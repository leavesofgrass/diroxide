//! A plugin's list inside a panel (lane L; R22 commit 39 and its N1): a
//! lister a plugin opens with `lister/open` shows in the panel the plugin
//! names, over the panel's place, and the focus moves to that panel so it
//! is heard. The place beneath is untouched (its rows, marks, history and
//! watch) and shows again when the list is left; the list is never saved
//! in the session or the history.
//!
//! A built-in list (lane LP1; the trash is the first, see
//! [`trash_ui`](super::trash_ui), and the volumes the second, see
//! [`volumes_ui`](super::volumes_ui)) is served here too: the moves, the
//! marks, the sort, the filter, the refusals, the title and the leaving
//! are one mechanism ([`ListOver`]). The functions named `panel_list_*`
//! and `list_*` serve either kind; those that name a lister, a plugin or
//! its command serve a plugin's alone. No plugin hears of a built-in
//! list, and no plugin command runs from a panel that shows one.
//!
//! What the owner hears of a plugin's list (every line meaning first, the plugin's name
//! last, answer 90):
//!
//! - On open, the landing line: "Changed files, 2 rows, left panel
//!   (Changed files)", with the cap sentence when rows were cut.
//! - Rows as the list model says them ("b.txt, state Modified, lines 12,
//!   2 of 2"); more rows are asked for at the end.
//! - Space says "Marked" or "Unmarked"; Enter runs the lister's
//!   `activate` command as a job on the marked rows or the focused one;
//!   the manifest's action keys run theirs.
//! - Every file command refuses with "This row is not a file." before a
//!   file is looked for, and so do the commands that work on the folder
//!   beneath (its filter, its labels, its views, select by pattern).
//! - The Sort commands offer the lister's columns, and the filter field
//!   matches text in every column, not the filter language.
//! - Left, Backspace and Alt+Up (`panel.up`) leave the list; Escape leaves
//!   it when no job or list filter is there to cancel; Back and Forward
//!   only leave it and act on the history at the next press. Leaving tells
//!   the plugin (`lister/closed`) and says "Plugin list closed (Changed
//!   files)", then the folder's landing line.
//! - A place opened in the panel closes the list: a plugin's `panel/set`
//!   quietly (the Sites list's Connect lands in the folder), the owner's
//!   Go to a path, Home or a place list with the closing line.

use diroxide_core::format::count;
use diroxide_core::{
    Command, CommandId, Effect, JobKind, Key, Layer, Message, Move, Place, Redraw, Side,
};
use diroxide_plugins::lines;
use diroxide_plugins::listers::ListerView;
use diroxide_plugins::manifest::Selection;

use super::plugin_ui::{Refresh, Wants, side_of};
use super::{Action, App, Purpose, typed};
use crate::commands::ids;
use crate::dialog::Dialog;
use crate::entry::{CompletionSource, EntryField};
use crate::keymap::Lookup;
use crate::list_over::{BuiltIn, BuiltInList, ListOver};
use crate::panel::place_leaf;
use crate::plugins::lister::{Lister, PanelList};
use crate::plugins::{PluginRequest, registry};
use crate::request::Request;

/// Said when a command would use the other panel's folder, hidden under a
/// list, with no question that could name it.
pub(super) const OTHER_SHOWS_LIST: &str = "Other panel shows a list. Open a folder there first.";

/// Said when a command would work in this panel's folder, hidden under a
/// list.
pub(super) const THIS_SHOWS_LIST: &str = "This panel shows a list. Open a folder first.";

/// Said for Undo over a list in the active panel, whatever list it is: it
/// asks nothing, and could change the folder beneath, which he cannot see.
const NO_UNDO_HERE: &str = "Undo is not run over a list. Leave it first.";

/// A panel as it was when a built-in list was asked for in it: the list
/// opens only where it was asked for, never over what came since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Here {
    /// The panel.
    pub(super) side: Side,
    tab: u64,
    place: Place,
    over: Option<(String, String)>,
}

impl Here {
    /// Whether the panel showed this list already: the asking was a
    /// reload.
    pub(super) fn showed(&self, kind: BuiltIn) -> bool {
        self.over
            .as_ref()
            .is_some_and(|(owner, id)| owner.is_empty() && id == kind.id())
    }
}

/// The first row under a question whose job goes into a folder hidden
/// under a list: the whole path.
pub(super) fn under_list_row(destination: &Place) -> String {
    format!(
        "Under the list: {}",
        diroxide_core::names::spell_out(&destination.to_string())
    )
}

/// A question's sentence with the folder under the list said in it: "Copy
/// 3 items to backup, under the list, 312 bytes? y or n" where it names
/// the folder, "Convert 3 files to MP4, into backup under the list? y or
/// n" where it does not. `before` is the word before the folder's name
/// ("to") in a sentence that names it.
pub(super) fn under_list_words(text: &str, destination: &Place, before: Option<&str>) -> String {
    if let Some(word) = before {
        let leaf = destination.name().unwrap_or_default().to_owned();
        for name in [destination.to_string(), leaf] {
            let named = format!(" {word} {}", diroxide_core::names::spell_out(&name));
            if !name.is_empty()
                && let Some(at) = text.find(&named)
            {
                let (head, tail) = text.split_at(at + named.len());
                return format!("{head}, under the list{tail}");
            }
        }
    }
    let words = format!(", into {} under the list", place_leaf(destination));
    match text.strip_suffix("? y or n") {
        Some(head) => format!("{head}{words}? y or n"),
        None => format!("{text}{words}"),
    }
}

/// The commands a list refuses, a plugin's with "This row is not a file.":
/// every one that acts on files, and those that work on the folder
/// beneath the list, which the owner cannot see while the list is up.
fn acts_on_files(action: Action) -> bool {
    matches!(
        action,
        Action::View
            | Action::Edit
            | Action::Copy
            | Action::Move
            | Action::CopyTo
            | Action::MoveTo
            | Action::MakeFolder
            | Action::Trash
            | Action::DeletePermanently
            | Action::Rename
            | Action::Duplicate
            | Action::Details
            | Action::ContextMenu
            | Action::RunCommand
            | Action::ClipCopy
            | Action::ClipCut
            | Action::Paste
            | Action::Pack
            | Action::Unpack
            | Action::TestArchive
            | Action::Split
            | Action::Join
            | Action::MakeLink
            | Action::Relink
            | Action::Permissions
            | Action::OpenAsArchive
            | Action::CopyPath
            | Action::CopyName
            | Action::ShowInOther
            | Action::SelectPattern
            | Action::UnselectPattern
            | Action::SelectRestore
            | Action::ToggleHidden
            | Action::QuickView
            | Action::OpenInTextweaver
    )
}

/// Whether a refused command acts on the row under the cursor or the
/// marked ones, rather than on the folder beneath: a built-in list says
/// what its rows are for the first, and that it hides a folder for the
/// second.
fn acts_on_rows(id: &CommandId, action: Option<Action>) -> bool {
    match action {
        Some(action) => !matches!(
            action,
            Action::MakeFolder
                | Action::RunCommand
                | Action::Paste
                | Action::SelectPattern
                | Action::UnselectPattern
                | Action::SelectRestore
                | Action::ToggleHidden
                | Action::QuickView
        ),
        None => {
            let space = id.as_str().split('.').next().unwrap_or_default();
            matches!(space, "file" | "label" | "type" | "rename")
                || [
                    ids::BOOKMARK_ITEM,
                    ids::COMPARE_FILES,
                    ids::REVIEW_PICTURES,
                    ids::SEARCH_SHOW_IN_FOLDER,
                    ids::SEARCH_REMOVE_ROW,
                ]
                .contains(id)
        }
    }
}

/// Whether a command outside the panel's own routes runs while a list is
/// up: the menus, the dialogs' answers, the keys, the jobs, the
/// plugins and the components, and the lists that open over the panels
/// (the trash, the volumes, the bookmarks, the labels, the history, find
/// and the saved searches). The rest work on the files or the folder
/// beneath, and are refused in words.
fn passes(id: &CommandId) -> bool {
    let space = id.as_str().split('.').next().unwrap_or_default();
    matches!(
        space,
        "app"
            | "menu"
            | "dialog"
            | "keys"
            | "jobs"
            | "plugins"
            | "components"
            | "trash"
            | "viewer"
            | "preview"
    ) || [
        ids::TRASH_BROWSER,
        ids::VOLUMES,
        ids::VOLUMES_BROWSE_HERE,
        ids::BOOKMARKS,
        ids::HISTORY_LIST,
        ids::LABELS,
        ids::FIND,
        ids::SEARCH_RESULTS,
        ids::SEARCH_RESULTS_HERE,
        ids::SEARCH_SAVED,
        ids::SEARCH_PAUSE,
        ids::SEARCH_LOCKED,
    ]
    .contains(id)
}

impl App {
    // ---- The panel's commands and keys in a list ----

    /// A command while a list is up in the active panel: its own moves,
    /// marks, Enter, sort, filter, reload, leaving and Say Status; a
    /// refusal in words for the file commands; `None` for the commands
    /// that run as they always do (the menus, Switch panels). A plugin's
    /// command goes on over a plugin's list, where the catalog refuses it
    /// on rows that are not files; over a built-in list it is refused
    /// here, before anything of the panel is told to it. Say Other Panel
    /// speaks of a list in the other panel too.
    pub(super) fn panel_list_dispatch(
        &mut self,
        command: &Command,
        action: Option<Action>,
    ) -> Option<Vec<Effect>> {
        if !self.dialogs.is_empty() || self.viewing.is_some() || self.in_preview() {
            return None;
        }
        let side = self.active;
        // The guards of the results dialog, before any arm (lane RP4).
        if self.shows_built_in(side, BuiltIn::Results) && self.results_here_held(&command.id) {
            return Some(Vec::new());
        }
        if action == Some(Action::SayOther) && self.panel(side.other()).shows_list() {
            return Some(self.say_other_list(side.other()));
        }
        let built_in = self.panel(side).list_over()?.built_in().map(|l| l.kind());
        if command.id == ids::PLUGINS {
            return None;
        }
        if registry::is_plugin_command(&command.id) {
            return built_in.map(|_| vec![self.say(Message::warning(THIS_SHOWS_LIST))]);
        }
        // Hex mode with no viewer open would read the file under the
        // cursor of the folder beneath, whatever list hides it.
        if command.id == ids::VIEWER_HEX {
            return Some(self.list_refuses(side, true));
        }
        if action == Some(Action::Undo) {
            return Some(vec![self.say(Message::warning(NO_UNDO_HERE))]);
        }
        let on_rows = acts_on_rows(&command.id, action);
        // The results' own commands, each by its own arm here and below:
        // never the dialog's table, which also edits and deletes for good
        // (alpha 7, lanes RP3b and RP4).
        let results = built_in == Some(BuiltIn::Results);
        if results {
            if let Some(refused) = self.results_here_refuses(&command.id) {
                return Some(refused);
            }
            if command.id == ids::SEARCH_SHOW_IN_FOLDER {
                return Some(self.results_here_show_in_folder());
            }
            if command.id == ids::SEARCH_REMOVE_ROW {
                return Some(self.results_here_remove());
            }
        }
        let Some(action) = action else {
            return (!passes(&command.id)).then(|| self.list_refuses(side, on_rows));
        };
        // A list whose rows are not marked says so to every key that
        // marks (lane LP2).
        if matches!(
            action,
            Action::ToggleSelect
                | Action::SelectAll
                | Action::SelectNone
                | Action::SelectInvert
                | Action::SelectNext
                | Action::SelectPrevious
        ) && let Some(why) = built_in.and_then(BuiltIn::no_marks)
        {
            return Some(vec![self.say(Message::info(why))]);
        }
        Some(match action {
            Action::Focus(movement) => self.list_focus(side, movement),
            Action::ToggleSelect => self.list_mark(side),
            Action::SelectAll => self.list_select(side, |list| list.select_all()),
            Action::SelectNone => self.list_select(side, |list| list.select_none()),
            Action::SelectInvert => self.list_select(side, |list| list.invert_selection()),
            Action::SelectNext => self.list_next_marked(side, true),
            Action::SelectPrevious => self.list_next_marked(side, false),
            Action::Enter => match built_in {
                Some(BuiltIn::Trash) => self.trash_here_enter(side),
                Some(BuiltIn::Volumes) => self.volumes_here_enter(side),
                Some(BuiltIn::Results) => self.results_here_enter(),
                None => self.list_activate(side),
            },
            Action::Trash | Action::DeletePermanently if built_in == Some(BuiltIn::Trash) => {
                self.trash_here_delete(side)
            }
            Action::Trash | Action::DeletePermanently if built_in == Some(BuiltIn::Volumes) => {
                self.volumes_here_delete(side)
            }
            Action::Into => self.list_into(side),
            Action::Up | Action::Back | Action::Forward => self.leave_panel_list(side),
            Action::Reload => match built_in {
                Some(BuiltIn::Trash) => self.trash_here(),
                Some(BuiltIn::Volumes) => self.volumes_here(),
                Some(BuiltIn::Results) => {
                    vec![self.say(Message::info("Results are not read again here."))]
                }
                None => self.list_reload(side),
            },
            Action::Sort | Action::SortList => match built_in.and_then(BuiltIn::no_sort) {
                Some(why) => vec![self.say(Message::info(why))],
                None => self.list_sort_choices(side),
            },
            Action::View if results => self.results_here_view(),
            Action::Copy if results => self.results_here_job(&command.id, JobKind::Copy),
            Action::Move if results => self.results_here_job(&command.id, JobKind::Move),
            Action::Trash if results => self.results_here_job(&command.id, JobKind::Trash),
            Action::ContextMenu if results => self.results_here_menu(side),
            Action::Filter if results => self.results_here_refine(),
            Action::FilterClear if results => self.results_here_refine_off(),
            Action::Filter => self.list_filter_prompt(side),
            Action::FilterClear => self.list_filter_off(side),
            Action::Cancel => self.list_cancel(side),
            Action::SayStatus => self.list_say_status(side),
            Action::Help => self.list_help(side),
            // Off, from over a list too; on only over a folder (lane RP6).
            Action::QuickView if self.quick_view_on() => self.toggle_quick_view(),
            action if acts_on_files(action) => self.list_refuses(side, on_rows),
            _ => return None,
        })
    }

    /// A key while a list is up in the active panel, before the keymap: a
    /// plugin manifest's action keys run their commands, and a letter no
    /// key takes jumps to the next row that starts with it.
    pub(super) fn panel_list_key(&mut self, key: &Key) -> Option<Vec<Effect>> {
        let side = self.active;
        let action = self.panel(side).list_over()?.plugin().and_then(|shown| {
            shown.lister().view.spec.actions.iter().find_map(|action| {
                Key::parse(&action.key)
                    .ok()
                    .filter(|k| k == key)
                    .map(|_| (action.command.clone(), action.selection))
            })
        });
        if let Some((local, selection)) = action {
            return Some(self.list_command(side, &local, selection != Selection::None));
        }
        // Pause's key is another command's in a panel (F2 renames there).
        if self.shows_built_in(side, BuiltIn::Results)
            && matches!(self.keymap.lookup(&[Layer::List], key),
                Lookup::Command(id) if id == ids::SEARCH_PAUSE)
        {
            if self.results_here_held(&ids::SEARCH_PAUSE) {
                return Some(Vec::new());
            }
            return Some(self.results_here_pause(side));
        }
        let layers = [Layer::Panel, Layer::List, Layer::Global];
        if matches!(self.keymap.lookup(&layers, key), Lookup::NoMatch)
            && self.settings.single_letters.types_ahead()
            && let Some(letter) = typed(key)
        {
            return Some(self.list_row_letter(side, letter));
        }
        None
    }

    /// Show picture over a list in the panel: refused, since it would
    /// show the picture under the cursor of the folder beneath.
    pub(super) fn picture_over_list(&mut self, id: &CommandId) -> Option<Vec<Effect>> {
        let side = self.active;
        let over = *id == ids::VIEW_PICTURE
            && self.dialogs.is_empty()
            && self.viewing.is_none()
            && !self.in_preview()
            && self.panel(side).shows_list();
        over.then(|| self.list_refuses(side, true))
    }

    fn not_a_file(&mut self) -> Vec<Effect> {
        vec![self.say(Message::warning(lines::not_a_file()))]
    }

    /// Why a list refuses a command: a plugin's row is not a file; a
    /// built-in list says what its row is, or that it hides the folder
    /// the command works in.
    pub(super) fn list_refuses(&mut self, side: Side, on_rows: bool) -> Vec<Effect> {
        let Some(shown) = self.panel(side).built_in_list() else {
            return self.not_a_file();
        };
        let kind = shown.kind();
        let empty = self.panel(side).shown_list().is_empty();
        let message = match (on_rows, empty) {
            (false, _) => Message::warning(THIS_SHOWS_LIST),
            (true, true) => Message::status(self.panel(side).shown_list().empty_text().to_owned()),
            (true, false) => Message::warning(kind.row_refusal()),
        };
        vec![self.say(message)]
    }

    fn list_focus(&mut self, side: Side, movement: Move) -> Vec<Effect> {
        let Some(shown) = self.panel_mut(side).list_over_mut() else {
            return Vec::new();
        };
        let list = shown.list_mut();
        if list.is_empty() {
            let empty = list.empty_text().to_owned();
            return vec![self.say(Message::status(empty))];
        }
        let moved = list.move_focus(movement);
        let at_end = list.focus_index().map(|i| i + 1) == Some(list.len());
        let line = list.announce_focus();
        let more = shown
            .plugin()
            .is_some_and(|shown| shown.lister().has_more() && !shown.lister().asking);
        let mut effects = if moved {
            vec![
                Effect::Redraw(Redraw::Panel(side)),
                Effect::Announce(Message::status(line)),
            ]
        } else {
            let edge = if matches!(movement, Move::Up | Move::PageUp | Move::Home) {
                "Top of the list"
            } else {
                "Bottom of the list"
            };
            vec![self.say(Message::status(edge))]
        };
        // The end of the rows: more from the plugin, when it has more.
        if at_end && more {
            effects.extend(self.ask_list_rows(side, false));
        }
        effects
    }

    fn list_mark(&mut self, side: Side) -> Vec<Effect> {
        let Some(shown) = self.panel_mut(side).list_over_mut() else {
            return Vec::new();
        };
        let list = shown.list_mut();
        let Some(marked) = list.toggle_selected() else {
            let empty = list.empty_text().to_owned();
            return vec![self.say(Message::status(empty))];
        };
        list.move_focus(Move::Down);
        let word = if marked { "Marked" } else { "Unmarked" };
        vec![self.redraw_panel(side), self.say(Message::info(word))]
    }

    fn list_select(
        &mut self,
        side: Side,
        change: impl FnOnce(&mut diroxide_core::ListModel),
    ) -> Vec<Effect> {
        let Some(shown) = self.panel_mut(side).list_over_mut() else {
            return Vec::new();
        };
        change(shown.list_mut());
        let (one, many) = shown.noun();
        let marked = shown.list().selected_count() as u64;
        let text = if marked == 0 {
            "Nothing selected".to_owned()
        } else {
            format!("{} selected", count(marked, one, many))
        };
        vec![self.redraw_panel(side), self.say(Message::info(text))]
    }

    fn list_next_marked(&mut self, side: Side, forward: bool) -> Vec<Effect> {
        let Some(shown) = self.panel_mut(side).list_over_mut() else {
            return Vec::new();
        };
        let (one, _) = shown.noun();
        let list = shown.list_mut();
        let focus = list.focus_index().unwrap_or(0);
        let rows = list.rows();
        let found = if forward {
            (focus + 1..rows.len()).find(|&i| rows[i].selected)
        } else {
            (0..focus).rev().find(|&i| rows[i].selected)
        };
        match found {
            Some(index) => {
                list.move_focus(Move::To(index));
                let line = list.announce_focus();
                vec![
                    Effect::Redraw(Redraw::Panel(side)),
                    Effect::Announce(Message::status(line)),
                ]
            }
            None => {
                let way = if forward { "below" } else { "above" };
                vec![self.say(Message::status(format!("No selected {one} {way}")))]
            }
        }
    }

    /// A letter in a list: the next row that starts with it. A list whose
    /// rows start with their state says what finds a row instead.
    fn list_row_letter(&mut self, side: Side, letter: char) -> Vec<Effect> {
        let jumps = self
            .panel(side)
            .built_in_list()
            .is_none_or(|shown| shown.kind().jumps_by_letter());
        if !jumps {
            let filter = self.keymap.key_text(&ids::FILTER);
            let text = if filter.is_empty() {
                "No jump by letter here.".to_owned()
            } else {
                format!("No jump by letter here. {filter} filters.")
            };
            return vec![self.say(Message::status(text))];
        }
        let Some(shown) = self.panel_mut(side).list_over_mut() else {
            return Vec::new();
        };
        let (one, _) = shown.noun();
        let list = shown.list_mut();
        if list.letter_jump(letter) {
            let line = list.announce_focus();
            return vec![
                Effect::Redraw(Redraw::Panel(side)),
                Effect::Announce(Message::status(line)),
            ];
        }
        vec![self.say(Message::status(format!("No {one} starts with {letter}")))]
    }

    /// Right in a list: a row is not a folder to go into.
    fn list_into(&mut self, side: Side) -> Vec<Effect> {
        let Some(shown) = self.panel(side).list_over() else {
            return Vec::new();
        };
        let what = shown
            .built_in()
            .map_or("a plugin list row", |shown| shown.kind().row_words());
        let text = match shown.list().focused() {
            Some(row) => format!("Not a folder: {}, {what}", row.label),
            None => shown.list().empty_text().to_owned(),
        };
        vec![self.say(Message::info(text))]
    }

    /// Escape in a list: the job in front stops first, then the
    /// list's filter comes off, and with nothing else to cancel the list
    /// is left.
    fn list_cancel(&mut self, side: Side) -> Vec<Effect> {
        if self.shows_built_in(side, BuiltIn::Results)
            && let Some(stopped) = self.results_here_cancel(side)
        {
            return stopped;
        }
        if self.jobs.front().is_some() {
            return self.cancel_front_job();
        }
        let filtered = self
            .panel(side)
            .list_over()
            .is_some_and(|shown| shown.filter().is_some());
        if filtered {
            return self.list_filtered(side, "");
        }
        self.leave_panel_list(side)
    }

    /// Say Status in a list: the selection first when there is one, the
    /// list and its count, the focus and its position, its filter and
    /// sort, a plugin's name, then the jobs.
    fn list_say_status(&mut self, side: Side) -> Vec<Effect> {
        let Some(shown) = self.panel(side).list_over() else {
            return Vec::new();
        };
        if let Some(status) = self.results_here_status(side) {
            return self.say_with_jobs(status);
        }
        let list = shown.list();
        let selected = list.selected_count();
        let what = shown.title_and_count();
        let mut text = if selected > 0 {
            format!("{selected} selected. {what}")
        } else if !shown.has_marks() || shown.built_in().is_some_and(BuiltInList::has_nothing) {
            what
        } else {
            format!("{what}, no selection")
        };
        if let Some(row) = list.focused() {
            text.push_str(&format!(", on {}, {}", row.label, list.position_text()));
        }
        if let Some(filter) = shown.filter() {
            text.push_str(&format!(", filter {filter}"));
        }
        if let Some(sort) = shown.sort_words() {
            text.push_str(&format!(", {sort}"));
        }
        let text = shown.with_source(text);
        self.say_with_jobs(text)
    }

    /// Says how a list stands, then each job.
    fn say_with_jobs(&mut self, mut text: String) -> Vec<Effect> {
        for job in self.jobs.ids() {
            if let Some(detail) = self.jobs.detail(job) {
                let after = if text.ends_with('.') { "" } else { "." };
                text.push_str(&format!("{after} {detail}"));
            }
        }
        vec![self.say(Message::info(text))]
    }

    /// Say Other Panel when the other panel shows a list.
    fn say_other_list(&mut self, side: Side) -> Vec<Effect> {
        let Some(shown) = self.panel(side).list_over() else {
            return Vec::new();
        };
        let list = shown.list();
        let mut text = format!("Other panel: {}", shown.title_and_count());
        if let Some(row) = list.focused() {
            text.push_str(&format!(", on {}, {}", row.spoken(), list.position_text()));
        }
        let text = shown.with_source(text);
        vec![self.say(Message::info(text))]
    }

    /// F1 in a list: its own help first, then the keys.
    fn list_help(&mut self, side: Side) -> Vec<Effect> {
        let first = self
            .panel(side)
            .list_over()
            .map(|shown| shown.list().help().to_owned())
            .unwrap_or_default();
        let list = self.keyboard_list(first);
        self.open_dialog(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::HELP),
            },
            Purpose::Read,
        )
    }

    /// What F1 says first in a plugin list, from the live keymap and the
    /// lister's own keys: "Enter runs the plugin's command, Space marks,
    /// Left or Backspace leaves the list, ...".
    fn list_help_text(&self, view: &ListerView) -> String {
        let mut parts = self.keys_and_words(&[
            (ids::ENTER, "runs the plugin's command"),
            (ids::SELECT_TOGGLE, "marks"),
            (ids::SORT_LIST, "sorts by its columns"),
            (ids::FILTER, "filters its rows"),
            (ids::RELOAD, "asks for the rows again"),
        ]);
        for action in &view.spec.actions {
            let Ok(key) = Key::parse(&action.key) else {
                continue;
            };
            let name = CommandId::new(format!("{}.{}", view.plugin_id, action.command))
                .ok()
                .and_then(|id| self.plugins.catalog.any_command(&id))
                .map_or_else(|| action.command.clone(), |(_, c)| c.name.clone());
            parts.push(format!(
                "{} {name}",
                crate::keymap::written(&key, self.keymap.platform())
            ));
        }
        self.help_with_leaving(parts)
    }

    /// Each command's key with what it does, a command with no key left
    /// out: "Enter offers Restore".
    pub(super) fn keys_and_words(&self, commands: &[(CommandId, &str)]) -> Vec<String> {
        commands
            .iter()
            .map(|(id, words)| (self.keymap.key_text(id), words))
            .filter(|(key, _)| !key.is_empty())
            .map(|(key, words)| format!("{key} {words}"))
            .collect()
    }

    /// A list's help, how it is left said last.
    pub(super) fn help_with_leaving(&self, mut parts: Vec<String>) -> String {
        let up = self.keymap.keys_text(&ids::UP);
        if !up.is_empty() {
            parts.push(format!("{up} leaves the list"));
        }
        format!("{}.", parts.join(", "))
    }

    // ---- The title line, the status line and the landing words ----

    /// The title line while the active panel shows a list: the list's
    /// title, the panel, its filter and sort, a plugin's name last:
    /// "Changed files, left panel, sorted by lines (Changed files)",
    /// "Trash, left panel, sorted by deleted time".
    pub(super) fn panel_list_title(&self, cells: usize) -> Option<String> {
        let shown = self.active_panel().list_over()?;
        let mut text = format!("{}, {} panel", shown.bare_title(), self.active.word());
        if let Some(filter) = shown.filter() {
            text.push_str(&format!(", filter {filter}"));
        }
        if let Some(sort) = shown.sort_words() {
            text.push_str(&format!(", {sort}"));
        }
        let text = shown.with_source(text);
        Some(text.chars().take(cells).collect())
    }

    // ---- The folder hidden under a list (lane LF1) ----

    /// Whether a panel's folder is hidden under a list: the one place that
    /// tells, for every command that would use that folder.
    pub(super) fn folder_under_list(&self, side: Side) -> bool {
        self.panel(side).shows_list()
    }

    /// Whether a job into this folder writes under a list: it is the
    /// folder of a panel that shows one now. Its question is then always
    /// asked and names the folder.
    pub(super) fn goes_under_list(&self, destination: &Place) -> bool {
        Side::BOTH
            .into_iter()
            .any(|side| self.folder_under_list(side) && self.panel(side).place() == destination)
    }

    /// Why a command that works in this panel's folder is refused: the
    /// folder is hidden under a list.
    pub(super) fn this_list_refusal(&self) -> Option<Message> {
        self.folder_under_list(self.active)
            .then(|| Message::warning(THIS_SHOWS_LIST))
    }

    /// Why a command that uses the other panel's folder with no question
    /// that names it is refused.
    pub(super) fn other_list_refusal(&self) -> Option<Message> {
        self.folder_under_list(self.active.other())
            .then(|| Message::warning(OTHER_SHOWS_LIST))
    }

    /// The status line with no message while the active panel shows a
    /// list: "Changed files, 2 rows, 1 selected", "Trash, 12 items, 2
    /// selected".
    pub(super) fn panel_list_status_line(&self) -> Option<String> {
        let shown = self.active_panel().list_over()?;
        let mut line = shown.title_and_count();
        let selected = shown.list().selected_count();
        if selected > 0 {
            line.push_str(&format!(", {selected} selected"));
        }
        Some(line)
    }

    /// A panel as Switch panels says it: a list's title and its count, a
    /// plugin's name last, or `None` for a folder.
    pub(super) fn panel_list_words(&self, side: Side) -> Option<String> {
        let shown = self.panel(side).list_over()?;
        Some(shown.with_source(shown.title_and_count()))
    }

    // ---- A built-in list in a panel: asked for, then opened ----

    /// A panel as it is now, to know it again when the rows come.
    pub(super) fn here(&self, side: Side) -> Here {
        let panel = self.panel(side);
        Here {
            side,
            tab: panel.tab_id(),
            place: panel.loading_place().unwrap_or(panel.place()).clone(),
            over: panel.list_over().map(|over| {
                let (owner, id) = over.key();
                (owner.to_owned(), id.to_owned())
            }),
        }
    }

    /// Whether the panel that asked is as it was, active, and with nothing
    /// over it.
    pub(super) fn as_asked(&self, asked: &Here) -> bool {
        self.active == asked.side
            && self.here(asked.side) == *asked
            && self.dialogs.is_empty()
            && self.viewing.is_none()
            && !self.in_preview()
    }

    /// Whether a panel shows this built-in list.
    pub(super) fn shows_built_in(&self, side: Side, kind: BuiltIn) -> bool {
        self.panel(side)
            .built_in_list()
            .is_some_and(|shown| shown.kind() == kind)
    }

    /// Why a built-in list cannot open now: the viewer or the preview is
    /// in the way.
    pub(super) fn built_in_in_the_way(&mut self) -> Option<Vec<Effect>> {
        let message = if self.viewing.is_some() {
            Message::status("Close the viewer first.")
        } else if self.in_preview() {
            Message::info(self.leave_first())
        } else {
            return None;
        };
        Some(vec![self.say(message)])
    }

    /// Shows a built-in list over a panel's place, in the place of any
    /// other list, and says its landing line.
    pub(super) fn built_in_opens(&mut self, side: Side, list: BuiltInList) -> Vec<Effect> {
        let list = ListOver::BuiltIn(Box::new(list));
        let line = list.landing_line(side);
        let mut effects = match self.panel_mut(side).show_list_over(list) {
            Some(old) => self.tell_closed(&old),
            None => Vec::new(),
        };
        self.quick = None;
        effects.extend(self.leave_tree(false));
        effects.push(Effect::Redraw(Redraw::All));
        effects.push(self.say(Message::info(line)));
        effects
    }

    /// Says a panel's list with its count, as a reload ends: "Trash, 12
    /// items".
    pub(super) fn built_in_count_said(&mut self, side: Side) -> Vec<Effect> {
        let line = self
            .panel(side)
            .list_over()
            .map(ListOver::title_and_count)
            .unwrap_or_default();
        vec![self.say(Message::info(line))]
    }

    // ---- Opening, finding and leaving ----

    /// The side whose plugin list is this plugin's lister of this id.
    fn list_side(&self, plugin: &str, lister: &str) -> Option<Side> {
        Side::BOTH.into_iter().find(|side| {
            self.panel(*side)
                .plugin_list()
                .is_some_and(|shown| shown.is(plugin, lister))
        })
    }

    /// A plugin opened a lister (`lister/open`): it shows in the panel the
    /// plugin names, over the place, and the focus moves there with the
    /// landing line. When the same lister is shown already, its rows come
    /// up to date in place, the focus and the marks kept by row id.
    /// `opener` is the command that opened it, and whether that run brings
    /// the rows up to date quietly.
    pub(super) fn open_lister(
        &mut self,
        view: ListerView,
        opener: Option<(CommandId, Refresh)>,
    ) -> Vec<Effect> {
        let silent = opener
            .as_ref()
            .is_some_and(|(_, refresh)| *refresh == Refresh::Silent);
        let opened_by = opener.map(|(command, _)| command);
        if let Some(side) = self.list_side(&view.plugin_id, &view.spec.id) {
            let count = view.rows.len() as u64;
            let Some(shown) = self.panel_mut(side).plugin_list_mut() else {
                return Vec::new();
            };
            shown.change(|lister| {
                lister.view = view;
                lister.asking = false;
                if opened_by.is_some() {
                    lister.opened_by = opened_by;
                }
            });
            if silent {
                return vec![Effect::Redraw(Redraw::Panel(side))];
            }
            let landing = shown.landing_line(side);
            let line = lines::with_source(&count_rows(count), shown.plugin());
            if side != self.active {
                self.active = side;
                return vec![
                    Effect::Redraw(Redraw::All),
                    self.say(Message::info(landing)),
                ];
            }
            return vec![
                Effect::Redraw(Redraw::Panel(side)),
                Effect::Redraw(Redraw::TitleLine),
                self.say(Message::info(line)),
            ];
        }
        let side = side_of(self.active, view.panel);
        let help = self.list_help_text(&view);
        let mut lister = Lister::new(view);
        lister.opened_by = opened_by;
        let page = self.panel(side).list().page_size();
        let shown = PanelList::new(lister, help, page);
        let mut line = shown.landing_line(side);
        if let Some(capped) = shown.lister().view.capped_line() {
            line.push_str(". ");
            line.push_str(&capped);
        }
        let mut effects = match self.panel_mut(side).show_plugin_list(shown) {
            Some(old) => self.tell_closed(&old),
            None => Vec::new(),
        };
        self.quick = None;
        self.active = side;
        effects.extend([Effect::Redraw(Redraw::All), self.say(Message::info(line))]);
        effects
    }

    /// What a list's going brings, whatever took it away: a plugin is told
    /// that its list closed, and a results list whose search runs stops it,
    /// saying so ([`App::results_left`]). Any other list has nobody to
    /// tell.
    pub(super) fn tell_closed(&mut self, old: &ListOver) -> Vec<Effect> {
        let old = match old {
            ListOver::BuiltIn(old) => return self.results_left(old),
            ListOver::Plugin(old) => old,
        };
        self.request(Request::Plugins(Box::new(PluginRequest::ListerClosed {
            plugin: old.plugin_id().to_owned(),
            lister: old.id().to_owned(),
        })));
        Vec::new()
    }

    /// Takes a panel's list away, telling its plugin when it is one's
    /// (`lister/closed`); `said` says "Plugin list closed (Changed
    /// files)" or "Trash list closed". Nothing when the panel shows none.
    pub(super) fn close_panel_list(&mut self, side: Side, said: bool) -> Vec<Effect> {
        let Some(old) = self.panel_mut(side).take_list_over() else {
            return Vec::new();
        };
        let mut effects = self.tell_closed(&old);
        self.quick = None;
        effects.push(Effect::Redraw(Redraw::Panel(side)));
        if side == self.active {
            effects.push(Effect::Redraw(Redraw::TitleLine));
        }
        if said {
            let line = match &old {
                ListOver::Plugin(old) => lines::with_source("Plugin list closed", old.plugin()),
                ListOver::BuiltIn(old) => format!("{} list closed", old.kind().title()),
            };
            effects.push(self.say(Message::info(line)));
        }
        effects
    }

    /// Leaves a list: it closes, and the folder beneath is said as when it
    /// was landed in.
    fn leave_panel_list(&mut self, side: Side) -> Vec<Effect> {
        let mut effects = self.close_panel_list(side, true);
        let line = self.folder_landing(side);
        effects.push(Effect::Redraw(Redraw::All));
        effects.push(self.say(Message::info(line)));
        effects
    }

    // ---- Sort, filter and rows ----

    /// Changes a panel's list and says the change, then the focus:
    /// "Sorted by lines. b.txt, state Modified, lines 12, 2 of 2".
    fn list_change(
        &mut self,
        side: Side,
        change: impl FnOnce(&mut ListOver) -> String,
    ) -> Vec<Effect> {
        let Some(shown) = self.panel_mut(side).list_over_mut() else {
            return Vec::new();
        };
        let sentence = change(shown);
        let line = format!("{sentence}. {}", shown.list().announce_focus());
        vec![
            Effect::Redraw(Redraw::Panel(side)),
            Effect::Redraw(Redraw::TitleLine),
            self.say(Message::info(line)),
        ]
    }

    fn list_sort_choices(&mut self, side: Side) -> Vec<Effect> {
        let Some(list) = self.panel(side).list_over().map(ListOver::sort_list) else {
            return Vec::new();
        };
        self.open_dialog(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::ACCEPT),
            },
            Purpose::Plugin(Box::new(Wants::ListerSort { side })),
        )
    }

    /// A column chosen in the Sort list of a list.
    pub(super) fn list_sorted(&mut self, side: Side, column: &str) -> Vec<Effect> {
        self.list_change(side, |shown| shown.sort_by(column))
    }

    fn list_filter_prompt(&mut self, side: Side) -> Vec<Effect> {
        let Some(shown) = self.panel(side).list_over() else {
            return Vec::new();
        };
        let text = shown.filter().unwrap_or_default().to_owned();
        let label = format!("Filter the {} by", shown.noun().1);
        let field = EntryField::new(label, CompletionSource::None).with_text(text);
        self.open_dialog(
            Dialog::edit(field),
            Purpose::Plugin(Box::new(Wants::ListerFilter { side })),
        )
    }

    /// The filter typed for a list: text found in any column; empty
    /// text takes it off.
    pub(super) fn list_filtered(&mut self, side: Side, text: &str) -> Vec<Effect> {
        let filter = text.trim().to_owned();
        self.list_change(side, move |shown| {
            if filter.is_empty() {
                shown.set_filter(None);
                "Filter off".to_owned()
            } else {
                let said = format!("Filter {filter}");
                shown.set_filter(Some(filter));
                said
            }
        })
    }

    fn list_filter_off(&mut self, side: Side) -> Vec<Effect> {
        let filtered = self
            .panel(side)
            .list_over()
            .is_some_and(|shown| shown.filter().is_some());
        if filtered {
            return self.list_filtered(side, "");
        }
        vec![self.say(Message::status("No filter"))]
    }

    /// Asks the plugin for more rows, or for all of them again.
    fn ask_list_rows(&mut self, side: Side, refresh: bool) -> Vec<Effect> {
        let Some(shown) = self.panel_mut(side).plugin_list_mut() else {
            return Vec::new();
        };
        let offset = if refresh {
            0
        } else {
            shown.lister().view.rows.len() as u64
        };
        shown.change(|lister| lister.asking = true);
        let request = PluginRequest::ListerRows {
            plugin: shown.plugin_id().to_owned(),
            lister: shown.id().to_owned(),
            offset,
            refresh,
        };
        let words = if refresh {
            "Asking for the rows again"
        } else {
            "Asking for more rows"
        };
        let line = lines::with_source(words, shown.plugin());
        self.request(Request::Plugins(Box::new(request)));
        vec![self.say(Message::status(line))]
    }

    /// Rows a plugin sent for its open list: added after the ones shown,
    /// or in their place; after one of the list's own commands, quietly.
    pub(super) fn lister_rows_came(
        &mut self,
        plugin: &str,
        lister: &str,
        rows: Vec<diroxide_core::Entry>,
        refresh: bool,
    ) -> Vec<Effect> {
        let Some(side) = self.list_side(plugin, lister) else {
            return Vec::new();
        };
        let Some(shown) = self.panel_mut(side).plugin_list_mut() else {
            return Vec::new();
        };
        if refresh && shown.lister().quiet_refresh {
            shown.change(|held| {
                held.quiet_refresh = false;
                held.take_rows(rows, true);
            });
            return vec![Effect::Redraw(Redraw::Panel(side))];
        }
        let added = shown.change(|held| held.take_rows(rows, refresh)) as u64;
        let words = if refresh {
            count_rows(added)
        } else {
            format!("{} more", count_rows(added))
        };
        let line = lines::with_source(&words, shown.plugin());
        vec![
            Effect::Redraw(Redraw::Panel(side)),
            Effect::Redraw(Redraw::TitleLine),
            self.say(Message::info(line)),
        ]
    }

    /// The reload key in a plugin list: every row asked for again, the
    /// new count said.
    fn list_reload(&mut self, side: Side) -> Vec<Effect> {
        let Some((plugin, lister)) = self
            .panel(side)
            .plugin_list()
            .map(|shown| (shown.plugin_id().to_owned(), shown.id().to_owned()))
        else {
            return Vec::new();
        };
        self.refresh_lister(&plugin, &lister, true)
    }

    /// Brings an open list's rows up to date, asking its plugin for all of
    /// them again (`lister/rows`); a plugin without that method has the
    /// list's opening command run again quietly instead
    /// ([`App::lister_no_rows`]). `said` says the new count, for the
    /// owner's reload; otherwise nothing is said. Nothing when the list is
    /// not open.
    pub(super) fn refresh_lister(&mut self, plugin: &str, lister: &str, said: bool) -> Vec<Effect> {
        let Some(side) = self.list_side(plugin, lister) else {
            return Vec::new();
        };
        if let Some(shown) = self.panel_mut(side).plugin_list_mut() {
            shown.change(|held| held.quiet_refresh = !said);
        }
        if said {
            return self.ask_list_rows(side, true);
        }
        self.request(Request::Plugins(Box::new(PluginRequest::ListerRows {
            plugin: plugin.to_owned(),
            lister: lister.to_owned(),
            offset: 0,
            refresh: true,
        })));
        Vec::new()
    }

    /// The plugin has no `lister/rows`: its list's opening command runs
    /// again quietly, and its new rows replace the old in place, the focus
    /// and the marks kept (the SFTP plugin's Sites list, after New site or
    /// a lost connection).
    pub(super) fn lister_no_rows(&mut self, plugin: &str, lister: &str) -> Vec<Effect> {
        let Some(side) = self.list_side(plugin, lister) else {
            return Vec::new();
        };
        let Some(held) = self
            .panel(side)
            .plugin_list()
            .map(|shown| shown.lister().clone())
        else {
            return Vec::new();
        };
        // One refresh at a time: a run of the opener still going will
        // bring the rows.
        if let Some(command) = &held.opened_by
            && self.plugin_refresh_running(command)
        {
            return Vec::new();
        }
        let entry = held
            .opened_by
            .as_ref()
            .and_then(|command| self.plugins.catalog.any_command(command))
            .map(|(_, entry)| entry.clone());
        let Some(entry) = entry else {
            let line = lines::with_source("These rows cannot be asked again", &held.view.plugin);
            return vec![self.say(Message::info(line))];
        };
        let context = self.plugin_context();
        let refresh = if held.quiet_refresh {
            Refresh::Silent
        } else {
            Refresh::Said
        };
        self.start_plugin_run_with(&entry, context, None, false, refresh)
    }

    /// Brings every open list of a plugin up to date (a lost connection
    /// turns a site's row to "lost").
    pub(super) fn refresh_listers_of(&mut self, plugin: &str) -> Vec<Effect> {
        let open: Vec<String> = Side::BOTH
            .into_iter()
            .filter_map(|side| self.panel(side).plugin_list())
            .filter(|shown| shown.plugin_id() == plugin)
            .map(|shown| shown.id().to_owned())
            .collect();
        let mut effects = Vec::new();
        for lister in open {
            effects.extend(self.refresh_lister(plugin, &lister, false));
        }
        effects
    }

    // ---- Enter and the action keys ----

    /// Enter in a plugin list: the lister's `activate` command, as a job,
    /// with the marked rows or the focused one.
    fn list_activate(&mut self, side: Side) -> Vec<Effect> {
        let Some(shown) = self.panel(side).plugin_list() else {
            return Vec::new();
        };
        let Some(local) = shown.lister().view.activate().map(str::to_owned) else {
            let line = lines::with_source("Enter does nothing here", shown.plugin());
            return vec![self.say(Message::info(line))];
        };
        self.list_command(side, &local, true)
    }

    /// Runs one of a list's commands with its chosen rows; `needs_row` is
    /// false for an action that takes no selection (New site in an empty
    /// Sites list), which runs with the focused row when there is one,
    /// and without one otherwise.
    fn list_command(&mut self, side: Side, local: &str, needs_row: bool) -> Vec<Effect> {
        let Some(shown) = self.panel(side).plugin_list() else {
            return Vec::new();
        };
        let rows = shown.chosen();
        if rows.is_empty() && needs_row {
            return vec![self.say(Message::info("No row is chosen"))];
        }
        let lister = shown.id().to_owned();
        let Ok(id) = CommandId::new(format!("{}.{local}", shown.plugin_id())) else {
            return Vec::new();
        };
        let entry = self
            .plugins
            .catalog
            .any_command(&id)
            .map(|(_, entry)| entry.clone());
        let Some(entry) = entry else {
            let text = format!("No enabled plugin has the command {id}.");
            return vec![self.say(Message::info(text))];
        };
        let context = self.plugin_context();
        self.start_plugin_run(&entry, context, Some((lister, rows)), false)
    }
}

fn count_rows(rows: u64) -> String {
    count(rows, "row", "rows")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_commands_are_refused_and_the_menus_pass() {
        assert!(acts_on_files(Action::Trash));
        assert!(acts_on_files(Action::MakeFolder));
        assert!(!acts_on_files(Action::Focus(Move::Down)));
        assert!(!acts_on_files(Action::SwitchPanel));
        assert!(passes(&ids::MENU_FILE));
        assert!(passes(&ids::JOBS_LIST));
        assert!(passes(&ids::TRASH_BROWSE_HERE));
        assert!(passes(&ids::VOLUMES_BROWSE_HERE));
        assert!(passes(&ids::TRASH_EMPTY));
        assert!(passes(&ids::FIND));
        assert!(!passes(&ids::LABEL_SET));
        assert!(!passes(&ids::SELECT_BY_KIND));
        assert!(!passes(&ids::WATCH_FOLDER));
    }

    #[test]
    fn a_refused_command_is_about_the_rows_or_about_the_folder() {
        let rows = |id: CommandId| acts_on_rows(&id, super::super::route(&id));
        for id in [
            ids::COPY,
            ids::VIEW,
            ids::RENAME,
            ids::CLIPBOARD_COPY,
            ids::PACK,
            ids::CHECKSUM,
            ids::LABEL_SET,
            ids::OPEN_WITH,
            ids::TYPE_USER_1,
        ] {
            assert!(rows(id.clone()), "{id}");
        }
        for id in [
            ids::CLIPBOARD_PASTE,
            ids::MAKE_FOLDER,
            ids::RUN_COMMAND,
            ids::TOGGLE_HIDDEN,
            ids::SELECT_BY_KIND,
            ids::TAB_NEW,
            ids::COMPARE_FOLDERS,
            ids::WATCH_FOLDER,
            ids::FLAT_VIEW,
        ] {
            assert!(!rows(id.clone()), "{id}");
        }
    }

    /// An app whose left panel shows two results over its folder. Nothing
    /// is read or run: what the app asks for is only looked at.
    fn with_results(folder: &std::path::Path) -> App {
        let here = Place::parse(&folder.to_string_lossy()).unwrap();
        let mut app = App::new(super::super::AppOptions::new(here.clone(), here));
        let row = |name: &str| crate::list_over::BuiltInRow {
            id: name.to_owned(),
            name: name.to_owned(),
            sort_name: None,
            details: Vec::new(),
            keys: Vec::new(),
        };
        let rows = vec![row("b.txt"), row("a.txt")];
        let list = BuiltInList::results(1, "name matches *.txt", rows, "help", 10);
        let opened = app.built_in_opens(Side::Left, list);
        assert_eq!(
            said(&opened),
            ["Results, 2 found, left panel, name matches *.txt"]
        );
        let _ = app.take_requests();
        app
    }

    fn said(effects: &[Effect]) -> Vec<&str> {
        effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Announce(message) => Some(message.text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// One command over the results: it says this line, opens nothing,
    /// asks for nothing, and the list stays as it was.
    fn only_says(app: &mut App, id: &CommandId, line: &str) {
        let effects = app.dispatch(&Command::new(id.clone()));
        assert_eq!(said(&effects), [line], "{id}");
        assert!(app.dialogs.is_empty(), "{id}: no dialog");
        let requests = app.take_requests();
        assert!(requests.is_empty(), "{id}: {requests:?}");
        assert!(app.shows_built_in(Side::Left, BuiltIn::Results), "{id}");
        let list = app.panel(Side::Left).shown_list();
        let order: Vec<&str> = list.rows().iter().map(|row| row.id.as_str()).collect();
        assert_eq!(order, ["b.txt", "a.txt"], "{id}");
        assert_eq!(list.focus_index(), Some(0), "{id}");
    }

    /// Every command for files, and those for the folder beneath, is
    /// refused over results in words. The ones that work on the rows
    /// (Enter, View, Copy, Move, Move to the trash, Refine, the Actions
    /// list) are tested over a real search.
    #[test]
    fn no_file_command_over_results_reaches_the_folder_beneath() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = with_results(folder.path());
        let routed = super::super::ROUTES
            .into_iter()
            .filter(|(id, action)| acts_on_files(*action) && !works_on_the_rows(id))
            .map(|(id, action)| (id, Some(action)));
        let others = [
            ids::CHECKSUM,
            ids::LABEL_SET,
            ids::OPEN_WITH,
            ids::TYPE_USER_1,
            ids::COMPARE_FOLDERS,
            ids::WATCH_FOLDER,
            ids::SELECT_BY_KIND,
        ]
        .map(|id| (id, None));
        let mut refused = 0;
        for (id, action) in routed.chain(others) {
            let line = if acts_on_rows(&id, action) {
                "This row is a search result."
            } else {
                THIS_SHOWS_LIST
            };
            only_says(&mut app, &id, line);
            refused += 1;
        }
        assert!(refused > 35, "{refused} commands asked");
        only_says(&mut app, &ids::SHELL_HERE, THIS_SHOWS_LIST);
    }

    fn works_on_the_rows(id: &CommandId) -> bool {
        [
            ids::ENTER,
            ids::VIEW,
            ids::COPY,
            ids::MOVE,
            ids::TRASH,
            ids::FILTER,
            ids::FILTER_CLEAR,
            ids::CONTEXT_MENU,
        ]
        .contains(id)
    }

    #[test]
    fn reload_and_sort_over_results_are_refused_in_words() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = with_results(folder.path());
        for (id, line) in [
            (ids::RELOAD, "Results are not read again here."),
            (ids::SORT_NAME, "Results are not sorted."),
            (ids::SORT_SIZE, "Results are not sorted."),
            (ids::SORT_LIST, "Results are not sorted."),
        ] {
            only_says(&mut app, &id, line);
            assert!(diroxide_core::format::within_cells(line, line), "{line}");
        }
    }
}
