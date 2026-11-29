//! Saved tasks in the app (alpha 6, lane KA): the Tasks list, Save as
//! task, the task form, Dry run and Run, the runs and the schedule line,
//! over the engine half in `diroxide_ops::tasks` (lane TK).
//!
//! Reserved by the contract step (lane P6): the command ids, their
//! catalog rows and menu items, this dispatch, the dialogs' [`TasksWants`]
//! hosted under `Wants::Tasks`, [`crate::tasks_ui::TasksNote`] (an
//! [`AppEvent`](crate::AppEvent) variant) and [`crate::tasks_ui::TasksAsk`]
//! (a [`Request`](crate::Request) variant). Every function below says
//! "Not built yet: NAME." until lane KA fills it; KA works in this file,
//! `app/scripts.rs`, `crate::tasks_ui` and `runtime/tasks.rs`.
//!
//! [`TasksWants`] has no purpose function yet, on purpose: the window's
//! every-purpose test reads each such function's names, and a purpose
//! with no scenario would fail it. Lane KA writes the function with its
//! first variant, and the window's lane adds the file to its test.

use diroxide_core::{Command, CommandId};

use super::{App, Effect};
use crate::commands::ids;
use crate::tasks_ui::TasksNote;

/// What a dialog of saved tasks or Save as script is for, hosted under
/// `Wants::Tasks` (the Tasks list, a task's actions, the task's name, the
/// places, the approval, the task form, the runs, the script's form and
/// its name). Lane KA adds the variants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum TasksWants {}

/// A saved-task command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    List,
    Save,
    New,
    Edit,
    Run,
    DryRun,
    Runs,
    Schedule,
}

const ROUTES: [(CommandId, Do); 8] = [
    (ids::TASKS_LIST, Do::List),
    (ids::TASKS_SAVE, Do::Save),
    (ids::TASKS_NEW, Do::New),
    (ids::TASKS_EDIT, Do::Edit),
    (ids::TASKS_RUN, Do::Run),
    (ids::TASKS_DRY_RUN, Do::DryRun),
    (ids::TASKS_RUNS, Do::Runs),
    (ids::TASKS_SCHEDULE, Do::Schedule),
];

fn route(id: &CommandId) -> Option<Do> {
    ROUTES
        .iter()
        .find(|(route, _)| route == id)
        .map(|(_, action)| *action)
}

impl App {
    /// The saved-task commands; `None` for any other.
    pub(super) fn tasks_dispatch(&mut self, command: &Command) -> Option<Vec<Effect>> {
        let action = route(&command.id)?;
        Some(match action {
            Do::List => self.tasks_list(command),
            Do::Save => self.save_as_task(command),
            Do::New => self.new_task(command),
            Do::Edit => self.edit_task(command),
            Do::Run => self.run_task(command),
            Do::DryRun => self.dry_run_task(command),
            Do::Runs => self.task_runs(command),
            Do::Schedule => self.task_schedule_line(command),
        })
    }

    /// Tasks: the saved tasks as a list, the count line first.
    fn tasks_list(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Save as task: from an open synchronize plan or a batch rename.
    fn save_as_task(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// New task: the task form, empty.
    fn new_task(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Edit task: the task form over the focused task.
    fn edit_task(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Run task: the question, then one job through the queue.
    fn run_task(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Dry run: the plan's rows, then "Nothing was changed.".
    fn dry_run_task(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Task runs: the run ledger, newest first.
    fn task_runs(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Schedule line: the line in the text viewer, never registered.
    fn task_schedule_line(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// At the app's start (called from `App::start`, ruling R23): asks the
    /// runtime for unattended refusals not yet said, so each is said once.
    /// Nothing until lane KA fills it.
    pub(super) fn tasks_start(&mut self) {}

    /// The purpose's name of one of these dialogs, for the window's test
    /// of every purpose; lane KA replaces this with its purpose function.
    pub(super) fn tasks_purpose(wants: &TasksWants) -> &'static str {
        match *wants {}
    }

    /// Enter or a typed answer in one of these dialogs.
    pub(super) fn tasks_accept(
        &mut self,
        wants: TasksWants,
        _row: Option<String>,
        _text: &str,
    ) -> Vec<Effect> {
        match wants {}
    }

    /// Yes to one of these questions (Run, the approval).
    pub(super) fn tasks_yes(&mut self, wants: TasksWants) -> Vec<Effect> {
        match wants {}
    }

    /// Escape on one of these dialogs, after it closed.
    pub(super) fn tasks_escape(&mut self, wants: TasksWants) -> Vec<Effect> {
        match wants {}
    }

    /// What the runtime answered a [`crate::tasks_ui::TasksAsk`].
    pub(super) fn tasks_note(&mut self, note: TasksNote) -> Vec<Effect> {
        match note {}
    }
}
