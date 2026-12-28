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
//!   which stops a running search: "Stopped at 12 found.", or for a walk
//!   with no count "Stopped. Nothing was listed." A list that only
//!   moves (to the other panel, back to the dialog) or whose search is
//!   replaced goes quietly, by [`App::close_results_lists`].
//! - **Reading (lane RP3b).** Enter, View, Refine, Show in its folder,
//!   Remove from results and the Actions list act on the rows here as in
//!   the dialog, each by its own arm of `panel_list_dispatch`.
//! - **File commands (lane RP4).** Copy, Move and Move to the trash act on
//!   the rows by the dialog's own guards ([`App::results_press_held`],
//!   [`App::result_job`]). A job that began here is noted in a table of its
//!   own; the list is looked at again when its plan arrives and at Yes
//!   ([`App::list_job_lost`]), and what comes after it reads that table.
//! - **Refusals.** Every other command that changes a file is refused, Undo
//!   too, and nothing reaches the folder hidden beneath.

use std::collections::HashSet;

use diroxide_config::Layout;
use diroxide_core::format::grouped;
use diroxide_core::{
    Command, CommandId, Effect, JobId, JobKind, ListModel, ListRow, Message, Move, Place, Redraw,
    Side,
};
use diroxide_ops::JobReport;

use super::super::plugin_lists::THIS_SHOWS_LIST;
use super::super::result_targets::{
    CHECK_STOPPED, LIST_CHANGED, ListJob, LostCheck, Stand, TargetAction, Waiting, Whereabouts,
};
use super::super::{App, Purpose};
use super::{ListKind, RowOn, STOPPED_UNLISTED, next_left};
use crate::commands::ids;
use crate::dialog::Dialog;
use crate::list_over::{BuiltIn, BuiltInList, BuiltInRow, ResultsReplaced};
use crate::panel::Panel;
use crate::request::Request;

/// Said when no search was made yet.
pub(super) const NO_SEARCH_YET: &str = "No search yet. Find files starts one.";
/// Said for a list that is not a search's.
const NOT_THIS_LIST: &str = "Not for this list yet.";
/// Said for what works on the results in the dialog and not here yet.
const NOT_IN_A_PANEL: &str = "Not in a panel yet. Search results opens the dialog.";

/// Said for Undo: it asks nothing, and could change the folder beneath
/// the list, which he cannot see.
const NO_UNDO_HERE: &str = "Undo is not run over a list. Leave it first.";

/// The commands that act on the rows of a results list in a panel.
const ON_THE_ROWS: [CommandId; 10] = [
    ids::ENTER,
    ids::VIEW,
    ids::COPY,
    ids::MOVE,
    ids::TRASH,
    ids::FILTER,
    ids::FILTER_CLEAR,
    ids::CONTEXT_MENU,
    ids::SEARCH_SHOW_IN_FOLDER,
    ids::SEARCH_REMOVE_ROW,
];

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

    /// Puts one row in the place of the one with its id, its mark and the
    /// focus kept; a row that is not in the list is not added.
    pub(super) fn replace_row(&mut self, row: ListRow) {
        match self {
            Sink::Dialog(list) => {
                if let Some(at) = list.rows().iter().position(|r| r.id == row.id) {
                    list.set_row(at, row);
                }
            }
            Sink::Panel(list) => {
                list.replace_row(panel_row(row));
            }
        }
    }

    /// Puts the focus on the row with this id, or on the first row.
    pub(super) fn focus(&mut self, row: Option<&str>) {
        let list = match self {
            Sink::Dialog(list) => list,
            Sink::Panel(list) => list.list_mut(),
        };
        if !row.is_some_and(|row| list.focus_id(row)) {
            list.move_focus(Move::Home);
        }
    }

    /// Where the focus goes when a job's rows leave the list: the row after
    /// the first of them, else the one before it. When he moved to another
    /// row since the command, and that row stays, the focus stays with him.
    /// `then` is the row it was on when the command was pressed.
    fn next_after(&self, gone: &HashSet<String>, then: Option<&str>) -> Option<String> {
        let list = match self {
            Sink::Dialog(list) => &**list,
            Sink::Panel(list) => list.list(),
        };
        if let Some(on) = list.focused()
            && !gone.contains(&on.id)
            && Some(on.id.as_str()) != then
        {
            return Some(on.id.clone());
        }
        let first = list.rows().iter().position(|row| gone.contains(&row.id));
        next_left(list, first, gone)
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

    /// Words a list with no rows for a walk whose hits come at its end.
    /// After a stop the panel's title says "none shown", not "none found":
    /// what the walk found was held back.
    fn unlisted(&mut self, words: &str, stopped: bool) {
        match self {
            Sink::Dialog(list) => list.set_empty_text(words),
            Sink::Panel(list) => {
                if stopped {
                    list.set_running(false);
                    list.set_held_back(true);
                }
                list.list_mut().set_empty_text(words);
            }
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

    /// The active panel, when its shown list is of the current results and
    /// nothing is over it: a command acts on that list's rows.
    pub(super) fn results_panel_over(&self) -> Option<Side> {
        self.results_side().filter(|side| {
            *side == self.active
                && self.dialogs.is_empty()
                && self.viewing.is_none()
                && !self.in_preview()
        })
    }

    /// The list of the results that a command acts on: the dialog on top,
    /// or the list in the active panel with nothing over it.
    pub(super) fn results_list(&self) -> Option<&ListModel> {
        if self.results_on_top() {
            return match self.dialogs.last() {
                Some((_, Dialog::Choose { list, .. })) => Some(list),
                _ => None,
            };
        }
        self.results_panel_over()
            .map(|side| self.panel(side).shown_list())
    }

    /// The id of the result under the cursor, in the dialog on top or in
    /// the active panel.
    pub(super) fn results_row(&self) -> Option<String> {
        if self.results_on_top() {
            return self.top_row_id();
        }
        let side = self.results_panel_over()?;
        results_in(self.panel(side))?
            .focused_id()
            .map(str::to_owned)
    }

    /// Whether the refining filter keeps some of the hits out of the rows;
    /// the ones the owner removed are gone, not hidden.
    pub(super) fn refine_holds_back(&self) -> bool {
        let clock = self.clock.as_ref();
        self.searching.current.as_ref().is_some_and(|search| {
            search.refine.is_some()
                && search
                    .hits
                    .iter()
                    .filter(|hit| !search.removed.contains(&hit.id()))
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

    /// Words the list for a walk whose hits come at its end, while it has
    /// none: after every change of its state, and after its rows were
    /// built again.
    pub(super) fn word_unlisted(&mut self) {
        let Some(search) = self.searching.current.as_ref() else {
            return;
        };
        let Some(words) = search.unlisted_words() else {
            return;
        };
        let stopped = search.stopped;
        if let Some(mut sink) = self.results_sink() {
            sink.unlisted(words, stopped);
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
        if let Some(words) = search.unlisted_words() {
            Sink::Panel(&mut list).unlisted(words, search.stopped);
        }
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
        let mut help = self.help_with_leaving(parts);
        let opens = self.keys_and_words(&[
            (ids::ENTER, "opens"),
            (ids::VIEW, "views"),
            (ids::COPY, "copies"),
            (ids::MOVE, "moves"),
            (ids::TRASH, "moves to the trash"),
            (ids::CONTEXT_MENU, "lists actions"),
        ]);
        if !opens.is_empty() {
            help.push_str(&format!(" {}.", opens.join(", ")));
        }
        help.push_str(" Edit and Delete for good: Search results opens the dialog");
        help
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
        let mut effects = self.check_stopped_said();
        self.forget_heard();
        let Some(search) = self.searching.current.as_ref().filter(|s| s.running) else {
            return effects;
        };
        let found = grouped(search.found);
        self.request(Request::StopSearch);
        let line = if self.end_unlisted() {
            format!("{STOPPED_UNLISTED}.")
        } else {
            format!("Stopped at {found} found.")
        };
        if let Some(search) = self.searching.current.as_mut() {
            search.left = true;
        }
        effects.push(self.say(Message::info(line)));
        effects
    }

    /// Lets a waiting action of a panel list go because the list is left,
    /// for the other panel or for good, and says so once: "Check stopped.
    /// Nothing was done." Nothing when none waited.
    pub(in crate::app) fn check_stopped_said(&mut self) -> Vec<Effect> {
        let in_panel = self
            .searching
            .waiting
            .as_ref()
            .is_some_and(|w| matches!(w.stand.at, Whereabouts::Panel { .. }));
        let dropped = self.drop_waiting() && in_panel;
        if self.searching.check_lost.take().is_none() && !dropped {
            return Vec::new();
        }
        vec![self.say(Message::info(CHECK_STOPPED))]
    }

    /// Looks where the cursor of the results list in the active panel is,
    /// after every event and command: on another row than before, whatever
    /// moved it there, that row's file is checked after a rest, and an
    /// action that waited is let go.
    pub(in crate::app) fn follow_results_row(&mut self) {
        let on = self.results_row_on();
        if on != self.searching.row_on {
            if on.is_some() {
                self.searching.stale_at = Some(self.now());
            }
            self.searching.row_on = on;
        }
        self.drop_moved_waiting();
        self.forget_left_heard();
    }

    /// Forgets the "Press again to go on." said over a list in a panel once
    /// that list is not under his hands as it was then: another row, a
    /// dialog or the viewer over it, the other panel, another tab, another
    /// list. The next press says the line again (lane RP4).
    fn forget_left_heard(&mut self) {
        let Some(heard) = self.searching.heard.as_ref() else {
            return;
        };
        let Whereabouts::Panel { side, .. } = heard.stand.at else {
            return;
        };
        if self.results_panel_over() != Some(side)
            || self.in_tree()
            || self.results_stand().as_ref() != Some(&heard.stand)
        {
            self.forget_heard();
        }
    }

    /// Keeps that a waiting action of a panel list was let go by something
    /// other than a command: a dialog that opened, rows that left. A move
    /// of the cursor over the list is not noted, since the row it goes to
    /// is said.
    pub(super) fn note_lost(&mut self, waiting: &Waiting) {
        if !matches!(waiting.stand.at, Whereabouts::Panel { .. }) {
            return;
        }
        let same_search = self
            .searching
            .current
            .as_ref()
            .is_some_and(|search| search.id == waiting.search);
        let rows_there = self.results_side().is_none_or(|side| {
            let list = self.panel(side).shown_list();
            let shown: HashSet<&str> = list.rows().iter().map(|row| row.id.as_str()).collect();
            waiting
                .stand
                .rows
                .iter()
                .all(|row| shown.contains(row.as_str()))
        });
        let list_changed = !same_search || !rows_there;
        if !list_changed && self.results_panel_over() == Some(waiting.side) {
            return;
        }
        self.searching.check_lost = Some(LostCheck {
            search: waiting.search,
            job: matches!(waiting.action, TargetAction::Job(_)),
            list_changed,
        });
    }

    /// The end of a command or an event that let a waiting action go. The
    /// list changed: said so. A command left the list by a way that did not
    /// say it (another tab, the dialog), or let a file job go: "Check
    /// stopped. Nothing was done." Quiet when only View waited and he
    /// stays on the list, and when the next action waits already.
    pub(in crate::app) fn check_lost_said(&mut self) -> Vec<Effect> {
        let Some(lost) = self.searching.check_lost.take() else {
            return Vec::new();
        };
        let same_search = self
            .searching
            .current
            .as_ref()
            .is_some_and(|search| search.id == lost.search);
        if lost.list_changed || !same_search {
            return vec![self.say(Message::info(LIST_CHANGED))];
        }
        let on_the_list = self.results_side() == Some(self.active) && !self.in_preview();
        if on_the_list && (!lost.job || self.searching.waiting.is_some()) {
            return Vec::new();
        }
        self.check_stopped_said_now()
    }

    fn check_stopped_said_now(&mut self) -> Vec<Effect> {
        self.drop_waiting();
        vec![self.say(Message::info(CHECK_STOPPED))]
    }

    fn results_row_on(&self) -> Option<RowOn> {
        let search = self.searching.current.as_ref()?.id;
        let side = self.results_panel_over().filter(|_| !self.in_tree())?;
        let panel = self.panel(side);
        Some(RowOn {
            search,
            side,
            tab: panel.tab_id(),
            row: results_in(panel)?.focused_id()?.to_owned(),
        })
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
        if !search.running {
            return None;
        }
        Some(self.stop_search())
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
        if let Some(words) = search.unlisted_words() {
            return Some(format!("{words}."));
        }
        let found = grouped(search.found);
        let stopped = search.summary.as_ref().is_some_and(|s| s.cancelled);
        let mut state = if search.found == 0 && !search.paused && !stopped {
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
        if search.refine.is_some() && search.found > 0 {
            state.push_str(&format!(", refine shows {}", grouped(list.len() as u64)));
        }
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
    /// hidden beneath, and Undo would change it unheard; the locked
    /// archives belong to the dialog so far.
    pub(in crate::app) fn results_here_refuses(&mut self, id: &CommandId) -> Option<Vec<Effect>> {
        if let Some(replaced) = self.results_replaced(self.active)
            && ON_THE_ROWS.contains(id)
        {
            return Some(vec![self.say(Message::warning(replaced.to_string()))]);
        }
        let line = if *id == ids::FIND {
            THIS_SHOWS_LIST
        } else if *id == ids::UNDO {
            NO_UNDO_HERE
        } else if *id == ids::SEARCH_LOCKED {
            NOT_IN_A_PANEL
        } else {
            return None;
        };
        Some(vec![self.say(Message::warning(line))])
    }

    // ---- What acts on the rows (lane RP3b) ----

    /// Enter over a results list, as in the dialog.
    pub(in crate::app) fn results_here_enter(&mut self) -> Vec<Effect> {
        self.open_result()
    }

    /// View over a results list: the focused file is checked, then it
    /// opens at the match.
    pub(in crate::app) fn results_here_view(&mut self) -> Vec<Effect> {
        self.check_focused_then(&ids::VIEW, TargetAction::View)
    }

    /// The filter key over a results list: the dialog's own refine prompt.
    pub(in crate::app) fn results_here_refine(&mut self) -> Vec<Effect> {
        self.refine_prompt()
    }

    /// Clear filter over a results list: the refine comes off.
    pub(in crate::app) fn results_here_refine_off(&mut self) -> Vec<Effect> {
        let refined = self
            .searching
            .current
            .as_ref()
            .is_some_and(|search| search.refine.is_some());
        if !refined {
            return vec![self.say(Message::status("No refine to clear."))];
        }
        self.refine_with(None)
    }

    /// Show in its folder over a results list.
    pub(in crate::app) fn results_here_show_in_folder(&mut self) -> Vec<Effect> {
        self.show_result_in_folder()
    }

    /// Remove from results over a results list.
    pub(in crate::app) fn results_here_remove(&mut self) -> Vec<Effect> {
        self.remove_results()
    }

    // ---- The file commands (lane RP4) ----

    /// What a press over a results list in the active panel goes through
    /// before anything else, as in the dialog. Whether it does nothing.
    pub(in crate::app) fn results_here_held(&mut self, id: &CommandId) -> bool {
        let stand = self.results_here_stand();
        self.results_press_held(id, stand.as_ref())
    }

    /// Where the results stand, only when that is the list in the active
    /// panel with nothing over it.
    fn results_here_stand(&self) -> Option<Stand> {
        let side = self.results_panel_over().filter(|_| !self.in_tree())?;
        self.results_stand()
            .filter(|stand| matches!(stand.at, Whereabouts::Panel { side: on, .. } if on == side))
    }

    /// Copy, Move and Move to the trash over a results list: the marked
    /// rows, or the focused one, by the dialog's own checks. Never the
    /// folder beneath: with no list to act on, nothing is done.
    pub(in crate::app) fn results_here_job(
        &mut self,
        id: &CommandId,
        kind: JobKind,
    ) -> Vec<Effect> {
        match self.results_here_stand() {
            Some(stand) => self.result_job(id, kind, Some(stand)),
            None => vec![self.say(Message::warning(THIS_SHOWS_LIST))],
        }
    }

    /// Notes the job that a checked command of a panel list began, if one
    /// did: the flow that was not there before.
    pub(super) fn note_list_job(
        &mut self,
        kind: JobKind,
        stand: &Stand,
        places: Vec<Place>,
        before: &HashSet<JobId>,
    ) {
        let Whereabouts::Panel { side, tab } = stand.at else {
            return;
        };
        let Some(job) = self.flows.keys().find(|job| !before.contains(job)).copied() else {
            return;
        };
        let flows = &self.flows;
        self.searching
            .list_jobs
            .retain(|job, _| flows.contains_key(job));
        self.searching.list_jobs.insert(
            job,
            ListJob {
                search: stand.search,
                kind,
                places,
                side,
                tab,
                focused: stand.focused.clone(),
            },
        );
    }

    /// Part of a list's job goes on as a job of its own: the files on a
    /// drive with no trash, deleted for good if he says yes. They leave the
    /// first job's files.
    pub(in crate::app) fn split_list_job(&mut self, job: JobId, into: JobId, places: &[Place]) {
        let Some(first) = self.searching.list_jobs.get_mut(&job) else {
            return;
        };
        let mut second = first.clone();
        first.places.retain(|place| !places.contains(place));
        second.places = places.to_vec();
        self.searching.list_jobs.insert(into, second);
    }

    /// Why a job that began on a results list in a panel does not go on:
    /// the list changed, or he left it. `None` when it still stands, and
    /// for every other job. Asked when its plan arrives and at Yes, so he
    /// acts only on rows that are still in front of him.
    pub(in crate::app) fn list_job_lost(&self, job: JobId) -> Option<&'static str> {
        let entry = self.searching.list_jobs.get(&job)?;
        let search = self
            .searching
            .current
            .as_ref()
            .filter(|search| search.id == entry.search);
        let Some(search) = search else {
            return Some(LIST_CHANGED);
        };
        let here = self.active == entry.side
            && self.results_side() == Some(entry.side)
            && self.panel(entry.side).tab_id() == entry.tab
            && self.viewing.is_none()
            && !self.in_preview()
            && !self.in_tree();
        if !here {
            return Some(CHECK_STOPPED);
        }
        let shown: HashSet<&Place> = self
            .panel(entry.side)
            .shown_list()
            .rows()
            .iter()
            .filter_map(|row| search.hits.get(&row.id))
            .map(|hit| &hit.place)
            .collect();
        let all_there = entry.places.iter().all(|place| shown.contains(place));
        (!all_there).then_some(LIST_CHANGED)
    }

    /// A job was planned while a results list hid this panel's folder: a
    /// Retry from the Jobs list, or the list's own.
    pub(in crate::app) fn note_job_over_list(&mut self, job: JobId, side: Side) {
        if self.results_side() == Some(side) {
            self.searching.over_list_jobs.insert(job);
        }
    }

    /// A job ended: what the list it began on is to know, taken once, and
    /// whether the folder beneath a list keeps its marks and its cursor.
    pub(in crate::app) fn list_job_ended(&mut self, job: JobId) -> (Option<ListJob>, bool) {
        let entry = self.searching.list_jobs.remove(&job);
        let over = self.searching.over_list_jobs.remove(&job);
        let spared = over || entry.is_some();
        (entry, spared)
    }

    /// The end line of a job from a results list in a panel: the rows of
    /// what was moved or trashed leave the list, whichever shows it now,
    /// and the row then focused is said after the line when that list is
    /// under his hands. The line alone in every other case; it is never
    /// left out.
    pub(in crate::app) fn list_job_rows(
        &mut self,
        entry: &ListJob,
        report: &JobReport,
        line: String,
    ) -> String {
        let gone = entry.gone(report);
        let Some(search) = self
            .searching
            .current
            .as_mut()
            .filter(|search| search.id == entry.search)
        else {
            return line;
        };
        let rows: HashSet<String> = search
            .hits
            .iter()
            .filter(|hit| gone.contains(&hit.place))
            .map(|hit| hit.id())
            .filter(|id| !search.removed.contains(id))
            .collect();
        if rows.is_empty() {
            return line;
        }
        search.removed.extend(rows.iter().cloned());
        let waiting = self.searching.waiting.as_ref().map(|waiting| LostCheck {
            search: waiting.search,
            job: matches!(waiting.action, TargetAction::Job(_)),
            list_changed: true,
        });
        let next = self
            .results_sink()
            .and_then(|sink| sink.next_after(&rows, entry.focused.as_deref()));
        self.results_rebuilt(next.as_deref());
        self.results_focus_moved();
        // A check that waited for the rows as they were: said so.
        if waiting.is_some() && self.searching.waiting.is_none() {
            self.searching.check_lost = waiting;
        }
        if self.results_panel_over().is_none() || self.in_tree() {
            return line;
        }
        self.then_focused_row(&line)
    }

    /// From a results list to a file's folder: the list closes first, by
    /// its one way out, also when that folder is the one beneath it. Only
    /// then does the folder's cursor move, and the folder's line is said.
    pub(in crate::app) fn list_to_folder(
        &mut self,
        side: Side,
        folder: Place,
        name: String,
    ) -> Vec<Effect> {
        let mut effects = self.close_panel_list(side, true);
        if &folder != self.panel(side).place() {
            effects.extend(self.open(side, folder, Some(name)));
            return effects;
        }
        self.panel_mut(side).list_mut().focus_id(&name);
        let line = self.folder_landing(side);
        effects.push(Effect::Redraw(Redraw::All));
        effects.push(self.say(Message::info(line)));
        effects.extend(self.focus_effects(side));
        effects
    }

    /// The viewer that a results list opened closed: back on that list, its
    /// row said once. `None` when the list is no longer there.
    pub(in crate::app) fn back_on_results(&mut self, side: Side) -> Option<Vec<Effect>> {
        if self.results_side() != Some(side) {
            return None;
        }
        self.active = side;
        let mut effects = vec![Effect::Redraw(Redraw::All)];
        effects.extend(self.focus_effects(side));
        Some(effects)
    }

    /// The Actions list over a results list: only what works there now, in
    /// a list of its own.
    pub(in crate::app) fn results_here_menu(&mut self, side: Side) -> Vec<Effect> {
        let Some(search) = self.searching.current.as_ref() else {
            return Vec::new();
        };
        let has_rows = !self.panel(side).shown_list().is_empty();
        let refined = search.refine.is_some();
        let pause = if search.paused { "Go on" } else { "Pause" };
        let rows: Vec<ListRow> = [
            (has_rows, ids::VIEW, "View"),
            (has_rows, ids::SEARCH_SHOW_IN_FOLDER, "Show in its folder"),
            (has_rows, ids::COPY, "Copy to other panel"),
            (has_rows, ids::MOVE, "Move to other panel"),
            (has_rows, ids::TRASH, "Move to the trash"),
            (true, ids::FILTER, "Refine"),
            (refined, ids::FILTER_CLEAR, "Clear refine"),
            (has_rows, ids::SEARCH_REMOVE_ROW, "Remove from results"),
            (search.running, ids::SEARCH_PAUSE, pause),
            (true, ids::SEARCH_RESULTS, "Search results"),
        ]
        .into_iter()
        .filter(|(works, ..)| *works)
        .map(|(_, id, name)| {
            let row = ListRow::new(id.as_str(), name);
            let key = self.key(&id);
            if key.is_empty() {
                row
            } else {
                row.with_details([key])
            }
        })
        .collect();
        let mut list = ListModel::new("Actions on the results").with_rows(rows);
        list.set_help("Actions for the results list. Enter runs one.");
        self.open_dialog(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::CONTEXT_MENU),
            },
            Purpose::ResultsHereMenu,
        )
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
