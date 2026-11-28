//! Saved tasks that run one plan (alpha 6, lane TK): a synchronize, a
//! rename or a trash, kept as a task file and run by hand from the Tasks
//! list or by `diro task run`, beside the watched folders of [`crate::hot`],
//! whose approval record and store it shares.
//!
//! Reserved by the contract step (lane P6): the shapes the app (lane KA)
//! and the command line (lane CL) call, each function returning the
//! engine's own [`OpsError::NotBuilt`] until lane TK fills it. Lane TK owns
//! this folder and may add, rename or reshape anything inside it; the
//! crate's `lib.rs` names only the module, so no lane edits it.
//!
//! - **A checked task** ([`CheckedTask`]): read from the task file's shape
//!   through serde, as a hot folder's is, so the engine gains no
//!   dependency on the config crate; every problem a sentence naming the
//!   task first ([`TaskProblem`]).
//! - **Its places** ([`TaskPlaces`]): two literal paths, or the panels the
//!   caller fills in ([`Places`]).
//! - **Its plan** ([`plan_task`], [`TaskPlan`]), whose dry run is the plan's
//!   own lines and then "Nothing was changed.".
//! - **Its run** ([`run_task`], [`TaskRun`]): one job whose origin is the
//!   task, one undo record; unattended, it never asks and never
//!   overwrites, and stops with the question in its report.
//! - **The run ledger** ([`RunLedger`], [`RunLine`]): one line a run in the
//!   task's store, newest first when read.
//! - **The schedule lines** ([`schedule_lines`], [`ScheduleLines`]): text
//!   for the owner to register himself; nothing is ever registered.
//!
//! Rulings that bind lane TK here: R11 (an unattended mirror runs only the
//! removals the owner approved, and refuses in words when the source is
//! missing or empty), and the approval rule of question 162.

use std::path::PathBuf;

use diroxide_core::{JobRequest, Place};
use serde::Serialize;

use crate::error::OpsError;
use crate::hot::{Surroundings, TaskProblem};
use crate::plan::Plan;

/// The name the not-built error carries until lane TK fills this module.
const NOT_BUILT: &str = "saved task";

/// A task file's task, checked: what it does, where, and how an unattended
/// run answers. Lane TK fills the fields.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CheckedTask {
    /// The task's name, its file's plain stem: `photos-to-nas`.
    pub name: String,
    /// Where its places come from.
    pub places: TaskPlaces,
}

impl CheckedTask {
    /// A task from any value with a task's keys, such as the config
    /// crate's `TaskConfig`; `label` names it when its keys cannot be read
    /// (its file: `tasks/photos-to-nas.toml`).
    pub fn from_serialized<T: Serialize>(
        value: &T,
        label: &str,
        around: &Surroundings,
    ) -> Result<Self, Vec<TaskProblem>> {
        let _ = (value, around);
        Err(vec![TaskProblem::new(
            label,
            "saved tasks are not built yet",
        )])
    }

    /// The task's name as said: `photos-to-nas` is "Photos to nas".
    pub fn title(&self) -> String {
        let mut words = self.name.replace(['-', '_'], " ");
        if let Some(first) = words.get(..1) {
            let upper = first.to_uppercase();
            words.replace_range(..1, &upper);
        }
        words
    }
}

/// Where a task's places come from.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TaskPlaces {
    /// Two literal places written in the task file: `here`, and `there`
    /// for a synchronize.
    Written(Box<Places>),
    /// Whatever the panels show when the task runs; a run with no panels
    /// (a shell) refuses in words.
    Panels,
}

/// The places a run uses, the panels filled in by the caller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    /// The place a rename or trash works in; a synchronize's first side.
    pub here: Place,
    /// A synchronize's other side.
    pub there: Option<Place>,
}

/// A task's plan, before anything runs: the engine's plan and its lines.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct TaskPlan {
    /// The job the run hands to the engine, its origin the task.
    pub request: JobRequest,
    /// The engine's plan.
    pub plan: Plan,
    /// The plan as plain lines, problems first: a dry run says these and
    /// then "Nothing was changed.".
    pub lines: Vec<String>,
}

/// Plans a task over its places.
pub fn plan_task(task: &CheckedTask, places: &Places) -> Result<TaskPlan, OpsError> {
    let _ = (task, places);
    Err(OpsError::NotBuilt(NOT_BUILT.to_owned()))
}

/// What a run did, for its report, its ledger line and the `after_task`
/// hook.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TaskRun {
    /// The task's name.
    pub task: String,
    /// Steps done.
    pub done: u64,
    /// Steps that failed.
    pub failed: u64,
    /// The question an unattended run stopped on, in words: "Stopped:
    /// Photos to nas needs an answer".
    pub stopped: Option<String>,
}

/// Runs a planned task as one job. `unattended` never asks and never
/// overwrites.
pub fn run_task(plan: &TaskPlan, unattended: bool) -> Result<TaskRun, OpsError> {
    let _ = (plan, unattended);
    Err(OpsError::NotBuilt(NOT_BUILT.to_owned()))
}

/// The run ledger of one task, in its store: one line a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunLedger {
    /// The ledger's file.
    pub file: PathBuf,
}

/// One run, as the ledger keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct RunLine {
    /// The line as said, the time first: "Today 10:02, 12 done, 0 failed".
    pub text: String,
}

impl RunLedger {
    /// The runs, newest first, at most `keep`.
    pub fn newest(&self, keep: usize) -> Result<Vec<RunLine>, OpsError> {
        let _ = keep;
        Err(OpsError::NotBuilt(NOT_BUILT.to_owned()))
    }
}

/// The lines that would run a task on a schedule, printed for the owner
/// and never registered (plan question 53).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScheduleLines {
    /// A crontab line.
    pub cron: String,
    /// A systemd service and timer pair.
    pub systemd: String,
    /// A Task Scheduler command for Windows.
    pub task_scheduler: String,
}

/// The schedule lines for `diro task run NAME --unattended`, `program` the
/// path of `diro` as a list of arguments until lane SW's quoting merges.
pub fn schedule_lines(task: &str, program: &[String]) -> Result<ScheduleLines, OpsError> {
    let _ = (task, program);
    Err(OpsError::NotBuilt(NOT_BUILT.to_owned()))
}
