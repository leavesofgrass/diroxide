//! The trash browser (R25 3.3; lane A3, commit 89; answer 98): what is in
//! the system trash, newest first, each row its name first ("report.pdf,
//! deleted Tuesday, D:\work"), from the Go menu, the palette and the place
//! list's Trash row.
//!
//! - **Space** marks rows; **Enter** offers the actions for the marked
//!   rows, or the focused one: Restore, Delete for good, Empty the trash.
//! - **Restore** puts each item back where it was, never over a name that
//!   is taken: the plan leaves a taken name out and says so, the question
//!   starts on No ("Restore 3 items? No is the default. y or n"), and the
//!   result counts what was taken ("Restored 2 items. 1 name was taken.").
//! - **Delete for good** lists every item first, starts on No, and asks
//!   for the typed count over 1,000, as every permanent delete does;
//!   **Empty the trash** is the same over everything in it.
//! - **macOS** says "The trash cannot be listed on this system." and opens
//!   nothing.
//! - The listing runs off the input thread with a time limit; the list
//!   follows each restore or delete, the focus kept by item.
//!
//! **Trash in this panel** (lane LP1) shows the same items inside the
//! active panel, over its folder, as the first of the built-in lists
//! ([`BuiltInList`]): "Trash, 12 items, left panel". Its moves, marks,
//! sort, filter and leaving are those of every list in a panel
//! ([`plugin_lists`](super::plugin_lists)); here are its rows, Enter with
//! the browser's own actions and questions, and the delete keys, which
//! delete for good behind the same question. The two doors share one
//! listing: whatever reads the trash again brings the dialog and every
//! panel that shows it up to date, the focus and the marks kept by item,
//! and says nothing by itself.

use diroxide_core::names::display_name;
use diroxide_core::{
    Command, Effect, JobKind, JobRequest, Key, Layer, ListModel, ListRow, Message, Place, Redraw,
    Side,
};
use diroxide_ops::JobReport;
use diroxide_vfs::TrashedItem;

use super::{App, Purpose, Then};
use crate::commands::ids;
use crate::dialog::Dialog;
use crate::keymap::Lookup;
use crate::list_over::{BuiltIn, BuiltInList, BuiltInRow, ListOver, SortKey};
use crate::request::Request;

/// What the app keeps for the trash browser.
#[derive(Debug, Default)]
pub(super) struct TrashState {
    /// The items the last listing gave, newest first.
    items: Vec<TrashedItem>,
    /// Whether the browser opens when the listing comes (otherwise an
    /// open browser follows it).
    opening: bool,
    /// The panel the trash was asked for in, until the listing comes.
    asked_here: Option<Here>,
}

/// A panel as it was when the trash was asked for in it: the list opens
/// only where it was asked for, never over what came since.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Here {
    side: Side,
    tab: u64,
    place: Place,
    over: Option<(String, String)>,
}

/// What a dialog of the trash browser is for.
#[derive(Clone, Debug)]
pub(super) enum Wants {
    /// The browser itself.
    List,
    /// The actions on the chosen items, by their row ids.
    Actions {
        /// The chosen rows.
        rows: Vec<String>,
    },
}

/// A row's id: the trash's own id of the item, so the focus and the marks
/// follow it from one listing to the next.
fn row_id(item: &TrashedItem) -> String {
    item.id.as_os_str().to_string_lossy().into_owned()
}

impl App {
    /// The trash browser's commands; `None` for commands that are not its.
    pub(super) fn trash_dispatch(&mut self, command: &Command) -> Option<Vec<Effect>> {
        let id = &command.id;
        if *id == ids::TRASH_BROWSE_HERE {
            return Some(if self.dialogs.is_empty() {
                self.trash_here()
            } else {
                vec![self.say(Message::status("Close this dialog first."))]
            });
        }
        if *id != ids::TRASH_BROWSER && *id != ids::TRASH_EMPTY {
            return None;
        }
        if !self.dialogs.is_empty() && !self.trash_on_top() {
            return Some(vec![self.say(Message::status("Close this dialog first."))]);
        }
        if *id == ids::TRASH_EMPTY {
            return Some(self.empty_trash());
        }
        self.trash.opening = true;
        self.request(Request::ListTrash);
        Some(vec![self.say(Message::status("Reading the trash"))])
    }

    /// Whether the trash browser is the dialog on top.
    fn trash_on_top(&self) -> bool {
        matches!(
            self.opens.last().map(|o| &o.purpose),
            Some(Purpose::Trash(_))
        )
    }

    /// Where the open browser is in the dialogs.
    fn trash_list_index(&self) -> Option<usize> {
        self.opens
            .iter()
            .rposition(|o| matches!(&o.purpose, Purpose::Trash(w) if matches!(**w, Wants::List)))
    }

    /// The browser's rows, newest first.
    fn trash_list(&self) -> ListModel {
        let clock = std::sync::Arc::clone(&self.clock);
        let rows = self
            .trash
            .items
            .iter()
            .map(|item| ListRow::new(row_id(item), item.words(clock.as_ref())))
            .collect();
        let title = format!(
            "Trash, {}",
            diroxide_core::format::count(self.trash.items.len() as u64, "item", "items")
        );
        let mut list = ListModel::new(title).with_rows(rows);
        list.set_empty_text("The trash is empty.");
        list.set_help(
            "Space marks, Enter offers Restore, Delete for good and Empty the trash, Escape closes.",
        );
        list
    }

    /// The trash was listed: the browser or the panel's list opens where
    /// it was asked for, and every open one follows, the focus and the
    /// marks kept by item. A trash that cannot be listed says so whole,
    /// and the panel stays as it is.
    pub(super) fn trash_listed(&mut self, result: Result<Vec<TrashedItem>, String>) -> Vec<Effect> {
        let opening = std::mem::take(&mut self.trash.opening);
        let asked = self.trash.asked_here.take();
        let items = match result {
            Ok(items) => items,
            Err(sentence) => {
                return if opening || asked.is_some() {
                    vec![self.say(Message::info(sentence))]
                } else {
                    Vec::new()
                };
            }
        };
        self.trash.items = items;
        let mut effects = self.trash_panels_follow();
        effects.extend(self.trash_browser_listed(opening));
        if let Some(asked) = asked {
            effects.extend(self.trash_opens_here(&asked));
        }
        effects
    }

    /// The browser's part of a new listing: an open one follows it, or it
    /// opens when it was asked for.
    fn trash_browser_listed(&mut self, opening: bool) -> Vec<Effect> {
        if let Some(index) = self.trash_list_index() {
            let fresh = self.trash_list();
            if let Some((_, Dialog::Choose { list, .. })) = self.dialogs.get_mut(index) {
                let focus = list.focused().map(|r| r.id.clone());
                let marked: Vec<String> =
                    list.selected_ids().into_iter().map(str::to_owned).collect();
                let mut fresh = fresh;
                fresh.select_matching(|row| marked.contains(&row.id));
                if let Some(focus) = focus {
                    fresh.focus_id(&focus);
                }
                *list = fresh;
            }
            return vec![Effect::Redraw(Redraw::All)];
        }
        if !opening {
            return Vec::new();
        }
        if self.trash.items.is_empty() {
            return vec![self.say(Message::info("The trash is empty."))];
        }
        let list = self.trash_list();
        self.open_dialog(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::ACCEPT),
            },
            Purpose::Trash(Box::new(Wants::List)),
        )
    }

    // ---- Trash in this panel (lane LP1) ----

    /// Trash in this panel, and the reload key in that list: the trash is
    /// read, then shown in the active panel, or brought up to date where
    /// it is shown already.
    pub(super) fn trash_here(&mut self) -> Vec<Effect> {
        if self.viewing.is_some() {
            return vec![self.say(Message::status("Close the viewer first."))];
        }
        if self.in_preview() {
            let text = self.leave_first();
            return vec![self.say(Message::info(text))];
        }
        self.trash.asked_here = Some(self.here(self.active));
        self.request(Request::ListTrash);
        vec![self.say(Message::status("Reading the trash"))]
    }

    fn here(&self, side: Side) -> Here {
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

    /// Whether a panel shows the trash.
    fn shows_trash(&self, side: Side) -> bool {
        self.panel(side)
            .built_in_list()
            .is_some_and(|shown| shown.kind() == BuiltIn::Trash)
    }

    /// The items as the panel's rows: the dialog's words, the name apart
    /// so a letter jumps to it and the lines about one item name it alone.
    fn trash_rows(&self) -> Vec<BuiltInRow> {
        self.trash
            .items
            .iter()
            .map(|item| {
                let name = display_name(&item.name).into_owned();
                let words = item.words(self.clock.as_ref());
                let after = words
                    .strip_prefix(&format!("{name}, "))
                    .unwrap_or(&words)
                    .to_owned();
                let from = item
                    .original
                    .parent()
                    .map_or_else(String::new, |folder| folder.to_string());
                BuiltInRow {
                    id: row_id(item),
                    name,
                    details: vec![after],
                    keys: vec![SortKey::Time(item.deleted), SortKey::Text(from)],
                }
            })
            .collect()
    }

    /// Every panel that shows the trash takes the new listing, saying
    /// nothing; a panel whose rows did not change is not drawn again.
    fn trash_panels_follow(&mut self) -> Vec<Effect> {
        let mut effects = Vec::new();
        for side in Side::BOTH {
            if !self.shows_trash(side) {
                continue;
            }
            let rows = self.trash_rows();
            let changed = self
                .panel_mut(side)
                .built_in_list_mut()
                .is_some_and(|shown| shown.set_rows(rows));
            if changed && (side == self.active || !self.screen_reader) {
                effects.push(self.redraw_panel(side));
            }
        }
        effects
    }

    /// The listing came for the panel that asked: the list opens there
    /// with its landing line, or says its count when it was there already.
    /// Nothing opens when the panel was left or shows something else now;
    /// that is said, but not of a reload whose list was left meanwhile.
    fn trash_opens_here(&mut self, asked: &Here) -> Vec<Effect> {
        let side = asked.side;
        let shown = self.shows_trash(side);
        let as_asked = self.active == side
            && self.here(side) == *asked
            && self.dialogs.is_empty()
            && self.viewing.is_none()
            && !self.in_preview();
        if !as_asked {
            let reload = asked
                .over
                .as_ref()
                .is_some_and(|(owner, id)| owner.is_empty() && id == BuiltIn::Trash.id());
            return if shown || reload {
                Vec::new()
            } else {
                vec![self.say(Message::status("Trash not opened: the panel changed"))]
            };
        }
        if shown {
            let line = self
                .panel(side)
                .list_over()
                .map(ListOver::title_and_count)
                .unwrap_or_default();
            return vec![self.say(Message::info(line))];
        }
        let page = self.panel(side).list().page_size();
        let list = BuiltInList::new(BuiltIn::Trash, self.trash_rows(), self.trash_help(), page);
        let list = ListOver::BuiltIn(Box::new(list));
        let line = list.landing_line(side);
        if let Some(old) = self.panel_mut(side).show_list_over(list) {
            self.tell_closed(&old);
        }
        self.quick = None;
        let mut effects = self.leave_tree(false);
        effects.push(Effect::Redraw(Redraw::All));
        effects.push(self.say(Message::info(line)));
        effects
    }

    /// What F1 says first in the list, from the live keymap.
    fn trash_help(&self) -> String {
        self.help_with_leaving(self.keys_and_words(&[
            (
                ids::ENTER,
                "offers Restore, Delete for good and Empty the trash",
            ),
            (ids::SELECT_TOGGLE, "marks"),
            (ids::TRASH, "deletes for good, asked first"),
            (ids::SORT_LIST, "sorts the items"),
            (ids::FILTER, "filters the items"),
            (ids::RELOAD, "reads the trash again"),
        ]))
    }

    /// The items chosen in the panel's list, or what it says when it
    /// shows none.
    fn trash_chosen_here(&mut self, side: Side) -> Result<Vec<String>, Vec<Effect>> {
        let chosen = self
            .panel(side)
            .built_in_list()
            .map(BuiltInList::chosen)
            .unwrap_or_default();
        if chosen.is_empty() {
            let empty = self.panel(side).shown_list().empty_text().to_owned();
            return Err(vec![self.say(Message::status(empty))]);
        }
        Ok(chosen)
    }

    /// Enter in the panel's list: the browser's actions on the marked
    /// items, or the focused one.
    pub(super) fn trash_here_enter(&mut self, side: Side) -> Vec<Effect> {
        match self.trash_chosen_here(side) {
            Ok(rows) => self.trash_actions(rows),
            Err(said) => said,
        }
    }

    /// The delete keys in the panel's list: what is in the trash already
    /// can only go for good, behind the question that starts on No.
    pub(super) fn trash_here_delete(&mut self, side: Side) -> Vec<Effect> {
        match self.trash_chosen_here(side) {
            Ok(rows) => self.plan_trash(JobKind::Purge, &rows),
            Err(said) => said,
        }
    }

    /// The items the rows name, in the listing's order.
    fn trash_items(&self, rows: &[String]) -> Vec<TrashedItem> {
        self.trash
            .items
            .iter()
            .filter(|item| rows.contains(&row_id(item)))
            .cloned()
            .collect()
    }

    /// Enter in one of the browser's dialogs.
    pub(super) fn trash_accept(&mut self, wants: Wants, row: Option<String>) -> Vec<Effect> {
        match wants {
            Wants::List => {
                let rows: Vec<String> = match self.dialogs.last() {
                    Some((_, Dialog::Choose { list, .. })) => {
                        let marked: Vec<String> =
                            list.selected_ids().into_iter().map(str::to_owned).collect();
                        if marked.is_empty() {
                            row.into_iter().collect()
                        } else {
                            marked
                        }
                    }
                    _ => Vec::new(),
                };
                self.trash_actions(rows)
            }
            Wants::Actions { rows } => {
                let Some(action) = row else {
                    return Vec::new();
                };
                let mut effects = self.close_top();
                effects.extend(match action.as_str() {
                    "restore" => self.plan_trash(JobKind::Restore, &rows),
                    "purge" => self.plan_trash(JobKind::Purge, &rows),
                    "empty" => self.empty_trash(),
                    _ => Vec::new(),
                });
                effects
            }
        }
    }

    /// The actions for the chosen items: Restore and Delete for good,
    /// disabled with their reason when nothing is chosen, then Empty the
    /// trash.
    fn trash_actions(&mut self, rows: Vec<String>) -> Vec<Effect> {
        let chosen = rows.len() as u64;
        let what = diroxide_core::format::count(chosen, "item", "items");
        let mut restore = ListRow::new("restore", format!("Restore {what}"));
        let mut purge = ListRow::new("purge", format!("Delete {what} for good"));
        if chosen == 0 {
            restore = ListRow::new("restore", "Restore");
            purge = ListRow::new("purge", "Delete for good");
            for row in [&mut restore, &mut purge] {
                row.enabled = false;
                row.details.push("Space marks an item first.".to_owned());
            }
        }
        let mut empty = ListRow::new("empty", "Empty the trash");
        if self.trash.items.is_empty() {
            empty.enabled = false;
            empty.details.push("The trash is empty.".to_owned());
        }
        let title = if chosen == 1 {
            self.trash_items(&rows).first().map_or_else(
                || "Trash".to_owned(),
                |item| display_name(&item.name).into_owned(),
            )
        } else {
            format!("Trash, {what} marked")
        };
        let mut list = ListModel::new(title).with_rows(vec![restore, purge, empty]);
        list.set_help("Up and Down choose, Enter does it, Escape goes back to the trash.");
        self.open_dialog(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::ACCEPT),
            },
            Purpose::Trash(Box::new(Wants::Actions { rows })),
        )
    }

    /// A restore or a delete for good of the chosen items: planned off the
    /// input thread, then the plan's question, starting on No, as every
    /// job's.
    fn plan_trash(&mut self, kind: JobKind, rows: &[String]) -> Vec<Effect> {
        let items = self.trash_items(rows);
        if items.is_empty() {
            return vec![self.say(Message::status("Space marks an item first."))];
        }
        let job = self.next_job_id();
        let sources = items.iter().map(|item| item.original.clone()).collect();
        let request = JobRequest::new(job, kind, sources);
        self.note_plan_flow(&request, true);
        self.request(Request::PlanTrash { job, kind, items });
        Vec::new()
    }

    /// Empty the trash: every item, listed first, behind the question
    /// that starts on No and the typed count over 1,000.
    fn empty_trash(&mut self) -> Vec<Effect> {
        let job = self.next_job_id();
        let request = JobRequest::new(job, JobKind::Purge, Vec::new());
        self.note_plan_flow(&request, true);
        self.request(Request::PlanEmptyTrash { job });
        Vec::new()
    }

    /// A job ended that may have changed the trash (a restore, a delete
    /// for good, a move to the trash, an Undo, or any job that put
    /// something there): it is listed again when a list of it is open.
    pub(super) fn trash_job_ended(&mut self, report: &JobReport) {
        let changes = matches!(
            report.kind,
            JobKind::Restore | JobKind::Purge | JobKind::Trash | JobKind::Undo
        ) || !report.undo.trashed.is_empty();
        let open = self.trash_list_index().is_some()
            || Side::BOTH.into_iter().any(|side| self.shows_trash(side));
        if changes && open {
            self.request(Request::ListTrash);
        }
    }

    /// A tab came forward: when it shows the trash, the trash is listed
    /// again.
    pub(super) fn trash_tab_came(&mut self, side: Side) {
        if self.shows_trash(side) {
            self.request(Request::ListTrash);
        }
    }

    /// Space in the browser marks or unmarks the focused item and moves
    /// on.
    pub(super) fn trash_key(&mut self, key: &Key) -> Option<Vec<Effect>> {
        let Some(Purpose::Trash(wants)) = self.opens.last().map(|o| &o.purpose) else {
            return None;
        };
        if !matches!(**wants, Wants::List) {
            return None;
        }
        let layers = [Layer::Panel, Layer::List, Layer::Global];
        let toggles = matches!(
            self.keymap.lookup(&layers, key),
            Lookup::Command(id) if id == ids::SELECT_TOGGLE
        );
        if !toggles {
            return None;
        }
        let state = match self.dialogs.last_mut() {
            Some((_, Dialog::Choose { list, .. })) => {
                let state = list.toggle_selected();
                list.move_focus(diroxide_core::Move::Down);
                state
            }
            _ => None,
        };
        let word = match state {
            Some(true) => "Marked",
            Some(false) => "Unmarked",
            None => return Some(Vec::new()),
        };
        Some(vec![
            Effect::Redraw(Redraw::All),
            self.say(Message::status(word)),
        ])
    }

    /// Escape in the browser: it closes; nothing changed.
    pub(super) fn trash_escape(&mut self, wants: Wants) -> Vec<Effect> {
        match wants {
            Wants::List => vec![self.say(Message::info("Trash closed."))],
            Wants::Actions { .. } => Vec::new(),
        }
    }

    /// The flow of a job planned outside [`App::plan_job`]: its facts for
    /// the Jobs list, and the plan shown and confirmed when it comes.
    fn note_plan_flow(&mut self, request: &JobRequest, confirm: bool) {
        self.note_job_facts(request);
        self.flows.insert(
            request.id,
            super::Flow {
                side: self.active,
                note: None,
                then: Then::Report,
                confirm,
                kind: request.kind,
            },
        );
    }
}
