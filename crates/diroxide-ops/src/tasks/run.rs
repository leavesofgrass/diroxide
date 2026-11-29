//! Running a saved task (lane TK, commit 19): one job whose origin is the
//! task, one undo record, the engine's own re-reads kept, and a line in
//! the task's ledger and log for every run, a refused one included.
//!
//! **Before anything changes,** in this order, each refusal said in words
//! and leaving everything as it was:
//!
//! 1. The task's lock: a second run of the same task, from the app or a
//!    scheduled `diro task run`, is "Task busy: Photos to nas".
//! 2. The approval (question 162): a task that removes or replaces runs
//!    only when the owner approved it as it is now; a change to the task,
//!    or to its preset, needs a new yes.
//! 3. A trash task where the place has no trash: never a delete for good.
//! 4. Unattended only, ruling R11 first: a mirror whose source is missing,
//!    or lists nothing while the other side has entries; a mirror with a
//!    removal the owner did not approve; a removal or a replacement that
//!    could not go to the trash; and any row that needs an answer
//!    ("Stopped: Photos to nas needs an answer").
//!
//! **Unattended, the run never asks and never overwrites:** its sink skips
//! every conflict and every failed item and cancels a lost connection's
//! wait, so nothing waits for a person who is not there.

use std::collections::BTreeSet;

use diroxide_core::job::ErrorPolicy;
use diroxide_core::{ConflictAnswer, ErrorAction, Side};
use diroxide_vfs::VfsError;

use super::check::{CheckedTask, Places, TaskAction};
use super::plan::{TaskBody, TaskInputs, TaskPlan, plan_task, task_places};
use super::record::{RunLine, RunOutcome, TaskRecord};
use super::words;
use crate::engine::{Conflict, ItemError, JobReport, JobSink};
use crate::error::OpsError;
use crate::gate::{ConnectionAnswer, ConnectionQuestion};
use crate::progress::JobProgress;
use crate::rename_rules::{RenameEnv, run_rename};
use crate::resume::JobNotice;
use crate::sync::{SyncEnv, run_sync};

/// What a run did, for its report, its ledger line and the `after_task`
/// hook.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TaskRun {
    /// The task's name.
    pub task: String,
    /// How it ended.
    pub outcome: RunOutcome,
    /// Steps done.
    pub done: u64,
    /// Steps that failed, missing results counted.
    pub failed: u64,
    /// Steps skipped, with a conflict an unattended run left alone.
    pub skipped: u64,
    /// Whether nobody was there to answer.
    pub unattended: bool,
    /// The stop or refusal, in words, when the run changed nothing:
    /// "Stopped: Photos to nas needs an answer".
    pub stopped: Option<String>,
    /// The run's line: its refusal, or its report's summary.
    pub said: String,
    /// The engine's report, when the job ran.
    pub report: Option<JobReport>,
    /// What could not be noted, when the ledger or the log could not be
    /// written.
    pub warnings: Vec<String>,
}

impl TaskRun {
    fn changed_nothing(
        task: &CheckedTask,
        outcome: RunOutcome,
        line: String,
        unattended: bool,
    ) -> Self {
        Self {
            task: task.name.clone(),
            outcome,
            done: 0,
            failed: 0,
            skipped: 0,
            unattended,
            stopped: Some(line.clone()),
            said: line,
            report: None,
            warnings: Vec::new(),
        }
    }

    /// The run's ledger line, at the clock's time.
    fn line(&self, at: diroxide_core::Timestamp) -> RunLine {
        RunLine {
            at,
            outcome: self.outcome,
            done: self.done,
            failed: self.failed,
            unattended: self.unattended,
            said: self.said.clone(),
        }
    }
}

/// A sink for a run nobody watches: every conflict skipped (never an
/// overwrite), every failed item skipped and listed, a lost connection's
/// wait cancelled. Progress and notices pass through.
struct Unattended<'a> {
    sink: &'a dyn JobSink,
}

impl JobSink for Unattended<'_> {
    fn progress(&self, progress: &JobProgress) {
        self.sink.progress(progress);
    }

    fn conflict(&self, _conflict: &Conflict) -> ConflictAnswer {
        ConflictAnswer::skip()
    }

    fn error(&self, _error: &ItemError) -> ErrorAction {
        ErrorAction::Skip
    }

    fn connection(&self, _question: &ConnectionQuestion) -> ConnectionAnswer {
        ConnectionAnswer::CancelJobs
    }

    fn notice(&self, notice: &JobNotice) {
        self.sink.notice(notice);
    }
}

/// Why a plan may not run, in words, before anything changes.
///
/// A mirror whose plan holds a removal the approved listing lacks is
/// refused attended or unattended (ruling R22), so a caller who forgets
/// the question still removes nothing the owner has not approved. The
/// source-empty refusal is unattended only: an owner who is there approves
/// those removals by name.
fn refusal(plan: &TaskPlan, unattended: bool, record: &TaskRecord) -> Option<(RunOutcome, String)> {
    let task = &plan.task;
    if task.needs_approval() {
        match record.approval(&plan.key) {
            crate::hot::Approval::Approved => {}
            crate::hot::Approval::NotYet => {
                return Some((RunOutcome::Refused, words::NOT_APPROVED.to_owned()));
            }
            crate::hot::Approval::Changed => {
                return Some((RunOutcome::Refused, words::CHANGED.to_owned()));
            }
        }
    }
    if task.action == TaskAction::Trash && plan.removals_for_good > 0 {
        return Some((
            RunOutcome::Refused,
            words::no_trash_removals(plan.removals_for_good),
        ));
    }
    if plan.mirror_source().is_some() {
        let removals = plan.removals.len() as u64;
        if unattended && plan.source_entries == 0 && removals > 0 {
            return Some((RunOutcome::Refused, words::source_empty(removals)));
        }
        let approved: BTreeSet<String> = record.approved_removals(&plan.key);
        let new = plan
            .removals
            .iter()
            .filter(|removal| !approved.contains(*removal))
            .count() as u64;
        if new > 0 {
            return Some((RunOutcome::Refused, words::new_removals(new)));
        }
    }
    if !unattended {
        return None;
    }
    if plan.removals_for_good > 0 {
        return Some((
            RunOutcome::Refused,
            words::no_trash_removals(plan.removals_for_good),
        ));
    }
    if plan.replaces_for_good > 0 {
        return Some((
            RunOutcome::Refused,
            words::no_trash_replaces(plan.replaces_for_good),
        ));
    }
    if plan.questions > 0 {
        return Some((RunOutcome::Stopped, words::stopped(&task.title())));
    }
    None
}

/// The run of a job's report.
fn from_report(plan: &TaskPlan, report: JobReport, unattended: bool) -> TaskRun {
    let missing = report
        .reconciliation
        .as_ref()
        .map_or(0, |r| r.missing.len());
    let outcome = if report.cancelled {
        RunOutcome::Cancelled
    } else {
        RunOutcome::Finished
    };
    TaskRun {
        task: plan.task.name.clone(),
        outcome,
        done: report.done.len() as u64,
        failed: (report.failed.len() + missing) as u64,
        skipped: report.skipped.len() as u64,
        unattended,
        stopped: None,
        said: report.summary(),
        report: Some(report),
        warnings: Vec::new(),
    }
}

/// The run of an error that stopped a job before its steps.
fn from_error(plan: &TaskPlan, error: &OpsError, unattended: bool) -> TaskRun {
    if matches!(error, OpsError::Vfs(VfsError::Cancelled)) {
        let mut run = TaskRun::changed_nothing(
            &plan.task,
            RunOutcome::Cancelled,
            format!("Task {} cancelled", plan.task.title()),
            unattended,
        );
        run.stopped = None;
        return run;
    }
    TaskRun::changed_nothing(
        &plan.task,
        RunOutcome::Refused,
        format!("Task {}: {error}", plan.task.title()),
        unattended,
    )
}

/// Runs a plan, the lock already held.
fn run_locked(
    plan: &TaskPlan,
    unattended: bool,
    inputs: &TaskInputs<'_>,
    sink: &dyn JobSink,
    record: &TaskRecord,
) -> TaskRun {
    if let Some((outcome, line)) = refusal(plan, unattended, record) {
        return TaskRun::changed_nothing(&plan.task, outcome, line, unattended);
    }
    if plan.changes == 0 {
        let mut run = TaskRun::changed_nothing(
            &plan.task,
            RunOutcome::NothingToDo,
            format!("Task {}: nothing to do", plan.task.title()),
            unattended,
        );
        run.stopped = None;
        return run;
    }
    let quiet = Unattended { sink };
    let sink: &dyn JobSink = if unattended { &quiet } else { sink };
    let job = plan.request.id;
    match &plan.body {
        TaskBody::Synchronize(sync) => {
            let env = SyncEnv {
                engine: inputs.engine,
                job,
                control: inputs.control,
                sink,
                hooks_asked: false,
                origin: plan.request.origin.clone(),
            };
            match run_sync(sync, &env) {
                Ok(report) => from_report(plan, report, unattended),
                Err(error) => from_error(plan, &error, unattended),
            }
        }
        TaskBody::Rename(rename) => {
            let env = RenameEnv {
                engine: inputs.engine,
                job,
                control: inputs.control,
                sink,
                lookup: inputs.lookup,
                offset: inputs.offset(),
                origin: plan.request.origin.clone(),
            };
            match run_rename(rename, &env) {
                Ok(report) => from_report(plan, report, unattended),
                Err(refused) => TaskRun::changed_nothing(
                    &plan.task,
                    RunOutcome::Refused,
                    refused.line(),
                    unattended,
                ),
            }
        }
        TaskBody::Trash(engine_plan) => {
            let mut engine_plan = (**engine_plan).clone();
            engine_plan.facts.origin = plan.request.origin.clone();
            if unattended {
                engine_plan.facts.error_policy = ErrorPolicy::ContinueAndList;
            }
            let report = inputs.engine.run(&engine_plan, inputs.control, sink);
            from_report(plan, report, unattended)
        }
    }
}

/// Notes a run in the task's ledger and log; what could not be noted goes
/// into the run's warnings.
fn noted(
    mut run: TaskRun,
    task: &CheckedTask,
    inputs: &TaskInputs<'_>,
    record: &TaskRecord,
    keep: usize,
) -> TaskRun {
    let line = run.line(inputs.clock.now());
    if let Err(error) = record.note_run(task, &line, keep, inputs.offset()) {
        run.warnings.push(error.to_string());
    }
    run
}

/// Runs a planned task as one job, after the checks of the module
/// documentation. `unattended` never asks and never overwrites. Every run
/// is noted in the task's ledger, kept to `keep` runs, and its log.
pub fn run_task(
    plan: &TaskPlan,
    unattended: bool,
    inputs: &TaskInputs<'_>,
    sink: &dyn JobSink,
    record: &TaskRecord,
    keep: usize,
) -> TaskRun {
    let run = match record.lock() {
        Ok(Some(_lock)) => run_locked(plan, unattended, inputs, sink, record),
        Ok(None) => TaskRun::changed_nothing(
            &plan.task,
            RunOutcome::Refused,
            words::busy(&plan.task.title()),
            unattended,
        ),
        Err(error) => from_error(plan, &error, unattended),
    };
    noted(run, &plan.task, inputs, record, keep)
}

/// Plans and runs a task in one go, under its lock: what `diro task run`
/// and a schedule line do. `panels` fills a task that uses the panels; a
/// place that cannot be found is refused in words before anything is
/// compared, a mirror's source as "Refused: source missing".
pub fn run_saved_task(
    task: &CheckedTask,
    panels: Option<&Places>,
    unattended: bool,
    inputs: &TaskInputs<'_>,
    sink: &dyn JobSink,
    record: &TaskRecord,
    keep: usize,
) -> TaskRun {
    let refused =
        |line: String| TaskRun::changed_nothing(task, RunOutcome::Refused, line, unattended);
    let run = match record.lock() {
        Ok(None) => refused(words::busy(&task.title())),
        Err(error) => refused(format!("Task {}: {error}", task.title())),
        Ok(Some(_lock)) => match task_places(task, panels) {
            Err(error) => refused(error.to_string()),
            Ok(places) => match missing_place(task, &places, inputs) {
                Some(line) => refused(line),
                None => match plan_task(task, &places, inputs) {
                    Ok(plan) => run_locked(&plan, unattended, inputs, sink, record),
                    Err(OpsError::Vfs(VfsError::Cancelled)) => {
                        let mut run = refused(format!("Task {} cancelled", task.title()));
                        run.outcome = RunOutcome::Cancelled;
                        run.stopped = None;
                        run
                    }
                    // A refusal already says its meaning first: passed on
                    // as it is, never pushed past 40 cells by the title.
                    Err(OpsError::Refused(line)) if line.starts_with("Refused:") => refused(line),
                    Err(error) => refused(format!("Task {}: {error}", task.title())),
                },
            },
        },
    };
    noted(run, task, inputs, record, keep)
}

/// The refusal for a place that cannot be found: a mirror's source is
/// "Refused: source missing"; any other "Refused: there is missing".
fn missing_place(task: &CheckedTask, places: &Places, inputs: &TaskInputs<'_>) -> Option<String> {
    let ctx = inputs.engine.context(&inputs.control.cancel);
    let gone = |place: &diroxide_core::Place| {
        matches!(
            inputs
                .engine
                .registry()
                .resolve(place)
                .and_then(|provider| provider.stat(place, &ctx)),
            Err(VfsError::NotFound)
        )
    };
    let source = match task.action {
        TaskAction::Synchronize {
            mode: crate::sync::SyncMode::MirrorThere,
        } => Some(Side::Left),
        TaskAction::Synchronize {
            mode: crate::sync::SyncMode::MirrorHere,
        } => Some(Side::Right),
        _ => None,
    };
    let sides = [
        (Side::Left, "here", Some(&places.here)),
        (Side::Right, "there", places.there.as_ref()),
    ];
    for (side, key, place) in sides {
        let Some(place) = place else { continue };
        if gone(place) {
            return Some(if source == Some(side) {
                words::SOURCE_MISSING.to_owned()
            } else {
                format!("Refused: {key} is missing")
            });
        }
    }
    None
}
