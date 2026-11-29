//! Saved tasks that run one plan (alpha 6, lane TK): a synchronize, a
//! rename or a trash, kept as a task file and run by hand from the Tasks
//! list or by `diro task run`, beside the watched folders of [`crate::hot`],
//! whose literal path rules, refused folders, approval record, store and
//! lock it shares.
//!
//! The flow the app (lane KA) and the command line (lane CL) follow:
//!
//! 1. **A checked task** ([`CheckedTask::from_serialized`], from the config
//!    crate's `TaskConfig`): every problem a sentence naming the task
//!    first ([`TaskProblem`]); places literal and absolute, or the panels
//!    ([`TaskPlaces`]), which the caller fills ([`Places`]).
//! 2. **Its plan** ([`plan_task`], [`TaskPlan`]), in its own kind
//!    ([`TaskBody`]): touching nothing. A dry run is
//!    [`TaskPlan::dry_run_lines`], ending "Nothing was changed.".
//! 3. **The approval** ([`TaskRecord::question`], [`TaskRecord::approve`]):
//!    a task that removes or replaces runs only after the owner's yes to
//!    it as it is now (question 162); a mirror's yes also lists its
//!    removals (ruling R11).
//! 4. **Its run** ([`run_task`] for a plan the owner read,
//!    [`run_saved_task`] to plan and run in one go): one job whose origin
//!    is the task, one undo record, under the task's lock. Unattended, it
//!    never asks and never overwrites, refuses in words what would need a
//!    question, and stops with the question in its report ([`TaskRun`]).
//!    A refusal changes nothing.
//! 5. **The run ledger** ([`RunLedger`], [`RunLine`]): one line a run in
//!    the task's folder, refused runs included, newest first when read;
//!    the task's log gets the line too.
//! 6. **The schedule lines** ([`schedule_lines`], [`ScheduleLines`]): text
//!    for the owner to register himself; nothing is ever registered.
//!
//! Every line a task says is in [`words`], inside 40 cells for a task
//! named "Photos to nas".

mod check;
mod plan;
mod record;
mod run;
mod schedule;
#[cfg(test)]
mod tests;
pub mod words;

pub use check::{CheckedTask, Places, RECIPE_KEYS, SavedShape, TaskAction, TaskPlaces, recipe_of};
pub use plan::{TaskBody, TaskFilter, TaskInputs, TaskPlan, plan_task, task_places};
pub use record::{
    ApprovedRemovals, REMOVALS_FILE, RUNS_FILE, RUNS_KEPT, RunLedger, RunLine, RunOutcome,
    TaskRecord,
};
pub use run::{TaskRun, run_saved_task, run_task};
pub use schedule::{ScheduleLines, schedule_lines};

pub use crate::hot::{Surroundings, TaskProblem};
