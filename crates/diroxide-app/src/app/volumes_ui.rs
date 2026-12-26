//! The Volumes list (R25 3.1; lane A3, commit 88): one list from the Go
//! menu and the palette over three sources, the local drives and mounts,
//! each plugin's storages and the devices the Volume actions plugin
//! reports, every row its state first ("Mounted: Backup, removable, 412
//! GB free"; "Connected: build, sftp, 1.2 TB free"; "Not mounted: Backup,
//! removable, 931 GB").
//!
//! - Free space is asked off the input thread, each row's answer said in
//!   place as it comes. A slow volume says "checking free space" until it
//!   answers, however late (alpha 6, lane VF); one that has not answered
//!   in thirty seconds says "free space not known", never zero. An answer
//!   for a list that was closed is dropped. A drive's media is never read.
//! - **Enter** offers the row's actions: Open, Mount, Unmount, Eject,
//!   Hide. An action the Volume actions plugin would do, when it is not
//!   here, is shown unavailable with its reason ("Eject needs the Volume
//!   actions plugin."), and Enter on it says the reason and offers the
//!   example plugins, asked first.
//! - **Hide** keeps the row's device or place in the "Hidden volumes"
//!   setting; the list leaves it out until it is removed there.
//! - Unmount, Eject and Mount run the plugin's own command with the row's
//!   identity as its selection; a busy volume is never forced, and the
//!   plugin's sentence says so. The list follows when the command ends.
//!
//! **Volumes in this panel** (alpha 7, lane LP2) shows the same rows
//! inside the active panel, over its folder, as the second of the built-in
//! lists ([`BuiltInList`]): "Volumes, 5 items, left panel". Its moves,
//! sort, filter and leaving are those of every list in a panel
//! ([`plugin_lists`](super::plugin_lists)); here are its rows, Enter with
//! the dialog's own actions, and its reload. The two doors share one
//! listing, and its answers reach the dialog and every panel that shows
//! it.
//!
//! - A row that fills in stays where it is: only Reload and the Sort
//!   commands put the rows in order. The row under the cursor is said once
//!   when its words change, and only when the cursor is there: the panel
//!   active, with no dialog, viewer, preview or tree in front.
//! - A listing nobody asked for (a tab that came forward, a volume hidden,
//!   an action that ended) keeps what each row said until its new answer
//!   comes, so nothing is said twice.

use std::collections::HashMap;

use diroxide_core::{
    Command, CommandId, Effect, EntryKind, Key, Layer, ListModel, ListRow, Message, Place,
    PlaceKind, Redraw, Side,
};
use diroxide_vfs::{SpaceAnswer, VolumeAction, VolumeAnswer, VolumeRow, VolumeState, VolumeTools};

use super::plugin_lists::Here;
use super::{App, Purpose};
use crate::commands::ids;
use crate::dialog::Dialog;
use crate::keymap::Lookup;
use crate::list_over::{BuiltIn, BuiltInList, BuiltInRow, SortKey};
use crate::panel::Load;
use crate::plugins::catalog::{self, ItemState};
use crate::request::Request;

/// The Volume actions plugin's id.
const PLUGIN: &str = "volume-actions";

/// What the app keeps for the Volumes list.
#[derive(Debug, Default)]
pub(super) struct VolumesState {
    /// The rows of the last listing, in order, as they are said now.
    rows: Vec<VolumeRow>,
    /// The same rows as they were listed, before any answer: an answer is
    /// taken in by the row as listed.
    listed: Vec<VolumeRow>,
    /// Each volume by its key as it last answered: a reload sorts by what
    /// was known while the new answers are on their way.
    answered: HashMap<String, VolumeRow>,
    /// The listing the rows and their answers belong to: an answer for an
    /// older one is dropped.
    generation: u64,
    /// Whether the list opens when the rows come.
    opening: bool,
    /// Whether the listing on its way keeps what each row said until its
    /// new answer comes.
    keeping: bool,
    /// The panel the volumes were asked for in, until the listing comes.
    asked_here: Option<Here>,
    /// Whether the go-to-place list asked for the rows this session.
    asked_for_places: bool,
}

/// What a dialog of the Volumes list is for.
#[derive(Clone, Debug)]
pub(super) enum Wants {
    /// The list itself.
    List,
    /// A row's actions, by its key.
    Actions {
        /// The row's key.
        key: String,
        /// The panel whose list asked; `None` from the dialog.
        from: Option<Side>,
    },
}

/// Why the volumes are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    /// The dialog's command: it opens when the rows come.
    ToOpen,
    /// The owner asked, for a panel or again: each row is checked anew.
    Asked,
    /// Nobody asked: the rows keep what they said until the new answers.
    Quiet,
}

/// The volumes' rows as a panel's list: the whole sentence, its state
/// first, is the row's name, and the Name sort goes by the volume's own
/// name. A row still asking sorts by what it last answered.
fn panel_rows(rows: &[VolumeRow], answered: &HashMap<String, VolumeRow>) -> Vec<BuiltInRow> {
    rows.iter()
        .map(|row| {
            let id = row.key();
            let known = if row.space == SpaceAnswer::Asking {
                answered.get(&id).unwrap_or(row)
            } else {
                row
            };
            let free = match known.space {
                SpaceAnswer::Known { free, .. } if row.state != VolumeState::NotMounted => {
                    Some(free)
                }
                _ => None,
            };
            BuiltInRow {
                id,
                name: row.words(),
                sort_name: Some(known.name.clone()),
                details: vec![row.detail()],
                keys: vec![
                    SortKey::Text(row.state.word().to_owned()),
                    SortKey::Number(free),
                ],
            }
        })
        .collect()
}

impl App {
    /// The Volumes list's command; `None` for commands that are not its.
    pub(super) fn volumes_dispatch(&mut self, command: &Command) -> Option<Vec<Effect>> {
        let here = command.id == ids::VOLUMES_BROWSE_HERE;
        if command.id != ids::VOLUMES && !here {
            return None;
        }
        if !self.dialogs.is_empty() {
            return Some(vec![self.say(Message::status("Close this dialog first."))]);
        }
        if here {
            return Some(self.volumes_here());
        }
        let mut effects = vec![self.say(Message::status("Reading the volumes"))];
        effects.extend(self.ask_volumes(Reading::ToOpen));
        Some(effects)
    }

    /// Asks for the rows: the devices first, through the Volume actions
    /// plugin's List devices when it is here, then the runtime's rows,
    /// the hidden ones left out.
    fn ask_volumes(&mut self, why: Reading) -> Vec<Effect> {
        self.volumes.generation += 1;
        self.volumes.keeping = why == Reading::Quiet;
        // A quiet reading never takes away the dialog that is on its way.
        self.volumes.opening |= why == Reading::ToOpen;
        let devices = self.volume_devices_command();
        match devices.and_then(|id| self.start_devices_run(&id)) {
            Some(started) => started,
            None => {
                self.volume_devices_came(Vec::new());
                Vec::new()
            }
        }
    }

    /// The devices the Volume actions plugin listed, one JSON line each
    /// (none when it is not here): the rows are asked for now.
    pub(super) fn volume_devices_came(&mut self, devices: Vec<String>) {
        // Each listing has a number of its own, so an answer never meets
        // the rows of another.
        self.volumes.generation += 1;
        self.request(Request::Volumes {
            generation: self.volumes.generation,
            hidden: self.settings.hidden_volumes.clone(),
            devices,
            spaces: true,
        });
    }

    /// A place on this computer to give the Volume actions plugin's
    /// commands as their panels: the active panel's, the other's, or the
    /// home folder. A folder hidden under a list is told to no plugin.
    pub(super) fn local_context_place(&self) -> Option<Place> {
        [self.active, self.active.other()]
            .into_iter()
            .filter(|side| !self.folder_under_list(*side))
            .map(|side| self.panel(side).place())
            .find(|place| place.kind() == PlaceKind::Local)
            .cloned()
            .or_else(|| self.home.clone())
    }

    /// The Volume actions plugin's command for an action on this
    /// computer, when it is enabled here: `eject-windows` on Windows.
    fn volume_command(&self, action: VolumeAction) -> Option<CommandId> {
        let local = match action {
            VolumeAction::Mount => "mount",
            VolumeAction::Unmount => "unmount",
            VolumeAction::Eject if cfg!(windows) => "eject-windows",
            VolumeAction::Eject => "eject",
            VolumeAction::Open | VolumeAction::Hide => return None,
        };
        let id = CommandId::new(format!("{PLUGIN}.{local}")).ok()?;
        let (item, entry) = self.plugins.catalog.any_command(&id)?;
        (matches!(item.state, ItemState::Enabled) && !entry.other_system).then_some(id)
    }

    /// The rows of the last listing, for the go-to-place list.
    pub(super) fn volume_rows(&self) -> &[VolumeRow] {
        &self.volumes.rows
    }

    /// The go-to-place list reads the volumes once a session, quietly,
    /// without List devices: its rows come as the list is open.
    pub(super) fn ask_volumes_for_places(&mut self) {
        if !self.volumes.rows.is_empty() || self.volumes.asked_for_places {
            return;
        }
        // The panel's own reading brings the rows, with their answers.
        if self.volumes.asked_here.is_some() || self.volumes_in_a_tab() {
            return;
        }
        self.volumes.asked_for_places = true;
        self.volumes.generation += 1;
        self.volumes.opening = false;
        // No drive is asked for its label or free space here: the rows
        // are what the places list already knows, and the plugins'.
        self.request(Request::Volumes {
            generation: self.volumes.generation,
            hidden: self.settings.hidden_volumes.clone(),
            devices: Vec::new(),
            spaces: false,
        });
    }

    /// The plugin's List devices command, when it is enabled here.
    fn volume_devices_command(&self) -> Option<CommandId> {
        let id = CommandId::new(format!("{PLUGIN}.devices")).ok()?;
        let (item, entry) = self.plugins.catalog.any_command(&id)?;
        (matches!(item.state, ItemState::Enabled) && !entry.other_system).then_some(id)
    }

    /// Which actions this computer has.
    fn volume_tools(&self) -> VolumeTools {
        VolumeTools {
            mount: self.volume_command(VolumeAction::Mount).is_some(),
            unmount: self.volume_command(VolumeAction::Unmount).is_some(),
            eject: self.volume_command(VolumeAction::Eject).is_some(),
        }
    }

    /// The list's rows: each its state first, its details after.
    fn volumes_list(&self) -> ListModel {
        let rows = self
            .volumes
            .rows
            .iter()
            .map(|row| ListRow::new(row.key(), row.words()).with_details([row.detail()]))
            .collect();
        let title = format!(
            "Volumes, {}",
            diroxide_core::format::count(self.volumes.rows.len() as u64, "volume", "volumes")
        );
        let mut list = ListModel::new(title).with_rows(rows);
        list.set_empty_text("No volumes to list");
        let reload = self.keymap.key_text(&ids::RELOAD);
        list.set_help(if reload.is_empty() {
            "Up and Down choose, Enter offers the actions, Escape closes.".to_owned()
        } else {
            format!(
                "Up and Down choose, Enter offers the actions, {reload} reads them again, Escape closes."
            )
        });
        list
    }

    /// Where the open list is in the dialogs.
    fn volumes_index(&self) -> Option<usize> {
        self.opens
            .iter()
            .rposition(|o| matches!(&o.purpose, Purpose::Volumes(w) if matches!(**w, Wants::List)))
    }

    /// Shows the rows again in an open list, the focus kept by key.
    fn volumes_shown_again(&mut self) -> Vec<Effect> {
        let Some(index) = self.volumes_index() else {
            return Vec::new();
        };
        let fresh = self.volumes_list();
        if let Some((_, Dialog::Choose { list, .. })) = self.dialogs.get_mut(index) {
            let focus = list.focused().map(|r| r.id.clone());
            let mut fresh = fresh;
            if let Some(focus) = focus {
                fresh.focus_id(&focus);
            }
            *list = fresh;
        }
        vec![Effect::Redraw(Redraw::All)]
    }

    /// The rows came: every panel that shows them follows, the list opens
    /// in the panel that asked, and the dialog opens or follows.
    pub(super) fn volumes_listed(&mut self, generation: u64, rows: Vec<VolumeRow>) -> Vec<Effect> {
        if generation != self.volumes.generation {
            return Vec::new();
        }
        let old = std::mem::replace(&mut self.volumes.rows, rows.clone());
        self.volumes.listed = rows;
        if std::mem::take(&mut self.volumes.keeping) {
            for row in &mut self.volumes.rows {
                if row.space == SpaceAnswer::Asking
                    && let Some(said) = old.iter().find(|said| said.key() == row.key())
                    && said.state == row.state
                {
                    row.space = said.space;
                    row.name.clone_from(&said.name);
                }
            }
        }
        let asked = self.volumes.asked_here.take();
        let sorted = asked.as_ref().map(|asked| asked.side);
        let (mut effects, focus) = self.volumes_panels_follow(sorted, false);
        if let Some(asked) = asked {
            effects.extend(self.volumes_open_here(&asked));
        }
        if self.volumes_heard(self.active) {
            effects.extend(focus);
        }
        effects.extend(self.volumes_dialog_listed());
        effects
    }

    /// The dialogs' part of a new listing: an open go-to-place list or
    /// Volumes list follows it, or the Volumes list opens when it was
    /// asked for.
    fn volumes_dialog_listed(&mut self) -> Vec<Effect> {
        // An open go-to-place list shows them.
        if matches!(
            self.opens.last().map(|o| &o.purpose),
            Some(Purpose::Places(_) | Purpose::PickDestination { .. })
        ) {
            return self.refresh_candidates();
        }
        let opening = std::mem::take(&mut self.volumes.opening);
        if self.volumes_index().is_some() {
            return self.volumes_shown_again();
        }
        if !opening {
            return Vec::new();
        }
        let list = self.volumes_list();
        self.open_dialog(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::ACCEPT),
            },
            Purpose::Volumes(Box::new(Wants::List)),
        )
    }

    // ---- Volumes in this panel (lane LP2) ----

    /// Volumes in this panel, and the reload key in that list: the volumes
    /// are read, then shown in the active panel, or brought up to date
    /// where they are shown already.
    pub(super) fn volumes_here(&mut self) -> Vec<Effect> {
        if let Some(said) = self.built_in_in_the_way() {
            return said;
        }
        let side = self.active;
        let line = if self.shows_built_in(side, BuiltIn::Volumes) {
            "Reading the volumes again"
        } else {
            "Reading the volumes"
        };
        self.volumes.asked_here = Some(self.here(side));
        let mut effects = vec![self.say(Message::status(line))];
        effects.extend(self.ask_volumes(Reading::Asked));
        effects
    }

    /// Whether a tab the owner can go to shows the volumes: a panel's
    /// current one, or a parked one.
    fn volumes_in_a_tab(&self) -> bool {
        self.volumes_in_a_panel()
            || self.tabs.parked_panels().any(|panel| {
                panel
                    .built_in_list()
                    .is_some_and(|shown| shown.kind() == BuiltIn::Volumes)
            })
    }

    /// Whether a panel shows the volumes now.
    fn volumes_in_a_panel(&self) -> bool {
        Side::BOTH
            .into_iter()
            .any(|side| self.shows_built_in(side, BuiltIn::Volumes))
    }

    /// Whether the owner is in this panel's volumes: it is the active
    /// panel, and no dialog, viewer, preview or folder tree has the focus.
    fn volumes_heard(&self, side: Side) -> bool {
        side == self.active
            && self.shows_built_in(side, BuiltIn::Volumes)
            && self.dialogs.is_empty()
            && self.viewing.is_none()
            && !self.in_preview()
            && !self.in_tree()
    }

    /// Every panel that shows the volumes takes the rows as they are now,
    /// each where it was; `sorted` is the panel whose reload puts them in
    /// order. With them, the focused row as it is to be said once where
    /// the owner is: when another row has the focus because the one it was
    /// on went or no longer matches the filter, and, after an `answer`,
    /// when the row's own words changed. A panel whose rows did not change
    /// is not drawn again.
    fn volumes_panels_follow(
        &mut self,
        sorted: Option<Side>,
        answer: bool,
    ) -> (Vec<Effect>, Option<Effect>) {
        let mut effects = Vec::new();
        let mut focus = None;
        for side in Side::BOTH {
            if !self.shows_built_in(side, BuiltIn::Volumes) {
                continue;
            }
            let rows = panel_rows(&self.volumes.rows, &self.volumes.answered);
            let Some(shown) = self.panel_mut(side).built_in_list_mut() else {
                continue;
            };
            let on = |shown: &BuiltInList| {
                let row = shown.list().focused();
                row.map(|row| (row.id.clone(), row.spoken()))
            };
            let before = on(shown);
            let changed = if sorted == Some(side) {
                shown.set_rows(rows)
            } else {
                shown.update_rows(rows)
            };
            let after = on(shown);
            let moved = before.as_ref().map(|(id, _)| id) != after.as_ref().map(|(id, _)| id);
            let line = shown.list().announce_focus();
            if changed && (side == self.active || !self.screen_reader) {
                effects.push(self.redraw_panel(side));
            }
            // A list that was empty has no row to lose: its count says it.
            if self.volumes_heard(side)
                && before.is_some()
                && (moved || (answer && before != after))
            {
                focus = Some(Effect::Announce(Message::status(line)));
            }
        }
        (effects, focus)
    }

    /// The listing came for the panel that asked: the list opens there
    /// with its landing line, or says its count when it was there already.
    /// Nothing opens when the panel was left or shows something else now;
    /// that is said, but not of a reload whose list was left meanwhile.
    fn volumes_open_here(&mut self, asked: &Here) -> Vec<Effect> {
        let side = asked.side;
        let shown = self.shows_built_in(side, BuiltIn::Volumes);
        if !self.as_asked(asked) {
            return if shown || asked.showed(BuiltIn::Volumes) {
                Vec::new()
            } else {
                vec![self.say(Message::status("Volumes not opened: the panel changed"))]
            };
        }
        if shown {
            return self.built_in_count_said(side);
        }
        let page = self.panel(side).list().page_size();
        let rows = panel_rows(&self.volumes.rows, &self.volumes.answered);
        let list = BuiltInList::new(BuiltIn::Volumes, rows, self.volumes_help(), page);
        self.built_in_opens(side, list)
    }

    /// What F1 says first in the panel's list, from the live keymap.
    fn volumes_help(&self) -> String {
        self.help_with_leaving(self.keys_and_words(&[
            (ids::ENTER, "offers the actions"),
            (ids::RELOAD, "reads the volumes again"),
            (ids::SORT_LIST, "sorts the items"),
            (ids::FILTER, "filters the items"),
        ]))
    }

    /// Enter in the panel's list: the dialog's actions on the focused row.
    pub(super) fn volumes_here_enter(&mut self, side: Side) -> Vec<Effect> {
        let list = self.panel(side).shown_list();
        match list.focused().map(|row| row.id.clone()) {
            Some(key) => self.volume_actions(&key, Some(side)),
            None => {
                let empty = list.empty_text().to_owned();
                vec![self.say(Message::status(empty))]
            }
        }
    }

    /// The delete keys in the panel's list: nothing here is deleted.
    pub(super) fn volumes_here_delete(&mut self, side: Side) -> Vec<Effect> {
        let list = self.panel(side).shown_list();
        let message = if list.is_empty() {
            Message::status(list.empty_text().to_owned())
        } else {
            Message::warning("A volume is not deleted. Enter for actions.")
        };
        vec![self.say(message)]
    }

    /// A tab came forward: when it shows the volumes, it takes the rows
    /// known now, and they are read again, saying nothing of it.
    pub(super) fn volumes_tab_came(&mut self, side: Side) -> Vec<Effect> {
        if !self.shows_built_in(side, BuiltIn::Volumes) {
            return Vec::new();
        }
        let (mut effects, _) = self.volumes_panels_follow(None, false);
        effects.extend(self.ask_volumes(Reading::Quiet));
        effects
    }

    /// A volume answered its free space and label: its row changes in
    /// place, in the dialog and in every panel that shows it, and the
    /// focused row is said again when it is the one.
    pub(super) fn volume_answered(
        &mut self,
        generation: u64,
        index: usize,
        answer: VolumeAnswer,
    ) -> Vec<Effect> {
        if generation != self.volumes.generation {
            return Vec::new();
        }
        // An answer that comes late, after the last list was closed, is
        // dropped (alpha 6, lane VF): nothing is said and no row changes.
        let at = self.volumes_index();
        if at.is_none() && !self.volumes_in_a_tab() {
            return Vec::new();
        }
        let Some(mut row) = self.volumes.listed.get(index).cloned() else {
            return Vec::new();
        };
        row.apply(answer);
        let Some(shown) = self.volumes.rows.get_mut(index) else {
            return Vec::new();
        };
        shown.clone_from(&row);
        self.volumes.answered.insert(row.key(), row.clone());
        let (mut effects, focus) = self.volumes_panels_follow(None, true);
        effects.extend(focus);
        if let Some(at) = at {
            effects.extend(self.volume_answered_in_dialog(at, &row));
        }
        effects
    }

    /// The dialog's part of an answer: its row changes in place, and is
    /// said once when it is the focused one of the list on top.
    fn volume_answered_in_dialog(&mut self, at: usize, row: &VolumeRow) -> Vec<Effect> {
        let (key, words, detail) = (row.key(), row.words(), row.detail());
        let mut focused = false;
        if let Some((_, Dialog::Choose { list, .. })) = self.dialogs.get_mut(at) {
            let mut rows = list.rows().to_vec();
            let mut changed = false;
            if let Some(shown) = rows.iter_mut().find(|r| r.id == key) {
                changed = shown.label != words;
                shown.label = words;
                shown.details = vec![detail];
            }
            focused = changed && list.focused().is_some_and(|r| r.id == key);
            let focus = list.focused().map(|r| r.id.clone());
            list.set_rows(rows);
            if let Some(focus) = focus {
                list.focus_id(&focus);
            }
        }
        let mut effects = vec![Effect::Redraw(Redraw::All)];
        // The focused row's new words are said quietly, once, when it is
        // the list on top (in the terminal the cursor's line changes too).
        if focused && self.volumes_index() == Some(self.opens.len() - 1) {
            let line = match self.dialogs.last() {
                Some((_, dialog)) => dialog.focus_line(),
                None => String::new(),
            };
            effects.push(Effect::Announce(Message::status(line)));
        }
        effects
    }

    fn volume_row(&self, key: &str) -> Option<VolumeRow> {
        self.volumes.rows.iter().find(|r| r.key() == key).cloned()
    }

    /// Enter in one of the list's dialogs.
    pub(super) fn volumes_accept(&mut self, wants: Wants, row: Option<String>) -> Vec<Effect> {
        match wants {
            Wants::List => match row {
                Some(key) => self.volume_actions(&key, None),
                None => Vec::new(),
            },
            Wants::Actions { key, from } => {
                let Some(action) = row else {
                    return Vec::new();
                };
                self.volume_action(&key, &action, from)
            }
        }
    }

    /// A row's actions, each offered or unavailable with its reason;
    /// `from` is the panel whose list asked, or `None` from the dialog.
    fn volume_actions(&mut self, key: &str, from: Option<Side>) -> Vec<Effect> {
        let Some(row) = self.volume_row(key) else {
            return vec![self.say(Message::info("That volume is gone."))];
        };
        let rows = row
            .actions(self.volume_tools())
            .into_iter()
            .map(|offer| {
                let name = offer.action.name();
                let mut shown = ListRow::new(name.to_lowercase(), name);
                // "Eject, unavailable, needs the Volume actions plugin":
                // the reason read right after the action's name.
                if let Some(why) = offer.why_not {
                    shown.enabled = false;
                    let reason = why
                        .strip_prefix(name)
                        .unwrap_or(&why)
                        .trim()
                        .trim_end_matches('.');
                    shown.details.push(reason.to_owned());
                }
                shown
            })
            .collect();
        let mut list = ListModel::new(row.name.clone()).with_rows(rows);
        list.set_help("Up and Down choose, Enter does it, Escape goes back to the volumes.");
        self.open_dialog(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::ACCEPT),
            },
            Purpose::Volumes(Box::new(Wants::Actions {
                key: key.to_owned(),
                from,
            })),
        )
    }

    /// One of a row's actions.
    fn volume_action(&mut self, key: &str, action: &str, from: Option<Side>) -> Vec<Effect> {
        let Some(row) = self.volume_row(key) else {
            return vec![self.say(Message::info("That volume is gone."))];
        };
        let Some(offer) = row
            .actions(self.volume_tools())
            .into_iter()
            .find(|offer| offer.action.name().eq_ignore_ascii_case(action))
        else {
            return Vec::new();
        };
        // An action the plugin would do, when it is not here: the reason,
        // then the example plugins, asked first.
        if let Some(why) = offer.why_not {
            let mut effects = self.close_all();
            effects.push(self.say(Message::info(why)));
            effects.extend(self.dispatch(&Command::new(ids::PLUGINS_EXAMPLES)));
            return effects;
        }
        match offer.action {
            VolumeAction::Open => {
                let Some(place) = row.place.clone() else {
                    return Vec::new();
                };
                let mut effects = self.close_all();
                let side = from.unwrap_or(self.active);
                if self.shows_built_in(side, BuiltIn::Volumes) && from.is_some() {
                    // A locked tab keeps its list: the place opens in a new
                    // tab. In any other the list goes, and only the folder's
                    // landing line is said.
                    if self.locked_tab_moves(side, &place, Load::Open) {
                        effects.extend(self.leave_locked_tab(side));
                    }
                    effects.extend(self.close_panel_list(side, false));
                }
                effects.extend(self.open(side, place, None));
                effects
            }
            VolumeAction::Hide => {
                let mut hidden = self.settings.hidden_volumes.clone();
                if !hidden.contains(&row.key()) {
                    hidden.push(row.key());
                }
                let value =
                    toml::Value::Array(hidden.into_iter().map(toml::Value::String).collect());
                let mut effects = self.close_top();
                effects.extend(self.apply_setting("hidden_volumes", Some(value)));
                // The setting's own line is replaced by the list's.
                effects.retain(|e| !matches!(e, Effect::Announce(_)));
                self.status_log.pop();
                self.volumes.rows.retain(|r| r.key() != row.key());
                self.volumes.listed.retain(|r| r.key() != row.key());
                effects.extend(self.volumes_shown_again());
                let (followed, focus) = self.volumes_panels_follow(None, false);
                effects.extend(followed);
                effects.push(self.say(Message::info(format!(
                    "Hidden: {}. Settings, Hidden volumes has it.",
                    row.name
                ))));
                effects.extend(focus);
                // The rows moved up, so an answer still on its way would
                // land on another row: they are read again (lane LP2).
                effects.extend(self.ask_volumes(Reading::Quiet));
                effects
            }
            VolumeAction::Mount | VolumeAction::Unmount | VolumeAction::Eject => {
                let Some(id) = self.volume_command(offer.action) else {
                    return Vec::new();
                };
                // The row's identity, as the plugin takes it: the device,
                // else the volume's place.
                let identity = row
                    .device
                    .as_deref()
                    .and_then(|device| Place::parse(device).ok())
                    .or_else(|| row.place.clone());
                let Some(identity) = identity else {
                    return vec![self.say(Message::info("This volume has no identity to act on."))];
                };
                let mut effects = self.close_top();
                // The plugin works on this computer's volumes: its panels
                // are the volume itself.
                let context = catalog::context_of(
                    &identity,
                    &identity,
                    Some((identity.clone(), EntryKind::Folder)),
                    None,
                    vec![(identity.clone(), EntryKind::Folder)],
                );
                effects.extend(self.run_volume_command(&id, context));
                effects
            }
        }
    }

    /// A volume action's command ended: the open list, or the panel's,
    /// reads the volumes again.
    pub(super) fn volume_command_ended(&mut self, command: &CommandId) -> Vec<Effect> {
        let ours = command.as_str().starts_with(&format!("{PLUGIN}."));
        if ours && (self.volumes_index().is_some() || self.volumes_in_a_panel()) {
            return self.ask_volumes(Reading::Quiet);
        }
        Vec::new()
    }

    /// Ctrl+R in the list reads the volumes again.
    pub(super) fn volumes_key(&mut self, key: &Key) -> Option<Vec<Effect>> {
        let Some(Purpose::Volumes(wants)) = self.opens.last().map(|o| &o.purpose) else {
            return None;
        };
        if !matches!(**wants, Wants::List) {
            return None;
        }
        let layers = [Layer::Panel, Layer::List, Layer::Global];
        let reloads = matches!(
            self.keymap.lookup(&layers, key),
            Lookup::Command(id) if id == ids::RELOAD
        );
        if !reloads {
            return None;
        }
        let mut effects = self.ask_volumes(Reading::Asked);
        effects.push(self.say(Message::status("Reading the volumes again")));
        Some(effects)
    }
}

/// Alpha 6, lane VF, commit 85: a late answer changes its row in place,
/// says the focused row once, moves no cursor and starts nothing; one for
/// a closed list is dropped. The rows come from mounts the test names in
/// a folder of its own; no drive is asked and no runtime runs.
#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{AppEvent, AppOptions};
    use diroxide_vfs::{LocalPlace, PlaceRole, SpaceAnswer, VolumeKind, VolumeSources};

    /// An app with the Volumes list open on two mounts, `quick` (row 0,
    /// focused) and `slow` (row 1), neither answered.
    fn opened(folder: &std::path::Path) -> App {
        let here = Place::parse(&folder.to_string_lossy()).unwrap();
        let mut app = App::new(AppOptions::new(here.clone(), here));
        let mount = |name: &str| {
            LocalPlace::new(
                Place::parse(&folder.join(name).to_string_lossy()).unwrap(),
                PlaceRole::Mount,
                VolumeKind::Removable,
            )
        };
        let sources = VolumeSources {
            local: vec![mount("quick"), mount("slow")],
            remote: Vec::new(),
            devices: Vec::new(),
        };
        let rows = diroxide_vfs::volume_rows(&sources, &[]);
        assert_eq!(rows.len(), 2);
        let _ = app.dispatch(&Command::new(ids::VOLUMES));
        let generation = app.volumes.generation;
        let _ = app.handle(AppEvent::VolumesListed { generation, rows });
        assert_eq!(app.dialog_purpose(), Some("Volumes"));
        // The listing's own request, which no runtime carries out here.
        assert!(matches!(
            app.take_requests().as_slice(),
            [Request::Volumes { spaces: true, .. }]
        ));
        app
    }

    fn known() -> VolumeAnswer {
        VolumeAnswer {
            space: SpaceAnswer::Known {
                free: 412_000_000_000,
                total: Some(931_000_000_000),
            },
            label: None,
        }
    }

    fn said(effects: &[Effect]) -> Vec<String> {
        effects
            .iter()
            .filter_map(|e| match e {
                Effect::Announce(message) => Some(message.text.clone()),
                _ => None,
            })
            .collect()
    }

    fn focused(app: &App) -> Option<String> {
        match app.dialogs.last() {
            Some((_, Dialog::Choose { list, .. })) => list.focused().map(|r| r.label.clone()),
            _ => None,
        }
    }

    fn late(app: &mut App, index: usize, answer: VolumeAnswer) -> Vec<Effect> {
        let generation = app.volumes.generation;
        app.handle(AppEvent::VolumeAnswered {
            generation,
            index,
            answer,
        })
    }

    #[test]
    fn a_row_waits_saying_checking_free_space() {
        let folder = tempfile::tempdir().unwrap();
        let app = opened(folder.path());
        let row = focused(&app).unwrap();
        assert!(row.starts_with("Mounted: quick, "), "{row}");
        assert!(row.ends_with("checking free space"), "{row}");
    }

    /// Safety rules 1 and 2: a late answer to a row the owner is not on
    /// says nothing, moves no focus and starts no action.
    #[test]
    fn a_late_answer_to_another_row_says_nothing_and_moves_no_focus() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = opened(folder.path());
        let before = focused(&app);
        let effects = late(&mut app, 1, known());
        assert!(said(&effects).is_empty(), "{effects:?}");
        assert!(
            !effects.iter().any(|e| matches!(e, Effect::AppRequests)),
            "nothing started: {effects:?}"
        );
        assert_eq!(focused(&app), before);
        assert_eq!(app.dialog_purpose(), Some("Volumes"));
        assert_eq!(app.volume_rows()[1].space, known().space);
    }

    /// Safety rule 2: a late answer to the focused row says its new line
    /// once, and only that row's line; the cursor stays on it.
    #[test]
    fn a_late_answer_to_the_focused_row_says_its_line_once() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = opened(folder.path());
        let effects = late(&mut app, 0, known());
        let lines = said(&effects);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].starts_with("Mounted: quick, removable, 412 GB free"),
            "{lines:?}"
        );
        assert!(
            !lines[0].contains("slow"),
            "one row, not the list: {lines:?}"
        );
        let row = focused(&app).unwrap();
        assert!(row.starts_with("Mounted: quick, "), "{row}");
        assert_eq!(app.dialog_purpose(), Some("Volumes"));
    }

    /// At the limit the row says "free space not known" (20), never zero.
    #[test]
    fn a_row_not_known_at_the_limit_never_says_zero() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = opened(folder.path());
        let lines = said(&late(&mut app, 0, VolumeAnswer::not_known()));
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].contains("free space not known"), "{lines:?}");
        assert!(!lines[0].contains(" 0 "), "{lines:?}");
    }

    /// A late answer after the list closed, or for an older listing, is
    /// dropped: nothing said, no row changed.
    #[test]
    fn a_late_answer_for_a_closed_or_older_list_is_dropped() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = opened(folder.path());
        let old = app.volumes.generation;
        let _ = app.close_all();
        let _ = app.take_requests();
        assert!(app.dialog_purpose().is_none());
        let effects = late(&mut app, 1, known());
        assert!(effects.is_empty(), "{effects:?}");
        assert_eq!(app.volume_rows()[1].space, SpaceAnswer::Asking);
        // Opened again: an answer for the first listing is dropped.
        let mut app = opened(folder.path());
        app.volumes.generation += 1;
        let effects = app.handle(AppEvent::VolumeAnswered {
            generation: old,
            index: 0,
            answer: known(),
        });
        assert!(effects.is_empty(), "{effects:?}");
    }

    // ---- Volumes in this panel (lane LP2) ----

    fn listing(folder: &std::path::Path, names: &[&str]) -> Vec<VolumeRow> {
        let mount = |name: &&str| {
            LocalPlace::new(
                Place::parse(&folder.join(name).to_string_lossy()).unwrap(),
                PlaceRole::Mount,
                VolumeKind::Removable,
            )
        };
        let sources = VolumeSources {
            local: names.iter().map(mount).collect(),
            remote: Vec::new(),
            devices: Vec::new(),
        };
        diroxide_vfs::volume_rows(&sources, &[])
    }

    fn listed(app: &mut App, rows: Vec<VolumeRow>) -> Vec<Effect> {
        let generation = app.volumes.generation;
        app.handle(AppEvent::VolumesListed { generation, rows })
    }

    /// An app whose left panel shows `quick` (row 0, focused) and `slow`
    /// (row 1), neither answered.
    fn in_panel(folder: &std::path::Path) -> App {
        let here = Place::parse(&folder.to_string_lossy()).unwrap();
        let mut app = App::new(AppOptions::new(here.clone(), here));
        let asked = app.dispatch(&Command::new(ids::VOLUMES_BROWSE_HERE));
        assert_eq!(said(&asked), ["Reading the volumes"]);
        let opened = listed(&mut app, listing(folder, &["quick", "slow"]));
        assert_eq!(said(&opened), ["Volumes, 2 items, left panel"]);
        assert!(app.dialogs.is_empty());
        let _ = app.take_requests();
        app
    }

    fn panel_row(app: &App, side: Side, at: usize) -> String {
        app.panel(side).shown_list().rows()[at].label.clone()
    }

    fn panel_focus(app: &App) -> String {
        let list = app.active_panel().shown_list();
        list.focused().map(|r| r.label.clone()).unwrap_or_default()
    }

    #[test]
    fn a_late_answer_in_the_panel_says_the_focused_row_once_and_no_other() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = in_panel(folder.path());
        let effects = late(&mut app, 1, known());
        assert!(said(&effects).is_empty(), "{effects:?}");
        assert!(panel_row(&app, Side::Left, 1).contains("412 GB free"));
        assert!(panel_focus(&app).starts_with("Mounted: quick"));
        let lines = said(&late(&mut app, 0, known()));
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(
            lines[0].starts_with("Mounted: quick, removable, 412 GB free"),
            "{lines:?}"
        );
        // The same answer again changes nothing and says nothing.
        let again = late(&mut app, 0, known());
        assert!(again.is_empty(), "{again:?}");
    }

    #[test]
    fn a_late_answer_is_silent_where_the_owner_is_not() {
        let folder = tempfile::tempdir().unwrap();
        // The other panel is active.
        let mut app = in_panel(folder.path());
        let _ = app.dispatch(&Command::new(ids::SWITCH_PANEL));
        assert!(said(&late(&mut app, 0, known())).is_empty());
        assert!(panel_row(&app, Side::Left, 0).contains("412 GB free"));
        // A dialog is in front.
        let mut app = in_panel(folder.path());
        let _ = app.dispatch(&Command::new(ids::MENU_GO));
        assert!(!app.dialogs.is_empty());
        assert!(said(&late(&mut app, 0, known())).is_empty());
        assert!(panel_row(&app, Side::Left, 0).contains("412 GB free"));
    }

    #[test]
    fn a_late_answer_after_the_panel_left_the_list_is_dropped() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = in_panel(folder.path());
        let _ = app.handle(AppEvent::Key(Key::parse("backspace").unwrap()));
        assert!(!app.shows_built_in(Side::Left, BuiltIn::Volumes));
        let effects = late(&mut app, 0, known());
        assert!(effects.is_empty(), "{effects:?}");
        assert_eq!(app.volume_rows()[0].space, SpaceAnswer::Asking);
    }

    /// The dialog over a panel's list: one answer reaches both, and only
    /// the dialog says it.
    #[test]
    fn an_answer_reaches_the_dialog_and_the_panel_and_is_said_once() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = in_panel(folder.path());
        let _ = app.dispatch(&Command::new(ids::VOLUMES));
        let _ = listed(&mut app, listing(folder.path(), &["quick", "slow"]));
        assert_eq!(app.dialog_purpose(), Some("Volumes"));
        let lines = said(&late(&mut app, 0, known()));
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(panel_row(&app, Side::Left, 0).contains("412 GB free"));
        assert!(focused(&app).unwrap().contains("412 GB free"));
    }

    /// A volume hidden moves the rows after it up: an answer of the older
    /// listing never lands on another row, and the new listing's does.
    #[test]
    fn an_answer_on_its_way_when_a_row_is_hidden_lands_on_its_own_row() {
        let folder = tempfile::tempdir().unwrap();
        for panel in [false, true] {
            let mut app = if panel {
                in_panel(folder.path())
            } else {
                opened(folder.path())
            };
            let old = app.volumes.generation;
            let key = app.volume_rows()[0].key();
            let from = panel.then_some(Side::Left);
            let _ = app.volume_actions(&key, from);
            let hidden = app.volume_action(&key, "hide", from);
            let lines = said(&hidden);
            assert_eq!(
                lines[0], "Hidden: quick. Settings, Hidden volumes has it.",
                "{lines:?}"
            );
            assert_eq!(app.volume_rows().len(), 1);
            let _ = app.take_requests();
            for index in [0, 1] {
                let effects = app.handle(AppEvent::VolumeAnswered {
                    generation: old,
                    index,
                    answer: known(),
                });
                assert!(effects.is_empty(), "{effects:?}");
            }
            assert_eq!(app.volume_rows()[0].space, SpaceAnswer::Asking);
            let quiet = listed(&mut app, listing(folder.path(), &["slow"]));
            assert!(said(&quiet).is_empty(), "{quiet:?}");
            let lines = said(&late(&mut app, 0, known()));
            assert_eq!(lines.len(), 1, "{lines:?}");
            assert!(lines[0].starts_with("Mounted: slow"), "{lines:?}");
        }
    }

    /// A listing nobody asked for keeps what the rows said, so the same
    /// answer again is not said a second time.
    #[test]
    fn a_quiet_reading_says_a_row_only_when_its_words_change() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = in_panel(folder.path());
        let _ = late(&mut app, 0, known());
        let _ = app.volumes_tab_came(Side::Left);
        let quiet = listed(&mut app, listing(folder.path(), &["quick", "slow"]));
        assert!(said(&quiet).is_empty(), "{quiet:?}");
        assert!(panel_row(&app, Side::Left, 0).contains("412 GB free"));
        assert!(said(&late(&mut app, 0, known())).is_empty());
        let lines = said(&late(&mut app, 0, VolumeAnswer::not_known()));
        assert_eq!(lines.len(), 1, "{lines:?}");
        // The focused volume gone, the row that has the focus is said.
        let _ = app.volumes_tab_came(Side::Left);
        let lines = said(&listed(&mut app, listing(folder.path(), &["slow"])));
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("Mounted: slow"), "{lines:?}");
    }

    /// Rows sorted by free space stay where they are as answers come, and
    /// a reload puts them in order.
    #[test]
    fn answers_never_move_a_row_and_a_reload_sorts_them() {
        let folder = tempfile::tempdir().unwrap();
        let mut app = in_panel(folder.path());
        let _ = app.list_sorted(Side::Left, "free");
        let _ = late(&mut app, 1, known());
        assert!(panel_row(&app, Side::Left, 0).starts_with("Mounted: quick"));
        let reload = app.dispatch(&Command::new(ids::RELOAD));
        assert_eq!(said(&reload), ["Reading the volumes again"]);
        let read = listed(&mut app, listing(folder.path(), &["quick", "slow"]));
        assert_eq!(said(&read), ["Volumes, 2 items"]);
        assert!(panel_row(&app, Side::Left, 0).starts_with("Mounted: slow"));
        assert!(panel_focus(&app).starts_with("Mounted: quick"));
    }

    /// The devices are asked for in a folder that is not hidden under a
    /// list: the other panel's, then home.
    #[test]
    fn no_plugin_is_told_the_folder_under_a_list() {
        let folder = tempfile::tempdir().unwrap();
        let at = |name: &str| Place::parse(&folder.path().join(name).to_string_lossy()).unwrap();
        let mut options = AppOptions::new(at("left"), at("right"));
        options.startup.home = Some(at("home"));
        let mut app = App::new(options);
        assert_eq!(app.local_context_place(), Some(at("left")));
        let _ = app.dispatch(&Command::new(ids::VOLUMES_BROWSE_HERE));
        let _ = listed(&mut app, listing(folder.path(), &["quick"]));
        assert_eq!(app.local_context_place(), Some(at("right")));
        let _ = app.dispatch(&Command::new(ids::SWITCH_PANEL));
        let _ = app.dispatch(&Command::new(ids::VOLUMES_BROWSE_HERE));
        let _ = listed(&mut app, listing(folder.path(), &["quick"]));
        assert_eq!(app.local_context_place(), Some(at("home")));
    }

    /// Go to a place never takes away a reading the panel waits for.
    #[test]
    fn go_to_a_place_leaves_the_panels_reading_alone() {
        let folder = tempfile::tempdir().unwrap();
        let here = Place::parse(&folder.path().to_string_lossy()).unwrap();
        let mut app = App::new(AppOptions::new(here.clone(), here));
        let _ = app.dispatch(&Command::new(ids::VOLUMES_BROWSE_HERE));
        let generation = app.volumes.generation;
        app.ask_volumes_for_places();
        assert_eq!(app.volumes.generation, generation);
        let opened = listed(&mut app, Vec::new());
        assert_eq!(said(&opened), ["No volumes, left panel"]);
        app.ask_volumes_for_places();
        assert_eq!(app.volumes.generation, generation);
    }
}
