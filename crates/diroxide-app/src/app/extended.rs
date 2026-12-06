//! The extended-attribute editor in the app (alpha 6, lane XA; the plan's
//! commits 49 to 51, rulings R28 to R32 and R37).
//!
//! - **Extended attributes** (File menu, `file.extended`) reads the
//!   focused entry's items on a worker, as a job Cancel stops, and lists
//!   them: "Streams of f1.txt: 2, 1 by the system" on Windows, "Extended
//!   attributes of f1.txt: 3" elsewhere. Each row puts the name first, so
//!   typing a letter finds it: "user.note, text, 12 bytes". The last row
//!   is "Add attribute". With several entries marked, the list is the
//!   focused entry's, and that is said first.
//! - **Enter on an item** shows its value in the editor's own list, never
//!   in the text or hex viewer (ruling R32): a text value as its row, bytes
//!   read only, the size first, then hex in lines of 8, at most the first
//!   4,096 bytes, then how many more. Under the value, the actions that
//!   may be done: "Edit value" and "Remove attribute".
//! - **Add attribute**, **Edit attribute value** and **Remove attribute**
//!   are also list commands, from the palette while the list or a value is
//!   open. A system item is never changed (question 149, ruling R30). A
//!   new name is checked before anything is written. Add never replaces.
//!   Only text is edited, in a field that shows the present value (R31).
//!   Remove asks first, starting on No. An item over the engine's cap is
//!   never changed, since Undo could not keep it.
//! - **Every change** is checked again on the worker, on a fresh listing,
//!   right before its plan is built; then it is one engine job
//!   (`JobKind::EditExtended`) with one undo (ruling R28). Its result
//!   words are said in place of the report's summary (R29), and an open
//!   list is read again.
//!
//! The door from the details view's row is lane VF's (`app/details.rs`).

use std::collections::HashMap;

use diroxide_core::{
    Command, CommandId, Effect, JobId, JobKind, ListModel, ListRow, Message, Place, Redraw,
};

use super::organize::Wants;
use super::{App, Purpose};
use crate::commands::ids;
use crate::dialog::{Dialog, with_default_no};
use crate::entry::{CompletionSource, EntryField};
use crate::extended_ui::{
    EXTENDED_MOST_BYTES, EXTENDED_NO_ENTRY, EXTENDED_NO_LIST, EXTENDED_SEVERAL, ExtendedAction,
    ExtendedAsk, ExtendedChange, ExtendedListing, ExtendedNote, ExtendedValue, already_there_line,
    done_line, entry_name, extended_hex_lines, extended_name_problem, extended_text,
    remove_question, start_line, system_line, too_large_line, value_too_large_line,
};
use crate::request::Request;

/// The row that adds an item, last in the list.
const ADD_ROW: &str = "add";
/// The row that edits the value, under it.
const EDIT_ROW: &str = "edit";
/// The row that removes the item, under its value.
const REMOVE_ROW: &str = "remove";
/// An item's row id starts with this, then its name.
const ITEM_ROW: &str = "item:";

/// Said when an action is asked for with the Add row focused. 31 cells.
const CHOOSE_ITEM: &str = "Choose an item first, then do it.";

/// What the editor keeps between a job's start and its end (ruling R37):
/// each job of this lane by its number, so its result words are said
/// even after the list was closed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct ExtendedState {
    jobs: HashMap<JobId, ExtendedPending>,
}

/// One job of the editor that has not ended.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ExtendedPending {
    /// A reading of an entry's items; `refresh` reads an open list again.
    Read { refresh: bool },
    /// A change, checked and then run.
    Change(ExtendedChange),
}

/// One entry's items as the editor shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ExtendedView {
    /// The entry.
    place: Place,
    /// Its items, as read.
    listing: ExtendedListing,
}

impl ExtendedView {
    fn file(&self) -> String {
        entry_name(&self.place)
    }
}

/// What a dialog of the extended-attribute editor is for, hosted under
/// `Wants::Extended`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ExtendedWants {
    /// The entry's items.
    Items(Box<ExtendedView>),
    /// One item's value, and what may be done with it.
    Value {
        /// The items, for the actions.
        view: Box<ExtendedView>,
        /// The item.
        name: String,
    },
    /// A new item's name.
    AddName(Box<ExtendedView>),
    /// A new item's value.
    AddValue {
        /// The items.
        view: Box<ExtendedView>,
        /// The new item's name, checked.
        name: String,
    },
    /// An item's new value, in a field that shows the present one.
    EditValue {
        /// The items.
        view: Box<ExtendedView>,
        /// The item.
        name: String,
    },
    /// The Remove question, No the default.
    Remove {
        /// The items.
        view: Box<ExtendedView>,
        /// The item.
        name: String,
    },
}

impl ExtendedWants {
    /// The purpose's name for the window's test of every purpose.
    pub(super) fn purpose(&self) -> &'static str {
        match self {
            ExtendedWants::Items(_) => "ExtendedItems",
            ExtendedWants::Value { .. } => "ExtendedValue",
            ExtendedWants::AddName(_) => "ExtendedAddName",
            ExtendedWants::AddValue { .. } => "ExtendedAddValue",
            ExtendedWants::EditValue { .. } => "ExtendedEditValue",
            ExtendedWants::Remove { .. } => "ExtendedRemove",
        }
    }
}

/// An extended-attribute command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    List,
    Add,
    Edit,
    Remove,
}

const ROUTES: [(CommandId, Do); 4] = [
    (ids::FILE_EXTENDED, Do::List),
    (ids::EXTENDED_ADD, Do::Add),
    (ids::EXTENDED_EDIT, Do::Edit),
    (ids::EXTENDED_REMOVE, Do::Remove),
];

fn route(id: &CommandId) -> Option<Do> {
    ROUTES
        .iter()
        .find(|(route, _)| route == id)
        .map(|(_, action)| *action)
}

/// The list of an entry's items, the Add row last.
fn extended_items_list(view: &ExtendedView) -> ListModel {
    let mut rows: Vec<ListRow> = view
        .listing
        .rows
        .iter()
        .map(|row| ListRow::new(format!("{ITEM_ROW}{}", row.item.name), row.line()))
        .collect();
    rows.push(ListRow::new(ADD_ROW, "Add attribute"));
    let mut list = ListModel::new(view.listing.title(&view.file())).with_rows(rows);
    list.set_help(
        "Enter on an item shows its value and what can be done with it; Add attribute makes a new one. Escape closes.",
    );
    list
}

/// One item's value and its actions (ruling R32): what forbids a change
/// first, the value as text or as hex, then "Edit value" and "Remove
/// attribute" where they may be done.
fn extended_value_list(view: &ExtendedView, name: &str) -> Option<ListModel> {
    let row = view.listing.row(name)?;
    let mut rows = Vec::new();
    if row.is_system() {
        rows.push(ListRow::new("why", system_line(name)));
    }
    match &row.value {
        ExtendedValue::Text(text) if text.is_empty() => {
            rows.push(ListRow::new("value", "Value: empty"));
        }
        ExtendedValue::Text(text) => rows.push(ListRow::new("value", format!("Value: {text}"))),
        ExtendedValue::Bytes(bytes) => rows.extend(
            extended_hex_lines(bytes)
                .into_iter()
                .enumerate()
                .map(|(n, line)| ListRow::new(format!("hex{n}"), line)),
        ),
        ExtendedValue::TooLarge => {
            rows.push(ListRow::new("why", too_large_line(row.item.size)));
        }
        ExtendedValue::Unreadable(why) => {
            rows.push(ListRow::new("why", format!("Cannot be read: {why}")));
        }
    }
    if row.edit_refusal().is_none() {
        rows.push(ListRow::new(EDIT_ROW, "Edit value"));
    }
    if row.change_refusal().is_none() {
        rows.push(ListRow::new(REMOVE_ROW, "Remove attribute"));
    }
    let mut list = ListModel::new(row.line()).with_rows(rows);
    list.set_help("Up and Down read the value; Enter on an action does it. Escape goes back.");
    Some(list)
}

impl App {
    /// The extended-attribute commands; `None` for any other.
    pub(super) fn extended_dispatch(&mut self, command: &Command) -> Option<Vec<Effect>> {
        let action = route(&command.id)?;
        Some(match action {
            Do::List => self.extended_list(command),
            Do::Add => self.extended_add(command),
            Do::Edit => self.extended_edit(command),
            Do::Remove => self.extended_remove(command),
        })
    }

    /// Extended attributes: the focused entry's items, read on a worker,
    /// then shown as a list.
    fn extended_list(&mut self, _command: &Command) -> Vec<Effect> {
        let side = self.active;
        let panel = self.panel(side);
        let Some(place) = panel.focused_place() else {
            return vec![self.say(Message::status(EXTENDED_NO_ENTRY))];
        };
        let focused = place.name().unwrap_or_default().to_owned();
        let marked = panel.list().selected_ids();
        let several = marked.len() > 1 || (marked.len() == 1 && marked[0] != focused);
        let mut effects = Vec::new();
        if several {
            effects.push(self.say(Message::info(EXTENDED_SEVERAL)));
        }
        effects.extend(self.extended_read(place, false));
        effects
    }

    /// Starts reading an entry's items, as a job Cancel stops.
    fn extended_read(&mut self, place: Place, refresh: bool) -> Vec<Effect> {
        let line = format!("Reading attributes of {}", entry_name(&place));
        let job = self.next_job_id();
        let now = self.now();
        self.jobs
            .begin(job, JobKind::EditExtended, line.clone(), now);
        self.extended
            .jobs
            .insert(job, ExtendedPending::Read { refresh });
        self.request(Request::Extended(Box::new(ExtendedAsk::List {
            job,
            place,
        })));
        let mut effects = vec![Effect::Redraw(Redraw::JobsLine)];
        if !refresh {
            effects.push(self.say(Message::status(line)));
        }
        effects
    }

    /// The editor's view on top, and the item it is on: the focused row
    /// of the items list, or the value shown.
    fn extended_top(&self) -> Option<(ExtendedView, Option<String>)> {
        let wants = match self.opens.last().map(|open| &open.purpose) {
            Some(Purpose::Organize(wants)) => match wants.as_ref() {
                Wants::Extended(wants) => wants.clone(),
                _ => return None,
            },
            _ => return None,
        };
        match wants {
            ExtendedWants::Items(view) => {
                let name = self
                    .top_row_id()
                    .and_then(|id| id.strip_prefix(ITEM_ROW).map(str::to_owned));
                Some((*view, name))
            }
            ExtendedWants::Value { view, name } => Some((*view, Some(name))),
            _ => None,
        }
    }

    /// Add attribute: a name, then a value.
    fn extended_add(&mut self, _command: &Command) -> Vec<Effect> {
        match self.extended_top() {
            Some((view, _)) => self.extended_ask_name(view),
            None => vec![self.say(Message::status(EXTENDED_NO_LIST))],
        }
    }

    /// Edit attribute value: the focused item's value.
    fn extended_edit(&mut self, _command: &Command) -> Vec<Effect> {
        match self.extended_top() {
            Some((view, Some(name))) => self.extended_ask_value(view, name),
            Some((_, None)) => vec![self.say(Message::status(CHOOSE_ITEM))],
            None => vec![self.say(Message::status(EXTENDED_NO_LIST))],
        }
    }

    /// Remove attribute: after its question, No the default.
    fn extended_remove(&mut self, _command: &Command) -> Vec<Effect> {
        match self.extended_top() {
            Some((view, Some(name))) => self.extended_ask_remove(view, name),
            Some((_, None)) => vec![self.say(Message::status(CHOOSE_ITEM))],
            None => vec![self.say(Message::status(EXTENDED_NO_LIST))],
        }
    }

    /// The field for a new item's name.
    fn extended_ask_name(&mut self, view: ExtendedView) -> Vec<Effect> {
        let label = format!("New attribute name for {}", view.file());
        let field = EntryField::new(label, CompletionSource::None);
        self.open_organize(
            Dialog::Edit {
                field,
                candidates: None,
                in_list: false,
            },
            Wants::Extended(ExtendedWants::AddName(Box::new(view))),
        )
    }

    /// The field for an item's new value, showing the present one, so the
    /// owner reads what he replaces (ruling R31); refused in words for a
    /// system item, bytes, or an item over the cap.
    fn extended_ask_value(&mut self, view: ExtendedView, name: String) -> Vec<Effect> {
        let Some(row) = view.listing.row(&name) else {
            return vec![self.say(Message::status(CHOOSE_ITEM))];
        };
        if let Some(line) = row.edit_refusal() {
            return vec![self.say(Message::status(line))];
        }
        let present = match &row.value {
            ExtendedValue::Text(text) => text.clone(),
            _ => String::new(),
        };
        let label = format!(
            "New value for {}",
            diroxide_core::names::display_name(&name)
        );
        let field = EntryField::new(label, CompletionSource::None).with_text(present);
        self.open_organize(
            Dialog::Edit {
                field,
                candidates: None,
                in_list: false,
            },
            Wants::Extended(ExtendedWants::EditValue {
                view: Box::new(view),
                name,
            }),
        )
    }

    /// The Remove question, starting on No; refused in words for a system
    /// item or an item over the cap.
    fn extended_ask_remove(&mut self, view: ExtendedView, name: String) -> Vec<Effect> {
        let Some(row) = view.listing.row(&name) else {
            return vec![self.say(Message::status(CHOOSE_ITEM))];
        };
        if let Some(line) = row.change_refusal() {
            return vec![self.say(Message::status(line))];
        }
        let question = with_default_no(Message::question(&remove_question(&name, &view.file())));
        self.open_organize(
            Dialog::Confirm {
                question,
                listing: vec![row.line(), "The old value is kept for Undo.".to_owned()],
                on_yes: Command::new(ids::YES),
            },
            Wants::Extended(ExtendedWants::Remove {
                view: Box::new(view),
                name,
            }),
        )
    }

    /// Closes the editor's dialogs above its list of items.
    fn extended_close_to_items(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        while let Some(Purpose::Organize(wants)) = self.opens.last().map(|open| &open.purpose) {
            match wants.as_ref() {
                Wants::Extended(ExtendedWants::Items(_)) => break,
                Wants::Extended(_) => effects.extend(self.close_top()),
                _ => break,
            }
        }
        effects
    }

    /// Sends a change to be checked again on a fresh listing; its plan
    /// comes back and runs.
    fn extended_change(&mut self, change: ExtendedChange) -> Vec<Effect> {
        let line = start_line(change.action, &change.name, &change.file());
        let job = self.next_job_id();
        let now = self.now();
        self.jobs
            .begin(job, JobKind::EditExtended, line.clone(), now);
        self.extended
            .jobs
            .insert(job, ExtendedPending::Change(change.clone()));
        self.request(Request::Extended(Box::new(ExtendedAsk::Change {
            job,
            change,
        })));
        vec![
            Effect::Redraw(Redraw::JobsLine),
            self.say(Message::status(line)),
        ]
    }

    /// The result lines of a job of this lane's that just ended, said in
    /// place of the report's summary (called from the shared
    /// `job_finished`, ruling R29); `None` for any other job. An open list
    /// of the entry's items is read again.
    pub(super) fn extended_job_lines(
        &mut self,
        report: &diroxide_ops::JobReport,
    ) -> Option<Vec<String>> {
        if report.kind != JobKind::EditExtended {
            return None;
        }
        let Some(ExtendedPending::Change(change)) = self.extended.jobs.remove(&report.job) else {
            return None;
        };
        let name = diroxide_core::names::display_name(&change.name).into_owned();
        let line = if report.cancelled {
            format!("Cancelled; nothing changed: {name}")
        } else if let Some((_, why)) = report.failed.first() {
            format!("Not done: {name}, {why}")
        } else {
            done_line(change.action, &change.name, &change.file())
        };
        if self.extended_items_open(&change.place) {
            let _ = self.extended_read(change.place.clone(), true);
        }
        Some(vec![line])
    }

    /// Whether a list of this entry's items is open.
    fn extended_items_open(&self, place: &Place) -> bool {
        self.opens.iter().any(|open| match &open.purpose {
            Purpose::Organize(wants) => matches!(
                wants.as_ref(),
                Wants::Extended(ExtendedWants::Items(view)) if view.place == *place
            ),
            _ => false,
        })
    }

    /// Puts a fresh reading in the open list of the entry's items, keeping
    /// the focus on the same item where it is still there.
    fn extended_refresh(&mut self, view: ExtendedView) -> Vec<Effect> {
        let index = self.opens.iter().rposition(|open| match &open.purpose {
            Purpose::Organize(wants) => matches!(
                wants.as_ref(),
                Wants::Extended(ExtendedWants::Items(open)) if open.place == view.place
            ),
            _ => false,
        });
        let Some(index) = index else {
            return Vec::new();
        };
        let list = extended_items_list(&view);
        if let Some(open) = self.opens.get_mut(index) {
            open.purpose = Purpose::Organize(Box::new(Wants::Extended(ExtendedWants::Items(
                Box::new(view),
            ))));
        }
        if let Some((_, Dialog::Choose { list: shown, .. })) = self.dialogs.get_mut(index) {
            let focus = shown.focused().map(|row| row.id.clone());
            *shown = list;
            if let Some(id) = focus {
                shown.focus_id(&id);
            }
        }
        vec![Effect::Redraw(Redraw::All)]
    }

    /// The purpose's name of one of these dialogs, for the window's test
    /// of every purpose.
    pub(super) fn extended_purpose(wants: &ExtendedWants) -> &'static str {
        wants.purpose()
    }

    /// Enter or a typed answer in one of these dialogs.
    pub(super) fn extended_accept(
        &mut self,
        wants: ExtendedWants,
        row: Option<String>,
        text: &str,
    ) -> Vec<Effect> {
        match wants {
            ExtendedWants::Items(view) => match row.as_deref() {
                Some(ADD_ROW) => self.extended_ask_name(*view),
                Some(id) => match id.strip_prefix(ITEM_ROW) {
                    Some(name) => self.extended_show_value(*view, name),
                    None => Vec::new(),
                },
                None => Vec::new(),
            },
            ExtendedWants::Value { view, name } => match row.as_deref() {
                Some(EDIT_ROW) => self.extended_ask_value(*view, name),
                Some(REMOVE_ROW) => self.extended_ask_remove(*view, name),
                _ => Vec::new(),
            },
            ExtendedWants::AddName(view) => self.extended_name_typed(*view, text),
            ExtendedWants::AddValue { view, name } => self.extended_add_typed(*view, name, text),
            ExtendedWants::EditValue { view, name } => self.extended_edit_typed(*view, name, text),
            ExtendedWants::Remove { .. } => Vec::new(),
        }
    }

    /// Enter on an item: its value in the editor's own list.
    fn extended_show_value(&mut self, view: ExtendedView, name: &str) -> Vec<Effect> {
        let Some(list) = extended_value_list(&view, name) else {
            return Vec::new();
        };
        self.open_organize(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::ACCEPT),
            },
            Wants::Extended(ExtendedWants::Value {
                view: Box::new(view),
                name: name.to_owned(),
            }),
        )
    }

    /// A new name typed: checked before anything is written, then the
    /// field for its value.
    fn extended_name_typed(&mut self, view: ExtendedView, text: &str) -> Vec<Effect> {
        if let Some(line) = extended_name_problem(text) {
            return vec![self.say(Message::status(line))];
        }
        if view.listing.row(text).is_some() {
            return vec![self.say(Message::status(already_there_line(text)))];
        }
        let mut effects = self.close_top();
        let label = format!("Value for {}", diroxide_core::names::display_name(text));
        let field = EntryField::new(label, CompletionSource::None);
        effects.extend(self.open_organize(
            Dialog::Edit {
                field,
                candidates: None,
                in_list: false,
            },
            Wants::Extended(ExtendedWants::AddValue {
                view: Box::new(view),
                name: text.to_owned(),
            }),
        ));
        effects
    }

    /// Whether a typed value may be written; the refusal in words.
    fn extended_value_refusal(text: &str) -> Option<String> {
        if text.len() > EXTENDED_MOST_BYTES {
            return Some(value_too_large_line());
        }
        if extended_text(text.as_bytes()).is_none() {
            return Some("Not text; only text values are written.".to_owned());
        }
        None
    }

    /// A new item's value typed: the change goes to be checked again.
    fn extended_add_typed(&mut self, view: ExtendedView, name: String, text: &str) -> Vec<Effect> {
        if let Some(line) = Self::extended_value_refusal(text) {
            return vec![self.say(Message::status(line))];
        }
        let mut effects = self.extended_close_to_items();
        effects.extend(self.extended_change(ExtendedChange {
            action: ExtendedAction::Add,
            place: view.place,
            name,
            value: Some(text.as_bytes().to_vec()),
            was: None,
        }));
        effects
    }

    /// An item's new value typed: the same value changes nothing; another
    /// goes to be checked again.
    fn extended_edit_typed(&mut self, view: ExtendedView, name: String, text: &str) -> Vec<Effect> {
        let Some(was) = view.listing.row(&name).and_then(|row| row.bytes()) else {
            return vec![self.say(Message::status(CHOOSE_ITEM))];
        };
        if let Some(line) = Self::extended_value_refusal(text) {
            return vec![self.say(Message::status(line))];
        }
        if was == text.as_bytes() {
            return vec![self.say(Message::status("Same value; nothing was changed."))];
        }
        let mut effects = self.extended_close_to_items();
        effects.extend(self.extended_change(ExtendedChange {
            action: ExtendedAction::Edit,
            place: view.place,
            name,
            value: Some(text.as_bytes().to_vec()),
            was: Some(was),
        }));
        effects
    }

    /// Yes to one of these questions (Remove).
    pub(super) fn extended_yes(&mut self, wants: ExtendedWants) -> Vec<Effect> {
        match wants {
            ExtendedWants::Remove { view, name } => {
                let Some(was) = view.listing.row(&name).and_then(|row| row.bytes()) else {
                    return vec![self.say(Message::status(CHOOSE_ITEM))];
                };
                let mut effects = self.extended_close_to_items();
                effects.extend(self.extended_change(ExtendedChange {
                    action: ExtendedAction::Remove,
                    place: view.place,
                    name,
                    value: None,
                    was: Some(was),
                }));
                effects
            }
            _ => Vec::new(),
        }
    }

    /// Escape on one of these dialogs, after it closed: a field or the
    /// question says nothing changed; a list goes back quietly.
    pub(super) fn extended_escape(&mut self, wants: ExtendedWants) -> Vec<Effect> {
        let shown = |name: &str| diroxide_core::names::display_name(name).to_string();
        let line = match wants {
            ExtendedWants::Items(_) | ExtendedWants::Value { .. } => return Vec::new(),
            // No name exists yet.
            ExtendedWants::AddName(_) => "Nothing was added.".to_owned(),
            ExtendedWants::AddValue { name, .. } => format!("{} was not added.", shown(&name)),
            ExtendedWants::EditValue { name, .. } => {
                format!("{} was not changed.", shown(&name))
            }
            ExtendedWants::Remove { name, .. } => format!("{} was not removed.", shown(&name)),
        };
        vec![self.say(Message::info(line))]
    }

    /// What the runtime answered a [`crate::extended_ui::ExtendedAsk`].
    pub(super) fn extended_note(&mut self, note: ExtendedNote) -> Vec<Effect> {
        match note {
            ExtendedNote::Listed { job, place, result } => {
                let Some(ExtendedPending::Read { refresh }) = self.extended.jobs.remove(&job)
                else {
                    return Vec::new();
                };
                self.jobs.finish(job);
                let mut effects = vec![Effect::Redraw(Redraw::JobsLine)];
                match result {
                    Err(problem) => effects.push(self.say(Message::info(problem.line()))),
                    Ok(listing) => {
                        let view = ExtendedView { place, listing };
                        if refresh {
                            effects.extend(self.extended_refresh(view));
                        } else {
                            let list = extended_items_list(&view);
                            effects.extend(self.open_organize(
                                Dialog::Choose {
                                    list,
                                    on_enter: Command::new(ids::ACCEPT),
                                },
                                Wants::Extended(ExtendedWants::Items(Box::new(view))),
                            ));
                        }
                    }
                }
                effects
            }
            ExtendedNote::Checked {
                job,
                change: _,
                result,
            } => {
                if !self.extended.jobs.contains_key(&job) {
                    return Vec::new();
                }
                self.jobs.finish(job);
                match result {
                    Err(problem) => {
                        self.extended.jobs.remove(&job);
                        vec![
                            Effect::Redraw(Redraw::JobsLine),
                            self.say(Message::info(problem.line())),
                        ]
                    }
                    // The plan runs exactly as built, on the same job
                    // number, so its result words are this lane's.
                    Ok(plan) => self.run_plan(*plan),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
