//! Saved tasks in the app (alpha 6, lane KA): the Tasks list, Save as
//! task, Dry run and Run, the runs and the schedule line, over the engine
//! half in `diroxide_ops::tasks` (lane TK).
//!
//! The flow, every step a dialog under the contract (named, Escape
//! closes, the focus returns):
//!
//! 1. **Tasks** (`app.tasks`): its name is the count line, "Tasks: 3
//!    saved, newest Photos to nas"; one row a task, name first: "Photos to
//!    nas, synchronize, update there". A task whose newest run was refused
//!    says so first: "Photos to nas refused: 3 new removals; approve
//!    again" (ruling R23). Enter lists its actions: Run, Dry run, Edit,
//!    Save as script, Runs, Schedule line, Remove. The row commands
//!    (`tasks.run` and the others) act on the focused task.
//! 2. **Dry run and Run** plan the task the same way and show the same
//!    listing (ruling R22): the heading, the removals by name first, then
//!    the plan's other rows. Dry run ends "Nothing was changed."; Run asks
//!    under the listing, starting on No: the engine's approval question
//!    when it gives one ("Removes files. Approve Photos to nas?", "3 new
//!    removals. Approve Photos to nas?"), else "Run task Photos to nas?".
//!    A yes runs exactly the plan shown, as one job; the approval is
//!    noted only after a yes to an approval question.
//! 3. **Save as task** (`tasks.save`): from the open synchronize plan or
//!    batch rename; the name, plain, a space offered back as a hyphen; the
//!    places, these folders or whatever the panels show; then "Saved task
//!    Photos to nas.". Saving never runs it.
//! 4. **Remove** sends the task's file to the trash through the ordinary
//!    plan and question, so it can be undone; its runs stay.
//!
//! The unattended refusals not yet said are said once at the app's start
//! ([`App::tasks_start`]), at most three, then "2 more in Tasks".

use std::sync::Arc;

use diroxide_config::tasks::{OnQuestion, RenameRecipe, TaskPlaces, TaskSyncMode};
use diroxide_config::{TaskConfig, TaskKind, TriggerKind};
use diroxide_core::names::spell_out;
use diroxide_core::{
    Command, CommandId, Effect, JobKind, JobRequest, ListModel, ListRow, Message, Place, Redraw,
};
use diroxide_ops::sync::SyncMode;
use diroxide_ops::tasks::TaskPlan;

use super::organize::Wants;
use super::{App, Purpose, Then};
use crate::commands::ids;
use crate::conversions::SharedTypes;
use crate::dialog::{Dialog, with_default_no};
use crate::entry::{CompletionSource, EntryField};
use crate::jobs::FinishedJob;
use crate::request::{Request, SharedClock, SpawnKind};
use crate::tasks_ui::words::{self, refusal_line, title_of};
use crate::tasks_ui::{HeldPlan, PlanFor, ScriptFrom, TaskListRow, TasksAsk, TasksNote};

/// What a dialog of saved tasks or Save as script is for, hosted under
/// `Wants::Tasks`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum TasksWants {
    /// The Tasks list: Enter lists a task's actions.
    List(Vec<TaskListRow>),
    /// A task's actions: Enter does one.
    Actions(Box<TaskListRow>),
    /// The engine's approval question under the plan's listing: Yes
    /// approves the plan shown and runs it.
    Approve(HeldPlan),
    /// "Run task Photos to nas?" under the plan's listing: Yes runs it.
    Run(HeldPlan),
    /// The new task's name, typed.
    Name(Box<TaskConfig>),
    /// Where the new task's places come from.
    Places(Box<TaskConfig>),
    /// Save as script: the forms.
    ScriptForms {
        /// Where the plan comes from.
        from: ScriptFrom,
        /// The folder the script goes in.
        folder: Place,
    },
    /// The task form: Enter changes a row, or saves.
    Form(Box<form::FormState>),
    /// A word for one of the form's rows.
    FormChoice(Box<form::FormState>, form::Field),
    /// Text for one of the form's rows.
    FormText(Box<form::FormState>, form::Field),
    /// Save as script: the file name, typed.
    ScriptName {
        /// Where the plan comes from.
        from: ScriptFrom,
        /// The form chosen.
        form: diroxide_ops::script_out::ScriptForm,
        /// The folder the script goes in.
        folder: Place,
    },
}

impl TasksWants {
    /// The purpose's name for the window's test of every purpose.
    pub(super) fn purpose(&self) -> &'static str {
        match self {
            TasksWants::List(_) => "TasksList",
            TasksWants::Actions(_) => "TaskActions",
            TasksWants::Approve(_) => "TaskApprove",
            TasksWants::Run(_) => "TaskRun",
            TasksWants::Name(_) => "TaskName",
            TasksWants::Places(_) => "TaskPlaces",
            TasksWants::Form(_) => "TaskForm",
            TasksWants::FormChoice(..) => "TaskFormChoice",
            TasksWants::FormText(..) => "TaskFormText",
            TasksWants::ScriptForms { .. } => "ScriptForms",
            TasksWants::ScriptName { .. } => "ScriptName",
        }
    }
}

/// The actions' row ids.
const RUN: &str = "run";
const DRY_RUN: &str = "dry-run";
const EDIT: &str = "edit";
const EDIT_FILE: &str = "edit-file";
const SCRIPT: &str = "script";
const RUNS: &str = "runs";
const SCHEDULE: &str = "schedule";
const REMOVE: &str = "remove";

/// The places list's row ids.
const THESE: &str = "these";
const PANELS: &str = "panels";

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

/// A synchronize mode in a task file's words, said: "update there".
fn mode_words(mode: TaskSyncMode) -> &'static str {
    match mode {
        TaskSyncMode::UpdateThere => "update there",
        TaskSyncMode::UpdateHere => "update here",
        TaskSyncMode::BothWays => "both ways",
        TaskSyncMode::MirrorThere => "mirror there",
        TaskSyncMode::MirrorHere => "mirror here",
    }
}

/// The engine's mode as a task file writes it.
pub(super) fn task_mode(mode: SyncMode) -> TaskSyncMode {
    match mode {
        SyncMode::UpdateThere => TaskSyncMode::UpdateThere,
        SyncMode::UpdateHere => TaskSyncMode::UpdateHere,
        SyncMode::BothWays => TaskSyncMode::BothWays,
        SyncMode::MirrorThere => TaskSyncMode::MirrorThere,
        _ => TaskSyncMode::MirrorHere,
    }
}

/// How many rules a rename recipe's table holds, over every pass.
fn rule_count(recipe: &RenameRecipe) -> u64 {
    recipe
        .0
        .get("pass")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|pass| pass.get("rule").and_then(toml::Value::as_array))
        .map(|rules| rules.len() as u64)
        .sum()
}

/// What a task does, after its title: "synchronize, update there",
/// "rename, 2 rules", "watched folder, on".
fn task_words(row: &TaskListRow) -> String {
    let task = &row.task;
    if let Some(on) = row.watched_on {
        return format!("watched folder, {}", if on { "on" } else { "off" });
    }
    match task.kind {
        TaskKind::Synchronize => {
            format!("synchronize, {}", mode_words(task.mode.unwrap_or_default()))
        }
        TaskKind::Rename => match (&task.preset, &task.rename) {
            (Some(preset), _) => format!("rename, preset {preset}"),
            (None, Some(recipe)) => format!("rename, {}", words::rules(rule_count(recipe))),
            (None, None) => "rename, no rules".to_owned(),
        },
        TaskKind::Trash => match &task.filter {
            Some(filter) => format!("trash, {filter}"),
            None => "trash".to_owned(),
        },
        _ => "watched folder".to_owned(),
    }
}

/// A row of the Tasks list, name first: "Photos to nas, synchronize,
/// update there"; a refused newest run says so first.
pub(super) fn task_row_label(row: &TaskListRow) -> String {
    let title = title_of(&row.name);
    match &row.refused {
        Some(said) => refusal_line(&title, said),
        None => format!("{title}, {}", task_words(row)),
    }
}

/// The listing a dry run shows and a run asks under, after the heading
/// (rulings R22 and R38): how many items the plan removes, when it removes
/// any, then the plan's rows as built, problems first, every removal among
/// them by name.
pub(super) fn plan_listing(plan: &TaskPlan) -> Vec<String> {
    let removes = if plan.task.removes() {
        if plan.removals.is_empty() {
            plan.changes
        } else {
            plan.removals.len() as u64
        }
    } else {
        0
    };
    (removes > 0)
        .then(|| words::removes(removes))
        .into_iter()
        .chain(plan.lines.iter().cloned())
        .collect()
}

/// A question as the dialogs ask it, starting on No.
fn question(text: &str) -> Message {
    with_default_no(Message::question(text))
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

    /// Asks the runtime one of the tasks' asks.
    fn tasks_ask(&mut self, ask: TasksAsk) {
        self.request(Request::Tasks(Box::new(ask)));
    }

    /// The app's clock, to travel to a worker.
    fn tasks_clock(&self) -> SharedClock {
        SharedClock(Arc::clone(&self.clock))
    }

    /// How many runs a task's ledger keeps.
    fn tasks_keep(&self) -> usize {
        usize::try_from(self.settings.tasks.keep_runs).unwrap_or(usize::MAX)
    }

    /// The top dialog's purpose, when it is one of these.
    pub(super) fn top_tasks(&self) -> Option<&TasksWants> {
        match self.opens.last().map(|open| &open.purpose) {
            Some(Purpose::Organize(wants)) => match wants.as_ref() {
                Wants::Tasks(wants) => Some(wants),
                _ => None,
            },
            _ => None,
        }
    }

    /// The task the row commands act on: the Tasks list's focused row, or
    /// the task whose actions are open.
    pub(super) fn focused_task(&self) -> Option<TaskListRow> {
        match self.top_tasks()? {
            TasksWants::Actions(row) => Some((**row).clone()),
            TasksWants::List(rows) => {
                let Some((_, Dialog::Choose { list, .. })) = self.dialogs.last() else {
                    return None;
                };
                let id = list.focused()?.id.clone();
                rows.iter().find(|row| row.name == id).cloned()
            }
            _ => None,
        }
    }

    /// Opens a dialog of these.
    fn open_tasks(&mut self, dialog: Dialog, wants: TasksWants) -> Vec<Effect> {
        self.open_dialog(dialog, Purpose::Organize(Box::new(Wants::Tasks(wants))))
    }

    /// Opens a list of these.
    fn open_tasks_list(&mut self, list: ListModel, wants: TasksWants) -> Vec<Effect> {
        self.open_tasks(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::ACCEPT),
            },
            wants,
        )
    }

    /// Tasks: the saved tasks as a list, the count line first.
    fn tasks_list(&mut self, _command: &Command) -> Vec<Effect> {
        if !self.dialogs.is_empty() {
            return vec![self.say(Message::status("Close this dialog first."))];
        }
        self.tasks_ask(TasksAsk::List);
        Vec::new()
    }

    /// The Tasks list, as the runtime read it.
    fn tasks_listed(
        &mut self,
        rows: Vec<TaskListRow>,
        problems: &[String],
        folder: &std::path::Path,
        warnings: Vec<String>,
    ) -> Vec<Effect> {
        let mut effects: Vec<Effect> = warnings
            .into_iter()
            .map(|line| self.say(Message::warning(line)))
            .collect();
        if rows.is_empty() && problems.is_empty() {
            let line = words::no_tasks(&folder.display().to_string());
            effects.push(self.say(Message::info(line)));
            return effects;
        }
        let newest = rows
            .iter()
            .max_by_key(|row| row.modified)
            .map(|row| title_of(&row.name));
        let title = words::count_line(rows.len(), newest.as_deref());
        let mut list_rows: Vec<ListRow> = rows
            .iter()
            .map(|row| {
                let mut list_row = ListRow::new(row.name.clone(), task_row_label(row));
                if row.refused.is_some() {
                    list_row.details.push(task_words(row));
                }
                if !row.task.about.is_empty() {
                    list_row.details.push(row.task.about.clone());
                }
                list_row
            })
            .collect();
        for (i, problem) in problems.iter().enumerate() {
            let mut row = ListRow::new(format!("problem:{i}"), problem.clone());
            row.enabled = false;
            list_rows.push(row);
        }
        let mut list = ListModel::new(title).with_rows(list_rows);
        list.set_help("Up and Down choose a task, Enter lists what it can do, Escape closes.");
        effects.extend(self.open_tasks_list(list, TasksWants::List(rows)));
        effects
    }

    /// A task's actions, each a row; a watched folder's are Edit and
    /// Remove, and it runs from Watched folders.
    fn task_actions_list(&mut self, row: TaskListRow) -> Vec<Effect> {
        let mut rows = Vec::new();
        if row.watched_on.is_none() {
            rows.push(ListRow::new(RUN, "Run").with_details(["shows the plan, then asks"]));
            rows.push(ListRow::new(DRY_RUN, "Dry run").with_details(["changes nothing"]));
        }
        rows.push(ListRow::new(EDIT, "Edit").with_details(["the task form"]));
        rows.push(ListRow::new(EDIT_FILE, "Edit file").with_details(["in the editor"]));
        if row.watched_on.is_none() {
            rows.push(ListRow::new(SCRIPT, "Save as script"));
            rows.push(ListRow::new(RUNS, "Runs").with_details(["newest first"]));
            rows.push(ListRow::new(SCHEDULE, "Schedule line").with_details(["never registered"]));
        }
        rows.push(ListRow::new(REMOVE, "Remove").with_details(["the file goes to the trash"]));
        let title = format!("{} actions", title_of(&row.name));
        let mut list = ListModel::new(title).with_rows(rows);
        list.set_help("Up and Down choose, Enter does it, Escape goes back.");
        self.open_tasks_list(list, TasksWants::Actions(Box::new(row)))
    }

    /// One of a task's actions.
    fn saved_task_action(&mut self, row: TaskListRow, action: &str) -> Vec<Effect> {
        let refused = match action {
            RUN | DRY_RUN => self.task_list_refusal(&row),
            SCRIPT => self.this_list_refusal(),
            _ => None,
        };
        if let Some(refused) = refused {
            return vec![self.say(refused)];
        }
        let mut effects = self.close_all();
        effects.extend(match action {
            RUN => self.plan_saved_task(&row.name, PlanFor::Run),
            DRY_RUN => self.plan_saved_task(&row.name, PlanFor::DryRun),
            EDIT => self.edit_task_form(row.task.clone()),
            EDIT_FILE => self.edit_task_file(&row),
            SCRIPT => self.script_forms(ScriptFrom::Task(row.name.clone())),
            RUNS => self.ask_task_runs(&row.name),
            SCHEDULE => {
                self.tasks_ask(TasksAsk::Schedule {
                    name: row.name.clone(),
                });
                Vec::new()
            }
            REMOVE => self.remove_task(&row),
            _ => Vec::new(),
        });
        effects
    }

    /// A row command: the focused task, or the line that says to choose
    /// one.
    fn with_focused_task(
        &mut self,
        then: impl FnOnce(&mut Self, TaskListRow) -> Vec<Effect>,
    ) -> Vec<Effect> {
        match self.focused_task() {
            Some(row) => {
                let mut effects = self.close_all();
                effects.extend(then(self, row));
                effects
            }
            None => vec![self.say(Message::info(words::CHOOSE_A_TASK))],
        }
    }

    /// Save as task: from an open synchronize plan or a batch rename.
    fn save_as_task(&mut self, _command: &Command) -> Vec<Effect> {
        let mut task = TaskConfig::default();
        task.trigger.kind = TriggerKind::Manual;
        if let Some(plan) = self.open_sync_plan() {
            task.kind = TaskKind::Synchronize;
            task.mode = Some(task_mode(plan.mode));
            task.here = Some(plan.left.to_string());
            task.there = Some(plan.right.to_string());
            task.on_question = Some(OnQuestion::Stop);
        } else if let Some((folder, recipe)) = self.open_rename_recipe() {
            let table = match toml::Value::try_from(&recipe) {
                Ok(toml::Value::Table(table)) => table,
                _ => return vec![self.say(Message::info(words::OPEN_A_PLAN))],
            };
            task.kind = TaskKind::Rename;
            task.here = Some(folder.to_string());
            task.rename = Some(RenameRecipe(table));
            task.on_question = Some(OnQuestion::Stop);
        } else {
            return vec![self.say(Message::info(words::OPEN_A_PLAN))];
        }
        self.ask_task_name(task, String::new())
    }

    /// The name field, with `text` typed.
    fn ask_task_name(&mut self, task: TaskConfig, text: String) -> Vec<Effect> {
        let field = EntryField::new(words::NAME_LABEL, CompletionSource::None).with_text(&text);
        self.open_tasks(Dialog::edit(field), TasksWants::Name(Box::new(task)))
    }

    /// The name typed: plain, a space offered back as a hyphen, then the
    /// places.
    fn task_name_typed(&mut self, mut task: TaskConfig, text: &str) -> Vec<Effect> {
        let name = text.trim();
        if name.is_empty() {
            return vec![self.say(Message::info(words::NAME_LABEL))];
        }
        if name.contains(' ') {
            let hyphens = name.split_whitespace().collect::<Vec<_>>().join("-");
            let mut effects = self.close_top();
            effects.extend(self.ask_task_name(task, hyphens.clone()));
            effects.push(self.say(Message::info(words::hyphens(&hyphens))));
            return effects;
        }
        task.name = name.to_owned();
        let mut effects = self.close_top();
        let here = task.here.clone().unwrap_or_default();
        let mut these = ListRow::new(THESE, words::THESE_FOLDERS);
        these.details.push(spell_out(&here).into_owned());
        if let Some(there) = &task.there {
            these.details.push(spell_out(there).into_owned());
        }
        if task.kind == TaskKind::Rename {
            these.details.push("every file in it".to_owned());
        }
        let panels =
            ListRow::new(PANELS, words::THE_PANELS).with_details(["this panel and the other"]);
        let title = format!("Places for {}", title_of(&task.name));
        let mut list = ListModel::new(title).with_rows(vec![these, panels]);
        list.set_help("Enter saves the task with these places. Escape saves nothing.");
        effects.extend(self.open_tasks_list(list, TasksWants::Places(Box::new(task))));
        effects
    }

    /// The places chosen: the task is saved, never run.
    fn task_places_chosen(&mut self, mut task: TaskConfig, row: &str) -> Vec<Effect> {
        if row == PANELS {
            task.places = Some(TaskPlaces::Panels);
            task.here = None;
            task.there = None;
        }
        let mut effects = self.close_top();
        self.tasks_ask(TasksAsk::Save(Box::new(task)));
        effects.push(Effect::Redraw(Redraw::All));
        effects
    }

    /// New task: the task form, a synchronize of the panels' folders.
    fn new_task(&mut self, _command: &Command) -> Vec<Effect> {
        if !self.dialogs.is_empty() && self.top_tasks().is_none() {
            return vec![self.say(Message::status("Close this dialog first."))];
        }
        // Both panels' folders are written into the form.
        if let Some(refused) = self.panels_refusal() {
            return vec![self.say(refused)];
        }
        let mut effects = self.close_all();
        effects.extend(self.new_task_form());
        effects
    }

    /// Edit task: the task form over the focused task.
    fn edit_task(&mut self, _command: &Command) -> Vec<Effect> {
        self.with_focused_task(|app, row| app.edit_task_form(row.task))
    }

    /// The task's file opened in the editor.
    fn edit_task_file(&mut self, row: &TaskListRow) -> Vec<Effect> {
        let title = title_of(&row.name);
        match row.file.to_str().and_then(|p| Place::parse(p).ok()) {
            Some(file) => {
                let side = self.active;
                let spawn = self.spawn_for(side, SpawnKind::Editor(file));
                self.request(Request::Spawn(Box::new(spawn)));
                vec![self.say(Message::info(format!("Editing {title}")))]
            }
            None => {
                let line = format!("The task file is {}", row.file.display());
                vec![self.say(Message::info(line))]
            }
        }
    }

    /// Remove: the task's file to the trash, through the ordinary plan
    /// and question, so it can be undone; its runs stay.
    fn remove_task(&mut self, row: &TaskListRow) -> Vec<Effect> {
        let Some(file) = row.file.to_str().and_then(|p| Place::parse(p).ok()) else {
            let line = format!("The task file is {}", row.file.display());
            return vec![self.say(Message::info(line))];
        };
        let job = self.next_job_id();
        let request = JobRequest::new(job, JobKind::Trash, vec![file]);
        let side = self.active;
        self.plan_job(side, request, None, Then::Report, true)
    }

    /// Why a command that uses both panels' folders is refused: one of
    /// them is hidden under a list, this panel's said first.
    fn panels_refusal(&self) -> Option<Message> {
        self.this_list_refusal()
            .or_else(|| self.other_list_refusal())
    }

    /// Why a task cannot be planned now: its places are the panels and a
    /// list hides one of them. A task with written folders runs.
    fn task_list_refusal(&self, row: &TaskListRow) -> Option<Message> {
        (row.task.places == Some(TaskPlaces::Panels))
            .then(|| self.panels_refusal())
            .flatten()
    }

    /// The refusal for the focused task, said with its list left open.
    fn focused_task_refused(&mut self) -> Option<Vec<Effect>> {
        let refused = self.task_list_refusal(&self.focused_task()?)?;
        Some(vec![self.say(refused)])
    }

    /// Run task: the plan, then its question under it.
    fn run_task(&mut self, _command: &Command) -> Vec<Effect> {
        if let Some(refused) = self.focused_task_refused() {
            return refused;
        }
        self.with_focused_task(|app, row| app.plan_saved_task(&row.name, PlanFor::Run))
    }

    /// Dry run: the plan's rows, then "Nothing was changed.".
    fn dry_run_task(&mut self, _command: &Command) -> Vec<Effect> {
        if let Some(refused) = self.focused_task_refused() {
            return refused;
        }
        self.with_focused_task(|app, row| app.plan_saved_task(&row.name, PlanFor::DryRun))
    }

    /// Asks the runtime for a task's plan, over the panels' folders when
    /// the task uses them.
    fn plan_saved_task(&mut self, name: &str, purpose: PlanFor) -> Vec<Effect> {
        let job = self.next_job_id();
        let here = self.panel(self.active).place().clone();
        let there = self.panel(self.active.other()).place().clone();
        // The planning is on the Jobs line, so the owner hears it is
        // working and Cancel stops it (the runtime registers its control).
        let line = words::planning(&title_of(name));
        let now = self.now();
        self.jobs.begin(job, JobKind::Compare, line.clone(), now);
        self.tasks_ask(TasksAsk::Plan {
            job,
            name: name.to_owned(),
            panels: (here, there),
            purpose,
            clock: self.tasks_clock(),
            types: SharedTypes(Arc::clone(&self.types)),
        });
        vec![
            Effect::Redraw(Redraw::JobsLine),
            self.say(Message::status(line)),
        ]
    }

    /// A plan came back: the dry run's listing, or the run's question
    /// under the same listing (ruling R22).
    fn task_planned(
        &mut self,
        purpose: PlanFor,
        result: Result<HeldPlan, String>,
        asked: Option<String>,
    ) -> Vec<Effect> {
        let plan = match result {
            Ok(plan) => plan,
            Err(line) => return vec![self.say(Message::info(line))],
        };
        let title = plan.0.task.title();
        let listing = plan_listing(&plan.0);
        match purpose {
            PlanFor::DryRun => {
                let mut lines = listing;
                lines.push(diroxide_ops::tasks::words::NOTHING_CHANGED.to_owned());
                let title = plan.0.dry_run_heading();
                self.open_dialog(Dialog::Read { title, lines }, Purpose::Read)
            }
            PlanFor::Run => {
                if plan.0.changes == 0 && asked.is_none() {
                    let line = format!("Task {title}: nothing to do");
                    return vec![self.say(Message::info(line))];
                }
                let mut shown = vec![plan.0.dry_run_heading()];
                shown.extend(listing);
                let (text, wants) = match asked {
                    Some(text) => (text, TasksWants::Approve(plan)),
                    None => (words::run_question(&title), TasksWants::Run(plan)),
                };
                self.open_tasks(
                    Dialog::Confirm {
                        question: question(&text),
                        listing: shown,
                        on_yes: Command::new(ids::YES),
                    },
                    wants,
                )
            }
        }
    }

    /// Yes: exactly the plan shown runs as one job; an approval is noted
    /// first only after a yes to an approval question.
    fn task_run_yes(&mut self, plan: HeldPlan, approve: bool) -> Vec<Effect> {
        let job = plan.0.request.id;
        let kind = plan.0.request.kind;
        let line = format!("Task {} started", plan.0.task.title());
        let now = self.now();
        self.jobs.begin(job, kind, line.clone(), now);
        self.tasks_ask(TasksAsk::Run {
            plan,
            approve,
            clock: self.tasks_clock(),
            keep: self.tasks_keep(),
        });
        vec![
            Effect::Redraw(Redraw::JobsLine),
            self.say(Message::info(line)),
        ]
    }

    /// Task runs: the run ledger, newest first.
    fn task_runs(&mut self, _command: &Command) -> Vec<Effect> {
        self.with_focused_task(|app, row| app.ask_task_runs(&row.name))
    }

    /// Asks the runtime for a task's runs.
    fn ask_task_runs(&mut self, name: &str) -> Vec<Effect> {
        self.tasks_ask(TasksAsk::Runs {
            name: name.to_owned(),
            clock: self.tasks_clock(),
            keep: self.tasks_keep(),
        });
        Vec::new()
    }

    /// Schedule line: the lines to read and copy, never registered.
    fn task_schedule_line(&mut self, _command: &Command) -> Vec<Effect> {
        self.with_focused_task(|app, row| {
            app.tasks_ask(TasksAsk::Schedule { name: row.name });
            Vec::new()
        })
    }

    /// At the app's start (called from `App::start`, ruling R23): asks the
    /// runtime for unattended refusals not yet said, so each is said once.
    /// A headless command asks nothing.
    pub(super) fn tasks_start(&mut self) {
        if !self.headless {
            self.tasks_ask(TasksAsk::StartRefusals);
        }
    }

    /// The purpose's name of one of these dialogs, for the window's test
    /// of every purpose.
    pub(super) fn tasks_purpose(wants: &TasksWants) -> &'static str {
        wants.purpose()
    }

    /// Enter or a typed answer in one of these dialogs.
    pub(super) fn tasks_accept(
        &mut self,
        wants: TasksWants,
        row: Option<String>,
        text: &str,
    ) -> Vec<Effect> {
        match wants {
            TasksWants::Name(task) => self.task_name_typed(*task, text),
            TasksWants::ScriptName { from, form, folder } => {
                self.script_name_typed(from, form, folder, text)
            }
            TasksWants::List(rows) => {
                let Some(row) = row else {
                    return Vec::new();
                };
                match rows.into_iter().find(|task| task.name == row) {
                    Some(task) => self.task_actions_list(task),
                    None => Vec::new(),
                }
            }
            TasksWants::Actions(task) => match row {
                Some(row) => self.saved_task_action(*task, &row),
                None => Vec::new(),
            },
            TasksWants::Places(task) => match row {
                Some(row) => self.task_places_chosen(*task, &row),
                None => Vec::new(),
            },
            TasksWants::ScriptForms { from, folder } => match row {
                Some(row) => self.script_form_chosen(from, folder, &row),
                None => Vec::new(),
            },
            TasksWants::Form(state) => match row {
                Some(row) => self.task_form_row(*state, &row),
                None => Vec::new(),
            },
            TasksWants::FormChoice(state, field) => match row {
                Some(row) => self.task_form_choice(*state, field, &row),
                None => Vec::new(),
            },
            TasksWants::FormText(state, field) => self.task_form_text(*state, field, text),
            TasksWants::Approve(_) | TasksWants::Run(_) => Vec::new(),
        }
    }

    /// Yes to one of these questions (Run, the approval).
    pub(super) fn tasks_yes(&mut self, wants: TasksWants) -> Vec<Effect> {
        match wants {
            TasksWants::Approve(plan) => self.task_run_yes(plan, true),
            TasksWants::Run(plan) => self.task_run_yes(plan, false),
            _ => Vec::new(),
        }
    }

    /// Escape on one of these dialogs, after it closed.
    pub(super) fn tasks_escape(&mut self, wants: TasksWants) -> Vec<Effect> {
        match wants {
            TasksWants::Approve(_) | TasksWants::Run(_) => {
                vec![self.say(Message::info(words::NOTHING_RUN))]
            }
            TasksWants::Name(_) | TasksWants::Places(_) | TasksWants::Form(_) => {
                vec![self.say(Message::info("No task was saved."))]
            }
            // Escape on a row's word or text keeps the row as it was.
            TasksWants::FormChoice(state, field) | TasksWants::FormText(state, field) => {
                self.open_task_form(*state, Some(field))
            }
            TasksWants::ScriptForms { .. } | TasksWants::ScriptName { .. } => {
                vec![self.say(Message::info("No script was saved."))]
            }
            _ => Vec::new(),
        }
    }

    /// A run ended without its job's report: the job leaves the Jobs line.
    fn task_job_ended(&mut self, job: diroxide_core::JobId, kind: JobKind, line: &str) {
        self.jobs.finished(FinishedJob {
            job,
            kind,
            summary: line.to_owned(),
            ..FinishedJob::default()
        });
    }

    /// What the runtime answered a [`crate::tasks_ui::TasksAsk`].
    pub(super) fn tasks_note(&mut self, note: TasksNote) -> Vec<Effect> {
        match note {
            TasksNote::Listed {
                rows,
                problems,
                folder,
                warnings,
            } => self.tasks_listed(rows, &problems, &folder, warnings),
            TasksNote::Refusals {
                lines,
                more,
                warnings,
            } => {
                let mut effects: Vec<Effect> = lines
                    .into_iter()
                    .chain((more > 0).then(|| words::more_refusals(more)))
                    .map(|line| self.say(Message::warning(line)))
                    .collect();
                effects.extend(
                    warnings
                        .into_iter()
                        .map(|line| self.say(Message::warning(line))),
                );
                effects
            }
            TasksNote::Planned {
                job,
                purpose,
                result,
                question,
            } => {
                // The planning leaves the Jobs line; a run takes the same
                // job again only after the owner's yes.
                self.jobs.finish(job);
                let mut effects = vec![Effect::Redraw(Redraw::JobsLine)];
                effects.extend(self.task_planned(purpose, result, question));
                effects
            }
            TasksNote::Ran {
                run,
                reported,
                job,
                kind,
            } => {
                let title = title_of(&run.task);
                let mut effects = vec![Effect::Redraw(Redraw::JobsLine)];
                let line = if reported {
                    words::finished(&title, run.done, run.failed)
                } else {
                    self.task_job_ended(job, kind, &run.said);
                    run.said.clone()
                };
                effects.push(self.say(Message::info(line)));
                for warning in &run.warnings {
                    effects.push(self.say(Message::warning(warning.clone())));
                }
                self.tasks_ask(TasksAsk::Ran(run));
                effects
            }
            TasksNote::NotRun { job, kind, line } => {
                self.task_job_ended(job, kind, &line);
                vec![
                    Effect::Redraw(Redraw::JobsLine),
                    self.say(Message::info(line)),
                ]
            }
            TasksNote::Runs { name, result } => {
                let title = title_of(&name);
                match result {
                    Err(line) => vec![self.say(Message::info(line))],
                    Ok(lines) if lines.is_empty() => {
                        vec![self.say(Message::info(words::no_runs(&title)))]
                    }
                    Ok(lines) => {
                        let title = words::runs_title(&title, lines.len());
                        self.open_dialog(Dialog::Read { title, lines }, Purpose::Read)
                    }
                }
            }
            TasksNote::Schedule { result, .. } => match result {
                Err(line) => vec![self.say(Message::info(line))],
                Ok(schedule) => {
                    let windows = cfg!(windows);
                    let parts = if windows {
                        [&schedule.task_scheduler, &schedule.cron, &schedule.systemd]
                    } else {
                        [&schedule.cron, &schedule.systemd, &schedule.task_scheduler]
                    };
                    let mut lines: Vec<String> = parts
                        .into_iter()
                        .flat_map(|part| part.lines().map(str::to_owned).collect::<Vec<_>>())
                        .collect();
                    lines.push(words::NOTHING_SCHEDULED.to_owned());
                    let title = words::schedule_title(windows).to_owned();
                    self.open_dialog(Dialog::Read { title, lines }, Purpose::Read)
                }
            },
            TasksNote::Saved { name, result } => match result {
                Ok(saved) => {
                    let mut effects = vec![self.say(Message::info(words::saved(&title_of(&name))))];
                    if let Some(note) = saved.note {
                        effects.push(self.say(Message::info(note)));
                    }
                    effects
                }
                Err(line) => vec![self.say(Message::error(line))],
            },
            TasksNote::ScriptSaved(result) => match result {
                Ok(lines) => lines
                    .into_iter()
                    .map(|line| self.say(Message::info(line)))
                    .collect(),
                Err(lines) => lines
                    .into_iter()
                    .map(|line| self.say(Message::error(line)))
                    .collect(),
            },
        }
    }
}

mod form;
#[cfg(test)]
mod tests;
