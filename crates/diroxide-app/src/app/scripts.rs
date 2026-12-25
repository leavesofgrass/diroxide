//! Save as script in the app (alpha 6, lane KA): from the Tasks list's
//! focused task, the open synchronize plan or the open batch rename's
//! plan, the form list ("A diro
//! command line", "A shell script, for sh and bash", "A PowerShell
//! script"), the setting's form first, then a file name that says the
//! folder, then "Script saved: photos.sh, 14 steps" and the folder, over
//! the engine half in `diroxide_ops::script_out` (lane SW).
//!
//! The script is written by the runtime into the active panel's folder
//! of this computer, as a new file only (ruling R24): a name that exists
//! is refused, and so is any place that is not a folder of this computer.
//! A writer's refusal is said whole, its first line first, and a refused
//! form never falls back to another (rulings R10, R11, R20). Nothing a
//! script holds is ever run by diroxide.

use std::sync::Arc;

use diroxide_config::settings::ScriptFormSetting;
use diroxide_core::{Command, Effect, ListModel, ListRow, Message, Place, PlaceKind};
use diroxide_ops::script_out::{ScriptForm, default_file_name};

use super::tasks::TasksWants;
use super::{App, Purpose};
use crate::commands::ids;
use crate::dialog::Dialog;
use crate::entry::{CompletionSource, EntryField};
use crate::panel::place_leaf;
use crate::request::SharedClock;
use crate::tasks_ui::words;
use crate::tasks_ui::{ScriptFrom, TasksAsk};

/// A form's row id.
fn form_id(form: ScriptForm) -> &'static str {
    match form {
        ScriptForm::Diro => "diro",
        ScriptForm::Posix => "posix",
        _ => "powershell",
    }
}

/// The form of a row id.
fn form_of(id: &str) -> Option<ScriptForm> {
    ScriptForm::ALL
        .into_iter()
        .find(|form| form_id(*form) == id)
}

/// The form the setting offers first.
fn first_form(setting: ScriptFormSetting) -> ScriptForm {
    match setting {
        ScriptFormSetting::Diro => ScriptForm::Diro,
        ScriptFormSetting::Posix => ScriptForm::Posix,
        _ => ScriptForm::PowerShell,
    }
}

impl App {
    /// Save as script; `None` for any other command.
    pub(super) fn scripts_dispatch(&mut self, command: &Command) -> Option<Vec<Effect>> {
        (command.id == ids::SCRIPT_SAVE).then(|| self.save_as_script(command))
    }

    /// Save as script: the focused task, else the open synchronize plan.
    fn save_as_script(&mut self, _command: &Command) -> Vec<Effect> {
        let from = if let Some(row) = self.focused_task() {
            ScriptFrom::Task(row.name)
        } else if let Some(plan) = self.open_sync_plan() {
            ScriptFrom::Sync(Box::new(plan.clone()))
        } else if let Some(plan) = self.open_rename_plan() {
            ScriptFrom::Rename(Box::new(plan))
        } else {
            return vec![self.say(Message::info(words::OPEN_A_SCRIPT_PLAN))];
        };
        // The file would land in the folder hidden under the list.
        if let Some(refused) = self.this_list_refusal() {
            return vec![self.say(refused)];
        }
        let mut effects = if matches!(from, ScriptFrom::Task(_)) {
            self.close_all()
        } else {
            Vec::new()
        };
        effects.extend(self.script_forms(from));
        effects
    }

    /// The forms, the setting's first; refused at once when the active
    /// panel is not a folder of this computer.
    pub(super) fn script_forms(&mut self, from: ScriptFrom) -> Vec<Effect> {
        let folder = self.panel(self.active).place().clone();
        if folder.kind() != PlaceKind::Local {
            return vec![self.say(Message::info(words::SCRIPT_NOT_HERE))];
        }
        let first = first_form(self.settings.scripts.form);
        let mut forms = vec![first];
        forms.extend(ScriptForm::ALL.into_iter().filter(|form| *form != first));
        let rows: Vec<ListRow> = forms
            .into_iter()
            .map(|form| ListRow::new(form_id(form), form.words()))
            .collect();
        let mut list = ListModel::new("Save as script: choose a form").with_rows(rows);
        list.set_help("Enter chooses the form, then the file name. Escape saves nothing.");
        self.open_dialog(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::ACCEPT),
            },
            Purpose::Organize(Box::new(super::organize::Wants::Tasks(
                TasksWants::ScriptForms { from, folder },
            ))),
        )
    }

    /// A form chosen: the file name, its default the form's, the folder in
    /// the label.
    pub(super) fn script_form_chosen(
        &mut self,
        from: ScriptFrom,
        folder: Place,
        row: &str,
    ) -> Vec<Effect> {
        let Some(form) = form_of(row) else {
            return Vec::new();
        };
        let mut effects = self.close_top();
        let label = words::script_name_label(&place_leaf(&folder));
        let field =
            EntryField::new(label, CompletionSource::None).with_text(default_file_name(form));
        effects.extend(self.open_dialog(
            Dialog::edit(field),
            Purpose::Organize(Box::new(super::organize::Wants::Tasks(
                TasksWants::ScriptName { from, form, folder },
            ))),
        ));
        effects
    }

    /// The file name typed: the runtime writes the script; the plain-name
    /// check is the writer's own.
    pub(super) fn script_name_typed(
        &mut self,
        from: ScriptFrom,
        form: ScriptForm,
        folder: Place,
        text: &str,
    ) -> Vec<Effect> {
        let file_name = text.trim();
        let file_name = if file_name.is_empty() {
            default_file_name(form)
        } else {
            file_name
        }
        .to_owned();
        let effects = self.close_top();
        self.request(crate::request::Request::Tasks(Box::new(TasksAsk::Script {
            from,
            form,
            file_name,
            folder,
            clock: SharedClock(Arc::clone(&self.clock)),
        })));
        effects
    }
}
