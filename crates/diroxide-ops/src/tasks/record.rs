//! A saved task's own folder (lane TK, commits 19 and 20): beside the
//! watched folders' state, under the state folder's `hot` (`hot/NAME/`),
//! shared through [`TaskStore`] (its approval key, its lock and its log),
//! and two files of a saved task's own:
//!
//! - `runs.txt`, **the run ledger** ([`RunLedger`]): one line a run, the
//!   time, the outcome, the counts, the words said. Kept to the setting's
//!   length, read back newest first.
//! - `removals.toml`, **the approved removals** of a mirror (ruling R11):
//!   the approval key the owner said yes to and the removals that plan
//!   listed. An unattended mirror runs only removals in this listing.
//! - `said.txt`, **the mark** (ruling R23): the time of the newest
//!   unattended refusal already said, so it is said once.
//!
//! The task file, which the owner writes, never holds any of it.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use diroxide_core::clock::describe_time;
use diroxide_core::names::spell_out;
use diroxide_core::{Clock, Timestamp};
use serde::{Deserialize, Serialize};

use super::check::CheckedTask;
use super::plan::TaskPlan;
use super::words;
use crate::error::OpsError;
use crate::hot::approval::Approval;
use crate::hot::log::{TaskLog, log_line};
use crate::hot::store::{TaskLock, TaskStore};

/// The run ledger's file name in a task's folder.
pub const RUNS_FILE: &str = "runs.txt";

/// The approved removals' file name in a task's folder.
pub const REMOVALS_FILE: &str = "removals.toml";

/// The mark's file name in a task's folder: the newest refusal said.
pub(crate) const SAID_FILE: &str = "said.txt";

/// How many runs the ledger keeps when the setting gives none.
pub const RUNS_KEPT: usize = 100;

/// How a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum RunOutcome {
    /// The job ran to its end; its failures are counted.
    Finished,
    /// The plan had nothing to do.
    NothingToDo,
    /// The job was cancelled.
    Cancelled,
    /// An unattended run met a question and stopped before any change.
    Stopped,
    /// The run was refused before any change.
    Refused,
}

impl RunOutcome {
    /// The word in the ledger: `finished`.
    pub fn word(self) -> &'static str {
        match self {
            RunOutcome::Finished => "finished",
            RunOutcome::NothingToDo => "nothing",
            RunOutcome::Cancelled => "cancelled",
            RunOutcome::Stopped => "stopped",
            RunOutcome::Refused => "refused",
        }
    }

    /// Reads the word.
    pub fn from_word(word: &str) -> Option<Self> {
        [
            RunOutcome::Finished,
            RunOutcome::NothingToDo,
            RunOutcome::Cancelled,
            RunOutcome::Stopped,
            RunOutcome::Refused,
        ]
        .into_iter()
        .find(|outcome| outcome.word() == word)
    }

    /// Whether the run changed nothing because it was stopped or refused.
    pub fn changed_nothing(self) -> bool {
        matches!(
            self,
            RunOutcome::Stopped | RunOutcome::Refused | RunOutcome::NothingToDo
        )
    }
}

/// One run, as the ledger keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RunLine {
    /// When it ended.
    pub at: Timestamp,
    /// How it ended.
    pub outcome: RunOutcome,
    /// Steps done.
    pub done: u64,
    /// Steps that failed.
    pub failed: u64,
    /// Whether nobody was there to answer.
    pub unattended: bool,
    /// What the run said: its refusal, its stop, or its report's line.
    pub said: String,
}

impl RunLine {
    /// The line as the Runs list says it, meaning first: "Today, 10:02
    /// AM, 12 done, 0 failed"; failures first when there are any, "Today,
    /// 10:02 AM, 2 failed, 10 done"; and a refusal or a stop by its own
    /// words, the time after: "Refused: source empty, 812 removals,
    /// today, 3:00 AM".
    pub fn text(&self, clock: &dyn Clock) -> String {
        let when = describe_time(self.at, clock);
        let mut chars = when.chars();
        let capital: String = match chars.next() {
            Some(first) => first.to_uppercase().chain(chars).collect(),
            None => String::new(),
        };
        match self.outcome {
            RunOutcome::Refused | RunOutcome::Stopped => format!("{}, {when}", self.said),
            RunOutcome::NothingToDo => format!("{capital}, nothing to do"),
            RunOutcome::Cancelled => format!("{capital}, cancelled, {} done", self.done),
            RunOutcome::Finished if self.failed > 0 => {
                format!("{capital}, {} failed, {} done", self.failed, self.done)
            }
            RunOutcome::Finished => format!("{capital}, {} done, 0 failed", self.done),
        }
    }

    /// The line as the ledger file keeps it: tab-separated, every name in
    /// the words spelled out, so the line never breaks.
    fn stored(&self) -> String {
        format!(
            "1\t{}\t{}\t{}\t{}\t{}\t{}",
            self.at.unix_seconds(),
            self.outcome.word(),
            self.done,
            self.failed,
            u8::from(self.unattended),
            spell_out(&self.said).replace('\t', " ")
        )
    }

    /// Reads a stored line; `None` for a line that is not one.
    fn read(line: &str) -> Option<Self> {
        let mut parts = line.splitn(7, '\t');
        if parts.next()? != "1" {
            return None;
        }
        let at = Timestamp::from_unix(parts.next()?.parse().ok()?, 0);
        let outcome = RunOutcome::from_word(parts.next()?)?;
        let done = parts.next()?.parse().ok()?;
        let failed = parts.next()?.parse().ok()?;
        let unattended = parts.next()? == "1";
        let said = parts.next().unwrap_or_default().to_owned();
        Some(Self {
            at,
            outcome,
            done,
            failed,
            unattended,
            said,
        })
    }
}

/// The run ledger of one task, in its folder: one line a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunLedger {
    /// The ledger's file.
    pub file: PathBuf,
}

impl RunLedger {
    /// Every run kept, oldest first; a line that cannot be read is left
    /// out.
    fn all(&self) -> Result<Vec<RunLine>, OpsError> {
        match fs::read_to_string(&self.file) {
            Ok(text) => Ok(text.lines().filter_map(RunLine::read).collect()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(error) => Err(OpsError::Refused(format!(
                "The task's runs could not be read: {error}"
            ))),
        }
    }

    /// The runs, newest first, at most `keep`.
    pub fn newest(&self, keep: usize) -> Result<Vec<RunLine>, OpsError> {
        let mut all = self.all()?;
        all.reverse();
        all.truncate(keep);
        Ok(all)
    }

    /// The newest run, when there is one: an unattended refusal is said at
    /// the app's next start from it.
    pub fn latest(&self) -> Result<Option<RunLine>, OpsError> {
        Ok(self.newest(1)?.into_iter().next())
    }

    /// The mark's file beside the ledger: the time of the newest refusal
    /// already said (ruling R23).
    pub fn mark_file(&self) -> PathBuf {
        self.file.with_file_name(SAID_FILE)
    }

    /// The time the mark holds; `None` when nothing was marked yet or the
    /// mark cannot be read, so a refusal is said again rather than lost.
    fn mark(&self) -> Option<i64> {
        fs::read_to_string(self.mark_file())
            .ok()
            .and_then(|text| text.trim().parse().ok())
    }

    /// The newest run when it is an unattended run that did not run,
    /// refused or stopped for a question, newer than the mark (ruling
    /// R23): what the Tasks list and the app's start say once, so the
    /// owner hears that a scheduled task did not run.
    pub fn unsaid_not_run(&self) -> Result<Option<RunLine>, OpsError> {
        let Some(line) = self.latest()? else {
            return Ok(None);
        };
        let not_run = matches!(line.outcome, RunOutcome::Refused | RunOutcome::Stopped);
        if !not_run || !line.unattended {
            return Ok(None);
        }
        let said = self
            .mark()
            .is_some_and(|mark| line.at.unix_seconds() <= mark);
        Ok((!said).then_some(line))
    }

    /// Marks `line` as said: its time is stored beside the ledger, written
    /// whole. A mark that cannot be written is an error for the caller to
    /// say as a warning; the refusal is then said again next time.
    pub fn mark_said(&self, line: &RunLine) -> Result<(), OpsError> {
        let text = format!("{}\n", line.at.unix_seconds());
        write_whole(&self.mark_file(), text.as_bytes()).map_err(|error| {
            OpsError::Refused(format!("The refusal was not marked as said: {error}"))
        })
    }

    /// Adds a run, keeping the newest `keep` (at least one), written whole
    /// so a crash leaves the old ledger or the new one.
    pub fn record(&self, line: &RunLine, keep: usize) -> Result<(), OpsError> {
        let mut all = self.all()?;
        all.push(line.clone());
        let skip = all.len().saturating_sub(keep.max(1));
        let mut text = String::new();
        for run in &all[skip..] {
            text.push_str(&run.stored());
            text.push('\n');
        }
        write_whole(&self.file, text.as_bytes())
            .map_err(|error| OpsError::Refused(format!("The task's run was not noted: {error}")))
    }
}

/// What `removals.toml` holds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct ApprovedRemovals {
    /// The approval key the listing was approved with.
    pub key: String,
    /// The removals, each as its names from the root joined by `/`.
    pub removals: BTreeSet<String>,
}

/// A saved task's folder under the state folder's `hot`. See the module
/// documentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskRecord {
    store: TaskStore,
}

impl TaskRecord {
    /// The folder of the task named `task` under `hot` (the state folder's
    /// `hot`); nothing is made until something is written.
    pub fn new(hot: &Path, task: &str) -> Result<Self, OpsError> {
        let store =
            TaskStore::new(hot, task).map_err(|error| OpsError::Refused(error.to_string()))?;
        Ok(Self { store })
    }

    /// The store shared with the watched folders: the approval key, the
    /// lock and the log.
    pub fn store(&self) -> &TaskStore {
        &self.store
    }

    /// The task's run ledger.
    pub fn ledger(&self) -> RunLedger {
        RunLedger {
            file: self.store.file(RUNS_FILE),
        }
    }

    /// The task's log, beside a watched folder's.
    pub fn log(&self) -> TaskLog {
        self.store.log()
    }

    /// Where the task stands with the owner's approval of a plan's key.
    pub fn approval(&self, key: &str) -> Approval {
        self.store.state().approval(key)
    }

    /// The question to ask before a plan runs, starting on No, or `None`
    /// when the task needs no approval or has it: "Removes files. Approve
    /// Photos to nas?"; "Changed. Approve Photos to nas again?".
    ///
    /// A mirror whose key is approved still asks (ruling R22) when its
    /// source lists nothing while the plan removes, "Source empty. Approve
    /// Photos to nas?", and when the plan holds removals the approved
    /// listing lacks, "3 new removals. Approve Photos to nas?". A yes to
    /// either is what [`TaskRecord::approve`] notes.
    pub fn question(&self, plan: &TaskPlan) -> Option<String> {
        if !plan.task.needs_approval() {
            return None;
        }
        let title = plan.task.title();
        match self.approval(&plan.key) {
            Approval::Approved => {
                plan.mirror_source()?;
                if plan.source_entries == 0 && !plan.removals.is_empty() {
                    return Some(words::source_empty_question(&title));
                }
                let new = self.unapproved_removals(plan);
                (new > 0).then(|| words::new_removals_question(&title, new))
            }
            Approval::NotYet => Some(words::approve_question(&title, plan.task.removes())),
            Approval::Changed => Some(words::approve_again_question(&title)),
        }
    }

    /// How many of a plan's removals the approved listing for its key
    /// lacks (ruling R11): every one of them when none were approved.
    pub fn unapproved_removals(&self, plan: &TaskPlan) -> u64 {
        let approved = self.approved_removals(&plan.key);
        plan.removals
            .iter()
            .filter(|removal| !approved.contains(*removal))
            .count() as u64
    }

    /// Notes the owner's yes to a plan: the task's key, and for a mirror
    /// the removals the plan lists (ruling R11). Approving again replaces
    /// both.
    pub fn approve(&self, plan: &TaskPlan, now: Timestamp) -> Result<(), OpsError> {
        let fail = |error: &dyn std::fmt::Display| {
            OpsError::Refused(format!(
                "Task {}: approval not saved: {error}",
                plan.task.name
            ))
        };
        let listing = ApprovedRemovals {
            key: plan.key.clone(),
            removals: plan.removals.iter().cloned().collect(),
        };
        let text = toml::to_string(&listing).map_err(|e| fail(&e))?;
        write_whole(&self.store.file(REMOVALS_FILE), text.as_bytes()).map_err(|e| fail(&e))?;
        self.store.approve(&plan.key, now).map_err(|e| fail(&e))
    }

    /// The removals the owner approved for this key; empty when none were,
    /// or when they were approved under another key.
    pub fn approved_removals(&self, key: &str) -> BTreeSet<String> {
        fs::read_to_string(self.store.file(REMOVALS_FILE))
            .ok()
            .and_then(|text| toml::from_str::<ApprovedRemovals>(&text).ok())
            .filter(|listing| listing.key == key)
            .map(|listing| listing.removals)
            .unwrap_or_default()
    }

    /// Takes the task's lock: `None` when another run holds it.
    pub fn lock(&self) -> Result<Option<TaskLock>, OpsError> {
        self.store
            .lock()
            .map_err(|error| OpsError::Refused(format!("Task {}: {error}", self.store.name())))
    }

    /// Notes one run in the ledger (kept to `keep`) and in the log, outcome
    /// first. A run is noted even when it was refused.
    pub fn note_run(
        &self,
        task: &CheckedTask,
        line: &RunLine,
        keep: usize,
        offset: diroxide_core::UtcOffset,
    ) -> Result<(), OpsError> {
        let counts = format!("{} done, {} failed", line.done, line.failed);
        let who = if line.unattended {
            "unattended"
        } else {
            "by hand"
        };
        let log = log_line(
            line.outcome.word(),
            &[&task.name, &line.said, &counts, who],
            line.at,
            offset,
        );
        let logged = self.log().write(&log);
        self.ledger().record(line, keep)?;
        logged
            .map_err(|error| OpsError::Refused(format!("The task's log was not written: {error}")))
    }
}

/// Writes a file whole: to `NAME.new`, flushed, then renamed into place.
/// The folder is made when missing.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write as _;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut new = path.as_os_str().to_owned();
    new.push(".new");
    let new = PathBuf::from(new);
    {
        let mut file = fs::File::create(&new)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    fs::rename(&new, path)
}
