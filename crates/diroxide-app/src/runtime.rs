//! The runtime: carries out the effects and requests that are I/O
//! (listing, planning and running jobs, watching, opening files, running
//! programs, writing the state folder) and turns their results into
//! [`AppEvent`]s. Frontends handle the screen and speech effects
//! themselves and hand the rest here.
//!
//! The work runs on worker threads, never on the input thread: one per
//! listing, one per plan, one per running job. Results come back on a
//! channel; [`Runtime::poll`] takes what is ready without waiting, and a
//! waker set with [`Runtime::set_waker`] tells the frontend that something
//! arrived. A listing's answer carries its request id, and the app drops
//! an answer to a request it no longer waits for.
//!
//! A job's questions (a conflict, an item's error, a password) block its
//! worker until the app answers through [`Request::Answer`]; a cancel
//! while a question is open answers it with Cancel. The engine's stall
//! watchdog reports through the same sink, so a stalled job is said as a
//! change of state.
//!
//! A frontend's loop is: `let screen = runtime.carry_out(&mut app,
//! app.handle(event));` then draw and say `screen`, then feed
//! `runtime.poll()` back to `app.handle`. [`Runtime::run_until_idle`] does
//! the same and waits for the workers, for tests and one-shot commands.

use std::collections::{HashMap, VecDeque};
use std::ffi::OsString;
use std::fmt;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use diroxide_archive::{Allowances, ArchiveError, ArchiveProvider, JobSecrets};
use diroxide_config::{ArchiveSettings, Paths};
use diroxide_core::{
    ConflictAction, ConflictAnswer, Effect, ErrorAction, JobId, JobState, Message, Place,
    RequestId, Secret, SecretRequest, Side,
};
use diroxide_ops::{
    Conflict, ConnectionAnswer, ConnectionQuestion, Engine, EngineOptions, ItemError, JobControl,
    JobNotice, JobProgress, JobSink, Journal, Ledger, Plan,
};
use diroxide_vfs::{
    CancelToken, OpContext, ProgressSink, ProgressUpdate, Registry, SecretSource, WatchHandle,
    limits,
};

mod archive_jobs;
// The readers of the custom columns (alpha 4, lane MA).
mod columns;
// The metadata commands' workers (alpha 4, lane MA).
mod meta;
// Change time's read-back and the Security dialog's hand-off (alpha 4,
// lane AP).
mod access;
pub use access::{SecurityDialog, SystemSecurityDialog};
// The photo helpers' reader (alpha 4, lane AP).
mod photos;
// Optional components (W4d).
mod components;
// Conversions on workers (alpha 4, lane AW).
mod converting;
// The gpg jobs and signature checks (alpha 4, lane AE).
mod crypt;
// The watched folders' tasks (alpha 4, lane AW).
mod watched;
// Plugins and script commands (W4d).
mod plugins;
// Hooks through the plugin hosts (lane A2, R25 commit 81).
mod hooks;
// The transfer queue (lane A2, R25 commit 79).
mod queue;
// The queue saved across restarts (lane Q2).
mod saved_queue;
// Free space asked with a short limit (lane A3, R25 commit 90).
mod space;
// The readers of the background type check (lane TA).
mod typing;
// Reserved for alpha 5's app lanes by the pre-wiring step (lane P5):
// batch rename (RA), compare and synchronize (SA), duplicates (DA), the
// flat view, collections and recent files (LA).
mod duplicates;
mod lists;
mod renaming;
// Search locked archives (alpha 7, lane SA2).
mod locked;
mod syncing;
// Reserved for alpha 6's app lanes by the contract step (lane P6): saved
// tasks and Save as script (KA), the folder tree (TA), the
// extended-attribute editor (XA), tags and labels as text (GA).
mod extended;
mod tags;
mod tasks;
mod tree;

pub(crate) use space::{question_lines, room_words};

use crate::app::{App, AppEvent};
use crate::request::{AskId, Question, Reply, Request, Spawn, SpawnKind};

/// Called when an event is ready, from whatever thread made it: the
/// frontend wakes its loop (W1d-2 wires it to the terminal's event wait).
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// Opens a file with the system's program for it, never through a shell
/// (the `opener` crate in the real runtime; a recorder in tests).
pub trait Opener: Send + Sync {
    /// Opens the file; the error is for the log, never shown (spike four
    /// found the crates' error text unreadable).
    fn open(&self, path: &Path) -> Result<(), String>;

    /// Opens a web or mail address with the system's browser or mail
    /// program, with no shell. The runtime has checked it first: only
    /// `https://`, `http://` and `mailto:` addresses, whole and plain,
    /// arrive here. An opener for files only refuses.
    fn open_address(&self, address: &str) -> Result<(), String> {
        let _ = address;
        Err("this opener opens files only".to_owned())
    }
}

/// The system opener, through the `opener` crate: ShellExecute on
/// Windows, `xdg-open` or `open` elsewhere, with no shell string.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemOpener;

impl Opener for SystemOpener {
    fn open(&self, path: &Path) -> Result<(), String> {
        if let Some(words) = diroxide_core::no_start::refusal("opening a file") {
            return Err(words);
        }
        opener::open(path).map_err(|e| e.to_string())
    }

    fn open_address(&self, address: &str) -> Result<(), String> {
        if let Some(words) = diroxide_core::no_start::refusal("opening an address") {
            return Err(words);
        }
        opener::open(address).map_err(|e| e.to_string())
    }
}

/// Lists and starts the programs that open a file, for Open with (alpha
/// 4, lane TA): the system's lists and its own dialog in the real
/// runtime; a recorder in tests, which never starts a program. Nothing is
/// ever run through a shell.
pub trait OpenWithPrograms: Send + Sync {
    /// The programs the system lists for a file (by its media type on
    /// Linux and the BSDs, by its extension on Windows), the default
    /// first.
    fn list(&self, file: &Path, mime: Option<&str>) -> crate::typing::OpenWithRows;

    /// Starts the program with this id on the file, never waited for; the
    /// error in lowercase words.
    fn start(&self, id: &str, file: &Path, mime: Option<&str>) -> Result<(), String>;

    /// Hands the file to the system's own Open with dialog, never waited
    /// for; the error in words ("No Open with dialog on this system.").
    fn choose_another(&self, file: &Path) -> Result<(), String>;
}

/// The system's Open with lists: the registry on Windows, the desktop
/// files on Linux and the BSDs, the application bundles on macOS.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemOpenWith;

impl OpenWithPrograms for SystemOpenWith {
    fn list(&self, file: &Path, mime: Option<&str>) -> crate::typing::OpenWithRows {
        crate::typing::OpenWithRows::of(&diroxide_vfs::open_with_list(file, mime).default_first())
    }

    fn start(&self, id: &str, file: &Path, mime: Option<&str>) -> Result<(), String> {
        if let Some(words) = diroxide_core::no_start::refusal("starting a program from Open with") {
            return Err(words);
        }
        let list = diroxide_vfs::open_with_list(file, mime);
        let app = list
            .apps
            .iter()
            .find(|app| app.id == id)
            .ok_or_else(|| "the system no longer lists that program".to_owned())?;
        app.start(file).map_err(|e| e.to_string())
    }

    fn choose_another(&self, file: &Path) -> Result<(), String> {
        if let Some(words) = diroxide_core::no_start::refusal("opening the Open with dialog") {
            return Err(words);
        }
        diroxide_vfs::choose_another_program(file).map_err(|e| e.to_string())
    }
}

/// A program to start: its path or name, its arguments, its working
/// folder and its extra environment. Built from a [`Spawn`]; never a shell
/// string made from names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Program {
    /// The program: a name looked up on the path, or a full path.
    pub program: OsString,
    /// Its arguments, each one argument.
    pub args: Vec<OsString>,
    /// The working folder.
    pub folder: PathBuf,
    /// Extra environment variables.
    pub env: Vec<(String, OsString)>,
}

/// Starts a program: with the terminal handed over, waiting for it to
/// end, or, for a launcher that does not wait ([`Launcher::waits`]), in a
/// window of its own.
pub trait Launcher: Send + Sync {
    /// Runs the program to its end, with the exit code when there is one;
    /// a launcher that does not wait returns once it has started, with no
    /// code.
    fn run(&self, program: &Program) -> Result<Option<i32>, String>;

    /// The user's shell and the arguments that make it run one command
    /// line: `$SHELL -c`, else on Windows PowerShell 7, then 5.1, then
    /// cmd, each found on the path rather than assumed (spike four found
    /// no PowerShell 7 on the owner's machine).
    fn shell(&self) -> (OsString, Vec<OsString>);

    /// The editor for F4 when the `editor` setting is empty: `$VISUAL`,
    /// `$EDITOR`, then the platform's. The runtime checks the setting
    /// first (the owner's answer 74).
    fn editor(&self) -> OsString;

    /// The editor the person chose outside diroxide, `$VISUAL` then
    /// `$EDITOR`, when one is set: the runtime puts it before textweaver
    /// found on the path, and [`Launcher::editor`]'s platform choice
    /// after both (lane AF). None by default.
    fn chosen_editor(&self) -> Option<OsString> {
        None
    }

    /// Whether [`Launcher::run`] waits for the program to end, the
    /// terminal handed over: the terminal frontend's launcher does, and
    /// the app hears [`AppEvent::ProgramEnded`]. A launcher that starts
    /// the program and returns at once, as the GUI's does (its programs
    /// run in windows of their own), says `false`: the handover hook is
    /// not called, and the app hears [`AppEvent::ProgramStarted`] with
    /// whether it started (lane A5).
    fn waits(&self) -> bool {
        true
    }
}

/// Runs programs on this machine with the standard library.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemLauncher;

fn on_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|folder| folder.join(name))
        .find(|candidate| candidate.is_file())
}

impl Launcher for SystemLauncher {
    fn run(&self, program: &Program) -> Result<Option<i32>, String> {
        if let Some(words) = diroxide_core::no_start::refusal("starting a program") {
            return Err(words);
        }
        let mut command = std::process::Command::new(&program.program);
        command.args(&program.args).current_dir(&program.folder);
        for (name, value) in &program.env {
            command.env(name, value);
        }
        command
            .status()
            .map(|status| status.code())
            .map_err(|e| e.to_string())
    }

    fn shell(&self) -> (OsString, Vec<OsString>) {
        if let Some(shell) = std::env::var_os("SHELL").filter(|s| !s.is_empty()) {
            return (shell, vec![OsString::from("-c")]);
        }
        if cfg!(windows) {
            let command = || vec![OsString::from("-NoLogo"), OsString::from("-Command")];
            if let Some(pwsh) = on_path("pwsh.exe") {
                return (pwsh.into_os_string(), command());
            }
            if let Some(powershell) = on_path("powershell.exe") {
                return (powershell.into_os_string(), command());
            }
            let cmd = std::env::var_os("ComSpec").unwrap_or_else(|| OsString::from("cmd.exe"));
            return (cmd, vec![OsString::from("/C")]);
        }
        (OsString::from("/bin/sh"), vec![OsString::from("-c")])
    }

    fn chosen_editor(&self) -> Option<OsString> {
        ["VISUAL", "EDITOR"]
            .into_iter()
            .find_map(|name| std::env::var_os(name).filter(|e| !e.is_empty()))
    }

    fn editor(&self) -> OsString {
        if let Some(editor) = self.chosen_editor() {
            return editor;
        }
        if cfg!(windows) {
            OsString::from("notepad.exe")
        } else if cfg!(target_os = "macos") {
            OsString::from("nano")
        } else {
            OsString::from("vi")
        }
    }
}

/// What the frontend does around a program that takes the terminal: leave
/// the alternate screen and raw mode before, come back after (W1d-2 wires
/// it; without one the program simply runs).
pub type TerminalHook = Box<dyn FnMut(Handover) + Send>;

/// The two moments of a handover.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Handover {
    /// Give the terminal to the program: restore the screen as it was.
    Suspend,
    /// Take it back: raw mode, the alternate screen, a full redraw.
    Resume,
}

/// How long a check of an action's targets may take before it is said.
const SLOW_CHECK: Duration = Duration::from_secs(1);

/// The questions workers wait on: the job that asks, and where the answer
/// goes.
type Asks = HashMap<AskId, (Option<JobId>, Sender<Reply>)>;

/// What the workers share with the runtime.
struct Shared {
    sender: Mutex<Sender<AppEvent>>,
    /// Work in flight that will end in an event: listings, plans, opens,
    /// and jobs not waiting for an answer.
    busy: AtomicUsize,
    waker: Mutex<Option<Waker>>,
    /// The questions workers wait on, with the job that asks.
    asks: Mutex<Asks>,
    next_ask: AtomicU64,
}

impl Shared {
    fn send(&self, event: AppEvent) {
        let sender = self
            .sender
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        let _ = sender.send(event);
        let waker = self
            .waker
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some(waker) = waker {
            waker();
        }
    }

    fn begin(&self) {
        self.busy.fetch_add(1, Ordering::SeqCst);
    }

    /// One worker fewer; never below none, so a plugin's question asked
    /// outside any job cannot wrap the count (W4d).
    fn end(&self) {
        let _ = self
            .busy
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
                Some(n.saturating_sub(1))
            });
    }

    /// Counts a worker idle while its plugin waits for the owner, when one
    /// is counted at all; returns whether it did.
    fn lower(&self) -> bool {
        self.busy
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
            .is_ok()
    }

    /// Asks a question and waits for the answer, counting the worker as
    /// idle meanwhile; a cancel while waiting answers `on_cancel`.
    fn ask(&self, question: Question, cancel: &CancelToken, on_cancel: Reply) -> Reply {
        let ask = AskId::new(self.next_ask.fetch_add(1, Ordering::SeqCst) + 1);
        let (reply_to, replies) = mpsc::channel();
        self.asks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(ask, (question.job(), reply_to));
        self.send(AppEvent::Asks { ask, question });
        self.end();
        loop {
            match replies.recv_timeout(Duration::from_millis(50)) {
                // The answerer counted this worker busy again.
                Ok(reply) => return reply,
                Err(RecvTimeoutError::Timeout) if !cancel.is_cancelled() => {}
                Err(_) => {
                    let still_asked = self
                        .asks
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .remove(&ask)
                        .is_some();
                    if still_asked {
                        self.begin();
                        return on_cancel;
                    }
                    // An answer is on its way, already counted busy.
                    return replies.recv().unwrap_or(on_cancel);
                }
            }
        }
    }

    /// Answers a waiting question once: the worker is counted busy again
    /// before it wakes, so the runtime never looks idle in between.
    fn answer(&self, ask: AskId, reply: Reply) {
        let waiting = self
            .asks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&ask);
        if let Some((_, reply_to)) = waiting {
            self.begin();
            if reply_to.send(reply).is_err() {
                self.end();
            }
        }
    }
}

/// Forwards a running job's progress and questions to the app.
struct ForwardSink {
    job: JobId,
    shared: Arc<Shared>,
    engine: Engine,
    cancel: CancelToken,
    last: Mutex<(Option<JobState>, Option<Instant>)>,
}

impl ForwardSink {
    /// Changes of state always go; other updates at most ten a second, the
    /// app thins them further by its own setting.
    fn worth_sending(&self, progress: &JobProgress) -> bool {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        let changed = last.0 != Some(progress.state);
        let due = last
            .1
            .is_none_or(|at| now.duration_since(at) >= Duration::from_millis(100));
        if changed || due {
            *last = (Some(progress.state), Some(now));
            true
        } else {
            false
        }
    }
}

impl JobSink for ForwardSink {
    fn progress(&self, progress: &JobProgress) {
        if self.worth_sending(progress) {
            self.shared.send(AppEvent::JobProgress {
                job: self.job,
                progress: progress.clone(),
            });
        }
    }

    fn conflict(&self, conflict: &Conflict) -> ConflictAnswer {
        let question = Question::Conflict {
            job: self.job,
            conflict: Box::new(conflict.clone()),
            replace_undoable: self.engine.replace_can_be_undone(conflict),
            adding: false,
        };
        let cancel = Reply::Conflict(ConflictAnswer::once(ConflictAction::Cancel));
        match self.shared.ask(question, &self.cancel, cancel) {
            Reply::Conflict(answer) => answer,
            _ => ConflictAnswer::once(ConflictAction::Cancel),
        }
    }

    fn error(&self, error: &ItemError) -> ErrorAction {
        let question = Question::Error {
            job: self.job,
            error: Box::new(error.clone()),
        };
        match self
            .shared
            .ask(question, &self.cancel, Reply::Error(ErrorAction::Cancel))
        {
            Reply::Error(action) => action,
            _ => ErrorAction::Cancel,
        }
    }

    /// The one question for a lost host (R25, 2.4), through the app; a
    /// cancel while it waits answers Keep waiting, and the gate then sees
    /// the job's own cancel.
    fn connection(&self, question: &ConnectionQuestion) -> ConnectionAnswer {
        let asked = Question::Connection {
            job: self.job,
            question: question.clone(),
        };
        let keep = Reply::Connection(ConnectionAnswer::KeepWaiting);
        match self.shared.ask(asked, &self.cancel, keep) {
            Reply::Connection(answer) => answer,
            _ => ConnectionAnswer::KeepWaiting,
        }
    }

    /// A line the job says once: a file resumed, or one that could not be.
    fn notice(&self, notice: &JobNotice) {
        self.shared.send(AppEvent::JobNotice {
            job: self.job,
            lines: notice.lines(),
        });
    }
}

/// Asks the app for a secret on behalf of a listing or a job (ADR-0009).
struct ForwardSecrets {
    job: Option<JobId>,
    shared: Arc<Shared>,
}

impl SecretSource for ForwardSecrets {
    fn ask(&self, request: &SecretRequest, cancel: &CancelToken) -> Option<Secret> {
        let question = Question::Secret {
            job: self.job,
            request: request.clone(),
        };
        match self.shared.ask(question, cancel, Reply::Secret(None)) {
            Reply::Secret(secret) => secret,
            _ => None,
        }
    }
}

/// Forwards a listing's count, so a slow folder says "Reading folder,
/// 12,000 so far".
struct ListingProgress {
    request: RequestId,
    shared: Arc<Shared>,
}

impl ProgressSink for ListingProgress {
    fn report(&self, update: ProgressUpdate) {
        self.shared.send(AppEvent::ListProgress {
            request: self.request,
            so_far: update.items_done,
        });
    }
}

/// A job that runs, or waits to.
struct RunningJob {
    control: JobControl,
}

/// Carries out I/O effects and requests, and queues their results.
pub struct Runtime {
    registry: Arc<Registry>,
    /// The registry without the plugins' providers, which each new
    /// catalog adds again (W4d).
    base: Arc<Registry>,
    /// Plugins and script commands (W4d).
    plugins: plugins::PluginRuntime,
    /// Optional components (W4d).
    components: components::ComponentRuntime,
    /// The `components_source` setting, from the app's settings.
    components_source: String,
    /// The Read text in picture jobs running, each with its cancel token
    /// (alpha 4, lane VA).
    picture_runs: Arc<Mutex<HashMap<JobId, CancelToken>>>,
    /// The metadata commands' jobs running, each with its cancel token
    /// (alpha 4, lane MA).
    meta_runs: Arc<Mutex<HashMap<JobId, CancelToken>>>,
    /// Duplicate searches waiting for the owner's answer to a large read.
    dup_answers: Arc<Mutex<HashMap<JobId, Sender<bool>>>>,
    /// The details list's field read running: a newer one or the list
    /// closing stops it.
    details_run: Option<CancelToken>,
    engine: Engine,
    shared: Arc<Shared>,
    receiver: Receiver<AppEvent>,
    queue: VecDeque<AppEvent>,
    jobs: Arc<Mutex<HashMap<JobId, RunningJob>>>,
    watches: [Option<WatchHandle>; 2],
    paths: Option<Paths>,
    opener: Arc<dyn Opener>,
    launcher: Arc<dyn Launcher>,
    hook: Option<TerminalHook>,
    /// The `editor` setting, when it names a program.
    editor: Option<OsString>,
    /// Where F4 looks for textweaver when no editor is chosen (lane AF);
    /// tests give none, so no lookup depends on the machine.
    editor_lookup: Option<diroxide_tools::ToolRegistry>,
    /// The archive provider in the registry, for the pack, unpack and test
    /// runners and for forgetting a locked archive.
    archives: Option<Arc<ArchiveProvider>>,
    /// The `[archives]` settings the provider was made from, when this
    /// runtime made it: a changed table makes it again.
    archive_settings: Option<ArchiveSettings>,
    /// The passwords of archive jobs between their plan and their run.
    archive_secrets: archive_jobs::JobSecretsMap,
    /// The arrival watch of Watch this folder (W3t): dropping it stops it.
    arrivals: Option<diroxide_ops::tracker::WatchRun>,
    /// Stops the check of an action's targets on the results (alpha 7,
    /// lane RP1).
    target_check: CancelToken,
    /// The walk behind the current results, whichever kind it is, and its
    /// control (W3a): one at a time, and Stop and Pause reach it.
    search: Option<(u64, diroxide_search::SearchControl)>,
    /// The transfer queue: when a confirmed plan starts (lane A2).
    scheduler: queue::Scheduler,
    /// A quit is under way: its stops interrupt running jobs, keeping
    /// their part files for a resume on Retry, rather than cancel them
    /// (lane A4).
    quitting: bool,
    /// The ledger of partial files, kept across engines made again: in
    /// the state folder once the paths are known (R25, 2.5).
    ledger: Arc<Ledger>,
    /// The `[jobs]` settings last applied (lane A2).
    job_settings: Option<diroxide_config::JobSettings>,
    /// The hosts each plugin said it lost, for a loss that turns final.
    lost: HashMap<String, Vec<diroxide_ops::HostKey>>,
    /// The engine's hook runner, through the plugin hosts (lane A2).
    hooks: Arc<hooks::AppHooks>,
    /// The active panel's place, marks and focus after the last batch,
    /// for the navigation hooks.
    nav_seen: Option<(Place, usize, Option<String>)>,
    /// The listings on their way, each with its cancel, so a listing the
    /// app no longer waits for stops (lane A2, R25 commit 77).
    listings: Arc<Mutex<HashMap<RequestId, CancelToken>>>,
    /// How long a place may take to say its free space (lane A3, R25
    /// commit 90).
    space_limit: Duration,
    /// The trash the engine lists, restores from and purges: the system's
    /// in the program, a test-only bin in tests (lane A3, R25 commit 89).
    trash: Arc<dyn diroxide_vfs::TrashBin>,
    /// The local volumes the Volumes list shows instead of this
    /// computer's, for tests that never list the owner's drives (lane
    /// A3).
    local_volumes: Option<Vec<diroxide_vfs::LocalPlace>>,
    /// Each panel's type check, counted, so a newer one stops the
    /// readers of the one before (lane TA).
    type_readers: typing::TypeReaders,
    /// Each panel's column reads, counted the same way (lane MA).
    column_readers: columns::ColumnReaders,
    /// Open with's lists and starts (lane TA): the system's, or a
    /// recorder in tests.
    open_with: Arc<dyn OpenWithPrograms>,
    /// The watched folders' running tasks (alpha 4, lane AW).
    hot: watched::WatchedRuntime,
    /// Windows' Security dialog for Change owner (lane AP): the system's,
    /// or a recorder in tests.
    security: Arc<dyn SecurityDialog>,
}

impl fmt::Debug for Runtime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Runtime")
            .field("registry", &self.registry)
            .field("busy", &self.shared.busy.load(Ordering::SeqCst))
            .field("paths", &self.paths)
            .finish_non_exhaustive()
    }
}

impl Runtime {
    /// A runtime over a registry, with the engine's default options, the
    /// system opener and launcher, and no state folder (nothing is
    /// written to disk but what jobs do).
    pub fn new(registry: Arc<Registry>) -> Self {
        let (sender, receiver) = mpsc::channel();
        // A registry that cannot open archives gets the archive provider,
        // at the `[archives]` defaults until the app's settings arrive
        // (see `carry_out`).
        let (registry, archives, archive_settings) = if crate::archives::serves_archives(&registry)
        {
            (registry, None, None)
        } else {
            let settings = ArchiveSettings::default();
            let (registry, provider) =
                crate::archives::install(&registry, crate::archives::provider(&settings, None));
            (registry, Some(provider), Some(settings))
        };
        let shared = Arc::new(Shared {
            sender: Mutex::new(sender),
            busy: AtomicUsize::new(0),
            waker: Mutex::new(None),
            asks: Mutex::new(HashMap::new()),
            next_ask: AtomicU64::new(0),
        });
        let ledger = Arc::new(Ledger::in_memory());
        let hooks = Arc::new(hooks::AppHooks::default());
        let runner: Arc<dyn diroxide_ops::HookRunner> = hooks.clone();
        // The base stays as given; the registry the engine and the
        // listings use asks remote free space with a time limit.
        let base = Arc::clone(&registry);
        let registry = Arc::new(space::timed(&registry, space::SPACE_LIMIT));
        let trash: Arc<dyn diroxide_vfs::TrashBin> = Arc::new(diroxide_vfs::SystemTrash::new());
        let engine = Engine::new(Arc::clone(&registry))
            .with_ledger(Arc::clone(&ledger))
            .with_hooks(runner)
            .with_trash(Arc::clone(&trash));
        // A host's gate speaks through the app: back, keep waiting, the
        // jobs cancelled or stopped (R25, 2.4). The gates outlive every
        // engine made again, and so does this listener.
        let speaker = Arc::clone(&shared);
        engine
            .gates()
            .on_event(move |event| speaker.send(AppEvent::Gate(event.clone())));
        Self {
            engine,
            base,
            plugins: plugins::PluginRuntime::default(),
            components: components::ComponentRuntime::default(),
            picture_runs: Arc::default(),
            meta_runs: Arc::default(),
            dup_answers: Arc::default(),
            details_run: None,
            components_source: String::new(),
            registry,
            shared,
            receiver,
            queue: VecDeque::new(),
            jobs: Arc::new(Mutex::new(HashMap::new())),
            watches: [None, None],
            paths: None,
            opener: Arc::new(SystemOpener),
            launcher: Arc::new(SystemLauncher),
            hook: None,
            editor: None,
            editor_lookup: None,
            archives,
            archive_settings,
            archive_secrets: Arc::new(Mutex::new(HashMap::new())),
            arrivals: None,
            target_check: CancelToken::new(),
            search: None,
            scheduler: queue::Scheduler::default(),
            quitting: false,
            ledger,
            job_settings: None,
            lost: HashMap::new(),
            hooks,
            nav_seen: None,
            listings: Arc::new(Mutex::new(HashMap::new())),
            space_limit: space::SPACE_LIMIT,
            trash,
            local_volumes: None,
            type_readers: typing::TypeReaders::default(),
            column_readers: columns::ColumnReaders::default(),
            open_with: Arc::new(SystemOpenWith),
            hot: watched::WatchedRuntime::default(),
            security: Arc::new(SystemSecurityDialog),
        }
    }

    /// The same runtime listing these local volumes in the Volumes list
    /// instead of this computer's drives and mounts: tests give places in
    /// their own folder, so the owner's drives are never asked.
    pub fn with_local_volumes(mut self, places: Vec<diroxide_vfs::LocalPlace>) -> Self {
        self.local_volumes = Some(places);
        self
    }

    /// The same runtime with another trash for the trash browser and its
    /// jobs: tests give a test-only bin, so the owner's trash is never
    /// listed or touched.
    pub fn with_trash_bin(mut self, trash: Arc<dyn diroxide_vfs::TrashBin>) -> Self {
        self.trash = trash;
        self.engine = self.engine.clone().with_trash(Arc::clone(&self.trash));
        self
    }

    /// The same runtime with another limit on how long a place may take
    /// to say its free space before it is "not known" (tests use a short
    /// one over a slow fake place).
    pub fn with_space_limit(mut self, limit: Duration) -> Self {
        self.space_limit = limit;
        self.rebuild_registry();
        self
    }

    /// The same runtime with an archive provider the caller installed in
    /// the registry itself (tests, a frontend with its own limits): the
    /// runners use it, and the settings no longer remake it.
    pub fn with_archive_provider(mut self, provider: Arc<ArchiveProvider>) -> Self {
        self.archives = Some(provider);
        self.archive_settings = None;
        self
    }

    /// The archive provider, when the registry has one this runtime knows.
    pub fn archives(&self) -> Option<&Arc<ArchiveProvider>> {
        self.archives.as_ref()
    }

    /// Makes the archive provider again from the `[archives]` table when
    /// it changed, the spool folder from the state folder; a provider the
    /// caller installed is left as it is. The cached indexes go with the
    /// old provider.
    pub fn apply_archive_settings(&mut self, settings: &ArchiveSettings) {
        let Some(current) = &self.archive_settings else {
            return;
        };
        if current == settings {
            return;
        }
        let provider = crate::archives::provider(settings, self.paths.as_ref());
        let (registry, provider) = crate::archives::install(&self.base, provider);
        self.base = registry;
        self.archives = Some(provider);
        self.archive_settings = Some(settings.clone());
        self.rebuild_registry();
    }

    /// Makes the registry again from the base and the enabled plugins'
    /// providers, with an engine over it (W4d).
    fn rebuild_registry(&mut self) {
        let registry = Arc::new(space::timed(
            &self.plugins.registry_with_providers(&self.base),
            self.space_limit,
        ));
        self.engine = self.engine_over(Arc::clone(&registry));
        self.registry = registry;
    }

    /// An engine over a registry that keeps what every engine shares: the
    /// options, the journal, the connection gates and their waiting jobs,
    /// the ledger of partial files and the global speed limit (lane A2).
    fn engine_over(&self, registry: Arc<Registry>) -> Engine {
        let mut engine = Engine::new(registry)
            .with_options(self.engine.options().clone())
            .with_gates(self.engine.gates().clone())
            .with_ledger(Arc::clone(&self.ledger))
            .with_speed_limit(self.engine.speed_limiter())
            .with_hooks(self.hooks.clone())
            .with_trash(Arc::clone(&self.trash))
            .with_tools(Arc::clone(self.engine.tools()));
        if let Some(journal) = self.engine.journal() {
            engine = engine.with_journal(journal.clone());
        }
        engine
    }

    /// The `[jobs]` settings, applied when they change: the queue's
    /// limits, the global speed limit and its scope, and the retries
    /// (R25 commit 80).
    pub fn apply_job_settings(&mut self, settings: &diroxide_config::JobSettings) {
        if self.job_settings.as_ref() == Some(settings) {
            return;
        }
        self.job_settings = Some(*settings);
        let limits = diroxide_ops::QueueLimits {
            per_host: usize::try_from(settings.per_host).unwrap_or(2).max(1),
            remote: usize::try_from(settings.remote).unwrap_or(4).max(1),
            ..diroxide_ops::QueueLimits::default()
        };
        let granted = self.scheduler.set_limits(limits);
        self.carry_granted(granted);
        let limiter = self.engine.speed_limit();
        let limit = diroxide_ops::SpeedLimit::bytes_per_second(
            settings.speed_limit_kb.saturating_mul(1000),
        );
        if limiter.limit() != limit {
            limiter.set(limit);
        }
        limiter.set_scope(match settings.speed_limit_scope {
            diroxide_config::SpeedLimitScope::Remote => diroxide_ops::LimitScope::RemoteJobs,
            diroxide_config::SpeedLimitScope::All => diroxide_ops::LimitScope::AllJobs,
        });
        let mut options = self.engine.options().clone();
        retries_from(&mut options, settings);
        if &options != self.engine.options() {
            self.engine = self.engine.clone().with_options(options);
        }
    }

    /// The same runtime with plugins off for the session (`--no-plugins`):
    /// nothing is started, and the Plugins menu says so (W4d).
    pub fn without_plugins(mut self) -> Self {
        self.plugins.turn_off();
        self
    }

    /// The same runtime starting plugins through another launcher: tests
    /// start the in-process fakes (W4d).
    pub fn with_plugin_launcher(
        mut self,
        launcher: Arc<dyn diroxide_plugins::host::Launcher>,
    ) -> Self {
        self.plugins.set_launcher(launcher);
        self
    }

    /// The same runtime fetching components from the owner's source
    /// alone, never a public address: tests, which never reach the
    /// network (W4d).
    pub fn with_components_offline(mut self) -> Self {
        self.components.set_offline();
        self
    }

    /// The same runtime fetching components through another fetcher
    /// (tests record what is fetched) (W4d).
    pub fn with_component_fetcher(
        mut self,
        fetcher: Arc<dyn diroxide_components::Fetcher>,
    ) -> Self {
        self.components.set_fetcher(fetcher);
        self
    }

    /// Stops every running plugin politely, within two seconds; a
    /// frontend calls it at quit (dropping the runtime kills what is
    /// left without waiting).
    pub fn stop_plugins(&mut self) {
        self.plugins.shutdown();
    }

    /// Sets the editor from the `editor` setting: a program's name on the
    /// path or its full path; empty leaves the choice to the launcher
    /// (`$VISUAL`, `$EDITOR`), then textweaver when
    /// [`Runtime::with_editor_lookup`] finds it, then the platform's. A
    /// changed setting
    /// reaches here through [`Request::SaveSetting`] too.
    pub fn set_editor(&mut self, editor: &str) {
        let editor = editor.trim();
        self.editor = (!editor.is_empty()).then(|| OsString::from(editor));
    }

    /// The same runtime making textweaver the editor for F4 when the
    /// tools registry finds it (`tw`, the owner's suggestion of November
    /// 6, 2026) and no editor is chosen: the `editor` setting, then
    /// `$VISUAL` and `$EDITOR`, then textweaver, then the platform's
    /// editor. textweaver turned off in `tools.toml` is passed over.
    pub fn with_editor_lookup(mut self, tools: diroxide_tools::ToolRegistry) -> Self {
        self.editor_lookup = Some(tools);
        self
    }

    /// The editor F4 starts: the `editor` setting, the launcher's chosen
    /// editor, textweaver when found, then the launcher's own. In a
    /// terminal (the launcher waits) on Linux and macOS, textweaver, a
    /// window program, is passed over unless chosen, and the launcher's
    /// own terminal editor starts (alpha 6, lane VF). On Windows the
    /// launcher's own is a window program too, so nothing changes there.
    fn editor_program(&self) -> OsString {
        if let Some(editor) = self.editor.clone() {
            return editor;
        }
        if let Some(editor) = self.launcher.chosen_editor() {
            return editor;
        }
        if self.launcher.waits() && !cfg!(windows) {
            return self.launcher.editor();
        }
        let textweaver = self.editor_lookup.as_ref().and_then(|tools| {
            match tools.find(crate::quickview::TEXTWEAVER) {
                Ok(diroxide_tools::ToolStatus::Found(program)) => Some(program.into_os_string()),
                _ => None,
            }
        });
        textweaver.unwrap_or_else(|| self.launcher.editor())
    }

    /// The same runtime running helper programs through `tools`: the tools
    /// registry in the program (7-Zip for a RAR, a conversion's tool), a
    /// recording runner in tests, so no test starts a real program. Every
    /// job's context and the archive listings carry it (CL's K4, lane AW).
    pub fn with_tool_runner(mut self, tools: Arc<dyn diroxide_vfs::ToolRunner>) -> Self {
        self.engine = self.engine.clone().with_tools(tools);
        self
    }

    /// The same runtime running the watched folders' carta conversions in
    /// a child of `program`, the current `diro`, which it can stop (lane
    /// AW); in process without it.
    pub fn with_carta_child(mut self, program: PathBuf) -> Self {
        self.hot.carta = diroxide_ops::convert::CartaRunner::child(program);
        self
    }

    /// The same runtime reading a tool's version through `registry` for a
    /// watched folder's approval (lane AW); tests give none, so no version
    /// command runs.
    pub fn with_tool_versions(mut self, registry: diroxide_tools::ToolRegistry) -> Self {
        self.hot.versions = Some(registry);
        self
    }

    /// A runtime with only the local provider.
    pub fn with_local() -> Self {
        Self::new(Arc::new(Registry::with_local()))
    }

    /// The same runtime with the config and state folders: the undo
    /// journal is written in the state folder, and the session, the
    /// prompts' histories, changed settings and the job queue (lane Q2)
    /// are saved there.
    pub fn with_paths(mut self, paths: Paths) -> Self {
        // The ledger of partial files lives in the state folder, so the
        // next start finds what a crash left; one that cannot be read is
        // said and kept, and this session's stays in memory.
        match Ledger::open(&paths.state_dir) {
            Ok(ledger) => {
                self.ledger = Arc::new(ledger);
                self.engine = self.engine.with_ledger(Arc::clone(&self.ledger));
            }
            Err(error) => self.queue.push_back(AppEvent::Problem(Message::could_not(
                "read",
                "the list of partial files",
                &error.to_string(),
                "",
            ))),
        }
        // The saved queue lives beside it (lane Q2): what the last
        // session held comes back as interrupted jobs, nothing started; a
        // file that does not read is said and set aside. Writes go to a
        // thread of their own, which says a failed one once.
        let speaker = Arc::clone(&self.shared);
        let report = Box::new(move |message| speaker.send(AppEvent::Problem(message)));
        let (note, problem) = self.scheduler.open_file(&paths.state_dir, report);
        if let Some(problem) = problem {
            self.queue.push_back(AppEvent::Problem(problem));
        }
        if let Some(note) = note {
            self.queue.push_back(AppEvent::Queue(Box::new(note)));
        }
        self.engine = self
            .engine
            .with_journal(Journal::new(paths.state_dir.clone()));
        if let (Some(provider), Some(settings)) = (&self.archives, &self.archive_settings) {
            provider.set_spool_dir(Some(settings.spool_dir(&paths)));
        }
        self.paths = Some(paths);
        self
    }

    /// The same runtime with the engine's options (built from the
    /// settings by [`engine_options`]).
    pub fn with_engine_options(mut self, options: EngineOptions) -> Self {
        self.engine = self.engine.with_options(options);
        self
    }

    /// The same runtime with another opener (a recorder in tests).
    pub fn with_opener(mut self, opener: Arc<dyn Opener>) -> Self {
        self.opener = opener;
        self
    }

    /// The opener, for this crate's own tests only, compiled out of the
    /// program: the quiet set-up's test proves the opener is its closed
    /// door before it asks for anything to be opened (lane NW2).
    #[cfg(test)]
    pub(crate) fn opener(&self) -> &Arc<dyn Opener> {
        &self.opener
    }

    /// The same runtime with other Open with lists and starts (a recorder
    /// in tests, which never starts a program).
    pub fn with_open_with(mut self, programs: Arc<dyn OpenWithPrograms>) -> Self {
        self.open_with = programs;
        self
    }

    /// The same runtime with another Security dialog (a recorder in
    /// tests, which never opens one; lane AP).
    pub fn with_security_dialog(mut self, dialog: Arc<dyn SecurityDialog>) -> Self {
        self.security = dialog;
        self
    }

    /// The same runtime with another launcher (a recorder in tests).
    pub fn with_launcher(mut self, launcher: Arc<dyn Launcher>) -> Self {
        self.launcher = launcher;
        self
    }

    /// Sets the waker the workers call when an event is ready. App-side
    /// hook for W1d-2: wake the terminal's event wait.
    pub fn set_waker(&mut self, waker: Waker) {
        *self
            .shared
            .waker
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(waker);
    }

    /// Sets what the frontend does around a program that takes the
    /// terminal. App-side hook for W1d-2: leave and re-enter the screen.
    pub fn set_terminal_hook(&mut self, hook: TerminalHook) {
        self.hook = Some(hook);
    }

    /// The registry.
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// The engine.
    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// Whether workers are still busy (waiting questions do not count).
    pub fn is_busy(&self) -> bool {
        self.shared.busy.load(Ordering::SeqCst) > 0
    }

    /// The control of a walk whose hits come all at its end (the largest
    /// items, the newest files, places looked up): it takes the place of
    /// the walk before, which stops, a held one too (alpha 7, lane RP3c).
    fn walk_control(&mut self, search: u64) -> diroxide_search::SearchControl {
        if let Some((_, old)) = self.search.take() {
            old.cancel();
        }
        let control = diroxide_search::SearchControl::new();
        self.search = Some((search, control.clone()));
        control
    }

    fn worker(&self, work: impl FnOnce(&Arc<Shared>) + Send + 'static) {
        let shared = Arc::clone(&self.shared);
        shared.begin();
        thread::spawn(move || {
            work(&shared);
            shared.end();
        });
    }

    /// Carries out an effect if it is I/O; returns whether it was. Screen
    /// and speech effects return `false` and are left to the frontend.
    /// [`Effect::AppRequests`] is the runtime's too, but the requests are
    /// the app's, so only [`Runtime::carry_out`] takes them; here it is
    /// consumed and the requests wait for that call.
    pub fn execute(&mut self, effect: &Effect) -> bool {
        match effect {
            Effect::AppRequests => true,
            Effect::List { request, place } => {
                self.list(*request, place.clone());
                true
            }
            Effect::StartJob(request) => {
                let engine = self.engine.clone();
                let request = request.clone();
                let jobs = Arc::clone(&self.jobs);
                let control = JobControl::new();
                lock(&jobs).insert(
                    request.id,
                    RunningJob {
                        control: control.clone(),
                    },
                );
                self.worker(move |shared| {
                    let sink = forward_sink(request.id, shared, &engine, &control);
                    let event = match engine.plan_with(&request, &control, &sink) {
                        Ok(plan) => {
                            AppEvent::JobFinished(Box::new(engine.run(&plan, &control, &sink)))
                        }
                        Err(error) => {
                            AppEvent::Problem(Message::from_error(request.kind.verb(), "", &error))
                        }
                    };
                    lock(&jobs).remove(&request.id);
                    shared.send(event);
                });
                true
            }
            Effect::CancelJob(job) => {
                self.cancel(*job);
                true
            }
            // A plugin's command runs through the app, which checks its
            // conditions and consent and makes it a job (W4d).
            Effect::RunPlugin(call) => {
                self.queue
                    .push_back(AppEvent::Command(call.command.clone()));
                true
            }
            Effect::OpenExternally(place) => {
                self.open(place.clone());
                true
            }
            Effect::OpenAddress(address) => {
                self.open_address(address.clone());
                true
            }
            Effect::SetClipboard(_) => {
                self.queue.push_back(AppEvent::Problem(Message::could_not(
                    "copy",
                    "to the system clipboard",
                    "alpha 1 keeps its own file clipboard",
                    "",
                )));
                true
            }
            _ => false,
        }
    }

    fn list(&self, request: RequestId, place: Place) {
        let registry = Arc::clone(&self.registry);
        if place.kind() == diroxide_core::PlaceKind::Archive
            && let Some(archives) = self.archives.clone()
        {
            let tools = Arc::clone(self.engine.tools());
            self.worker(move |shared| {
                list_archive(shared, &registry, &archives, request, place, tools);
            });
            return;
        }
        let cancel = CancelToken::new();
        lock(&self.listings).insert(request, cancel.clone());
        let listings = Arc::clone(&self.listings);
        self.worker(move |shared| {
            let progress = Arc::new(ListingProgress {
                request,
                shared: Arc::clone(shared),
            });
            let secrets = Arc::new(ForwardSecrets {
                job: None,
                shared: Arc::clone(shared),
            });
            let ctx = OpContext::new()
                .with_progress(progress)
                .with_secrets(secrets)
                .with_cancel(cancel.clone());
            let result = registry.resolve(&place).and_then(|provider| {
                let entries = match provider.as_streaming() {
                    Some(streaming) => list_streamed(shared, streaming, request, &place, &ctx)?,
                    None => provider.list(&place, &ctx)?,
                };
                shared.send(AppEvent::PlaceFacts {
                    place: place.clone(),
                    capabilities: provider.capabilities(&place),
                });
                Ok(entries)
            });
            lock(&listings).remove(&request);
            shared.send(AppEvent::Listed {
                request,
                place,
                result,
            });
        });
    }

    fn open(&self, place: Place) {
        let opener = Arc::clone(&self.opener);
        self.worker(move |shared| {
            let name = place
                .name()
                .map_or_else(|| place.to_string(), str::to_owned);
            let name = diroxide_core::names::display_name(&name).into_owned();
            if let Some(refusal) = limits::opener_refusal(&place) {
                shared.send(AppEvent::Problem(Message::error(format!(
                    "{refusal}: {name}."
                ))));
                return;
            }
            let Some(path) = place.local_path() else {
                shared.send(AppEvent::Problem(Message::could_not(
                    "open",
                    &name,
                    "only files on this computer open in other programs",
                    "",
                )));
                return;
            };
            if let Err(cause) = opener.open(Path::new(path)) {
                if let Some(refusal) = diroxide_core::no_start::said(&cause) {
                    // The doors are closed (DIRO_NO_START): said whole.
                    shared.send(AppEvent::Problem(Message::error(refusal)));
                    return;
                }
                shared.send(AppEvent::Problem(Message::could_not(
                    "open",
                    &name,
                    "the system has no program for it, or the program failed",
                    "Try Edit, or Run a command",
                )));
            }
        });
    }

    /// Opens a web or mail address on a worker, after checking it again
    /// by the safe opener rule: anything but a whole, plain `https://`,
    /// `http://` or `mailto:` address is refused and said.
    fn open_address(&mut self, address: String) {
        let shown = diroxide_core::names::spell_out(&address).into_owned();
        let what = match crate::quickview::LinkTarget::of(&address) {
            crate::quickview::LinkTarget::Web(_) => "the browser",
            crate::quickview::LinkTarget::Mail(_) => "the mail program",
            crate::quickview::LinkTarget::Refused(_) => {
                self.queue.push_back(AppEvent::Problem(Message::could_not(
                    "open",
                    &shown,
                    "only web and mail addresses open from here",
                    "",
                )));
                return;
            }
        };
        let opener = Arc::clone(&self.opener);
        self.worker(move |shared| {
            if let Err(cause) = opener.open_address(&address) {
                if let Some(refusal) = diroxide_core::no_start::said(&cause) {
                    // The doors are closed (DIRO_NO_START): said whole.
                    shared.send(AppEvent::Problem(Message::error(refusal)));
                    return;
                }
                shared.send(AppEvent::Problem(Message::could_not(
                    "open",
                    &shown,
                    &format!("{what} did not start"),
                    "Copy the address and open it yourself",
                )));
            }
        });
    }

    fn cancel(&mut self, job: JobId) {
        // A job that waits its turn leaves the queue at once: nothing was
        // done, and its report says it was cancelled (R25, 2.2).
        let (waiting, granted) = self.scheduler.cancel(job);
        if let Some(plan) = waiting {
            lock(&self.jobs).remove(&job);
            let mut report = diroxide_ops::JobReport::new(job, plan.kind);
            report.cancelled = true;
            self.queue
                .push_back(AppEvent::JobFinished(Box::new(report)));
        }
        self.carry_granted(granted);
        if let Some(running) = lock(&self.jobs).get(&job) {
            // Quit's stop keeps a copy's part file and its ledger line, the
            // way a lost connection does; Cancel removes them.
            if self.quitting {
                running.control.interrupt();
            } else {
                running.control.cancel.cancel();
            }
        }
        self.plugins.cancel(job);
        self.components.cancel(job);
        if let Some(token) = lock(&self.picture_runs).get(&job) {
            token.cancel();
        }
        if let Some(token) = lock(&self.meta_runs).get(&job) {
            token.cancel();
        }
        let asks: Vec<AskId> = lock(&self.shared.asks)
            .iter()
            .filter(|(_, (asker, _))| *asker == Some(job))
            .map(|(ask, _)| *ask)
            .collect();
        for ask in asks {
            self.shared.answer(ask, Reply::Error(ErrorAction::Cancel));
        }
    }

    /// Carries out one request from the app.
    pub fn request(&mut self, request: Request) {
        match request {
            Request::Components(request) => {
                let shared = Arc::clone(&self.shared);
                let worker = |work: Work| {
                    spawn_worker(&shared, work);
                };
                self.components.request(
                    *request,
                    self.paths.as_ref(),
                    &self.components_source,
                    &worker,
                );
            }
            Request::Plugins(request) => {
                let shared = Arc::clone(&self.shared);
                let worker = |work: Work| {
                    spawn_worker(&shared, work);
                };
                self.plugins
                    .request(*request, &self.shared, self.paths.as_ref(), &worker);
            }
            Request::Plan(job) => {
                // Kept for the saved queue, so an interrupted job can be
                // planned again (lane Q2).
                self.scheduler.planned(&job);
                let engine = self.engine.clone();
                let control = JobControl::new();
                let registry = Arc::clone(&self.registry);
                self.worker(move |shared| {
                    let sink = forward_sink(job.id, shared, &engine, &control);
                    let result = engine.plan_with(&job, &control, &sink).map(Box::new);
                    // A remote destination that cannot say its free space
                    // is said before the plan's question; the copy goes on
                    // (R25, 3.4).
                    if let Ok(plan) = &result
                        && let Some(line) = space::room_not_known(&registry, &job, plan)
                    {
                        shared.send(AppEvent::PlanNote { job: job.id, line });
                    }
                    shared.send(AppEvent::Planned {
                        job: job.id,
                        result,
                    });
                });
            }
            Request::PlanMoves { request, moves } => {
                // Moves into several folders, planned by the engine so the
                // checks and the before-move hooks are any move's (lane AF).
                self.scheduler.planned(&request);
                let engine = self.engine.clone();
                let control = JobControl::new();
                self.worker(move |shared| {
                    let sink = forward_sink(request.id, shared, &engine, &control);
                    let result = engine
                        .plan_moves(&request, &moves, &control, &sink)
                        .map(Box::new);
                    shared.send(AppEvent::Planned {
                        job: request.id,
                        result,
                    });
                });
            }
            Request::PlanUndo { job, record } => {
                let engine = self.engine.clone();
                self.worker(move |shared| {
                    let result = engine.plan_undo(&record, job).map(Box::new);
                    shared.send(AppEvent::Planned { job, result });
                });
            }
            Request::Run(plan) => self.run(*plan),
            Request::Answer { ask, reply } => {
                // A job that asked gave its slot back; its answer waits for
                // the slot again (R25, 2.2).
                let job = lock(&self.shared.asks).get(&ask).and_then(|(job, _)| *job);
                let granted = self.scheduler.answer(job, ask, reply);
                self.carry_granted(granted);
            }
            Request::Queue(request) => self.queue_request(request),
            Request::StopListing(listing) => {
                if let Some(cancel) = lock(&self.listings).get(&listing) {
                    cancel.cancel();
                }
            }
            Request::Watch { side, place } => self.watch(side, place),
            // The Volumes list (lane A3, R25 commit 88): the rows from
            // their three sources, then each row's free space as it
            // answers, within the limit, off the input thread.
            Request::Volumes {
                generation,
                hidden,
                devices,
                spaces,
            } => self.volumes_asked(generation, hidden, devices, spaces),
            // The trash browser (lane A3, R25 commit 89): its listing and
            // its plans run off the input thread, through the engine's
            // trash.
            Request::ListTrash => {
                let engine = self.engine.clone();
                self.worker(move |shared| {
                    let result = engine.list_trash(&OpContext::new()).map_err(|error| {
                        error.sentence().unwrap_or_else(|| {
                            Message::from_error("list", "the trash", &error).text
                        })
                    });
                    shared.send(AppEvent::TrashListed(result));
                });
            }
            Request::PlanTrash { job, kind, items } => {
                let engine = self.engine.clone();
                self.worker(move |shared| {
                    let result = engine.plan_trash_items(job, kind, items).map(Box::new);
                    shared.send(AppEvent::Planned { job, result });
                });
            }
            Request::PlanEmptyTrash { job } => {
                let engine = self.engine.clone();
                self.worker(move |shared| {
                    let result = engine.plan_empty_trash(job).map(Box::new);
                    shared.send(AppEvent::Planned { job, result });
                });
            }
            Request::Room { side, place } => {
                let registry = Arc::clone(&self.registry);
                let limit = self.space_limit;
                self.worker(move |shared| {
                    let space = registry.resolve(&place).ok().and_then(|provider| {
                        let asked = place.clone();
                        space::within(limit, &OpContext::new(), move |ctx| {
                            provider.space(&asked, ctx)
                        })
                        .and_then(Result::ok)
                    });
                    shared.send(AppEvent::Room { side, place, space });
                });
            }
            Request::Places => {
                let sources = self.plugins.site_sources();
                self.worker(move |shared| {
                    shared.send(AppEvent::Places(diroxide_vfs::local_places()));
                    // The plugins' sites, asked without signing in.
                    let sites = plugins::sites_of(&sources);
                    shared.send(AppEvent::Sites(sites));
                });
            }
            Request::SaveSession(session) => {
                if let Some(paths) = &self.paths
                    && let Err(error) = diroxide_config::save_session(paths, &session)
                {
                    self.queue.push_back(AppEvent::Problem(Message::from_error(
                        "save",
                        "the session",
                        &error,
                    )));
                }
            }
            Request::SaveHistory { key, entries } => {
                if let Some(paths) = &self.paths
                    && let Err(error) = crate::state::save_history(paths, &key, &entries)
                {
                    self.queue.push_back(AppEvent::Problem(Message::could_not(
                        "save",
                        &format!("the {key} history"),
                        &error,
                        "",
                    )));
                }
            }
            Request::SaveSetting { key, value } => {
                if key == "editor" {
                    let editor = value
                        .as_ref()
                        .and_then(|v| v.as_str())
                        .unwrap_or_default()
                        .to_owned();
                    self.set_editor(&editor);
                }
                if let Some(paths) = &self.paths {
                    let saved = match value {
                        Some(value) => diroxide_config::set_setting(paths, &key, value),
                        None => diroxide_config::reset_setting(paths, &key),
                    };
                    if let Err(error) = saved {
                        self.queue.push_back(AppEvent::Problem(Message::from_error(
                            "save", &key, &error,
                        )));
                    }
                }
            }
            Request::EditKeymap(edit) => {
                if let Some(paths) = &self.paths
                    && let Err(said) = crate::keymap::file::save(paths, &edit)
                {
                    self.queue
                        .push_back(AppEvent::Problem(Message::error(said)));
                }
            }
            Request::Settle(job) => {
                if let Some(paths) = &self.paths {
                    let _ = Journal::new(paths.state_dir.clone()).settle(job);
                }
            }
            Request::Spawn(spawn) => self.spawn(&spawn),
            Request::PlanUnpack { job, request } => {
                let Some(archives) = self.archives.clone() else {
                    self.queue.push_back(AppEvent::ArchivePlanned {
                        job,
                        result: Err(archive_jobs::no_archives("unpack")),
                    });
                    return;
                };
                let registry = Arc::clone(&self.registry);
                let map = Arc::clone(&self.archive_secrets);
                let tools = Arc::clone(self.engine.tools());
                self.worker(move |shared| {
                    archive_jobs::plan_unpack_job(
                        shared, &registry, &archives, &map, job, &request, tools,
                    );
                });
            }
            Request::PlanPack { job, request } => {
                let registry = Arc::clone(&self.registry);
                let tools = Arc::clone(self.engine.tools());
                self.worker(move |shared| {
                    archive_jobs::plan_pack_job(shared, &registry, job, &request, tools);
                });
            }
            Request::Convert(ask) => self.convert(*ask),
            Request::Crypt(ask) => self.crypt(*ask),
            Request::Watched(request) => self.watched(*request),
            Request::PlanRewrite(ask) => {
                let Some(archives) = self.archives.clone() else {
                    self.queue.push_back(AppEvent::ArchivePlanned {
                        job: ask.job,
                        result: Err(archive_jobs::no_archives("change")),
                    });
                    return;
                };
                let tools = Arc::clone(self.engine.tools());
                self.worker(move |shared| {
                    archive_jobs::plan_rewrite_job(shared, &archives, &ask, tools);
                });
            }
            Request::PlanAdd(ask) => {
                let Some(archives) = self.archives.clone() else {
                    self.queue.push_back(AppEvent::ArchivePlanned {
                        job: ask.job,
                        result: Err(archive_jobs::no_archives("add to")),
                    });
                    return;
                };
                let engine = self.engine.clone();
                let registry = Arc::clone(&self.registry);
                let map = Arc::clone(&self.archive_secrets);
                self.worker(move |shared| {
                    archive_jobs::plan_add_job(shared, &engine, &registry, &archives, &map, *ask);
                });
            }
            Request::RunArchive(plan) => {
                let Some(archives) = self.archives.clone() else {
                    self.queue
                        .push_back(AppEvent::Problem(archive_jobs::no_archives("run")));
                    return;
                };
                let engine = self.engine.clone();
                let registry = Arc::clone(&self.registry);
                let map = Arc::clone(&self.archive_secrets);
                let job = plan.job();
                let control = self.register(job);
                let jobs = Arc::clone(&self.jobs);
                self.worker(move |shared| {
                    archive_jobs::run_archive_job(
                        shared, &engine, &registry, &archives, &map, &control, &plan,
                    );
                    lock(&jobs).remove(&job);
                });
            }
            Request::TestArchive { job, archive } => {
                let Some(archives) = self.archives.clone() else {
                    self.queue
                        .push_back(AppEvent::Problem(archive_jobs::no_archives("test")));
                    return;
                };
                let engine = self.engine.clone();
                let control = self.register(job);
                let jobs = Arc::clone(&self.jobs);
                self.worker(move |shared| {
                    archive_jobs::test_archive_job(
                        shared, &engine, &archives, &control, job, &archive,
                    );
                    lock(&jobs).remove(&job);
                });
            }
            Request::OpenViewer {
                request,
                place,
                size,
                cap,
            } => {
                let registry = Arc::clone(&self.registry);
                let tools = Arc::clone(self.engine.tools());
                self.worker(move |shared| {
                    let result = open_viewer_source(shared, &registry, &place, size, cap, tools);
                    shared.send(AppEvent::ViewerSource {
                        request,
                        place,
                        result,
                    });
                });
            }
            Request::ViewerWords(ask) => {
                let registry = Arc::clone(&self.registry);
                self.worker(move |shared| {
                    let crate::request::WordsAsk {
                        request,
                        place,
                        entry,
                        refresh,
                        preview,
                    } = *ask;
                    let cancel = CancelToken::new();
                    let result = preview
                        .read(&registry, &place, &entry, refresh, &cancel)
                        .map_err(|error| {
                            let name = diroxide_core::names::display_name(&entry.name).into_owned();
                            Message::from_error("read", &name, &error)
                        });
                    shared.send(AppEvent::ViewerWords {
                        request,
                        place,
                        result,
                    });
                });
            }
            Request::ArchiveEntries(place) => {
                let Some(archives) = self.archives.clone() else {
                    return;
                };
                let tools = Arc::clone(self.engine.tools());
                self.worker(move |shared| {
                    let source: Arc<dyn SecretSource> = Arc::new(ForwardSecrets {
                        job: None,
                        shared: Arc::clone(shared),
                    });
                    let secrets = JobSecrets::new(source);
                    // 7-Zip counts a RAR's entries (lane AW).
                    let opened = secrets.with_tries(&OpContext::new().with_tools(tools), |ctx| {
                        archives.open_archive(&place, ctx, Allowances::default())
                    });
                    secrets.forget();
                    let line = match opened {
                        Ok(opened) => {
                            let summary = opened.index().summary();
                            Ok(format!(
                                "Entries: {}",
                                diroxide_core::format::count(
                                    summary.members + summary.folders,
                                    "item",
                                    "items"
                                )
                            ))
                        }
                        Err(error) => Err(error.message("count", "the entries")),
                    };
                    shared.send(AppEvent::ArchiveEntries { place, line });
                });
            }
            Request::Details(ask) => {
                let registry = Arc::clone(&self.registry);
                let cancel = CancelToken::new();
                if ask.wanted == crate::details::Wanted::Fields
                    && let Some(older) = self.details_run.replace(cancel.clone())
                {
                    older.cancel();
                }
                self.worker(move |shared| {
                    let note = crate::details::answer_with(&registry, &ask, &cancel);
                    shared.send(AppEvent::Details(Box::new(note)));
                });
            }
            Request::StopDetails => {
                if let Some(running) = self.details_run.take() {
                    running.cancel();
                }
            }
            Request::PictureText { job, place, tools } => {
                let registry = Arc::clone(&self.registry);
                let token = CancelToken::new();
                lock(&self.picture_runs).insert(job, token.clone());
                let runs = Arc::clone(&self.picture_runs);
                self.worker(move |shared| {
                    let result = crate::picture_text::read(&registry, &place, &tools, &token);
                    lock(&runs).remove(&job);
                    shared.send(AppEvent::PictureText { job, place, result });
                });
            }
            // The metadata commands (alpha 4, lane MA): a job's token is
            // kept until its answer, so Cancel stops the engine.
            Request::Meta(ask) => {
                let registry = Arc::clone(&self.registry);
                let token = CancelToken::new();
                let job = meta::job_of(&ask);
                if let Some(job) = job {
                    lock(&self.meta_runs).insert(job, token.clone());
                }
                let runs = Arc::clone(&self.meta_runs);
                // A list's signature is checked through the tools (lane AE).
                let tools = Arc::clone(self.engine.tools());
                self.worker(move |shared| {
                    meta::run(shared, &registry, tools.as_ref(), *ask, token);
                    if let Some(job) = job {
                        lock(&runs).remove(&job);
                    }
                });
            }
            // Change time's read-back, Change owner's hand-off (lane AP).
            Request::Access(ask) => {
                let registry = Arc::clone(&self.registry);
                let security = Arc::clone(&self.security);
                self.worker(move |shared| access::run(shared, &registry, &security, *ask));
            }
            // The photo helpers' facts (lane AP).
            Request::Photos(ask) => {
                let registry = Arc::clone(&self.registry);
                self.worker(move |shared| photos::run(shared, &registry, *ask));
            }
            Request::ToolsReport(tools) => {
                self.worker(move |shared| {
                    let report = tools.0.report();
                    shared.send(AppEvent::ToolsReported(Box::new(report)));
                });
            }
            Request::DropArchiveJob(job) => {
                // Dropping the job's secrets wipes its password.
                lock(&self.archive_secrets).remove(&job);
            }
            Request::ForgetArchive(container) => {
                if let Some(archives) = &self.archives {
                    archives.forget(&container);
                }
            }
            Request::Sweep { folders } => {
                let registry = Arc::clone(&self.registry);
                let spool = match (&self.paths, &self.archive_settings) {
                    (Some(paths), Some(settings)) => Some(settings.spool_dir(paths)),
                    (Some(paths), None) => Some(paths.spool_dir()),
                    _ => None,
                };
                // Nothing is said: what is swept is the program's own.
                thread::spawn(move || {
                    crate::archives::sweep(&registry, spool.as_deref(), &folders);
                });
            }
            Request::SaveLabels(store) => {
                if let Some(paths) = &self.paths
                    && let Err(error) = crate::labels::save(paths, &store)
                {
                    self.queue.push_back(AppEvent::Problem(Message::could_not(
                        "save",
                        "the labels",
                        &error,
                        "",
                    )));
                }
            }
            Request::SaveBookmarks(bookmarks) => {
                if let Some(paths) = &self.paths
                    && let Err(error) = crate::bookmarks::save(paths, &bookmarks)
                {
                    self.queue.push_back(AppEvent::Problem(Message::could_not(
                        "save",
                        "the bookmarks",
                        &error,
                        "",
                    )));
                }
            }
            Request::SaveViews(views) => {
                if let Some(paths) = &self.paths
                    && let Err(error) = crate::views::save(paths, &views)
                {
                    self.queue.push_back(AppEvent::Problem(Message::could_not(
                        "save",
                        "the folder views",
                        &error,
                        "",
                    )));
                }
            }
            // Reserved for alpha 5's app lanes (lane P5).
            Request::RenameBatch(ask) => self.rename_request(*ask),
            Request::Sync(ask) => self.sync_request(*ask),
            Request::Duplicates(ask) => self.dups_request(*ask),
            Request::Lists(ask) => self.lists_request(*ask),
            // Reserved for alpha 6's app lanes (lane P6).
            Request::Tasks(ask) => self.tasks_request(*ask),
            Request::Tree(ask) => self.tree_request(*ask),
            Request::Extended(ask) => self.extended_request(*ask),
            Request::Tags(ask) => self.tags_request(*ask),
            Request::SaveTabSets(sets) => {
                if let Some(paths) = &self.paths
                    && let Err(error) = crate::tabs::save(paths, &sets)
                {
                    self.queue.push_back(AppEvent::Problem(Message::could_not(
                        "save",
                        "the tab sets",
                        &error,
                        "",
                    )));
                }
            }
            Request::CheckPlaces { request, places } => {
                let registry = Arc::clone(&self.registry);
                self.worker(move |shared| {
                    let ctx = OpContext::new();
                    let mut missing = Vec::new();
                    let mut unreadable = 0;
                    for place in places {
                        match registry
                            .resolve(&place)
                            .and_then(|provider| provider.stat(&place, &ctx))
                        {
                            Ok(_) => {}
                            Err(diroxide_vfs::VfsError::NotFound) => missing.push(place),
                            Err(_) => unreadable += 1,
                        }
                    }
                    shared.send(AppEvent::PlacesChecked {
                        request,
                        missing,
                        unreadable,
                    });
                });
            }
            Request::WatchArrivals { watch, place, pace } => {
                self.watch_arrivals(watch, place, pace);
            }
            Request::StopArrivals => self.arrivals = None,
            Request::Search {
                search,
                query,
                clock,
            } => self.start_search(search, *query, clock),
            Request::SearchLocked {
                search,
                archives,
                query,
                clock,
            } => self.search_locked(search, archives, *query, clock),
            Request::StatPlaces { search, places } => {
                let registry = Arc::clone(&self.registry);
                let control = self.walk_control(search);
                self.worker(move |shared| {
                    let ctx = control.op_context();
                    let mut found = Vec::new();
                    let mut missing = Vec::new();
                    let mut unreadable = 0;
                    for place in places {
                        if held_or_stopped(&control) {
                            break;
                        }
                        match registry
                            .resolve(&place)
                            .and_then(|provider| provider.stat(&place, &ctx))
                        {
                            Ok(entry) => found.push(diroxide_search::SearchHit::new(place, entry)),
                            Err(diroxide_vfs::VfsError::NotFound) => missing.push(place),
                            Err(_) => unreadable += 1,
                        }
                    }
                    shared.send(AppEvent::LabeledFound {
                        search,
                        found,
                        missing,
                        unreadable,
                    });
                });
            }
            Request::Compare {
                request,
                before,
                after,
                options,
            } => {
                let registry = Arc::clone(&self.registry);
                self.worker(move |shared| {
                    let result = compare_two(shared, &registry, request, &before, &after, &options);
                    shared.send(AppEvent::Compared { request, result });
                });
            }
            Request::SaveSearch(saved) => {
                if let Some(paths) = &self.paths {
                    let folder = paths.state_dir.join(diroxide_search::SAVED_FOLDER);
                    if let Err(error) = saved.save(&folder) {
                        let line = format!("Could not save the search: {error}");
                        self.queue
                            .push_back(AppEvent::Problem(Message::error(line)));
                    }
                }
            }
            Request::ListSaved { request } => {
                let folder = self
                    .paths
                    .as_ref()
                    .map(|p| p.state_dir.join(diroxide_search::SAVED_FOLDER));
                self.worker(move |shared| {
                    let found = folder
                        .map(|folder| {
                            diroxide_search::Saved::list(&folder)
                                .into_iter()
                                .map(|(path, result)| (path, result.map_err(|e| e.to_string())))
                                .collect()
                        })
                        .unwrap_or_default();
                    shared.send(AppEvent::SavedListed { request, found });
                });
            }
            Request::DeleteSaved(path) => {
                // Only a file inside the saved searches' own folder.
                let inside = self.paths.as_ref().is_some_and(|p| {
                    path.parent() == Some(p.state_dir.join(diroxide_search::SAVED_FOLDER).as_path())
                        && path.extension().is_some_and(|x| x == "toml")
                });
                if inside && let Err(error) = std::fs::remove_file(&path) {
                    let line = format!("Could not delete the saved search: {error}");
                    self.queue
                        .push_back(AppEvent::Problem(Message::error(line)));
                }
            }
            Request::SpaceList {
                request,
                place,
                grouping,
                clock,
            } => {
                let registry = Arc::clone(&self.registry);
                self.worker(move |shared| {
                    use diroxide_search::{Grouping, SearchControl};
                    let control = SearchControl::new();
                    let leaf = crate::panel::place_leaf(&place);
                    let result = match grouping {
                        Grouping::Kind => {
                            diroxide_search::space_by_kind(&place, &registry, &control)
                        }
                        Grouping::Age => diroxide_search::space_by_age(
                            &place,
                            &registry,
                            clock.0.as_ref(),
                            &control,
                        ),
                        _ => diroxide_search::space_list(&place, &registry, &control),
                    }
                    .map_err(|error| Message::from_error("count", &leaf, &error));
                    shared.send(AppEvent::SpaceListed { request, result });
                });
            }
            Request::Largest {
                search,
                place,
                limit,
            } => {
                let registry = Arc::clone(&self.registry);
                let control = self.walk_control(search);
                self.worker(move |shared| {
                    let leaf = crate::panel::place_leaf(&place);
                    let result = diroxide_search::largest_below(&place, &registry, &control, limit)
                        .map_err(|error| Message::from_error("search", &leaf, &error));
                    shared.send(AppEvent::LargestFound { search, result });
                });
            }
            Request::DirSizes { request, places } => {
                let registry = Arc::clone(&self.registry);
                self.worker(move |shared| {
                    let control = diroxide_search::SearchControl::new();
                    let sizes = diroxide_search::size_every_folder(
                        &places,
                        &registry,
                        &control,
                        &mut |_, _| {},
                    )
                    .into_iter()
                    .map(|(place, result)| {
                        let leaf = crate::panel::place_leaf(&place);
                        let result =
                            result.map_err(|error| Message::from_error("size", &leaf, &error));
                        (place, result)
                    })
                    .collect();
                    shared.send(AppEvent::DirSized { request, sizes });
                });
            }
            Request::Newest {
                search,
                scope,
                before,
                clock,
            } => {
                let registry = Arc::clone(&self.registry);
                let control = self.walk_control(search);
                self.worker(move |shared| {
                    let leaf = scope
                        .places
                        .first()
                        .map(crate::panel::place_leaf)
                        .unwrap_or_default();
                    let result = diroxide_search::newest_files(
                        &scope,
                        &registry,
                        clock.0.as_ref(),
                        &control,
                        before,
                    )
                    .map_err(|error| Message::from_error("search", &leaf, &error));
                    shared.send(AppEvent::NewestFound { search, result });
                });
            }
            Request::StopSearch => {
                if let Some((_, control)) = &self.search {
                    control.cancel();
                }
            }
            Request::PauseSearch(pause) => {
                if let Some((_, control)) = &self.search {
                    if pause {
                        control.pause();
                    } else {
                        control.resume();
                    }
                }
            }
            Request::CheckStale { search, row, hit } => {
                let registry = Arc::clone(&self.registry);
                self.worker(move |shared| {
                    let freshness =
                        diroxide_search::stale_check(&hit, &registry, &OpContext::new());
                    shared.send(AppEvent::StaleChecked {
                        search,
                        row,
                        freshness,
                    });
                });
            }
            Request::CheckTargets {
                search,
                token,
                hits,
            } => self.check_targets(search, token, hits),
            Request::StopTargetCheck => self.target_check.cancel(),
            Request::FilterContents {
                request,
                side: _,
                place,
                filter,
                hidden,
                clock,
            } => {
                let registry = Arc::clone(&self.registry);
                self.worker(move |shared| {
                    let result = filter_contents(&registry, place, *filter, hidden, &clock);
                    shared.send(AppEvent::FilterContents { request, result });
                });
            }
            Request::CheckTypes {
                side,
                listing,
                folder,
                items,
                urgent,
                types,
                clock,
            } => {
                let job = typing::TypeJob {
                    side,
                    listing,
                    generation: self.type_readers.next(side),
                    current: self.type_readers.current(side),
                    folder,
                    items,
                    next: AtomicUsize::new(0),
                    urgent,
                    types,
                    clock: clock.0,
                    registry: Arc::clone(&self.registry),
                };
                self.worker(move |shared| typing::run(shared, &job));
            }
            Request::StopTypes(side) => {
                self.type_readers.next(side);
            }
            Request::ReadColumns {
                side,
                listing,
                folder,
                items,
                urgent,
                costs,
                pipeline,
                ask,
            } => {
                let job = columns::ColumnJob {
                    side,
                    listing,
                    generation: self.column_readers.next(side),
                    current: self.column_readers.current(side),
                    folder,
                    items,
                    next: AtomicUsize::new(0),
                    urgent,
                    costs,
                    pipeline: pipeline.0,
                    registry: Arc::clone(&self.registry),
                    ask,
                };
                self.worker(move |shared| columns::run(shared, &job));
            }
            Request::StopColumns(side) => {
                self.column_readers.next(side);
            }
            Request::ListOpenWith { place, mime } => {
                let programs = Arc::clone(&self.open_with);
                self.worker(move |shared| {
                    let list = match place.local_path() {
                        Some(path) => programs.list(Path::new(path), mime.as_deref()),
                        None => crate::typing::OpenWithRows::default(),
                    };
                    shared.send(AppEvent::OpenWithListed {
                        place,
                        list: Box::new(list),
                    });
                });
            }
            Request::StartWith {
                place,
                program,
                mime,
            } => {
                let programs = Arc::clone(&self.open_with);
                self.worker(move |shared| {
                    let name = place
                        .name()
                        .map_or_else(|| place.to_string(), str::to_owned);
                    let name = diroxide_core::names::display_name(&name).into_owned();
                    let object = format!("{name} with {}", program.name);
                    let cause = match (limits::opener_refusal(&place), place.local_path()) {
                        (Some(refusal), _) => Some(refusal.to_lowercase()),
                        (None, None) => {
                            Some("only files on this computer open in other programs".to_owned())
                        }
                        (None, Some(path)) => programs
                            .start(&program.id, Path::new(path), mime.as_deref())
                            .err(),
                    };
                    if let Some(cause) = cause {
                        let line = match diroxide_core::no_start::said(&cause) {
                            // The doors are closed (DIRO_NO_START).
                            Some(refusal) => Message::error(refusal),
                            None => Message::could_not("open", &object, &cause, ""),
                        };
                        shared.send(AppEvent::Problem(line));
                    }
                });
            }
            Request::ChooseAnother(place) => {
                let programs = Arc::clone(&self.open_with);
                self.worker(move |shared| {
                    let said = match place.local_path() {
                        Some(path) => programs.choose_another(Path::new(path)).err(),
                        None => {
                            Some("No Open with dialog for a place off this computer.".to_owned())
                        }
                    };
                    if let Some(said) = said {
                        // A refusal (DIRO_NO_START) is an error, as at
                        // every other door; the dialog's own words stay
                        // as they were.
                        let line = match diroxide_core::no_start::said(&said) {
                            Some(refusal) => Message::error(refusal),
                            None => Message::info(said),
                        };
                        shared.send(AppEvent::Problem(line));
                    }
                });
            }
        }
    }

    /// Starts the arrival watch of Watch this folder on its own thread,
    /// replacing the one before (W3t). Its notes come back tagged with
    /// `watch`; it never counts as busy, so waiting for the workers never
    /// waits for it.
    fn watch_arrivals(&mut self, watch: u64, place: Place, pace: Duration) {
        use diroxide_ops::tracker::{WatchNote, WatchOptions, spawn_watch};
        self.arrivals = None;
        let failed = |line: String| AppEvent::Arrivals {
            watch,
            note: WatchNote::Failed { line },
        };
        let folder = crate::panel::place_leaf(&place);
        let provider = match self.registry.resolve(&place) {
            Ok(provider) => provider,
            Err(error) => {
                let line = Message::from_error("watch", &folder, &error).text;
                self.queue.push_back(failed(line));
                return;
            }
        };
        let shared = Arc::clone(&self.shared);
        let sink = Box::new(move |note| shared.send(AppEvent::Arrivals { watch, note }));
        let options = WatchOptions {
            quiet: None,
            pace: Some(pace),
        };
        let clock = Arc::new(diroxide_core::SystemClock::utc());
        match spawn_watch(provider, place, options, clock, sink) {
            Ok(run) => self.arrivals = Some(run),
            Err(error) => {
                let line = Message::from_error("watch", &folder, &error).text;
                self.queue.push_back(failed(line));
            }
        }
    }

    /// Checks the targets of an action on the results on one worker,
    /// stopping the check before, and answers once for them all; a check
    /// that is stopped answers nothing. Files are read only through the
    /// registry's providers, for their facts. A timer beside it says once
    /// that the check goes on, even while one slow place holds it up.
    fn check_targets(&mut self, search: u64, token: u64, hits: Vec<diroxide_search::SearchHit>) {
        self.target_check.cancel();
        let cancel = CancelToken::new();
        self.target_check = cancel.clone();
        let registry = Arc::clone(&self.registry);
        let (done, ended) = mpsc::channel::<()>();
        let shared = Arc::clone(&self.shared);
        let stopped = cancel.clone();
        thread::spawn(move || {
            if ended.recv_timeout(SLOW_CHECK) == Err(RecvTimeoutError::Timeout)
                && !stopped.is_cancelled()
            {
                shared.send(AppEvent::TargetsSlow { search, token });
            }
        });
        self.worker(move |shared| {
            let ctx = OpContext::new().with_cancel(cancel.clone());
            let mut results = Vec::with_capacity(hits.len());
            for hit in hits {
                if cancel.is_cancelled() {
                    return;
                }
                let state = diroxide_search::stale_check(&hit, &registry, &ctx);
                results.push((hit.place, state));
            }
            drop(done);
            if !cancel.is_cancelled() {
                shared.send(AppEvent::TargetsChecked {
                    search,
                    token,
                    results,
                });
            }
        });
    }

    /// Starts a search on a worker, stopping the one before. Its hits go
    /// to the app in batches (at most a tenth of a second apart), its
    /// progress at most four times a second; an online-only file asks the
    /// app once when the scope says to read such files.
    fn start_search(
        &mut self,
        search: u64,
        query: diroxide_search::SearchQuery,
        clock: crate::request::SharedClock,
    ) {
        use diroxide_search::run_search;
        let control = self.search_control(search, &query);
        let registry = Arc::clone(&self.registry);
        self.worker(move |shared| {
            let place = query
                .scope
                .places
                .first()
                .map(crate::panel::place_leaf)
                .unwrap_or_default();
            let mut sink = BatchSink {
                shared: Arc::clone(shared),
                search,
                batch: Vec::new(),
                sent: Instant::now(),
                progress_sent: None,
            };
            let result = run_search(&query, &registry, clock.0.as_ref(), &control, &mut sink);
            sink.flush();
            let result = result.map_err(|error| Message::from_error("search", &place, &error));
            shared.send(AppEvent::SearchDone { search, result });
        });
    }

    /// Notes a running job's control, so Cancel reaches it.
    fn register(&self, job: JobId) -> JobControl {
        let control = JobControl::new();
        lock(&self.jobs).insert(
            job,
            RunningJob {
                control: control.clone(),
            },
        );
        control
    }

    /// A confirmed plan goes to the queue, which starts it now or holds it
    /// until its turn; its control is noted at once, so Cancel, Pause and
    /// a speed limit reach a waiting job too.
    fn run(&mut self, plan: Plan) {
        if diroxide_ops::JobClass::of_plan(&plan) == diroxide_ops::JobClass::Unqueued {
            self.scheduler.take_planned(plan.job);
            self.start_plan(plan);
            return;
        }
        self.register(plan.job);
        let granted = self.scheduler.submit(plan);
        self.carry_granted(granted);
    }

    /// Starts what the queue granted, delivers the answers it let go, and
    /// tells the app.
    fn carry_granted(&mut self, granted: queue::Granted) {
        for note in granted.notes {
            self.queue.push_back(AppEvent::Queue(Box::new(note)));
        }
        for (ask, reply) in granted.answers {
            self.shared.answer(ask, reply);
        }
        for plan in granted.start {
            self.start_plan(plan);
        }
    }

    /// One of the Jobs list's actions, or a queue setting.
    fn queue_request(&mut self, request: crate::jobs::QueueRequest) {
        use crate::jobs::QueueRequest as Q;
        let control = |runtime: &Self, job: JobId| {
            lock(&runtime.jobs)
                .get(&job)
                .map(|running| running.control.clone())
        };
        let granted = match request {
            Q::RunNow(job) => self.scheduler.run_now(job),
            Q::MoveUp(job) => self.scheduler.shift(job, queue::Shift::Up).1,
            Q::MoveDown(job) => self.scheduler.shift(job, queue::Shift::Down).1,
            Q::MoveToFront(job) => self.scheduler.shift(job, queue::Shift::Front).1,
            Q::MoveToEnd(job) => self.scheduler.shift(job, queue::Shift::End).1,
            // A job that waits its turn is held in its place, and let go
            // in it (lane Q2); a started one pauses after its chunk.
            Q::Pause(job) => self.scheduler.hold(job).unwrap_or_else(|| {
                if let Some(control) = control(self, job) {
                    control.pause();
                }
                queue::Granted::default()
            }),
            Q::Resume(job) => self.scheduler.release(job).unwrap_or_else(|| {
                if let Some(control) = control(self, job) {
                    control.resume();
                }
                queue::Granted::default()
            }),
            Q::PauseQueue => self.scheduler.set_paused(true),
            Q::ResumeQueue => self.scheduler.set_paused(false),
            Q::PauseAll | Q::ResumeAll => {
                let pause = request == Q::PauseAll;
                for running in lock(&self.jobs).values() {
                    if pause {
                        running.control.pause();
                    } else {
                        running.control.resume();
                    }
                }
                // Every waiting job is held with the queue, and let go
                // with it (lane Q2).
                if pause {
                    self.scheduler.hold_all()
                } else {
                    self.scheduler.release_all()
                }
            }
            Q::SpeedLimit {
                job: Some(job),
                limit,
            } => {
                if let Some(control) = control(self, job) {
                    control.set_speed_limit(limit);
                }
                queue::Granted::default()
            }
            Q::SpeedLimit { job: None, limit } => {
                self.engine.speed_limit().set(limit);
                queue::Granted::default()
            }
            Q::LimitScope(scope) => {
                self.engine.speed_limit().set_scope(scope);
                queue::Granted::default()
            }
            Q::Limits(limits) => self.scheduler.set_limits(limits),
            Q::ErrorPolicy { job, policy } => {
                self.scheduler.set_error_policy(job, policy);
                queue::Granted::default()
            }
            Q::Forget(key) => self.scheduler.forget(key),
            Q::Retried { key, job } => {
                self.scheduler.retried(key, job);
                queue::Granted::default()
            }
        };
        self.carry_granted(granted);
    }

    /// Runs a plan on a worker now, with the control noted for it.
    fn start_plan(&mut self, plan: Plan) {
        let engine = self.engine.clone();
        let jobs = Arc::clone(&self.jobs);
        let control = lock(&jobs)
            .entry(plan.job)
            .or_insert_with(|| RunningJob {
                control: JobControl::new(),
            })
            .control
            .clone();
        self.worker(move |shared| {
            let sink = forward_sink(plan.job, shared, &engine, &control);
            let report = engine.run(&plan, &control, &sink);
            lock(&jobs).remove(&plan.job);
            shared.send(AppEvent::JobFinished(Box::new(report)));
        });
    }

    fn watch(&mut self, side: Side, place: Option<Place>) {
        self.watches[side.index()] = None;
        let Some(place) = place else {
            return;
        };
        let provider = match self.registry.resolve(&place) {
            Ok(provider) => provider,
            Err(_) => {
                self.queue.push_back(AppEvent::NotWatched { side, place });
                return;
            }
        };
        let shared = Arc::clone(&self.shared);
        let watched = place.clone();
        // The slot of the `folder_changed` hook (alpha 6, reserved by lane
        // P6): it sends nothing until lane HK fills it.
        let hooks = Arc::clone(&self.hooks);
        let sink = Box::new(move |event| {
            hooks.folder_changed(&watched, &event);
            shared.send(AppEvent::Watched {
                side,
                place: watched.clone(),
                event,
            });
        });
        match provider.watch(&place, sink) {
            Ok(Some(handle)) => self.watches[side.index()] = Some(handle),
            Ok(None) | Err(_) => self.queue.push_back(AppEvent::NotWatched { side, place }),
        }
    }

    fn spawn(&mut self, spawn: &Spawn) {
        let what = match &spawn.kind {
            SpawnKind::Shell => "Shell".to_owned(),
            SpawnKind::CommandLine(_) => "Command".to_owned(),
            SpawnKind::Editor(file) | SpawnKind::EditorAt { file, .. } => {
                file.name().unwrap_or("The editor").to_owned()
            }
            SpawnKind::Program { name, .. } => name.clone(),
        };
        let editing = match &spawn.kind {
            SpawnKind::Editor(file) | SpawnKind::EditorAt { file, .. } => Some(file),
            _ => None,
        };
        if let Some(refusal) = limits::program_refusal(&spawn.folder, editing) {
            self.queue
                .push_back(AppEvent::Problem(Message::error(format!("{refusal}."))));
            return;
        }
        let program = match self.program_for(spawn) {
            Ok(program) => program,
            Err(problem) => {
                self.queue.push_back(AppEvent::Problem(problem));
                return;
            }
        };
        if !self.launcher.waits() {
            // The program runs in a window of its own and diroxide stays:
            // nothing is handed over, and nothing has ended yet.
            let result = self.launcher.run(&program).map(|_| ());
            self.queue.push_back(AppEvent::ProgramStarted {
                kind: spawn.kind.clone(),
                folder: spawn.folder.clone(),
                result,
            });
            return;
        }
        if let Some(hook) = self.hook.as_mut() {
            hook(Handover::Suspend);
        }
        let result = self.launcher.run(&program);
        if let Some(hook) = self.hook.as_mut() {
            hook(Handover::Resume);
        }
        self.queue.push_back(AppEvent::ProgramEnded {
            what,
            folder: spawn.folder.clone(),
            result,
        });
    }

    fn program_for(&self, spawn: &Spawn) -> Result<Program, Message> {
        let folder = spawn
            .folder
            .local_path()
            .map(PathBuf::from)
            .ok_or_else(|| {
                Message::could_not(
                    "start a program",
                    "here",
                    "programs start only in folders on this computer",
                    "Go to a local folder first",
                )
            })?;
        let level = std::env::var("DIRO_LEVEL")
            .ok()
            .and_then(|level| level.parse::<u32>().ok())
            .unwrap_or(0)
            + 1;
        let mut env = vec![
            ("DIRO_LEVEL".to_owned(), OsString::from(level.to_string())),
            (
                "DIRO_ACTIVE".to_owned(),
                OsString::from(spawn.folder.to_string()),
            ),
            (
                "DIRO_OTHER".to_owned(),
                OsString::from(spawn.other.to_string()),
            ),
        ];
        if let Some(cursor) = &spawn.cursor {
            env.push(("DIRO_CURSOR".to_owned(), OsString::from(cursor.to_string())));
        }
        if let Some(list) = self.selection_file(&spawn.selection) {
            env.push(("DIRO_SELECTION_FILE".to_owned(), list.into_os_string()));
        }
        let (program, args) = match &spawn.kind {
            SpawnKind::Shell => (self.launcher.shell().0, Vec::new()),
            SpawnKind::CommandLine(line) => {
                let (shell, mut args) = self.launcher.shell();
                args.push(OsString::from(line));
                (shell, args)
            }
            SpawnKind::EditorAt { file, line } => {
                let path = file.local_path().ok_or_else(|| {
                    Message::could_not(
                        "edit",
                        file.name().unwrap_or("it"),
                        "only files on this computer can be edited",
                        "",
                    )
                })?;
                let editor = self.editor_program();
                let mut args = Vec::new();
                if takes_line(&editor) {
                    args.push(OsString::from(format!("+{line}")));
                }
                args.push(OsString::from(path));
                (editor, args)
            }
            SpawnKind::Editor(file) => {
                let path = file.local_path().ok_or_else(|| {
                    Message::could_not(
                        "edit",
                        file.name().unwrap_or("it"),
                        "only files on this computer can be edited",
                        "",
                    )
                })?;
                let editor = self.editor_program();
                (editor, vec![OsString::from(path)])
            }
            SpawnKind::Program { program, args, .. } => {
                (program.clone().into_os_string(), args.clone())
            }
        };
        Ok(Program {
            program,
            args,
            folder,
            env,
        })
    }

    /// Writes the selection as a NUL-separated list in the state folder,
    /// for `DIRO_SELECTION_FILE`; `None` without a state folder.
    fn selection_file(&self, selection: &[Place]) -> Option<PathBuf> {
        let paths = self.paths.as_ref()?;
        let folder = paths.state_dir.join("run");
        std::fs::create_dir_all(&folder).ok()?;
        let path = folder.join("selection.nul");
        let mut file = std::fs::File::create(&path).ok()?;
        for place in selection {
            file.write_all(place.to_string().as_bytes()).ok()?;
            file.write_all(&[0]).ok()?;
        }
        Some(path)
    }

    /// Takes the results that are ready, without waiting. A plugin
    /// catalog is adopted as it passes: the hosts of the enabled plugins
    /// and their providers (W4d).
    pub fn poll(&mut self) -> Vec<AppEvent> {
        while let Ok(event) = self.receiver.try_recv() {
            self.queue.push_back(event);
        }
        let events: Vec<AppEvent> = self.queue.drain(..).collect();
        for event in &events {
            match event {
                AppEvent::Plugin(plugin) => {
                    if let crate::plugins::PluginEvent::Found(catalog) = plugin.as_ref()
                        && self.plugins.adopt(
                            catalog,
                            &self.shared,
                            self.paths.as_ref(),
                            &self.base,
                        )
                    {
                        self.rebuild_registry();
                    }
                    if let crate::plugins::PluginEvent::Found(_) = plugin.as_ref() {
                        self.hooks.set(self.plugins.hooked());
                    }
                    if let crate::plugins::PluginEvent::Host(host) = plugin.as_ref() {
                        self.host_event(host);
                    }
                }
                // The queue hears what its jobs do as it passes: a job's
                // end frees its slots, a question gives them back.
                AppEvent::JobFinished(report) => {
                    let granted = self.scheduler.finished(report.job);
                    self.carry_granted(granted);
                }
                AppEvent::Asks { question, .. } => {
                    if let Some(job) = question.job()
                        && question.gives_slot_back()
                    {
                        let granted = self.scheduler.asking(job);
                        self.carry_granted(granted);
                    }
                }
                _ => {}
            }
        }
        events
    }

    /// What a plugin host's event means for the connection gates: a lost
    /// provider holds its host's jobs waiting (`provider/lost`), and a
    /// plugin turned off for good stops them with its reason, so a job
    /// stops only when the loss is final.
    fn host_event(&mut self, event: &diroxide_plugins::host::HostEvent) {
        use diroxide_plugins::host::HostEvent;
        match event {
            HostEvent::ProviderLost {
                plugin,
                authority,
                message,
                for_good,
            } => {
                let place = Place::parse(authority)
                    .or_else(|_| Place::parse(&format!("{authority}/")))
                    .ok();
                if let Some(host) = place.as_ref().and_then(diroxide_ops::HostKey::of) {
                    if *for_good {
                        // The plugin will not reconnect: the waiting jobs
                        // stop with its reason rather than wait.
                        self.engine.gates().lost_for_good(&host, &message.text);
                        if let Some(hosts) = self.lost.get_mut(plugin) {
                            hosts.retain(|h| h != &host);
                        }
                    } else {
                        self.engine.gates().lost(&host);
                        let hosts = self.lost.entry(plugin.clone()).or_default();
                        if !hosts.contains(&host) {
                            hosts.push(host);
                        }
                    }
                }
            }
            HostEvent::TurnedOff { plugin, message } => {
                for host in self.lost.remove(plugin).unwrap_or_default() {
                    self.engine.gates().lost_for_good(&host, &message.text);
                }
            }
            _ => {}
        }
    }

    /// Waits up to `timeout` for a result, then takes what is ready.
    pub fn wait(&mut self, timeout: Duration) -> Vec<AppEvent> {
        if self.queue.is_empty()
            && let Ok(event) = self.receiver.recv_timeout(timeout)
        {
            self.queue.push_back(event);
        }
        self.poll()
    }

    /// Takes what is ready, waiting while workers are busy; empty only
    /// when nothing is ready and no worker will send more on its own.
    fn settle(&mut self) -> Vec<AppEvent> {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            let events = self.poll();
            if !events.is_empty() {
                return events;
            }
            if !self.is_busy() || Instant::now() > deadline {
                return self.poll();
            }
            let waited = self.wait(Duration::from_millis(10));
            if !waited.is_empty() {
                return waited;
            }
        }
    }

    /// Carries out the effects that are I/O and the app's queued
    /// requests, and returns the screen and speech effects in order. A
    /// frontend calls this with every batch of effects the app returns.
    /// The requests are taken where [`Effect::AppRequests`] stands in the
    /// batch, and any still waiting at its end (from an app call that does
    /// not mark them) after it.
    pub fn carry_out(&mut self, app: &mut App, effects: Vec<Effect>) -> Vec<Effect> {
        self.apply_archive_settings(&app.settings().archives);
        self.apply_job_settings(&app.settings().jobs);
        self.plugins.set_settings(&app.settings().plugins);
        if self.components_source != app.settings().components_source {
            self.components_source = app.settings().components_source.clone();
        }
        // A batch that quits carries the cancels of its stop: the saved
        // queue is written as it stands first, and kept so (lane Q2), and
        // each running job is interrupted, keeping its part files, so a
        // copy cut by the quit resumes at its offset on Retry (lane A4).
        if effects.contains(&Effect::Quit) {
            self.scheduler.freeze_for_quit();
            self.quitting = true;
        }
        let mut screen = Vec::new();
        for effect in effects {
            if effect == Effect::AppRequests {
                for request in app.take_requests() {
                    self.request(request);
                }
            } else if !self.execute(&effect) {
                screen.push(effect);
            }
        }
        for request in app.take_requests() {
            self.request(request);
        }
        self.observe_navigation(app);
        screen
    }

    /// Notes where the active panel is, its marks and its focus, and tells
    /// the navigation hooks what changed, debounced (R25 commit 81): a new
    /// folder is `enter_folder`, other changes `select`. Nothing is noted
    /// while no plugin hooks them.
    fn observe_navigation(&mut self, app: &App) {
        if !self.hooks.wants_nav() {
            self.nav_seen = None;
            return;
        }
        let panel = app.active_panel();
        if panel.is_loading() {
            return;
        }
        let place = panel.place().clone();
        let count = panel.list().selected_count();
        let cursor = panel.list().focused().map(|row| row.id.clone());
        let now = (place.clone(), count, cursor.clone());
        let event = match &self.nav_seen {
            Some(seen) if *seen == now => None,
            Some((seen, ..)) if *seen == place => Some(hooks::NavEvent::Select {
                place,
                count: count as u64,
                cursor,
            }),
            _ => Some(hooks::NavEvent::EnterFolder { place }),
        };
        self.nav_seen = Some(now);
        if let Some(event) = event {
            self.hooks.navigated(event);
        }
    }

    /// Carries out effects, feeds their results back to the app, and
    /// repeats until nothing is left and no worker is busy; returns the
    /// screen and speech effects in order. A job waiting for an answer is
    /// not busy, so this returns with its question open. For tests, `diro`
    /// one-shot commands and the server; an interactive frontend polls
    /// instead.
    pub fn run_until_idle(&mut self, app: &mut App, effects: Vec<Effect>) -> Vec<Effect> {
        let mut for_frontend = Vec::new();
        let mut pending = effects;
        loop {
            for_frontend.extend(self.carry_out(app, pending));
            let events = self.settle();
            if events.is_empty() {
                return for_frontend;
            }
            pending = events
                .into_iter()
                .flat_map(|event| app.handle(event))
                .collect();
        }
    }
}

/// Compares two files for the app, the progress sent at most four times a
/// second; a cancel says "Not compared".
fn compare_two(
    shared: &Arc<Shared>,
    registry: &Registry,
    request: RequestId,
    before: &Place,
    after: &Place,
    options: &diroxide_diff::FileOptions,
) -> Result<Box<diroxide_diff::FileComparison>, Message> {
    use diroxide_diff::{DiffError, FileSide, Verdict, compare_files, verdict_line};
    let name = |place: &Place| crate::panel::place_leaf(place);
    let before_provider = registry
        .resolve(before)
        .map_err(|e| Message::from_error("compare", &name(before), &e))?;
    let after_provider = registry
        .resolve(after)
        .map_err(|e| Message::from_error("compare", &name(after), &e))?;
    let sink = Arc::new(CompareSink {
        shared: Arc::clone(shared),
        request,
        sent: Mutex::new(None),
    });
    let ctx = OpContext::new().with_progress(sink);
    let result = compare_files(
        FileSide {
            provider: before_provider.as_ref(),
            place: before,
        },
        FileSide {
            provider: after_provider.as_ref(),
            place: after,
        },
        options,
        &ctx,
    );
    match result {
        Ok(result) => Ok(Box::new(result)),
        Err(DiffError::Cancelled) => Err(Message::info(verdict_line(
            Verdict::NotCompared,
            &name(after),
            &name(before),
        ))),
        Err(error) => Err(Message::from_error("compare", &name(after), &error)),
    }
}

/// Sends a compare's progress to the app, thinned.
struct CompareSink {
    shared: Arc<Shared>,
    request: RequestId,
    sent: Mutex<Option<Instant>>,
}

impl ProgressSink for CompareSink {
    fn report(&self, update: ProgressUpdate) {
        let mut sent = lock(&self.sent);
        if sent.is_some_and(|at| at.elapsed() < Duration::from_millis(250)) {
            return;
        }
        *sent = Some(Instant::now());
        self.shared.send(AppEvent::CompareProgress {
            request: self.request,
            done: update.bytes_done,
            total: update.bytes_total,
        });
    }
}

/// A search's sink: hits in batches, progress thinned, both sent to the
/// app tagged with the search's number.
struct BatchSink {
    shared: Arc<Shared>,
    search: u64,
    batch: Vec<diroxide_search::SearchHit>,
    sent: Instant,
    progress_sent: Option<Instant>,
}

impl BatchSink {
    const BATCH: usize = 256;
    const EVERY: Duration = Duration::from_millis(100);
    const PROGRESS_EVERY: Duration = Duration::from_millis(250);

    fn flush(&mut self) {
        if self.batch.is_empty() {
            return;
        }
        let hits = std::mem::take(&mut self.batch);
        self.sent = Instant::now();
        self.shared.send(AppEvent::SearchFound {
            search: self.search,
            hits,
        });
    }
}

impl diroxide_search::SearchSink for BatchSink {
    fn found(&mut self, hit: diroxide_search::SearchHit) -> std::ops::ControlFlow<()> {
        self.batch.push(hit);
        if self.batch.len() >= Self::BATCH || self.sent.elapsed() >= Self::EVERY {
            self.flush();
        }
        std::ops::ControlFlow::Continue(())
    }

    fn progress(&mut self, progress: &diroxide_search::SearchProgress) {
        if self.sent.elapsed() >= Self::EVERY {
            self.flush();
        }
        if self
            .progress_sent
            .is_some_and(|at| at.elapsed() < Self::PROGRESS_EVERY)
        {
            return;
        }
        self.progress_sent = Some(Instant::now());
        self.shared.send(AppEvent::SearchProgress {
            search: self.search,
            progress: progress.clone(),
        });
    }
}

/// Asks the app, once a search, whether online-only files may be read,
/// which downloads them; the answer holds for the rest of the search.
struct OnlineAsker {
    shared: Arc<Shared>,
    cancel: CancelToken,
    answer: Mutex<Option<bool>>,
}

impl diroxide_search::OnlineGuard for OnlineAsker {
    fn allow(&self, _place: &Place, entry: &diroxide_core::Entry) -> bool {
        let mut answer = lock(&self.answer);
        if let Some(yes) = *answer {
            return yes;
        }
        let question = Question::OnlineOnly {
            name: entry.name.clone(),
            size: entry.size,
        };
        let yes = matches!(
            self.shared
                .ask(question, &self.cancel, Reply::Confirm(false)),
            Reply::Confirm(true)
        );
        *answer = Some(yes);
        yes
    }
}

/// Runs a panel's content filter over its folder alone, depth 1, every
/// hit kept: the names that matched, and what could not be decided.
fn filter_contents(
    registry: &Registry,
    place: Place,
    filter: diroxide_core::filter::Filter,
    hidden: bool,
    clock: &crate::request::SharedClock,
) -> Result<crate::app::FilterContents, Message> {
    use diroxide_search::{FnSink, RowShape, Scope, SearchControl, SearchQuery, run_search};
    let folder = crate::panel::place_leaf(&place);
    let query = SearchQuery {
        filter: Some(filter),
        scope: Scope::new(place)
            .with_hidden(hidden)
            .with_max_depth(Some(1))
            .with_row_cap(None),
        rows: RowShape::PerFile,
    };
    let mut matched = Vec::new();
    let summary = run_search(
        &query,
        registry,
        clock.0.as_ref(),
        &SearchControl::new(),
        &mut FnSink(|hit: diroxide_search::SearchHit| matched.push(hit.entry.name)),
    )
    .map_err(|error| Message::from_error("filter", &folder, &error))?;
    Ok(crate::app::FilterContents {
        matched,
        unknown: summary.unknown,
    })
}

/// Whether an editor takes `+LINE` before the file: vi and its family,
/// nano, Emacs, Micro, Kakoune, joe, ne and mcedit.
fn takes_line(editor: &std::ffi::OsStr) -> bool {
    let name = Path::new(editor)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    matches!(
        name.as_str(),
        "vi" | "vim"
            | "nvim"
            | "gvim"
            | "view"
            | "nano"
            | "pico"
            | "emacs"
            | "emacsclient"
            | "micro"
            | "kak"
            | "joe"
            | "jstar"
            | "ne"
            | "mcedit"
            | "testeditor"
    )
}

/// Reads a file for the viewer: a seekable read where the provider has one
/// (a local file, a stored member, a spooled one), else a stream kept up to
/// `cap`; a locked member asks its password through the app, three tries.
fn open_viewer_source(
    shared: &Arc<Shared>,
    registry: &Registry,
    place: &Place,
    size: Option<u64>,
    cap: u64,
    tools: Arc<dyn diroxide_vfs::ToolRunner>,
) -> Result<crate::viewer::ViewerSource, Message> {
    let source: Arc<dyn SecretSource> = Arc::new(ForwardSecrets {
        job: None,
        shared: Arc::clone(shared),
    });
    let secrets = JobSecrets::new(source);
    // A member of a RAR is read through 7-Zip (lane AW).
    let ctx = OpContext::new().with_tools(tools);
    let opened = secrets.with_tries(&ctx, |ctx| {
        let provider = registry.resolve(place)?;
        match provider.open_seekable(place, ctx) {
            Ok(reader) => crate::viewer::ViewerSource::seekable(reader)
                .map_err(|e| ArchiveError::Vfs(diroxide_vfs::VfsError::from(e))),
            Err(diroxide_vfs::VfsError::WrongPassword) => {
                Err(ArchiveError::Vfs(diroxide_vfs::VfsError::WrongPassword))
            }
            Err(_) => {
                let reader = provider.read(place, ctx)?;
                Ok(crate::viewer::ViewerSource::stream(reader, size, cap))
            }
        }
    });
    opened.map_err(|error| {
        let name = place
            .name()
            .map(diroxide_core::names::display_name)
            .unwrap_or_default()
            .into_owned();
        error.message("view", &name)
    })
}

/// Lists a place inside an archive on a worker: the archive opened with
/// its password asked through the app (three tries, "Wrong password"
/// first from the second) and each limit's question asked once per kind,
/// then the folder listed with the cap's line; the facts go to the app
/// first, then the listing.
fn list_archive(
    shared: &Arc<Shared>,
    registry: &Registry,
    archives: &ArchiveProvider,
    request: RequestId,
    place: Place,
    tools: Arc<dyn diroxide_vfs::ToolRunner>,
) {
    let progress = Arc::new(ListingProgress {
        request,
        shared: Arc::clone(shared),
    });
    let source: Arc<dyn SecretSource> = Arc::new(ForwardSecrets {
        job: None,
        shared: Arc::clone(shared),
    });
    let secrets = JobSecrets::new(source);
    // 7-Zip reads a RAR and the other tool formats (lane AW).
    let ctx = OpContext::new().with_progress(progress).with_tools(tools);
    let Some((container, _)) = place.archive() else {
        return;
    };
    let container = container.clone();
    let mut allow = Allowances::default();
    let outcome = loop {
        let attempt = secrets.with_tries(&ctx, |ctx| {
            let opened = archives.open_archive(&container, ctx, allow)?;
            let listing = archives.list_folder(&place, ctx, allow)?;
            Ok((opened, listing))
        });
        match attempt {
            Err(ArchiveError::Ask(question)) => {
                let asked = Question::Limit {
                    job: None,
                    question: question.clone(),
                };
                match shared.ask(asked, &ctx.cancel, Reply::Confirm(false)) {
                    Reply::Confirm(true) => allow = allow.with(question.kind),
                    _ => break Err(question.as_error()),
                }
            }
            other => break other.map_err(ArchiveError::into_vfs),
        }
    };
    let locked = secrets.asked() > 0;
    secrets.forget();
    let result = match outcome {
        Ok((opened, listing)) => {
            if let Ok(provider) = registry.resolve(&place) {
                shared.send(AppEvent::PlaceFacts {
                    place: place.clone(),
                    capabilities: provider.capabilities(&place),
                });
            }
            let mut notes = Vec::new();
            if listing.capped() {
                notes.push(diroxide_archive::capped_line());
            }
            // A tool-read archive that cannot be unpacked here says why
            // after its opening line (lane AW).
            notes.extend(opened.unpack_note());
            let facts = crate::archives::ArchiveFacts {
                place: place.clone(),
                container: container.clone(),
                title: archives.title(&place),
                opened: opened.opened_line(),
                notes,
                locked,
            };
            shared.send(AppEvent::ArchiveOpened {
                request,
                facts: Box::new(facts),
            });
            Ok(listing.entries)
        }
        Err(error) => Err(error),
    };
    shared.send(AppEvent::Listed {
        request,
        place,
        result,
    });
}

/// A listing that comes in batches (R25 commit 77): each batch goes to
/// the app as it arrives, so the rows appear as the provider sends them;
/// the whole list ends the listing as any listing does. A stop asked by
/// the app keeps what came: the panel lists it, and says it stopped.
fn list_streamed(
    shared: &Arc<Shared>,
    streaming: &dyn diroxide_vfs::StreamingList,
    request: RequestId,
    place: &Place,
    ctx: &OpContext,
) -> Result<Vec<diroxide_core::Entry>, diroxide_vfs::VfsError> {
    let mut all = Vec::new();
    let outcome = streaming.list_batches(place, ctx, &mut |batch| {
        if ctx.cancel.is_cancelled() {
            return std::ops::ControlFlow::Break(());
        }
        all.extend(batch.iter().cloned());
        shared.send(AppEvent::ListBatch {
            request,
            place: place.clone(),
            entries: batch,
        });
        std::ops::ControlFlow::Continue(())
    });
    match outcome {
        Ok(()) => Ok(all),
        Err(diroxide_vfs::VfsError::Cancelled) if ctx.cancel.is_cancelled() => Ok(all),
        Err(error) => Err(error),
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Work for a worker thread, with what the workers share.
type Work = Box<dyn FnOnce(&Arc<Shared>) + Send>;

/// How often a held loop looks whether it may go on.
const HELD_LOOK: Duration = Duration::from_millis(20);

/// Waits while the walk is held; whether it was stopped. For a loop here,
/// between two places: the walks of diroxide-search have their own.
fn held_or_stopped(control: &diroxide_search::SearchControl) -> bool {
    while control.is_paused() && !control.is_cancelled() {
        thread::sleep(HELD_LOOK);
    }
    control.is_cancelled()
}

/// Runs work on a worker thread, counted busy until it ends.
fn spawn_worker(shared: &Arc<Shared>, work: Work) {
    let shared = Arc::clone(shared);
    shared.begin();
    thread::spawn(move || {
        work(&shared);
        shared.end();
    });
}

fn forward_sink(
    job: JobId,
    shared: &Arc<Shared>,
    engine: &Engine,
    control: &JobControl,
) -> ForwardSink {
    ForwardSink {
        job,
        shared: Arc::clone(shared),
        engine: engine.clone(),
        cancel: control.cancel.clone(),
        last: Mutex::new((None, None)),
    }
}

/// The engine's options from the settings: replace keeps the old file in
/// the trash as the setting says, and the home, config and state folders
/// are protected from a recursive removal.
pub fn engine_options(
    settings: &diroxide_config::Settings,
    protected: Vec<Place>,
) -> EngineOptions {
    let mut options = EngineOptions::default();
    options.replace_keeps_old_in_trash = settings.replace_to_trash;
    options.protected = protected;
    retries_from(&mut options, &settings.jobs);
    options
}

/// The silent tries after a lost network, from the `[jobs]` settings: the
/// count and the first wait; each next wait is three times longer (R25,
/// 2.3).
fn retries_from(options: &mut EngineOptions, settings: &diroxide_config::JobSettings) {
    options.network_retries = u32::try_from(settings.network_retries).unwrap_or(3);
    options.network_retry_wait = Duration::from_secs(settings.network_retry_seconds.max(1));
}

#[cfg(test)]
mod tests {
    use super::*;
    use diroxide_core::{JobKind, JobRequest, Redraw};
    use diroxide_ops::{FakeProvider, FakeSwitches, Latency};

    fn p(text: &str) -> Place {
        if cfg!(windows) {
            Place::parse(&format!("D:{}", text.replace('/', "\\"))).unwrap()
        } else {
            Place::parse(text).unwrap()
        }
    }

    fn fake_runtime(fake: &FakeProvider) -> Runtime {
        let mut registry = Registry::new();
        registry.set_local(Arc::new(fake.clone()));
        crate::test_doors::runtime(Arc::new(registry))
    }

    #[test]
    fn a_listing_runs_on_a_worker_and_comes_back_with_its_request() {
        let mut runtime = crate::test_doors::local();
        let place = Place::parse(env!("CARGO_MANIFEST_DIR")).unwrap();
        assert!(runtime.execute(&Effect::List {
            request: RequestId::new(7),
            place,
        }));
        assert!(!runtime.execute(&Effect::Redraw(Redraw::All)));
        let mut events = Vec::new();
        loop {
            let more = runtime.settle();
            if more.is_empty() {
                break;
            }
            events.extend(more);
        }
        assert!(events.iter().any(|e| matches!(
            e,
            AppEvent::Listed { request, result: Ok(entries), .. }
                if *request == RequestId::new(7) && !entries.is_empty()
        )));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, AppEvent::PlaceFacts { .. }))
        );
        assert!(runtime.poll().is_empty());
    }

    /// The three walks whose hits come at their end, over a small tree.
    fn walks(search: u64) -> [Request; 3] {
        [
            Request::Largest {
                search,
                place: p("/a"),
                limit: 5,
            },
            Request::Newest {
                search,
                scope: Box::new(diroxide_search::Scope::new(p("/a"))),
                before: None,
                clock: crate::request::SharedClock(Arc::new(diroxide_core::SystemClock::utc())),
            },
            Request::StatPlaces {
                search,
                places: vec![p("/a/x.txt"), p("/a/gone.txt")],
            },
        ]
    }

    /// Lane RP3c: one slot for every walk, so Stop and Pause reach it, and
    /// the next walk ends the one before, a held one too.
    #[test]
    fn stop_and_pause_reach_every_walk_and_a_new_one_ends_it() {
        for which in 0..3 {
            for after in 0..3 {
                let (_, mut runtime) = conflict_tree();
                runtime.request(walks(7)[which].clone());
                let (number, first) = runtime.search.clone().unwrap();
                assert_eq!(number, 7);
                runtime.request(Request::PauseSearch(true));
                assert!(first.is_paused());
                runtime.request(Request::PauseSearch(false));
                assert!(!first.is_paused());
                runtime.request(Request::PauseSearch(true));
                runtime.request(walks(8)[after].clone());
                assert!(first.is_cancelled(), "{which} then {after}");
                let (number, second) = runtime.search.clone().unwrap();
                assert_eq!(number, 8);
                assert!(!second.is_cancelled() && !second.is_paused());
                runtime.request(Request::StopSearch);
                assert!(second.is_cancelled());
                // Both threads end.
                while !runtime.settle().is_empty() {}
                assert!(!runtime.is_busy());
            }
        }
    }

    #[test]
    fn a_held_loop_waits_until_it_may_go_on_or_is_stopped() {
        let control = diroxide_search::SearchControl::new();
        assert!(!held_or_stopped(&control));
        for stop in [false, true] {
            control.pause();
            let (tell, told) = mpsc::channel();
            let held = control.clone();
            let waiting = thread::spawn(move || {
                let _ = tell.send(held_or_stopped(&held));
            });
            // Nothing comes while it is held.
            assert!(told.recv_timeout(HELD_LOOK * 5).is_err());
            if stop {
                control.cancel();
            } else {
                control.resume();
            }
            assert_eq!(told.recv_timeout(Duration::from_secs(30)), Ok(stop));
            waiting.join().unwrap();
        }
    }

    #[test]
    fn a_slow_listing_does_not_hold_up_the_caller() {
        let fake = FakeProvider::with_switches(FakeSwitches {
            latency: Latency {
                per_call: Duration::from_millis(400),
                ..Latency::default()
            },
            ..FakeSwitches::default()
        });
        fake.add_folder(&p("/slow"));
        let mut runtime = fake_runtime(&fake);
        let started = Instant::now();
        runtime.execute(&Effect::List {
            request: RequestId::new(1),
            place: p("/slow"),
        });
        assert!(started.elapsed() < Duration::from_millis(200));
        assert!(runtime.is_busy());
        assert!(runtime.poll().is_empty());
        // The place's facts may arrive in a batch of their own before the
        // listing under load, so wait for the listing itself rather than
        // for the first batch (the full-suite run on main flaked on this).
        next(&mut runtime, |event| {
            matches!(event, AppEvent::Listed { .. }).then_some(())
        });
    }

    /// Waits for the first event `pick` takes; fails when the runtime goes
    /// idle without one.
    fn next<T>(runtime: &mut Runtime, mut pick: impl FnMut(AppEvent) -> Option<T>) -> T {
        loop {
            let events = runtime.settle();
            assert!(!events.is_empty(), "the runtime went idle first");
            for event in events {
                if let Some(found) = pick(event) {
                    return found;
                }
            }
        }
    }

    fn planned(runtime: &mut Runtime) -> Plan {
        next(runtime, |event| match event {
            AppEvent::Planned { result, .. } => Some(*result.unwrap()),
            _ => None,
        })
    }

    fn conflict_tree() -> (FakeProvider, Runtime) {
        let fake = FakeProvider::new();
        fake.add_file(&p("/a/x.txt"), b"new");
        fake.add_file(&p("/b/x.txt"), b"old");
        let runtime = fake_runtime(&fake);
        (fake, runtime)
    }

    fn copy_request() -> JobRequest {
        JobRequest::new(JobId::new(3), JobKind::Copy, vec![p("/a/x.txt")]).to(p("/b"))
    }

    fn asked(runtime: &mut Runtime) -> AskId {
        next(runtime, |event| match event {
            AppEvent::Asks {
                ask,
                question: Question::Conflict { .. },
            } => Some(ask),
            AppEvent::JobFinished(report) => panic!("finished without asking: {report:?}"),
            AppEvent::Asks { question, .. } => panic!("asked another question: {question:?}"),
            _ => None,
        })
    }

    fn finished(runtime: &mut Runtime) -> diroxide_ops::JobReport {
        next(runtime, |event| match event {
            AppEvent::JobFinished(report) => Some(*report),
            _ => None,
        })
    }

    #[test]
    fn a_conflict_waits_for_its_answer_and_the_job_goes_on() {
        let (fake, mut runtime) = conflict_tree();
        runtime.request(Request::Plan(Box::new(copy_request())));
        let plan = planned(&mut runtime);
        runtime.request(Request::Run(Box::new(plan)));
        let ask = asked(&mut runtime);
        // The worker counts itself idle on its own thread just after it
        // sends the question, so under load the flag can come down a
        // moment after the question arrives (P3b, W3l's finding). Settle
        // instead of looking at once: settling waits while any worker is
        // busy and ends only when nothing more will come on its own, so a
        // waiting job counted busy would leave the flag up here. What
        // matters is the order and the counts: nothing more before the
        // answer, one question, one finish, the file replaced.
        let mut before_answer = Vec::new();
        loop {
            let more = runtime.settle();
            if more.is_empty() {
                break;
            }
            before_answer.extend(more);
        }
        assert!(!runtime.is_busy(), "a job waiting for an answer is idle");
        assert!(
            !before_answer
                .iter()
                .any(|e| matches!(e, AppEvent::Asks { .. } | AppEvent::JobFinished(_))),
            "nothing is asked or finished before the answer: {before_answer:?}"
        );
        assert_eq!(fake.contents(&p("/b/x.txt")).unwrap(), b"old");
        runtime.request(Request::Answer {
            ask,
            reply: Reply::Conflict(ConflictAnswer::once(ConflictAction::Replace)),
        });
        let mut after_answer = Vec::new();
        loop {
            let more = runtime.settle();
            if more.is_empty() {
                break;
            }
            after_answer.extend(more);
        }
        let finishes: Vec<&diroxide_ops::JobReport> = after_answer
            .iter()
            .filter_map(|e| match e {
                AppEvent::JobFinished(report) => Some(&**report),
                _ => None,
            })
            .collect();
        assert_eq!(finishes.len(), 1, "{after_answer:?}");
        assert_eq!(finishes[0].done.len(), 1, "{:?}", finishes[0]);
        assert!(
            !after_answer
                .iter()
                .any(|e| matches!(e, AppEvent::Asks { .. })),
            "one question only: {after_answer:?}"
        );
        assert!(!runtime.is_busy());
        assert_eq!(fake.contents(&p("/b/x.txt")).unwrap(), b"new");
    }

    #[test]
    fn a_cancel_while_a_question_is_open_answers_it_with_cancel() {
        let (fake, mut runtime) = conflict_tree();
        runtime.request(Request::Plan(Box::new(copy_request())));
        let plan = planned(&mut runtime);
        runtime.request(Request::Run(Box::new(plan)));
        let _ = asked(&mut runtime);
        runtime.execute(&Effect::CancelJob(JobId::new(3)));
        let report = finished(&mut runtime);
        assert!(report.cancelled || report.done.is_empty(), "{report:?}");
        assert_eq!(fake.contents(&p("/b/x.txt")).unwrap(), b"old");
    }

    #[derive(Default)]
    struct Recorder {
        programs: Mutex<Vec<Program>>,
        opened: Mutex<Vec<PathBuf>>,
        addresses: Mutex<Vec<String>>,
    }

    impl Launcher for Recorder {
        fn run(&self, program: &Program) -> Result<Option<i32>, String> {
            lock(&self.programs).push(program.clone());
            Ok(Some(0))
        }
        fn shell(&self) -> (OsString, Vec<OsString>) {
            (OsString::from("testshell"), vec![OsString::from("-c")])
        }
        fn editor(&self) -> OsString {
            OsString::from("testeditor")
        }
    }

    impl Opener for Recorder {
        fn open(&self, path: &Path) -> Result<(), String> {
            lock(&self.opened).push(path.to_owned());
            Ok(())
        }

        fn open_address(&self, address: &str) -> Result<(), String> {
            lock(&self.addresses).push(address.to_owned());
            Ok(())
        }
    }

    #[test]
    fn an_address_opens_only_when_it_is_a_web_or_mail_address() {
        let recorder = Arc::new(Recorder::default());
        let mut runtime = crate::test_doors::local().with_opener(recorder.clone());
        for address in ["https://example.org/docs", "mailto:someone@example.org"] {
            runtime.execute(&Effect::OpenAddress(address.to_owned()));
            assert!(runtime.settle().is_empty());
        }
        for refused in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "C:\\x.exe",
            "https://a b",
        ] {
            runtime.execute(&Effect::OpenAddress(refused.to_owned()));
            let events = runtime.settle();
            assert!(
                matches!(
                    events.as_slice(),
                    [AppEvent::Problem(m)] if m.text.contains("only web and mail addresses open from here")
                ),
                "{refused}: {events:?}"
            );
        }
        assert_eq!(
            *lock(&recorder.addresses),
            ["https://example.org/docs", "mailto:someone@example.org"]
        );
        assert!(lock(&recorder.opened).is_empty());
    }

    #[test]
    fn a_program_gets_its_context_in_the_environment_never_in_the_line() {
        let recorder = Arc::new(Recorder::default());
        let mut runtime = crate::test_doors::local().with_launcher(recorder.clone());
        let here = Place::parse(env!("CARGO_MANIFEST_DIR")).unwrap();
        let odd = here.join("name with spaces; and $HOME").unwrap();
        runtime.request(Request::Spawn(Box::new(Spawn {
            kind: SpawnKind::CommandLine("echo hi".to_owned()),
            folder: here.clone(),
            other: here.clone(),
            cursor: Some(odd.clone()),
            selection: vec![odd],
        })));
        let events = runtime.poll();
        assert!(matches!(
            events.as_slice(),
            [AppEvent::ProgramEnded {
                result: Ok(Some(0)),
                ..
            }]
        ));
        let programs = lock(&recorder.programs);
        let program = &programs[0];
        assert_eq!(program.program, OsString::from("testshell"));
        assert_eq!(
            program.args,
            [OsString::from("-c"), OsString::from("echo hi")]
        );
        let names: Vec<&str> = program.env.iter().map(|(n, _)| n.as_str()).collect();
        assert!(names.contains(&"DIRO_ACTIVE") && names.contains(&"DIRO_CURSOR"));
        assert!(names.contains(&"DIRO_LEVEL"));
    }

    /// A launcher that starts and does not wait, as the GUI's (lane A5).
    #[derive(Default)]
    struct Starter {
        programs: Mutex<Vec<Program>>,
    }

    impl Launcher for Starter {
        fn run(&self, program: &Program) -> Result<Option<i32>, String> {
            lock(&self.programs).push(program.clone());
            Ok(None)
        }
        fn shell(&self) -> (OsString, Vec<OsString>) {
            (OsString::from("testshell"), vec![OsString::from("-c")])
        }
        fn editor(&self) -> OsString {
            OsString::from("testeditor")
        }
        fn waits(&self) -> bool {
            false
        }
    }

    #[test]
    fn a_launcher_that_does_not_wait_says_started_and_hands_nothing_over() {
        let starter = Arc::new(Starter::default());
        let mut runtime = crate::test_doors::local().with_launcher(starter.clone());
        let handovers = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&handovers);
        runtime.set_terminal_hook(Box::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
        }));
        let here = Place::parse(env!("CARGO_MANIFEST_DIR")).unwrap();
        runtime.request(Request::Spawn(Box::new(Spawn {
            kind: SpawnKind::Shell,
            folder: here.clone(),
            other: here.clone(),
            cursor: None,
            selection: Vec::new(),
        })));
        let events = runtime.poll();
        assert!(
            matches!(
                events.as_slice(),
                [AppEvent::ProgramStarted {
                    kind: SpawnKind::Shell,
                    result: Ok(()),
                    ..
                }]
            ),
            "{events:?}"
        );
        assert_eq!(handovers.load(Ordering::SeqCst), 0);
        assert_eq!(lock(&starter.programs).len(), 1);
        // A launcher that waits hands the terminal over and back.
        let recorder = Arc::new(Recorder::default());
        let mut runtime = crate::test_doors::local().with_launcher(recorder);
        let counted = Arc::clone(&handovers);
        runtime.set_terminal_hook(Box::new(move |_| {
            counted.fetch_add(1, Ordering::SeqCst);
        }));
        runtime.request(Request::Spawn(Box::new(Spawn {
            kind: SpawnKind::Shell,
            folder: here.clone(),
            other: here,
            cursor: None,
            selection: Vec::new(),
        })));
        let events = runtime.poll();
        assert!(
            matches!(events.as_slice(), [AppEvent::ProgramEnded { .. }]),
            "{events:?}"
        );
        assert_eq!(handovers.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn the_editor_setting_comes_before_the_launchers_choice() {
        let recorder = Arc::new(Recorder::default());
        let mut runtime = crate::test_doors::local().with_launcher(recorder.clone());
        let here = Place::parse(env!("CARGO_MANIFEST_DIR")).unwrap();
        let file = here.join("Cargo.toml").unwrap();
        let spawn = |runtime: &mut Runtime| {
            runtime.request(Request::Spawn(Box::new(Spawn {
                kind: SpawnKind::Editor(file.clone()),
                folder: here.clone(),
                other: here.clone(),
                cursor: None,
                selection: Vec::new(),
            })));
            runtime.poll();
        };
        spawn(&mut runtime);
        runtime.set_editor("  ");
        spawn(&mut runtime);
        runtime.set_editor("myeditor");
        spawn(&mut runtime);
        runtime.request(Request::SaveSetting {
            key: "editor".to_owned(),
            value: Some(toml::Value::String("othereditor".to_owned())),
        });
        spawn(&mut runtime);
        runtime.request(Request::SaveSetting {
            key: "editor".to_owned(),
            value: None,
        });
        spawn(&mut runtime);
        let used: Vec<OsString> = lock(&recorder.programs)
            .iter()
            .map(|p| p.program.clone())
            .collect();
        assert_eq!(
            used,
            [
                "testeditor",
                "testeditor",
                "myeditor",
                "othereditor",
                "testeditor"
            ]
            .map(OsString::from)
        );
    }

    /// A recorder with an editor chosen in the environment, as `$EDITOR`.
    struct Chosen(Recorder);

    impl Launcher for Chosen {
        fn run(&self, program: &Program) -> Result<Option<i32>, String> {
            self.0.run(program)
        }
        fn shell(&self) -> (OsString, Vec<OsString>) {
            self.0.shell()
        }
        fn editor(&self) -> OsString {
            self.0.editor()
        }
        fn chosen_editor(&self) -> Option<OsString> {
            Some(OsString::from("envEditor"))
        }
    }

    #[test]
    fn textweaver_is_the_editor_when_found_and_nothing_else_is_chosen() {
        let folder = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) { "tw.exe" } else { "tw" };
        let tw = folder.path().join(name);
        std::fs::write(&tw, b"").unwrap();
        let path_var = Some(folder.path().as_os_str().to_owned());
        let found = || diroxide_tools::ToolRegistry::builtin().with_path(path_var.clone());
        let here = Place::parse(env!("CARGO_MANIFEST_DIR")).unwrap();
        let file = here.join("Cargo.toml").unwrap();
        let spawn = |runtime: &mut Runtime| {
            runtime.request(Request::Spawn(Box::new(Spawn {
                kind: SpawnKind::Editor(file.clone()),
                folder: here.clone(),
                other: here.clone(),
                cursor: None,
                selection: Vec::new(),
            })));
            runtime.poll();
        };
        // Found, nothing chosen, in the window (the launcher does not
        // wait): textweaver, with the file. The terminal's rule is in
        // `a_terminal_passes_over_textweaver_unless_it_is_chosen`.
        let window = Arc::new(Starter::default());
        let mut runtime = crate::test_doors::local()
            .with_launcher(window.clone())
            .with_editor_lookup(found());
        spawn(&mut runtime);
        // The setting comes first.
        runtime.set_editor("myeditor");
        spawn(&mut runtime);
        // Windows names it with PATHEXT's ending, in PATHEXT's case.
        let used: Vec<String> = lock(&window.programs)
            .iter()
            .map(|p| p.program.to_string_lossy().to_lowercase())
            .collect();
        let tw = tw.to_string_lossy().to_lowercase();
        assert_eq!(used, [tw.as_str(), "myeditor"]);
        // $VISUAL or $EDITOR comes before textweaver.
        let chosen = Arc::new(Chosen(Recorder::default()));
        let mut runtime = crate::test_doors::local()
            .with_launcher(chosen.clone())
            .with_editor_lookup(found());
        spawn(&mut runtime);
        assert_eq!(
            lock(&chosen.0.programs)[0].program,
            OsString::from("envEditor")
        );
        // Not found, or turned off in tools.toml: the platform's editor.
        let mut off = diroxide_config::ToolsConfig::default();
        off.tools.insert(
            crate::quickview::TEXTWEAVER.to_owned(),
            diroxide_config::ToolOverride {
                path: None,
                disabled: true,
                needed: false,
            },
        );
        for tools in [
            diroxide_tools::ToolRegistry::builtin().with_path(None),
            found().with_overrides(off),
        ] {
            let recorder = Arc::new(Recorder::default());
            let mut runtime = crate::test_doors::local()
                .with_launcher(recorder.clone())
                .with_editor_lookup(tools);
            spawn(&mut runtime);
            assert_eq!(
                lock(&recorder.programs)[0].program,
                OsString::from("testeditor")
            );
        }
    }

    /// Alpha 6, lane VF: in a terminal (the launcher waits) on Linux and
    /// macOS, F4 passes over textweaver, a window program the terminal
    /// would wait for, and starts the launcher's own terminal editor,
    /// unless the owner chose an editor. On Windows nothing changes: the
    /// launcher's own there is a window program too. No editor starts:
    /// the launchers record.
    #[test]
    fn a_terminal_passes_over_textweaver_unless_it_is_chosen() {
        let folder = tempfile::tempdir().unwrap();
        let name = if cfg!(windows) { "tw.exe" } else { "tw" };
        let tw = folder.path().join(name);
        std::fs::write(&tw, b"").unwrap();
        let path_var = Some(folder.path().as_os_str().to_owned());
        let found = || diroxide_tools::ToolRegistry::builtin().with_path(path_var.clone());
        let here = Place::parse(env!("CARGO_MANIFEST_DIR")).unwrap();
        let file = here.join("Cargo.toml").unwrap();
        let spawn = |runtime: &mut Runtime| {
            runtime.request(Request::Spawn(Box::new(Spawn {
                kind: SpawnKind::Editor(file.clone()),
                folder: here.clone(),
                other: here.clone(),
                cursor: None,
                selection: Vec::new(),
            })));
            runtime.poll();
        };
        let tw_name = tw.to_string_lossy().to_lowercase();
        let lower = |programs: &Mutex<Vec<Program>>| -> Vec<String> {
            lock(programs)
                .iter()
                .map(|p| p.program.to_string_lossy().to_lowercase())
                .collect()
        };
        // The terminal, textweaver found, nothing chosen.
        let terminal = Arc::new(Recorder::default());
        assert!(terminal.waits());
        let mut runtime = crate::test_doors::local()
            .with_launcher(terminal.clone())
            .with_editor_lookup(found());
        spawn(&mut runtime);
        // The owner's own choice by the setting starts in a terminal too,
        // textweaver among them.
        runtime.set_editor(&tw.to_string_lossy());
        spawn(&mut runtime);
        let used = lower(&terminal.programs);
        if cfg!(windows) {
            assert_eq!(used, [tw_name.as_str(), tw_name.as_str()]);
        } else {
            assert_eq!(used, ["testeditor", tw_name.as_str()]);
        }
        // $VISUAL or $EDITOR in a terminal: the chosen one, everywhere.
        let chosen = Arc::new(Chosen(Recorder::default()));
        assert!(chosen.waits());
        let mut runtime = crate::test_doors::local()
            .with_launcher(chosen.clone())
            .with_editor_lookup(found());
        spawn(&mut runtime);
        assert_eq!(lower(&chosen.0.programs), ["enveditor"]);
        // The window (the launcher does not wait): textweaver, everywhere.
        let window = Arc::new(Starter::default());
        assert!(!window.waits());
        let mut runtime = crate::test_doors::local()
            .with_launcher(window.clone())
            .with_editor_lookup(found());
        spawn(&mut runtime);
        assert_eq!(lower(&window.programs), [tw_name.as_str()]);
    }

    #[test]
    fn open_externally_goes_to_the_opener_and_a_deep_path_is_refused() {
        let recorder = Arc::new(Recorder::default());
        let mut runtime = crate::test_doors::local().with_opener(recorder.clone());
        let file = Place::parse(env!("CARGO_MANIFEST_DIR"))
            .unwrap()
            .join("Cargo.toml")
            .unwrap();
        runtime.execute(&Effect::OpenExternally(file));
        assert!(runtime.settle().is_empty());
        assert_eq!(lock(&recorder.opened).len(), 1);
        if cfg!(windows) {
            let deep = Place::parse(&format!("D:\\{}", "d".repeat(270))).unwrap();
            runtime.execute(&Effect::OpenExternally(deep));
            let events = runtime.settle();
            assert!(matches!(
                events.as_slice(),
                [AppEvent::Problem(m)] if m.text.starts_with("Cannot open a file this deep")
            ));
            assert_eq!(lock(&recorder.opened).len(), 1);
        }
    }

    #[test]
    fn a_place_that_cannot_be_watched_says_so() {
        let fake = FakeProvider::new();
        fake.add_folder(&p("/w"));
        let mut runtime = fake_runtime(&fake);
        runtime.request(Request::Watch {
            side: Side::Left,
            place: Some(p("/w")),
        });
        assert!(matches!(
            runtime.poll().as_slice(),
            [AppEvent::NotWatched {
                side: Side::Left,
                ..
            }]
        ));
    }
}
