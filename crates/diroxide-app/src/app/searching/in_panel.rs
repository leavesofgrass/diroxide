//! Search results as a list in a panel (alpha 7, lane RP3a): "Results in
//! this panel" moves the current results out of their dialog, or opens
//! them, over the active panel's folder.
//!
//! - **One set of hits.** The hits stay in the search state; the panel
//!   holds rows. At most one list shows them: the dialog or one panel
//!   list, never both.
//! - **Reading and writing.** [`App::results_stand`] says where the
//!   results stand (which list, its rows, focus and marks);
//!   [`App::results_sink`] is what a search writes its rows into. Both ask
//!   the list whether it is still of the current search first.
//! - **Leaving.** Every way out of the list comes to [`App::results_left`],
//!   which stops a running search: "Stopped at 12 found." A list that only
//!   moves (to the other panel, back to the dialog) or whose search is
//!   replaced goes quietly, by [`App::close_results_lists`].
//! - **Refusals.** Nothing over the list opens or changes a file yet, and
//!   nothing reaches the folder hidden beneath.

use diroxide_config::Layout;
use diroxide_core::format::grouped;
use diroxide_core::{CommandId, Effect, ListModel, ListRow, Message, Redraw, Side};

use super::super::App;
use super::super::plugin_lists::THIS_SHOWS_LIST;
use super::super::result_targets::CHECK_STOPPED;
use super::{ListKind, Search};
use crate::commands::ids;
use crate::list_over::{BuiltIn, BuiltInList, BuiltInRow, ResultsReplaced};
use crate::panel::Panel;
use crate::request::Request;

/// Said when no search was made yet.
pub(super) const NO_SEARCH_YET: &str = "No search yet. Find files starts one.";
/// Said for a list that is not a search's.
const NOT_THIS_LIST: &str = "Not for this list yet.";
/// Said for what works on the results in the dialog and not here yet.
const NOT_IN_A_PANEL: &str = "Not in a panel yet. Search results opens the dialog.";
/// Said on leaving the results of a walk that cannot be stopped.
const STILL_LOOKING: &str = "Still looking. Search results opens it.";

impl ListKind {
    /// Whether the list may be shown in a panel: a search's results and
    /// the newest files. In the others a key means something else (the
    /// trash key takes an item out of a collection), so they stay in the
    /// dialog.
    pub(super) fn goes_in_a_panel(&self) -> bool {
        match self {
            ListKind::Search | ListKind::Newest => true,
            ListKind::Labels
            | ListKind::Flat
            | ListKind::Collection(_)
            | ListKind::Recent
            | ListKind::Compared
            | ListKind::DuplicateGroup => false,
        }
    }
}

/// The list that shows the results now, to write rows into.
pub(super) enum Sink<'a> {
    /// The results lister, open or parked.
    Dialog(&'a mut ListModel),
    /// A list in a panel.
    Panel(&'a mut BuiltInList),
}

fn panel_row(row: ListRow) -> BuiltInRow {
    BuiltInRow {
        id: row.id,
        name: row.label,
        sort_name: None,
        details: row.details,
        keys: Vec::new(),
    }
}

fn panel_rows(rows: Vec<ListRow>) -> Vec<BuiltInRow> {
    rows.into_iter().map(panel_row).collect()
}

/// What a search looks for, from the title of its results.
fn words_of(title: &str) -> &str {
    title.strip_prefix("Results: ").unwrap_or(title)
}

impl Sink<'_> {
    pub(super) fn is_empty(&self) -> bool {
        match self {
            Sink::Dialog(list) => list.is_empty(),
            Sink::Panel(list) => list.list().is_empty(),
        }
    }

    /// Adds rows at the end; the focus and the marks stay.
    pub(super) fn append(&mut self, new_rows: Vec<ListRow>) {
        match self {
            Sink::Dialog(list) => {
                let mut rows = list.rows().to_vec();
                rows.extend(new_rows);
                list.set_rows(rows);
            }
            Sink::Panel(list) => {
                list.append(panel_rows(new_rows));
            }
        }
    }

    /// Takes the rows as they are now, the focus and the marks by id.
    pub(super) fn reset_rows(&mut self, rows: Vec<ListRow>) {
        match self {
            Sink::Dialog(list) => {
                list.set_rows(rows);
            }
            Sink::Panel(list) => {
                list.set_rows(panel_rows(rows));
            }
        }
    }

    pub(super) fn retitle(&mut self, title: String) {
        match self {
            Sink::Dialog(list) => list.set_title(title),
            Sink::Panel(list) => list.set_words(words_of(&title)),
        }
    }

    /// Whether the refining filter keeps some hits out of the rows; the
    /// dialog says so in its own words.
    pub(super) fn held_back(&mut self, held_back: bool) {
        if let Sink::Panel(list) = self {
            list.set_held_back(held_back);
        }
    }

    /// Whether the search is running, which words an empty list.
    pub(super) fn running(&mut self, running: bool) {
        match self {
            Sink::Dialog(list) => list.set_empty_text(if running {
                "Searching, nothing found yet"
            } else {
                "Nothing found"
            }),
            Sink::Panel(list) => list.set_running(running),
        }
    }
}

/// A panel's results list, whatever search it is of.
fn results_in(panel: &Panel) -> Option<&BuiltInList> {
    panel
        .built_in_list()
        .filter(|list| list.kind() == BuiltIn::Results)
}

/// Takes a panel's results list away; whether it had one.
fn take_results(panel: &mut Panel) -> bool {
    results_in(panel).is_some() && panel.take_list_over().is_some()
}

impl App {
    // ---- Where the results are ----

    /// The panel whose shown tab lists the current results.
    pub(super) fn results_side(&self) -> Option<Side> {
        let id = self.searching.current.as_ref()?.id;
        Side::BOTH.into_iter().find(|side| {
            results_in(self.panel(*side)).is_some_and(|list| list.still_of(id).is_ok())
        })
    }

    /// The list that shows the current results, to write into: the
    /// dialog, open or parked, or a list in a panel, in a tab that is not
    /// shown too. `None` when nothing shows them.
    pub(super) fn results_sink(&mut self) -> Option<Sink<'_>> {
        let id = self.searching.current.as_ref()?.id;
        if self.results_list_mut().is_some() {
            return self.results_list_mut().map(Sink::Dialog);
        }
        if let Some(side) = self.results_side() {
            return self.panel_mut(side).built_in_list_mut().map(Sink::Panel);
        }
        self.tabs
            .parked_panels_mut()
            .filter_map(Panel::built_in_list_mut)
            .find(|list| list.still_of(id).is_ok())
            .map(Sink::Panel)
    }

    /// Whether the refining filter keeps some of the hits out of the rows.
    pub(super) fn refine_holds_back(&self) -> bool {
        let clock = self.clock.as_ref();
        self.searching.current.as_ref().is_some_and(|search| {
            search.refine.is_some()
                && search
                    .hits
                    .iter()
                    .any(|hit| !Self::shows_hit(search, hit, clock))
        })
    }

    /// Whether the panel list of the results is on the screen: its tab is
    /// shown, no viewer covers it, and its panel is one the layout shows.
    fn results_panel_seen(&self) -> Option<Side> {
        self.results_side().filter(|side| {
            self.viewing.is_none()
                && (self.settings.layout != Layout::Single || *side == self.active)
        })
    }

    /// Whether the search's progress and its end are not said: it was left,
    /// or its results were moved to a panel that does not show them now.
    pub(super) fn end_is_quiet(&self) -> bool {
        self.searching.current.as_ref().is_some_and(|search| {
            search.left || (search.in_panel && self.results_panel_seen().is_none())
        })
    }

    /// Draws the panel that lists the results again.
    pub(super) fn results_panel_redraw(&self) -> Vec<Effect> {
        self.results_panel_seen()
            .map(|side| Effect::Redraw(Redraw::Panel(side)))
            .into_iter()
            .collect()
    }

    /// The search failed: a panel list with no rows no longer says that it
    /// is searching.
    pub(super) fn results_panel_ended(&mut self) {
        if let Some(mut sink @ Sink::Panel(_)) = self.results_sink() {
            sink.running(false);
        }
    }

    /// Whether a first row arriving now is to be said: the panel list of
    /// the results is empty, in the active panel, with nothing over it.
    pub(super) fn first_row_wanted(&self) -> bool {
        self.results_panel_seen().is_some_and(|side| {
            side == self.active
                && self.panel(side).shown_list().is_empty()
                && self.dialogs.is_empty()
                && !self.in_preview()
                && !self.in_tree()
        })
    }

    /// Says the first row that arrived, once, when it was wanted
    /// ([`App::first_row_wanted`]): the next key then acts on a row the
    /// owner heard.
    pub(super) fn first_row_said(&self, wanted: bool) -> Vec<Effect> {
        let list = self.panel(self.active).shown_list();
        if !wanted || list.is_empty() {
            return Vec::new();
        }
        vec![Effect::Announce(Message::status(list.announce_focus()))]
    }

    // ---- Opening ----

    /// Results in this panel: the current results as a list over the
    /// active panel's folder, their marks and their focus kept, in place
    /// of the dialog or of the list in the other panel. Asked for again in
    /// the same panel, the count is said.
    pub(super) fn results_here(&mut self) -> Vec<Effect> {
        let Some(search) = self.searching.current.as_ref() else {
            return vec![self.say(Message::status(NO_SEARCH_YET))];
        };
        if !search.kind.goes_in_a_panel() {
            return vec![self.say(Message::warning(NOT_THIS_LIST))];
        }
        if let Some(in_the_way) = self.built_in_in_the_way() {
            return in_the_way;
        }
        let side = self.active;
        if self.dialogs.is_empty() && self.results_side() == Some(side) {
            return self.built_in_count_said(side);
        }
        let stand = self.results_stand();
        let mut effects = Vec::new();
        if self.results_on_top() {
            effects.extend(self.close_top());
        }
        self.drop_waiting();
        self.forget_heard();
        self.close_results_lists();
        self.results_belong(true);
        self.searching.stale_at = None;
        let held_back = self.refine_holds_back();
        let help = self.results_here_help();
        let page = self.panel(side).list().page_size();
        let Some(search) = self.searching.current.as_ref() else {
            return effects;
        };
        let rows = panel_rows(self.result_rows(search));
        let mut list = BuiltInList::results(search.id, words_of(&search.title), rows, help, page);
        list.set_running(search.running);
        list.set_held_back(held_back);
        if let Some(stand) = &stand {
            stand.restore(list.list_mut());
        }
        effects.extend(self.built_in_opens(side, list));
        effects
    }

    /// The results are shown again: in a panel or in the dialog. What the
    /// search says from now on is said there, though it was left before.
    pub(super) fn results_belong(&mut self, in_panel: bool) {
        if let Some(search) = self.searching.current.as_mut() {
            search.in_panel = in_panel;
            search.left = false;
        }
    }

    /// What F1 says first over the list: what works in it today.
    fn results_here_help(&self) -> String {
        let mut parts = self.keys_and_words(&[
            (ids::SELECT_TOGGLE, "marks"),
            (ids::SEARCH_PAUSE, "pauses the search"),
            (ids::CANCEL, "stops it"),
            (ids::SAY_STATUS, "says how it stands"),
        ]);
        parts.retain(|part| !part.is_empty());
        let keys = self.help_with_leaving(parts);
        format!("{keys} Files are not opened or changed here yet: Search results opens the dialog")
    }

    // ---- Leaving ----

    /// Takes every results list off the panels, in the tabs that are not
    /// shown too, with nothing said: the results move, or another search
    /// replaces them. Whether there was one.
    pub(super) fn close_results_lists(&mut self) -> bool {
        let mut closed = false;
        for side in Side::BOTH {
            closed |= take_results(self.panel_mut(side));
        }
        for panel in self.tabs.parked_panels_mut() {
            closed |= take_results(panel);
        }
        if closed {
            self.quick = None;
        }
        closed
    }

    /// Whether Stop search ends the running search: a walk Find files or a
    /// saved search made. The largest items and the newest files run to
    /// their end.
    fn can_stop(&self, search: &Search) -> bool {
        self.searching
            .asked
            .as_ref()
            .is_some_and(|(id, _)| *id == search.id)
    }

    /// A list went from a panel for good, whatever took it away. When it
    /// listed the current results, an action that waited is let go, and a
    /// running search stops: "Stopped at 12 found." is said here, so the
    /// search's own end is not.
    pub(in crate::app) fn results_left(&mut self, old: &BuiltInList) -> Vec<Effect> {
        if old.kind() != BuiltIn::Results || !self.is_of_current(old) {
            return Vec::new();
        }
        // The copy of the tab that a locked tab leaves behind.
        self.close_results_lists();
        self.drop_waiting();
        self.forget_heard();
        let Some(search) = self.searching.current.as_ref().filter(|s| s.running) else {
            return Vec::new();
        };
        let line = if self.can_stop(search) {
            let line = format!("Stopped at {} found.", grouped(search.found));
            self.request(Request::StopSearch);
            line
        } else {
            STILL_LOOKING.to_owned()
        };
        if let Some(search) = self.searching.current.as_mut() {
            search.left = true;
        }
        vec![self.say(Message::info(line))]
    }

    fn is_of_current(&self, list: &BuiltInList) -> bool {
        self.searching
            .current
            .as_ref()
            .is_some_and(|search| list.still_of(search.id).is_ok())
    }

    // ---- Keys and commands over the list ----

    /// Why this panel's results list cannot be acted on: its rows are of an
    /// earlier search. A list goes when its search is replaced, so this is
    /// the last guard, not something the owner is expected to hear.
    fn results_replaced(&self, side: Side) -> Option<ResultsReplaced> {
        let id = self.searching.current.as_ref()?.id;
        results_in(self.panel(side))?.still_of(id).err()
    }

    /// Pause search over a results list.
    pub(in crate::app) fn results_here_pause(&mut self, side: Side) -> Vec<Effect> {
        if let Some(replaced) = self.results_replaced(side) {
            return vec![self.say(Message::warning(replaced.to_string()))];
        }
        let fixed = self
            .searching
            .current
            .as_ref()
            .is_some_and(|search| search.running && !self.can_stop(search));
        if fixed {
            return vec![self.say(Message::status("This search cannot be paused."))];
        }
        self.pause_search()
    }

    /// Escape over a results list, before what Escape does over any list:
    /// an action that waits is let go, then a running search stops and the
    /// list stays. `None` when there is neither.
    pub(in crate::app) fn results_here_cancel(&mut self, side: Side) -> Option<Vec<Effect>> {
        if self.results_side() != Some(side) {
            return None;
        }
        if self.drop_waiting() {
            return Some(vec![self.say(Message::info(CHECK_STOPPED))]);
        }
        let search = self.searching.current.as_ref()?;
        if !search.running || !self.can_stop(search) {
            return None;
        }
        self.request(Request::StopSearch);
        Some(Vec::new())
    }

    /// Say Status over a results list: how the search stands with its
    /// count, then the marks and the focused row. "Searching, 4 found so
    /// far. 2 selected, on a.txt, 1 of 4".
    pub(in crate::app) fn results_here_status(&self, side: Side) -> Option<String> {
        let shown = results_in(self.panel(side))?;
        let search = self.searching.current.as_ref()?;
        if let Err(replaced) = shown.still_of(search.id) {
            return Some(replaced.to_string());
        }
        let found = grouped(search.found);
        let stopped = search.summary.as_ref().is_some_and(|s| s.cancelled);
        let state = if search.found == 0 && !search.paused && !stopped {
            shown.list().empty_text().to_owned()
        } else if search.paused {
            format!("Paused at {found} found")
        } else if search.running {
            format!("Searching, {found} found so far")
        } else if stopped {
            format!("Stopped at {found} found")
        } else {
            format!("{found} found")
        };
        let list = shown.list();
        let Some(row) = list.focused() else {
            return Some(if search.found == 0 {
                format!("{state}.")
            } else {
                format!("{state}. {}.", list.empty_text())
            });
        };
        let marked = list.selected_count();
        let on = if marked > 0 {
            format!("{} selected, on", grouped(marked as u64))
        } else {
            "On".to_owned()
        };
        Some(format!(
            "{state}. {on} {}, {}",
            row.label,
            list.position_text()
        ))
    }

    /// Why a command that runs over the other lists is refused over the
    /// results; `None` for any other. Find files would search the folder
    /// hidden beneath; the filter and the locked archives belong to the
    /// dialog so far; Hex mode with no viewer open would read the file
    /// under the cursor of the folder beneath.
    pub(in crate::app) fn results_here_refuses(&mut self, id: &CommandId) -> Option<Vec<Effect>> {
        if *id == ids::VIEWER_HEX {
            return Some(self.list_refuses(self.active, true));
        }
        let line = if *id == ids::FIND {
            THIS_SHOWS_LIST
        } else if [ids::SEARCH_LOCKED, ids::FILTER, ids::FILTER_CLEAR].contains(id) {
            NOT_IN_A_PANEL
        } else {
            return None;
        };
        Some(vec![self.say(Message::warning(line))])
    }

    /// Show picture over a results list: refused, since it would show the
    /// picture under the cursor of the folder beneath.
    pub(in crate::app) fn picture_over_results(&mut self, id: &CommandId) -> Option<Vec<Effect>> {
        let side = self.active;
        let over = *id == ids::VIEW_PICTURE
            && self.dialogs.is_empty()
            && self.viewing.is_none()
            && !self.in_preview()
            && self.shows_built_in(side, BuiltIn::Results);
        over.then(|| self.list_refuses(side, true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_search_and_the_newest_files_go_in_a_panel() {
        for kind in [ListKind::Search, ListKind::Newest] {
            assert!(kind.goes_in_a_panel(), "{kind:?}");
        }
        for kind in [
            ListKind::Labels,
            ListKind::Flat,
            ListKind::Collection("Trip photos".to_owned()),
            ListKind::Recent,
            ListKind::Compared,
            ListKind::DuplicateGroup,
        ] {
            assert!(!kind.goes_in_a_panel(), "{kind:?}");
        }
    }
}
