//! What the app asks of the runtime beyond the core's effects.
//!
//! The core's [`Effect`](diroxide_core::Effect) names the I/O every
//! frontend shares (list a place, start a job, cancel it, open a file).
//! The app needs a few more conversations with its runtime: a job is
//! planned first and run only after the user confirms the frozen plan; a
//! running job's question is answered; a folder is watched; the session,
//! a prompt's history and a changed setting are written to disk; a program
//! runs with the screen handed over. The app queues these as [`Request`]s
//! and [`Runtime::carry_out`](crate::Runtime::carry_out) takes them, so a
//! frontend's loop stays one call: effects in, screen effects out.
//!
//! A request never holds a secret, except [`Reply::Secret`], which goes
//! straight to the job that asked and is never logged or serialized
//! (ADR-0009).

use std::fmt;

use diroxide_config::SessionState;
use diroxide_core::{
    ConflictAnswer, ErrorAction, JobId, JobRequest, Place, Secret, SecretRequest, Side,
};
use diroxide_ops::{Conflict, ItemError, Plan, UndoRecord};

/// The connection question's shapes, for frontends that draw or answer it
/// (lane A2).
pub use diroxide_ops::{ConnectionAnswer, ConnectionQuestion, Waiter};

/// One question a job or a listing is waiting on, numbered by the runtime
/// so the answer finds its way back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AskId(u64);

impl AskId {
    /// Wraps a raw number.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// The raw number.
    pub const fn get(self) -> u64 {
        self.0
    }
}

impl fmt::Display for AskId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "question {}", self.0)
    }
}

/// What a job or a listing asks the user, on a worker thread that waits
/// for the answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Question {
    /// A name is taken (ADR-0004): the lines and the nine verb-first
    /// choices come from the conflict itself.
    Conflict {
        /// The job that asks.
        job: JobId,
        /// The clash.
        conflict: Box<Conflict>,
        /// Whether a replace keeps the old file in the trash, so Undo can
        /// bring it back; when false the question adds "Replacing cannot be
        /// undone."
        replace_undoable: bool,
        /// Whether an add to a zip is being planned: the question then
        /// offers only what an add can do (no rename, no "only if newer"),
        /// and nothing has started yet.
        adding: bool,
    },
    /// An item failed: Retry, Skip, Skip all like this or Cancel.
    Error {
        /// The job that asks.
        job: JobId,
        /// The failure.
        error: Box<ItemError>,
    },
    /// A password or passphrase (ADR-0009).
    Secret {
        /// The job that asks, or `None` for a listing.
        job: Option<JobId>,
        /// What is asked.
        request: SecretRequest,
    },
    /// A content search reached a file whose data is not on this computer,
    /// and the scope says to read such files: reading downloads it. Asked
    /// once a search; the answer is [`Reply::Confirm`].
    OnlineOnly {
        /// The file's name.
        name: String,
        /// Its size, when known.
        size: Option<u64>,
    },
    /// A host whose connection did not come back within its budget of
    /// tries (R25, 2.4): one question per host, asked by the job that
    /// probes for every job waiting on it; Keep waiting first. The answer
    /// is [`Reply::Connection`].
    Connection {
        /// The job that asks for every job on the host.
        job: JobId,
        /// The host and its waiting jobs.
        question: ConnectionQuestion,
    },
    /// An archive limit's question ("Expands to 40 GB from 40 KB. Unpack?
    /// y or n"), asked once per kind in a job, starting on No; the answer
    /// is [`Reply::Confirm`].
    Limit {
        /// The job that asks, or `None` for a listing.
        job: Option<JobId>,
        /// The question.
        question: diroxide_archive::Question,
    },
}

impl Question {
    /// The job that asks, when a job does.
    pub fn job(&self) -> Option<JobId> {
        match self {
            Question::Conflict { job, .. }
            | Question::Error { job, .. }
            | Question::Connection { job, .. } => Some(*job),
            Question::Secret { job, .. } | Question::Limit { job, .. } => *job,
            Question::OnlineOnly { .. } => None,
        }
    }

    /// Whether the job that asks gives its queue slot back while it waits
    /// for the answer (R25, 2.2): every job's question does, except the
    /// connection question, whose job probes for every job on its host.
    pub fn gives_slot_back(&self) -> bool {
        self.job().is_some() && !matches!(self, Question::Connection { .. })
    }
}

/// The answer to a [`Question`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// The answer to a conflict.
    Conflict(ConflictAnswer),
    /// The answer to an item's error.
    Error(ErrorAction),
    /// A typed secret, or `None` when the user gave none.
    Secret(Option<Secret>),
    /// Yes or no, to a limit's question.
    Confirm(bool),
    /// The answer to the connection question.
    Connection(ConnectionAnswer),
}

/// An archive job planned and waiting to run: what the pack, unpack and
/// test dialogs confirm (plan commits 60 and 61). A pack's password,
/// typed twice in its dialog, travels with its plan to the runner and is
/// dropped with the job; it is never serialized or shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ArchivePlan {
    /// An unpack, or a copy out of an archive, with the answers given to
    /// its limit questions while it was planned.
    Unpack {
        /// The plan.
        plan: Box<diroxide_archive::UnpackPlan>,
        /// The limits the user let pass.
        allow: diroxide_archive::Allowances,
    },
    /// A pack.
    Pack {
        /// The plan.
        plan: Box<diroxide_archive::PackPlan>,
        /// The new archive's password, when one was set.
        password: Option<Secret>,
    },
    /// Delete, Rename or Make folder inside a zip (alpha 4, lane AW): the
    /// zip written again without, or with, those members, the old one to
    /// the trash. A locked zip's password is asked once when it runs.
    Rewrite {
        /// The plan.
        plan: Box<diroxide_archive::RewritePlan>,
    },
    /// Copy, Move or Paste into a zip (alpha 7, lane AR2): the zip written
    /// again with the new files, the old one to the trash; a Move's
    /// sources go once the new zip is in place.
    Add(Box<AddJob>),
}

/// An add to a zip, planned and waiting to run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddJob {
    /// The plan.
    pub plan: diroxide_archive::AddPlan,
    /// A Move's sources and whether their places have a trash; `None` for
    /// a Copy.
    pub sources: Option<crate::add_sources::SourceTrash>,
    /// Whether the old zip will be kept in the trash, by its place and by
    /// the settings.
    pub old_kept: bool,
}

impl AddJob {
    /// The rows that come before every other: that there is no Undo, then
    /// that the sources go for good.
    pub fn warnings(&self) -> Vec<String> {
        crate::add_sources::no_undo_row(self.sources.as_ref(), self.old_kept)
            .into_iter()
            .chain(self.sources.as_ref().and_then(|s| s.row()))
            .map(str::to_owned)
            .collect()
    }

    /// The name, in the folder added to, of the first new entry: with Keep
    /// both, the numbered one.
    pub fn first_name(&self) -> Option<String> {
        let folder = self.plan.folder.as_str();
        let path = &crate::add_sources::new_items(&self.plan).next()?.name;
        let inside = if folder.is_empty() {
            path.as_str()
        } else {
            path.strip_prefix(folder)?.strip_prefix('/')?
        };
        inside.split('/').next().map(str::to_owned)
    }
}

impl ArchivePlan {
    /// The job.
    pub fn job(&self) -> JobId {
        match self {
            ArchivePlan::Unpack { plan, .. } => plan.job,
            ArchivePlan::Pack { plan, .. } => plan.job,
            ArchivePlan::Rewrite { plan } => plan.pack.job,
            ArchivePlan::Add(add) => add.plan.pack.job,
        }
    }

    /// The question before it runs, starting on No: "Unpack 4 members
    /// into out? y or n", "Pack 2 items into reports.zip? y or n",
    /// "Remove 2 members from course.zip? y or n".
    pub fn question(&self) -> diroxide_core::Message {
        match self {
            ArchivePlan::Unpack { plan, .. } => plan.question(),
            ArchivePlan::Pack { plan, .. } => plan.question(),
            ArchivePlan::Rewrite { plan } => plan.question(),
            ArchivePlan::Add(add) => add.plan.question(),
        }
    }

    /// The plan's rows, each a labeled setting with its meaning first. A
    /// rewrite's are its cost first ("Rewrites all of course.zip: 1.2
    /// GB"), then what it loses and where the old copy goes; the change
    /// itself is the question.
    pub fn rows(&self, other_panel: bool) -> Vec<String> {
        match self {
            ArchivePlan::Unpack { plan, .. } => plan.rows(),
            ArchivePlan::Pack { plan, .. } => plan.rows_for(other_panel),
            ArchivePlan::Rewrite { plan } => {
                let summary = plan.summary();
                plan.rows().into_iter().filter(|r| *r != summary).collect()
            }
            ArchivePlan::Add(add) => {
                crate::add_sources::plan_rows(&add.plan, add.sources.as_ref(), add.old_kept)
            }
        }
    }

    /// The job request kept in the jobs list: no password in it. A
    /// rewrite's says the rewrite, not Pack.
    pub fn job_request(&self) -> JobRequest {
        match self {
            ArchivePlan::Unpack { plan, .. } => plan.job_request(),
            ArchivePlan::Pack { plan, .. } => plan.job_request(),
            ArchivePlan::Rewrite { plan } => {
                let mut request = plan.pack.job_request();
                request.kind = diroxide_core::JobKind::Rewrite;
                request
            }
            ArchivePlan::Add(add) => {
                let mut request = add.plan.pack.job_request();
                request.kind = diroxide_core::JobKind::Rewrite;
                request
            }
        }
    }
}

/// A change asked inside a zip, to plan as a rewrite (lane AW): member
/// paths as the panel has them, `/` between names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RewriteAsk {
    /// The job.
    pub job: JobId,
    /// The archive file.
    pub archive: Place,
    /// The members to remove, with everything inside a folder among them.
    pub removals: Vec<String>,
    /// The members to rename: old path, new path.
    pub renames: Vec<(String, String)>,
    /// The folders to make.
    pub folders: Vec<String>,
}

/// Files to add to a zip (alpha 7, lane AR2), to plan on a worker, every
/// clash asked while it is planned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddAsk {
    /// The job.
    pub job: JobId,
    /// What to add and where, with no answers yet.
    pub request: diroxide_archive::AddRequest,
}

/// What the program that runs is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpawnKind {
    /// The user's shell, interactive, in the folder.
    Shell,
    /// A command line the user typed, run by the user's shell.
    CommandLine(String),
    /// The editor, on one file.
    Editor(Place),
    /// The editor, on one file, at a line (a search result): editors that
    /// take `+LINE` get it; others open the file.
    EditorAt {
        /// The file.
        file: Place,
        /// The line, from 1.
        line: u64,
    },
    /// A program the tools registry found, with its arguments and no
    /// shell: "Open in textweaver" (plan commit 64).
    Program {
        /// What it is called when it is said: "textweaver".
        name: String,
        /// The program.
        program: std::path::PathBuf,
        /// Its arguments, each one argument.
        args: Vec<std::ffi::OsString>,
    },
}

/// A program to run with the screen handed over: the run-command prompt,
/// shell here, and the F4 editor. The context goes in environment
/// variables and a NUL-separated list file, never into the command line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spawn {
    /// What runs.
    pub kind: SpawnKind,
    /// The working folder: the active panel's folder.
    pub folder: Place,
    /// The other panel's folder (`DIRO_OTHER`).
    pub other: Place,
    /// The focused entry (`DIRO_CURSOR`).
    pub cursor: Option<Place>,
    /// The marked entries, or the focused one (`DIRO_SELECTION_FILE`).
    pub selection: Vec<Place>,
}

/// The app's clock, handed to a worker that reads date words (a content
/// filter, a search), so "today" means the app's day. Two are equal when
/// they are the same clock.
#[derive(Clone, Debug)]
pub struct SharedClock(pub std::sync::Arc<dyn diroxide_core::Clock>);

impl PartialEq for SharedClock {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The runner the app's tool-backed work goes through (alpha 4: the
/// details list's ffprobe and ExifTool, Say Details, Read text in
/// picture), handed to a worker: the tools registry in the program, a
/// recording runner in tests, so no test starts a real program. Two are
/// equal when they are the same runner.
#[derive(Clone)]
pub struct SharedTools(pub std::sync::Arc<dyn diroxide_vfs::ToolRunner>);

impl fmt::Debug for SharedTools {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SharedTools")
    }
}

impl PartialEq for SharedTools {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The metadata pipeline the custom columns read through (alpha 4, lane
/// MA): the details' readers under a guard of their own, handed to the
/// column readers. Two are equal when they are the same pipeline.
#[derive(Clone, Debug)]
pub struct SharedPipeline(pub std::sync::Arc<diroxide_meta::Pipeline>);

impl PartialEq for SharedPipeline {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The tools registry the Settings Tools page reports on, handed to a
/// worker (alpha 4, lane VA). Two are equal when they are the same
/// registry.
#[derive(Clone, Debug)]
pub struct SharedRegistry(pub std::sync::Arc<diroxide_tools::ToolRegistry>);

impl PartialEq for SharedRegistry {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The preview's words the viewer asks for (lane VP).
#[derive(Clone, Debug, PartialEq)]
pub struct WordsAsk {
    /// The request, so a late answer to an old one is dropped.
    pub request: diroxide_core::RequestId,
    /// The file.
    pub place: Place,
    /// Its entry, as listed.
    pub entry: diroxide_core::Entry,
    /// Ask its size and time again (Reload).
    pub refresh: bool,
    /// The quick view's readers, tools and cache.
    pub preview: crate::quickview::ViewerPreview,
}

/// A request from the app to its runtime. See the module documentation.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum Request {
    /// Plan a job without touching anything; the answer comes back as
    /// [`AppEvent::Planned`](crate::AppEvent::Planned). Counting progress
    /// arrives as job progress meanwhile.
    Plan(Box<JobRequest>),
    /// Plan one move job into several folders, each source with the
    /// folder it goes into (Move into month folders, through the engine's
    /// `plan_moves`, so plugins' before-move hooks hear it; lane AF);
    /// answered like [`Request::Plan`].
    PlanMoves {
        /// The job: its id, origin, conflicts and errors, and the folder
        /// said as its destination.
        request: Box<JobRequest>,
        /// Each source and the folder it goes into.
        moves: Vec<(Place, Place)>,
    },
    /// Plugins and script commands: scan, enable, run, answer a plugin's
    /// call (W4d).
    Plugins(Box<crate::plugins::PluginRequest>),
    /// Optional components: list, download, verify, remove, install
    /// (W4d).
    Components(Box<crate::components::ComponentRequest>),
    /// Plan the undo of a job's record; answered like [`Request::Plan`].
    PlanUndo {
        /// The undo job's id.
        job: JobId,
        /// What the job to undo did.
        record: Box<UndoRecord>,
    },
    /// Run a plan the user confirmed, exactly as it was shown: the queue
    /// starts it now or when its turn comes, and says which as
    /// [`AppEvent::Queue`](crate::AppEvent::Queue).
    Run(Box<Plan>),
    /// One of the Jobs list's actions, or a queue setting (lane A2).
    Queue(crate::jobs::QueueRequest),
    /// Stop a listing the app no longer waits for, or one the owner
    /// stopped: what came is kept (lane A2, R25 commit 77).
    StopListing(diroxide_core::RequestId),
    /// Answer a question a worker waits on.
    Answer {
        /// The question.
        ask: AskId,
        /// The answer.
        reply: Reply,
    },
    /// Watch a panel's folder, replacing that panel's earlier watch, or
    /// stop watching with `None`.
    Watch {
        /// The panel.
        side: Side,
        /// The folder, or `None`.
        place: Option<Place>,
    },
    /// Ask a panel's place for its free space, off the input thread and
    /// with a short limit, for Say Status (lane A3, R25 commit 90);
    /// answered with [`AppEvent::Room`](crate::AppEvent::Room).
    Room {
        /// The panel.
        side: Side,
        /// The place it shows.
        place: Place,
    },
    /// The Volumes list's rows (lane A3, R25 commit 88): the local
    /// drives and mounts, the plugins' storages and these device lines of
    /// the Volume actions plugin, the hidden ones left out; answered with
    /// [`AppEvent::VolumesListed`](crate::AppEvent::VolumesListed), then a
    /// [`AppEvent::VolumeAnswered`](crate::AppEvent::VolumeAnswered) for
    /// each row's free space as it comes.
    Volumes {
        /// The listing, so answers for an older one are dropped.
        generation: u64,
        /// The keys the Hide action keeps.
        hidden: Vec<String>,
        /// The List devices command's lines, one JSON object each.
        devices: Vec<String>,
        /// Whether each volume's label and free space are asked after the
        /// rows: the Volumes list asks, the go-to-place list does not.
        spaces: bool,
    },
    /// List the system trash, newest first, for the trash browser (lane
    /// A3, R25 commit 89); answered with
    /// [`AppEvent::TrashListed`](crate::AppEvent::TrashListed).
    ListTrash,
    /// Plan a restore or a delete for good of items the trash browser
    /// listed; answered like [`Request::Plan`].
    PlanTrash {
        /// The job.
        job: JobId,
        /// [`JobKind::Restore`](diroxide_core::JobKind::Restore) or
        /// [`JobKind::Purge`](diroxide_core::JobKind::Purge).
        kind: diroxide_core::JobKind,
        /// The items, as the trash listed them.
        items: Vec<diroxide_vfs::TrashedItem>,
    },
    /// Plan Empty the trash: everything in it deleted for good, listed
    /// first; answered like [`Request::Plan`].
    PlanEmptyTrash {
        /// The job.
        job: JobId,
    },
    /// List the drives, the root, the home folder and the mounts, for the
    /// go-to-place list.
    Places,
    /// Write the session to the state folder.
    SaveSession(Box<SessionState>),
    /// Write a prompt's history (newest first) to the state folder.
    SaveHistory {
        /// The prompt's history key: "go-path", "rename".
        key: String,
        /// The entries, newest first.
        entries: Vec<String>,
    },
    /// Write one setting to `config.toml`, or put it back to its default
    /// with `None`.
    SaveSetting {
        /// The setting's dotted key.
        key: String,
        /// Its new value.
        value: Option<toml::Value>,
    },
    /// Mark an interrupted job of the last session as heard.
    Settle(JobId),
    /// Run a program with the screen handed over.
    Spawn(Box<Spawn>),
    /// Plan an unpack, or a copy out of an archive, on a worker: the
    /// archive opened (its password asked through the app, three tries)
    /// and each limit's question asked once; answered as
    /// [`AppEvent::ArchivePlanned`](crate::AppEvent::ArchivePlanned).
    PlanUnpack {
        /// The job.
        job: JobId,
        /// What to unpack and where.
        request: Box<diroxide_archive::UnpackRequest>,
    },
    /// Plan a pack on a worker; answered like [`Request::PlanUnpack`].
    PlanPack {
        /// The job.
        job: JobId,
        /// What to pack and where, with its password.
        request: Box<diroxide_archive::PackRequest>,
    },
    /// Plan a rewrite of a zip on a worker (Delete, Rename and Make folder
    /// inside it, lane AW); answered like [`Request::PlanUnpack`].
    PlanRewrite(Box<RewriteAsk>),
    /// Plan an add to a zip on a worker (Copy, Move and Paste into it,
    /// lane AR2), each taken name asked as [`Question::Conflict`];
    /// answered like [`Request::PlanUnpack`].
    PlanAdd(Box<AddAsk>),
    /// One of the Convert command's asks (alpha 4, lane AW); answered as
    /// [`AppEvent::Convert`](crate::AppEvent::Convert).
    Convert(Box<crate::conversions::ConvertAsk>),
    /// One of the gpg commands' asks or a signature check (alpha 4, lane
    /// AE); answered as [`AppEvent::Crypt`](crate::AppEvent::Crypt).
    Crypt(Box<crate::crypt::CryptAsk>),
    /// One of the Watched folders list's asks (alpha 4, lane AW); answered
    /// as [`AppEvent::HotFolder`](crate::AppEvent::HotFolder).
    Watched(Box<crate::watched::WatchedRequest>),
    /// Run an archive job the user confirmed, exactly as planned; its end
    /// comes as [`AppEvent::ArchiveFinished`](crate::AppEvent::ArchiveFinished).
    RunArchive(Box<ArchivePlan>),
    /// Test an archive: read every member and check it, writing nothing.
    TestArchive {
        /// The job.
        job: JobId,
        /// The archive file.
        archive: Place,
    },
    /// Read a file's bytes for the viewer on a worker (a seekable read
    /// where the provider has one, a stream kept up to `cap` otherwise; a
    /// locked member asks its password); answered as
    /// [`AppEvent::ViewerSource`](crate::AppEvent::ViewerSource).
    OpenViewer {
        /// The request, so a late answer to an old one is dropped.
        request: diroxide_core::RequestId,
        /// The file.
        place: Place,
        /// Its listed size, for the large-file policy.
        size: Option<u64>,
        /// The bytes a stream keeps at most.
        cap: u64,
    },
    /// Read the preview's words for the viewer on a worker (lane VP): F3
    /// on a document or a sound whose bytes are binary, or on a picture
    /// in the terminal; answered as
    /// [`AppEvent::ViewerWords`](crate::AppEvent::ViewerWords).
    ViewerWords(Box<WordsAsk>),
    /// Count an archive's entries for the details list, on a worker;
    /// answered as [`AppEvent::ArchiveEntries`](crate::AppEvent::ArchiveEntries).
    ArchiveEntries(Place),
    /// Read a file's details on a worker: its fields for the details list
    /// or Copy details, the preview's summary for Say Details, or every
    /// tag ExifTool reads for Show all (alpha 4, R30 commit 41); answered
    /// as [`AppEvent::Details`](crate::AppEvent::Details).
    Details(Box<crate::details::DetailsAsk>),
    /// Make the tools registry's report on a worker, each found program's
    /// version command run (two seconds at most, side by side), for the
    /// Settings Tools page (alpha 4, R30 commit 42); answered as
    /// [`AppEvent::ToolsReported`](crate::AppEvent::ToolsReported).
    ToolsReport(SharedRegistry),
    /// Stop the details list's field read: the list closed (VA's request
    /// 6, the app's half).
    StopDetails,
    /// A metadata command's work on a worker (alpha 4, lane MA): a
    /// checksum, a verify, a strip, a check or the internet mark, as a job
    /// in the jobs line that Cancel stops; answered as
    /// [`AppEvent::Meta`](crate::AppEvent::Meta).
    Meta(Box<crate::metadata::MetaAsk>),
    /// Change time's read-back and Change owner's hand-off to Windows'
    /// Security dialog, on a worker (alpha 4, lane AP); answered as
    /// [`AppEvent::Access`](crate::AppEvent::Access).
    Access(Box<crate::access::AccessAsk>),
    /// Read the date taken and the camera of a panel's pictures on a
    /// worker, for the photo helpers (alpha 4, lane AP); answered as
    /// [`AppEvent::Photos`](crate::AppEvent::Photos).
    Photos(Box<crate::photos::PhotoAsk>),
    /// Read the text in a picture with Tesseract on a worker, as a job in
    /// the jobs line that Cancel stops (alpha 4, R30 commit 44); answered
    /// as [`AppEvent::PictureText`](crate::AppEvent::PictureText).
    PictureText {
        /// The job.
        job: JobId,
        /// The picture.
        place: Place,
        /// The runner Tesseract goes through.
        tools: SharedTools,
    },
    /// Drop the passwords an archive job's plan holds: its confirmation
    /// said no, or it was never run.
    DropArchiveJob(JobId),
    /// Make the archive provider forget an archive's cached index, and
    /// with it a password a locked 7z keeps while it is open: the panel
    /// left it (W2b's notes).
    ForgetArchive(Place),
    /// Sweep what an interrupted run left, at start: the spool folder's
    /// spool files, and the temporary archives packs left in these
    /// folders ([`crate::archives::sweep`]).
    Sweep {
        /// The folders packs wrote into.
        folders: Vec<Place>,
    },
    /// Write the Keys list's change to `keymap.toml`, one line at a time,
    /// keeping the owner's comments (W3k); a failure comes back in words.
    EditKeymap(Box<crate::keymap::file::KeymapEdit>),
    /// Write the labels to `labels.toml` in the state folder (W3l).
    SaveLabels(Box<crate::labels::LabelStore>),
    /// Write the bookmarks to `bookmarks.toml` in the state folder (W3l).
    SaveBookmarks(Box<crate::bookmarks::Bookmarks>),
    /// Write the folder views to `folder-views.toml` in the state folder
    /// (W3l).
    SaveViews(Box<crate::views::FolderViews>),
    /// Write the saved tab sets to `tab-sets.toml` in the state folder
    /// (alpha 5, lane TB).
    SaveTabSets(Box<crate::tabs::TabSets>),
    /// A batch rename's reads and writes (alpha 5, lane RA; reserved by
    /// lane P5); answered as
    /// [`AppEvent::Renaming`](crate::AppEvent::Renaming).
    RenameBatch(Box<crate::rename_batch::RenameAsk>),
    /// A folder compare or a synchronize (alpha 5, lane SA; reserved by
    /// lane P5); answered as [`AppEvent::Syncing`](crate::AppEvent::Syncing).
    Sync(Box<crate::sync_ui::SyncAsk>),
    /// A duplicates scan (alpha 5, lane DA; reserved by lane P5);
    /// answered as
    /// [`AppEvent::Duplicates`](crate::AppEvent::Duplicates).
    Duplicates(Box<crate::dups_ui::DupsAsk>),
    /// The flat view, collections and recent files (alpha 5, lane LA;
    /// reserved by lane P5); answered as
    /// [`AppEvent::Lists`](crate::AppEvent::Lists).
    Lists(Box<crate::lists::ListsAsk>),
    /// A saved task's plan, run, file, ledger or script (alpha 6, lane KA;
    /// reserved by lane P6); answered as
    /// [`AppEvent::Tasks`](crate::AppEvent::Tasks).
    Tasks(Box<crate::tasks_ui::TasksAsk>),
    /// A folder tree's level read (alpha 6, lane TA; reserved by lane P6);
    /// answered as [`AppEvent::Tree`](crate::AppEvent::Tree).
    Tree(Box<crate::tree::TreeAsk>),
    /// The extended-attribute editor's reads and edits (alpha 6, lane XA;
    /// reserved by lane P6); answered as
    /// [`AppEvent::Extended`](crate::AppEvent::Extended).
    Extended(Box<crate::extended_ui::ExtendedAsk>),
    /// Tag editing's and labels as text's reads and writes (alpha 6, lane
    /// GA; reserved by lane P6); answered as
    /// [`AppEvent::Tags`](crate::AppEvent::Tags).
    Tags(Box<crate::tags_ui::TagsAsk>),
    /// Find which of these places are gone, on a worker, for the Labels
    /// list's missing counts (W3l); answered as
    /// [`AppEvent::PlacesChecked`](crate::AppEvent::PlacesChecked).
    CheckPlaces {
        /// The request, so a late answer to an old one is dropped.
        request: diroxide_core::RequestId,
        /// The places to look for.
        places: Vec<Place>,
    },
    /// Watch a folder for arriving files, on a thread of the runtime,
    /// replacing an earlier watch (W3t); its notes come back as
    /// [`AppEvent::Arrivals`](crate::AppEvent::Arrivals) tagged with
    /// `watch`.
    WatchArrivals {
        /// The watch's number.
        watch: u64,
        /// The folder.
        place: Place,
        /// The least time between two paced lines.
        pace: std::time::Duration,
    },
    /// Stop watching for arriving files (W3t).
    StopArrivals,
    /// Run a search on a worker, stopping the one before (W3a): its hits
    /// come back in the order found as
    /// [`AppEvent::SearchFound`](crate::AppEvent::SearchFound), its
    /// progress as [`AppEvent::SearchProgress`](crate::AppEvent::SearchProgress),
    /// and its end as [`AppEvent::SearchDone`](crate::AppEvent::SearchDone).
    Search {
        /// The search's number.
        search: u64,
        /// What to look for and where.
        query: Box<diroxide_search::SearchQuery>,
        /// The app's clock, for the date words.
        clock: SharedClock,
    },
    /// Search the archives an ended search skipped as locked (alpha 7,
    /// lane SA2), one at a time: each one's password is asked and proved,
    /// then the archive is searched with the same query. Its hits come as
    /// a search's do, each archive's end as
    /// [`AppEvent::LockedSearched`](crate::AppEvent::LockedSearched), and
    /// the last as [`AppEvent::LockedDone`](crate::AppEvent::LockedDone).
    /// Stopping and pausing reach it as they reach a search.
    SearchLocked {
        /// The search's number.
        search: u64,
        /// The locked archives, in the order asked.
        archives: Vec<Place>,
        /// What the search looked for and where.
        query: Box<diroxide_search::SearchQuery>,
        /// The app's clock, for the date words.
        clock: SharedClock,
    },
    /// Look up a label's items, or a script's, for the results lister
    /// (W3a); answered as
    /// [`AppEvent::LabeledFound`](crate::AppEvent::LabeledFound). Stopping
    /// and pausing reach it between two places.
    StatPlaces {
        /// The search's number.
        search: u64,
        /// The places.
        places: Vec<Place>,
    },
    /// Compare two files on a worker (W3a); answered as
    /// [`AppEvent::Compared`](crate::AppEvent::Compared), with
    /// [`AppEvent::CompareProgress`](crate::AppEvent::CompareProgress)
    /// meanwhile.
    Compare {
        /// The request.
        request: diroxide_core::RequestId,
        /// The file read from.
        before: Place,
        /// The file read to.
        after: Place,
        /// What it ignores, its limits.
        options: diroxide_diff::FileOptions,
    },
    /// Write a saved search to the state folder's `saved` folder (W3a).
    SaveSearch(Box<diroxide_search::Saved>),
    /// Read the saved searches (W3a); answered as
    /// [`AppEvent::SavedListed`](crate::AppEvent::SavedListed).
    ListSaved {
        /// The request.
        request: diroxide_core::RequestId,
    },
    /// Delete a saved search's file, only inside the `saved` folder (W3a).
    DeleteSaved(std::path::PathBuf),
    /// Count a folder's Space list (W3a); answered as
    /// [`AppEvent::SpaceListed`](crate::AppEvent::SpaceListed).
    SpaceList {
        /// The request.
        request: diroxide_core::RequestId,
        /// The folder.
        place: Place,
        /// By items, by kind or by age.
        grouping: diroxide_search::Grouping,
        /// The app's clock, for the ages.
        clock: SharedClock,
    },
    /// Find the largest items below a folder (W3a); answered as
    /// [`AppEvent::LargestFound`](crate::AppEvent::LargestFound).
    Largest {
        /// The results' search number.
        search: u64,
        /// The folder.
        place: Place,
        /// How many.
        limit: usize,
    },
    /// Size folders (W3a); answered as
    /// [`AppEvent::DirSized`](crate::AppEvent::DirSized).
    DirSizes {
        /// The request.
        request: diroxide_core::RequestId,
        /// The folders.
        places: Vec<Place>,
    },
    /// Find the newest files (W3a); answered as
    /// [`AppEvent::NewestFound`](crate::AppEvent::NewestFound).
    Newest {
        /// The results' search number.
        search: u64,
        /// Where.
        scope: Box<diroxide_search::Scope>,
        /// The day to look before, for Earlier day.
        before: Option<diroxide_search::Day>,
        /// The app's clock.
        clock: SharedClock,
    },
    /// Stop the walk behind the current results. A search's summary says
    /// where it stopped; a walk whose hits come all at its end (the largest
    /// items, the newest files, places looked up) says nothing, and the
    /// app has ended it already.
    StopSearch,
    /// Hold that walk (`true`) or let it go on (`false`).
    PauseSearch(bool),
    /// Check a result's file when its row takes the focus (W3a); answered
    /// as [`AppEvent::StaleChecked`](crate::AppEvent::StaleChecked).
    CheckStale {
        /// The search.
        search: u64,
        /// The result's row.
        row: String,
        /// The result.
        hit: Box<diroxide_search::SearchHit>,
    },
    /// Check every target of an action on the results just before it, on
    /// one worker, stopping the check before (alpha 7, lane RP1); answered
    /// once, as [`AppEvent::TargetsChecked`](crate::AppEvent::TargetsChecked),
    /// with [`AppEvent::TargetsSlow`](crate::AppEvent::TargetsSlow) when it
    /// takes about a second.
    CheckTargets {
        /// The search or list the targets are of.
        search: u64,
        /// The check's number, so an older answer is dropped.
        token: u64,
        /// The targets, one hit for each file.
        hits: Vec<diroxide_search::SearchHit>,
    },
    /// Stop the check of an action's targets: it sends no answer.
    StopTargetCheck,
    /// Read the files of a panel's folder for its content filter, on a
    /// worker (W3a): the filter is run over the folder alone, and the
    /// names it matched come back as
    /// [`AppEvent::FilterContents`](crate::AppEvent::FilterContents).
    FilterContents {
        /// The request, so a late answer to an old one is dropped.
        request: diroxide_core::RequestId,
        /// The panel.
        side: Side,
        /// The panel's folder.
        place: Place,
        /// The filter.
        filter: Box<diroxide_core::filter::Filter>,
        /// Whether hidden files are read too.
        hidden: bool,
        /// The app's clock, for the date words.
        clock: SharedClock,
    },
    /// Type a panel's files by their first bytes, off the input thread
    /// (alpha 4, lane TA): the items in their order, the first `urgent`
    /// of them the rows on screen. A newer check of the same panel stops
    /// this one's readers. Answered in batches as
    /// [`AppEvent::TypesChecked`](crate::AppEvent::TypesChecked).
    CheckTypes {
        /// The panel.
        side: Side,
        /// The panel's entries the items belong to
        /// ([`crate::Panel::entries_generation`]).
        listing: u64,
        /// The panel's folder.
        folder: Place,
        /// The files, nearest the focus first.
        items: Vec<crate::typing::TypeItem>,
        /// How many of the first items are on screen: their answers come
        /// back first, in a small batch.
        urgent: usize,
        /// The app's types, so the answers' indexes are the app's.
        types: std::sync::Arc<diroxide_filetype::TypeRegistry>,
        /// The app's clock, for a type's condition.
        clock: SharedClock,
    },
    /// Stop a panel's type check: the panel left the folder, or nothing
    /// in it is left to read.
    StopTypes(Side),
    /// Read a panel's column cells off the input thread (alpha 4, lane
    /// MA, R30 commit 52): the files in their order, the first `urgent`
    /// of them the rows on screen, each with the keys it waits for. A
    /// newer read of the same panel stops this one's readers. Answered in
    /// batches as [`AppEvent::ColumnsRead`](crate::AppEvent::ColumnsRead).
    ReadColumns {
        /// The panel.
        side: Side,
        /// The panel's entries the items belong to.
        listing: u64,
        /// The panel's folder.
        folder: Place,
        /// The files, nearest the focus first.
        items: Vec<crate::columns::ColumnItem>,
        /// How many of the first items are on screen.
        urgent: usize,
        /// Each key's cost class: which readers run for it.
        costs: Vec<(String, diroxide_meta::Cost)>,
        /// The pipeline the cells are read through.
        pipeline: SharedPipeline,
        /// The app's number for this read, carried by its answers.
        ask: u64,
    },
    /// Stop a panel's column readers: it left the folder, or nothing is
    /// left to read.
    StopColumns(Side),
    /// List the programs the system has for a file, for Open with (lane
    /// TA); answered as
    /// [`AppEvent::OpenWithListed`](crate::AppEvent::OpenWithListed).
    ListOpenWith {
        /// The file.
        place: Place,
        /// Its media type, from its type.
        mime: Option<String>,
    },
    /// Start one of Open with's programs on a file, never waited for; a
    /// failure comes back as a problem in words.
    StartWith {
        /// The file.
        place: Place,
        /// The program, as Open with listed it.
        program: crate::typing::OpenWithRow,
        /// The file's media type, as the list was read with.
        mime: Option<String>,
    },
    /// Hand a file to the system's own Open with dialog ("Choose another
    /// program").
    ChooseAnother(Place),
}

#[cfg(test)]
mod tests {
    use super::*;
    use diroxide_core::SecretKind;

    #[test]
    fn a_reply_never_shows_its_secret() {
        let reply = Reply::Secret(Some(Secret::new("canary-7f3a-not-a-password".to_owned())));
        let request = Request::Answer {
            ask: AskId::new(3),
            reply,
        };
        assert!(!format!("{request:?}").contains("canary"));
        let question = Question::Secret {
            job: None,
            request: SecretRequest::new(SecretKind::ArchivePassword, "course.zip"),
        };
        assert_eq!(question.job(), None);
        assert_eq!(AskId::new(7).to_string(), "question 7");
    }
}
