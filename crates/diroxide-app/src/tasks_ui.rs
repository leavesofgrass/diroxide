//! Saved tasks and Save as script, their types in the app (alpha 6, lane
//! KA): the Tasks list, Save as task, the task form, a dry run and a run,
//! the run ledger, the schedule line, and Save as script, over the engine
//! halves in `diroxide_ops::tasks` (lane TK) and `diroxide_ops::script_out`
//! (lane SW), and the task-file writer
//! `diroxide_config::task_files::save_task`.
//!
//! Reserved by the contract step (lane P6): [`TasksAsk`] travels as
//! [`Request::Tasks`](crate::Request::Tasks) to the runtime, which answers
//! in `runtime/tasks.rs`, and [`TasksNote`] comes back as
//! [`AppEvent::Tasks`](crate::AppEvent::Tasks), handled in `app/tasks.rs`.
//! A task's run is one job whose origin is `JobOrigin::Task`; its finish
//! calls the hook slot `after_task` (`runtime/tasks.rs`).

use std::path::PathBuf;
use std::sync::Arc;

use diroxide_config::TaskConfig;
use diroxide_core::{JobId, JobKind, Place};
use diroxide_ops::script_out::ScriptForm;
use diroxide_ops::sync::SyncPlan;
use diroxide_ops::tasks::{ScheduleLines, TaskPlan, TaskRun};

use crate::conversions::SharedTypes;
use crate::request::SharedClock;

/// A task's plan as it travels between the app and the runtime. Two are
/// equal when they are the same plan, so the plan the owner read is the
/// plan that runs (ruling R22).
#[derive(Clone, Debug)]
pub struct HeldPlan(pub Arc<TaskPlan>);

impl PartialEq for HeldPlan {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for HeldPlan {}

/// What a plan is asked for: to be read, or to be run after its question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlanFor {
    /// The dry run: the listing, then "Nothing was changed.".
    DryRun,
    /// The run: the listing under its question, starting on No.
    Run,
}

/// One row of the Tasks list, as the runtime read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskListRow {
    /// The task's name, its file's stem: `photos-to-nas`.
    pub name: String,
    /// The task's file.
    pub file: PathBuf,
    /// The task as written.
    pub task: TaskConfig,
    /// A watched folder's state, `Some(true)` when it is on; `None` for a
    /// task run by hand.
    pub watched_on: Option<bool>,
    /// Its newest run's line, when that run was refused or stopped for a
    /// question: "Refused: 3 new removals; approve again" (ruling R23).
    pub refused: Option<String>,
    /// The file's modified time in seconds, for the count line's newest.
    pub modified: i64,
}

/// Where Save as script takes its plan from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScriptFrom {
    /// The open synchronize plan.
    Sync(Box<SyncPlan>),
    /// The open batch rename's plan.
    Rename(Box<diroxide_ops::rename_rules::RenamePlan>),
    /// A saved task, by name.
    Task(String),
}

/// What the app asks the runtime for a task or a script.
#[derive(Clone, Debug, PartialEq)]
pub enum TasksAsk {
    /// Every task file, each with its newest refusal; the refusals not yet
    /// said are marked as said (ruling R23).
    List,
    /// At the app's start: the unattended refusals not yet said, marked
    /// as said once sent (ruling R23).
    StartRefusals,
    /// A task's plan, touching nothing (`plan_task`).
    Plan {
        /// The job the plan and its run use.
        job: JobId,
        /// The task.
        name: String,
        /// This panel's folder and the other panel's, for a task that uses
        /// the panels.
        panels: (Place, Place),
        /// What the plan is for.
        purpose: PlanFor,
        /// The app's clock.
        clock: SharedClock,
        /// The type registry, for the filter's groups.
        types: SharedTypes,
    },
    /// Runs exactly this plan as one job (`run_task`), after approving it
    /// when the owner said yes to its approval question.
    Run {
        /// The plan the owner read.
        plan: HeldPlan,
        /// Whether the yes was to `TaskRecord::question`'s question.
        approve: bool,
        /// The app's clock.
        clock: SharedClock,
        /// How many runs the ledger keeps (`tasks.keep_runs`).
        keep: usize,
    },
    /// A task's run ledger, newest first.
    Runs {
        /// The task.
        name: String,
        /// The app's clock, for "Today, 10:02 AM".
        clock: SharedClock,
        /// How many runs the ledger keeps (`tasks.keep_runs`).
        keep: usize,
    },
    /// A task's schedule lines, never registered.
    Schedule {
        /// The task.
        name: String,
    },
    /// Writes a new task's file (`save_task` with no task read).
    Save(Box<TaskConfig>),
    /// Writes the task form's task: checked first when it is a one-plan
    /// task, then `save_task`, an edit with the task as read.
    SaveForm {
        /// The task as the form has it.
        task: Box<TaskConfig>,
        /// The task as read, for an edit.
        was: Option<Box<TaskConfig>>,
    },
    /// Writes a script into a folder of this computer (ruling R24).
    Script {
        /// Where its plan comes from.
        from: ScriptFrom,
        /// Its form.
        form: ScriptForm,
        /// Its file name, plain.
        file_name: String,
        /// The folder it goes in.
        folder: Place,
        /// The app's clock, for the header's date.
        clock: SharedClock,
    },
    /// A run ended: tells the plugins' `after_task` hooks.
    Ran(Box<TaskRun>),
}

/// What the runtime answers a [`TasksAsk`].
#[derive(Debug)]
pub enum TasksNote {
    /// The Tasks list.
    Listed {
        /// One row a task, in name order.
        rows: Vec<TaskListRow>,
        /// Every file that could not be read, a sentence each.
        problems: Vec<String>,
        /// The tasks folder.
        folder: PathBuf,
        /// What could not be marked as said.
        warnings: Vec<String>,
    },
    /// The unattended refusals at the start, each the task's title first.
    Refusals {
        /// At most three lines.
        lines: Vec<String>,
        /// How many more there are.
        more: usize,
        /// What could not be marked as said.
        warnings: Vec<String>,
    },
    /// A plan, or why there is none.
    Planned {
        /// The plan's job.
        job: JobId,
        /// What it was asked for.
        purpose: PlanFor,
        /// The plan, or the line that says why not.
        result: Result<HeldPlan, String>,
        /// `TaskRecord::question`'s question, when it gives one.
        question: Option<String>,
    },
    /// A run ended, its report already sent when it had one.
    Ran {
        /// The run, its report taken out.
        run: Box<TaskRun>,
        /// Whether its report went as `AppEvent::JobFinished`.
        reported: bool,
        /// The run's job.
        job: JobId,
        /// The job's kind.
        kind: JobKind,
    },
    /// A run that could not start: its record could not be made, or the
    /// owner's approval could not be saved. Nothing changed.
    NotRun {
        /// The run's job.
        job: JobId,
        /// The job's kind.
        kind: JobKind,
        /// Why, in words.
        line: String,
    },
    /// A task's runs, newest first, or why they cannot be read.
    Runs {
        /// The task.
        name: String,
        /// The lines.
        result: Result<Vec<String>, String>,
    },
    /// A task's schedule lines, or why there are none.
    Schedule {
        /// The task.
        name: String,
        /// The lines.
        result: Result<ScheduleLines, String>,
    },
    /// A task saved, or why not.
    Saved {
        /// The task's name.
        name: String,
        /// The file and the writer's note, or the writer's sentence.
        result: Result<diroxide_config::task_files::SavedTask, String>,
    },
    /// A script saved, or every line of why not, the first first.
    ScriptSaved(Result<Vec<String>, Vec<String>>),
}

/// Every line the app's tasks and scripts say that is not the engine's,
/// meaning first and inside 40 cells for a task named "Photos to nas";
/// each is in a test with its cell count. The engine's own lines (the
/// approval questions, the refusals, the dry run's heading, the runs) are
/// lane TK's and lane SW's, said as they are.
pub mod words {
    use diroxide_core::format::count;

    /// A task's filter tests a label, which a task's listing cannot see
    /// (33 cells).
    pub const FILTER_NAMES_A_LABEL: &str = diroxide_ops::tasks::words::FILTER_NAMES_A_LABEL;

    /// A rename's rules read file details, which a task cannot read yet
    /// (39 cells).
    pub const RENAME_NEEDS_DETAILS: &str = diroxide_ops::tasks::words::RENAME_NEEDS_DETAILS;

    /// A task's planning the owner cancelled (39 cells).
    pub const PLANNING_CANCELLED: &str = "Planning cancelled; nothing was changed";

    /// A task's planning, on the Jobs line: "Planning task Photos to nas"
    /// (27 cells).
    pub fn planning(title: &str) -> String {
        format!("Planning task {title}")
    }

    /// The runtime has no config folder (28 cells).
    pub const NO_FOLDER: &str = "Tasks need the config folder";

    /// Save as task with no plan open (31 cells).
    pub const OPEN_A_PLAN: &str = "Save as task: open a plan first";

    /// Save as script with no plan or task chosen (33 cells).
    pub const OPEN_A_SCRIPT_PLAN: &str = "Save as script: open a plan first";

    /// A row command with no task chosen (28 cells).
    pub const CHOOSE_A_TASK: &str = "Choose a task in Tasks first";

    /// The name field's label; the field adds ", empty" (23 cells).
    pub const NAME_LABEL: &str = "Task name for this plan";

    /// The places list's two rows.
    pub const THESE_FOLDERS: &str = "These folders";
    /// Whatever the panels show when it runs.
    pub const THE_PANELS: &str = "Whatever the panels show";

    /// A script's folder is not one of this computer (40 cells).
    pub const SCRIPT_NOT_HERE: &str = "No script: not a folder of this computer";

    /// A script that could not be written; the cause follows (17 cells).
    pub const SCRIPT_NOT_SAVED: &str = "Script not saved.";

    /// Said when a question about a task is answered No (20 cells).
    pub const NOTHING_RUN: &str = "Nothing was changed.";

    /// The last line under the schedule lines (33 cells).
    pub const NOTHING_SCHEDULED: &str = diroxide_ops::tasks::words::NOTHING_SCHEDULED;

    /// A task's title as said: `photos-to-nas` is "Photos to nas".
    pub fn title_of(name: &str) -> String {
        diroxide_ops::hot::task::title(name)
    }

    /// A run that did not run, the task's title first, then "refused" or
    /// "stopped", then why (ruling R23): "Photos to nas refused: 3 new
    /// removals; approve again" (the meaning in its first 40 cells);
    /// "Photos to nas stopped: needs an answer" (38).
    pub fn refusal_line(title: &str, said: &str) -> String {
        if let Some(stop) = said.strip_prefix("Stopped: ") {
            let why = stop.strip_prefix(title).unwrap_or(stop).trim_start();
            return format!("{title} stopped: {why}");
        }
        match said.strip_prefix("Refused: ") {
            Some(why) => format!("{title} refused: {why}"),
            None => format!("{title} refused: {said}"),
        }
    }

    /// The count line over a plan that removes (ruling R38): "Removes 3
    /// items" (15 cells).
    pub fn removes(n: u64) -> String {
        format!("Removes {}", count(n, "item", "items"))
    }

    /// The question before a run that needs no approval (ruling R22):
    /// "Run task Photos to nas?" (23 cells).
    pub fn run_question(title: &str) -> String {
        format!("Run task {title}?")
    }

    /// The Tasks list's name: "Tasks: 3 saved, newest Photos to nas" (36
    /// cells).
    pub fn count_line(saved: usize, newest: Option<&str>) -> String {
        let saved = format!("Tasks: {} saved", saved);
        match newest {
            Some(newest) => format!("{saved}, newest {newest}"),
            None => saved,
        }
    }

    /// A rename task's rules: "2 rules", or "preset Tidy".
    pub fn rules(rules: u64) -> String {
        count(rules, "rule", "rules")
    }

    /// A space typed in a task's name, offered back as a hyphen:
    /// "Spaces become hyphens: photos-to-nas" (36 cells).
    pub fn hyphens(name: &str) -> String {
        format!("Spaces become hyphens: {name}")
    }

    /// A task saved: "Saved task Photos to nas." (25 cells).
    pub fn saved(title: &str) -> String {
        format!("Saved task {title}.")
    }

    /// A task's run ended: "Task Photos to nas finished: 12 done" (36
    /// cells), failures first when there are any.
    pub fn finished(title: &str, done: u64, failed: u64) -> String {
        if failed > 0 {
            format!("Task {title} finished: {failed} failed, {done} done")
        } else {
            format!("Task {title} finished: {done} done")
        }
    }

    /// The Runs list's title: "Photos to nas runs: 3, newest first".
    pub fn runs_title(title: &str, runs: usize) -> String {
        format!("{title} runs: {runs}, newest first")
    }

    /// A task never run: "Photos to nas has no runs yet" (29 cells).
    pub fn no_runs(title: &str) -> String {
        format!("{title} has no runs yet")
    }

    /// More refusals than the start says: "2 more in Tasks" (15 cells).
    pub fn more_refusals(more: usize) -> String {
        format!("{more} more in Tasks")
    }

    /// No task is saved: "No tasks. Each is a file in D:\config\tasks".
    pub fn no_tasks(folder: &str) -> String {
        format!("No tasks. Each is a file in {folder}")
    }

    /// A script's name is taken: "Script not saved: photos.sh exists" (34
    /// cells).
    pub fn script_exists(file_name: &str) -> String {
        format!("Script not saved: {file_name} exists")
    }

    /// The script's file name field: "Script name, saved in photos".
    pub fn script_name_label(folder: &str) -> String {
        format!("Script name, saved in {folder}")
    }

    /// The schedule's title on this system: "Schedule: a Task Scheduler
    /// command" (34 cells) on Windows, "Schedule: a cron line" (21)
    /// elsewhere.
    pub fn schedule_title(windows: bool) -> &'static str {
        if windows {
            "Schedule: a Task Scheduler command"
        } else {
            "Schedule: a cron line"
        }
    }
}
