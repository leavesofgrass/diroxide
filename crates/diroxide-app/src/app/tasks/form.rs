//! The task form (lane KA, the plan's commit 40): one form for every
//! kind, a watched folder's among them, as rows that say their field and
//! then its value in words ("Kind: synchronize", "Filter: none"). Enter on
//! a row changes it: a word from a list, or text typed. "Save task" writes
//! the task's file through `save_task`, which keeps the owner's comments
//! and never renames a task; saving never runs it.
//!
//! A new task (`tasks.new`) starts as a synchronize of the two panels'
//! folders; Edit task (`tasks.edit`) opens the focused task as it is
//! written. A rename's own rules are edited in its file, the form says
//! how many there are.

use diroxide_config::tasks::{OnQuestion, TaskPlaces, TaskSyncMode};
use diroxide_config::{TaskConfig, TaskKind, TriggerKind};
use diroxide_core::names::spell_out;
use diroxide_core::{Effect, ListModel, ListRow, Message};

use super::{TasksWants, mode_words, rule_count};
use crate::app::App;
use crate::dialog::Dialog;
use crate::entry::{CompletionSource, EntryField};
use crate::tasks_ui::TasksAsk;
use crate::tasks_ui::words::title_of;

/// A row of the form.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Field {
    /// The task's name, its file's stem; typed for a new task only.
    Name,
    /// What it does, in one sentence.
    About,
    /// What kind of task it is.
    Kind,
    /// Where the places come from: written, or the panels.
    Places,
    /// The place a task works in, a synchronize's first side.
    Here,
    /// A synchronize's other side.
    There,
    /// A synchronize's mode.
    Mode,
    /// A rename's saved preset.
    Preset,
    /// The filter a rename's or trash's files pass, or a watched folder's.
    Filter,
    /// A watched folder's folder, which holds `in`.
    Home,
    /// A watched folder's name patterns, comma separated.
    Match,
    /// A convert task's recipe.
    Recipe,
    /// A move or copy task's folder.
    To,
    /// A script task's script command.
    Script,
    /// A plugin task's command.
    Plugin,
    /// Saves the task.
    Save,
}

impl Field {
    /// The field's row id.
    fn id(self) -> &'static str {
        match self {
            Field::Name => "name",
            Field::About => "about",
            Field::Kind => "kind",
            Field::Places => "places",
            Field::Here => "here",
            Field::There => "there",
            Field::Mode => "mode",
            Field::Preset => "preset",
            Field::Filter => "filter",
            Field::Home => "home",
            Field::Match => "match",
            Field::Recipe => "recipe",
            Field::To => "to",
            Field::Script => "script",
            Field::Plugin => "plugin",
            Field::Save => "save",
        }
    }

    /// The field's name, said first on its row.
    fn label(self) -> &'static str {
        match self {
            Field::Name => "Name",
            Field::About => "About",
            Field::Kind => "Kind",
            Field::Places => "Places",
            Field::Here => "Here",
            Field::There => "There",
            Field::Mode => "Mode",
            Field::Preset => "Preset",
            Field::Filter => "Filter",
            Field::Home => "Folder",
            Field::Match => "Names",
            Field::Recipe => "Recipe",
            Field::To => "To",
            Field::Script => "Script",
            Field::Plugin => "Plugin",
            Field::Save => "Save task",
        }
    }

    /// Every field, in the form's order.
    const ALL: [Field; 16] = [
        Field::Name,
        Field::About,
        Field::Kind,
        Field::Places,
        Field::Here,
        Field::There,
        Field::Mode,
        Field::Preset,
        Field::Filter,
        Field::Home,
        Field::Match,
        Field::Recipe,
        Field::To,
        Field::Script,
        Field::Plugin,
        Field::Save,
    ];

    fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|field| field.id() == id)
    }
}

/// The form's task, and the task as read when it edits one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct FormState {
    /// The task as the form has it now.
    pub(in crate::app) task: TaskConfig,
    /// The task as read, for an edit; `None` for a new task.
    pub(in crate::app) was: Option<TaskConfig>,
}

/// The kinds, in the list's order, each with its word.
const KINDS: [(TaskKind, &str); 9] = [
    (TaskKind::Synchronize, "synchronize"),
    (TaskKind::Rename, "rename"),
    (TaskKind::Trash, "trash"),
    (TaskKind::Convert, "convert, a watched folder"),
    (TaskKind::Move, "move, a watched folder"),
    (TaskKind::Copy, "copy, a watched folder"),
    (TaskKind::Script, "script, a watched folder"),
    (TaskKind::Plugin, "plugin, a watched folder"),
    (TaskKind::Tell, "tell, a watched folder"),
];

/// The modes, in the list's order.
const MODES: [TaskSyncMode; 5] = [
    TaskSyncMode::UpdateThere,
    TaskSyncMode::UpdateHere,
    TaskSyncMode::BothWays,
    TaskSyncMode::MirrorThere,
    TaskSyncMode::MirrorHere,
];

/// A kind's word: "synchronize".
fn kind_word(kind: TaskKind) -> &'static str {
    KINDS
        .iter()
        .find(|(k, _)| *k == kind)
        .map_or("synchronize", |(_, word)| word)
}

/// A text value said, or "none".
fn value(text: Option<&str>) -> String {
    match text {
        Some(text) if !text.trim().is_empty() => spell_out(text).into_owned(),
        _ => "none".to_owned(),
    }
}

/// The fields this kind of task uses, in order.
fn fields(task: &TaskConfig) -> Vec<Field> {
    let panels = task.places == Some(TaskPlaces::Panels);
    let mut out = vec![Field::Name, Field::About, Field::Kind];
    match task.kind {
        TaskKind::Synchronize => {
            out.push(Field::Places);
            if !panels {
                out.extend([Field::Here, Field::There]);
            }
            out.push(Field::Mode);
        }
        TaskKind::Rename => {
            out.push(Field::Places);
            if !panels {
                out.push(Field::Here);
            }
            out.extend([Field::Preset, Field::Filter]);
        }
        TaskKind::Trash => {
            out.push(Field::Places);
            if !panels {
                out.push(Field::Here);
            }
            out.push(Field::Filter);
        }
        kind => {
            out.extend([Field::Home, Field::Match, Field::Filter]);
            out.push(match kind {
                TaskKind::Convert => Field::Recipe,
                TaskKind::Move | TaskKind::Copy => Field::To,
                TaskKind::Script => Field::Script,
                _ => Field::Plugin,
            });
            if kind == TaskKind::Tell {
                out.pop();
            }
        }
    }
    out.push(Field::Save);
    out
}

/// What a field holds, in words.
fn field_value(task: &TaskConfig, field: Field) -> String {
    match field {
        Field::Name => value(Some(&task.name)),
        Field::About => value(Some(&task.about)),
        Field::Kind => kind_word(task.kind).to_owned(),
        Field::Places => if task.places == Some(TaskPlaces::Panels) {
            "the panels"
        } else {
            "these folders"
        }
        .to_owned(),
        Field::Here => value(task.here.as_deref()),
        Field::There => value(task.there.as_deref()),
        Field::Mode => mode_words(task.mode.unwrap_or_default()).to_owned(),
        Field::Preset => match (&task.preset, &task.rename) {
            (Some(preset), _) => preset.clone(),
            (None, Some(recipe)) => format!("none, {} in the file", rule_words(recipe)),
            (None, None) => "none".to_owned(),
        },
        Field::Filter => {
            if task.kind.runs_per_file() {
                value(task.trigger.filter.as_deref())
            } else {
                value(task.filter.as_deref())
            }
        }
        Field::Home => value(Some(&task.trigger.home)),
        Field::Match => value(Some(&task.trigger.matches.join(", "))),
        Field::Recipe => value(task.recipe.as_deref()),
        Field::To => value(task.to.as_deref()),
        Field::Script => value(task.script.as_deref()),
        Field::Plugin => value(task.plugin.as_deref()),
        Field::Save => String::new(),
    }
}

/// "2 rules".
fn rule_words(recipe: &diroxide_config::tasks::RenameRecipe) -> String {
    crate::tasks_ui::words::rules(rule_count(recipe))
}

/// A row of the form: "Kind: synchronize" (meaning first, the field's
/// name then its value).
pub(in crate::app) fn form_row(task: &TaskConfig, field: Field) -> String {
    match field {
        Field::Save => field.label().to_owned(),
        _ => format!("{}: {}", field.label(), field_value(task, field)),
    }
}

/// The form's title: "New task" or "Edit task Photos to nas".
fn form_title(state: &FormState) -> String {
    match &state.was {
        None => "New task".to_owned(),
        Some(was) => format!("Edit task {}", title_of(&was.name)),
    }
}

/// The text a typed field starts with.
fn field_text(task: &TaskConfig, field: Field) -> String {
    match field {
        Field::Name => task.name.clone(),
        Field::About => task.about.clone(),
        Field::Here => task.here.clone().unwrap_or_default(),
        Field::There => task.there.clone().unwrap_or_default(),
        Field::Preset => task.preset.clone().unwrap_or_default(),
        Field::Filter if task.kind.runs_per_file() => {
            task.trigger.filter.clone().unwrap_or_default()
        }
        Field::Filter => task.filter.clone().unwrap_or_default(),
        Field::Home => task.trigger.home.clone(),
        Field::Match => task.trigger.matches.join(", "),
        Field::Recipe => task.recipe.clone().unwrap_or_default(),
        Field::To => task.to.clone().unwrap_or_default(),
        Field::Script => task.script.clone().unwrap_or_default(),
        Field::Plugin => task.plugin.clone().unwrap_or_default(),
        _ => String::new(),
    }
}

/// `Some(text)` for a value typed, `None` for an empty one.
fn some(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// The kind set, with the trigger and the question rule a kind needs.
fn set_kind(task: &mut TaskConfig, kind: TaskKind) {
    task.kind = kind;
    if kind.runs_per_file() {
        task.trigger.kind = TriggerKind::Folder;
        task.on_question = None;
        task.places = None;
        task.mode = None;
        task.there = None;
    } else {
        task.trigger.kind = TriggerKind::Manual;
        task.on_question = Some(OnQuestion::Stop);
        if kind == TaskKind::Synchronize && task.mode.is_none() {
            task.mode = Some(TaskSyncMode::UpdateThere);
        }
        if kind != TaskKind::Synchronize {
            task.mode = None;
            task.there = None;
        }
    }
}

impl App {
    /// The form over this state, its focus on `focus` when given.
    pub(in crate::app) fn open_task_form(
        &mut self,
        state: FormState,
        focus: Option<Field>,
    ) -> Vec<Effect> {
        let rows: Vec<ListRow> = fields(&state.task)
            .into_iter()
            .map(|field| {
                let row = ListRow::new(field.id(), form_row(&state.task, field));
                match field {
                    Field::Name if state.was.is_some() => {
                        let mut row = row.with_details(["an edit never renames a task"]);
                        row.enabled = false;
                        row
                    }
                    Field::Save => row.with_details(["writes the task file; runs nothing"]),
                    _ => row,
                }
            })
            .collect();
        let mut list = ListModel::new(form_title(&state)).with_rows(rows);
        list.set_help("Enter changes a row. Save task writes the file. Escape saves nothing.");
        if let Some(focus) = focus {
            list.focus_id(focus.id());
        }
        self.open_tasks_list(list, TasksWants::Form(Box::new(state)))
    }

    /// New task: the form, a synchronize of the two panels' folders.
    pub(in crate::app) fn new_task_form(&mut self) -> Vec<Effect> {
        let mut task = TaskConfig::default();
        set_kind(&mut task, TaskKind::Synchronize);
        task.here = Some(self.panel(self.active).place().to_string());
        task.there = Some(self.panel(self.active.other()).place().to_string());
        self.open_task_form(FormState { task, was: None }, None)
    }

    /// Edit task: the form over the task as written.
    pub(in crate::app) fn edit_task_form(&mut self, task: TaskConfig) -> Vec<Effect> {
        let state = FormState {
            task: task.clone(),
            was: Some(task),
        };
        self.open_task_form(state, None)
    }

    /// Enter on a row of the form.
    pub(in crate::app) fn task_form_row(&mut self, state: FormState, row: &str) -> Vec<Effect> {
        let Some(field) = Field::of(row) else {
            return Vec::new();
        };
        match field {
            Field::Save => {
                let mut effects = self.close_all();
                self.request(crate::request::Request::Tasks(Box::new(
                    TasksAsk::SaveForm {
                        task: Box::new(state.task),
                        was: state.was.map(Box::new),
                    },
                )));
                effects.push(Effect::Redraw(diroxide_core::Redraw::All));
                effects
            }
            Field::Name if state.was.is_some() => Vec::new(),
            Field::Kind | Field::Mode | Field::Places => {
                let rows: Vec<ListRow> = match field {
                    Field::Kind => KINDS
                        .iter()
                        .map(|(kind, word)| ListRow::new(format!("k:{kind:?}"), *word))
                        .collect(),
                    Field::Mode => MODES
                        .iter()
                        .map(|mode| ListRow::new(format!("m:{mode:?}"), mode_words(*mode)))
                        .collect(),
                    _ => vec![
                        ListRow::new("p:these", crate::tasks_ui::words::THESE_FOLDERS),
                        ListRow::new("p:panels", crate::tasks_ui::words::THE_PANELS),
                    ],
                };
                let mut list =
                    ListModel::new(format!("{} for this task", field.label())).with_rows(rows);
                list.set_help("Enter chooses. Escape keeps it as it was.");
                let mut effects = self.close_top();
                effects.extend(
                    self.open_tasks_list(list, TasksWants::FormChoice(Box::new(state), field)),
                );
                effects
            }
            _ => {
                let label = format!("{} for this task", field.label());
                let text = field_text(&state.task, field);
                let entry = EntryField::new(label, CompletionSource::None).with_text(text);
                let mut effects = self.close_top();
                effects.extend(self.open_tasks(
                    Dialog::edit(entry),
                    TasksWants::FormText(Box::new(state), field),
                ));
                effects
            }
        }
    }

    /// A word chosen for a field: the form again, on that row.
    pub(in crate::app) fn task_form_choice(
        &mut self,
        mut state: FormState,
        field: Field,
        row: &str,
    ) -> Vec<Effect> {
        let task = &mut state.task;
        if let Some(kind) = row.strip_prefix("k:") {
            if let Some((kind, _)) = KINDS.iter().find(|(k, _)| format!("{k:?}") == kind) {
                set_kind(task, *kind);
            }
        } else if let Some(mode) = row.strip_prefix("m:") {
            task.mode = MODES.iter().find(|m| format!("{m:?}") == mode).copied();
        } else if row == "p:panels" {
            task.places = Some(TaskPlaces::Panels);
            task.here = None;
            task.there = None;
        } else if row == "p:these" {
            task.places = None;
        }
        let mut effects = self.close_top();
        effects.extend(self.open_task_form(state, Some(field)));
        effects
    }

    /// Text typed for a field: the form again, on that row. A space in a
    /// new task's name comes back as a hyphen.
    pub(in crate::app) fn task_form_text(
        &mut self,
        mut state: FormState,
        field: Field,
        text: &str,
    ) -> Vec<Effect> {
        let mut said = None;
        let task = &mut state.task;
        match field {
            Field::Name => {
                let name = text.split_whitespace().collect::<Vec<_>>().join("-");
                if name != text.trim() {
                    said = Some(crate::tasks_ui::words::hyphens(&name));
                }
                task.name = name;
            }
            Field::About => task.about = text.trim().to_owned(),
            Field::Here => task.here = some(text),
            Field::There => task.there = some(text),
            Field::Preset => task.preset = some(text),
            Field::Filter if task.kind.runs_per_file() => task.trigger.filter = some(text),
            Field::Filter => task.filter = some(text),
            Field::Home => task.trigger.home = text.trim().to_owned(),
            Field::Match => {
                task.trigger.matches = text
                    .split(',')
                    .map(str::trim)
                    .filter(|m| !m.is_empty())
                    .map(str::to_owned)
                    .collect();
            }
            Field::Recipe => task.recipe = some(text),
            Field::To => task.to = some(text),
            Field::Script => task.script = some(text),
            Field::Plugin => task.plugin = some(text),
            _ => {}
        }
        let mut effects = self.close_top();
        effects.extend(self.open_task_form(state, Some(field)));
        if let Some(line) = said {
            effects.push(self.say(Message::info(line)));
        }
        effects
    }
}
