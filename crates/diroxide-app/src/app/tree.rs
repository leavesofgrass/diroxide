//! The folder tree in the app (alpha 6, lane TA): Folder tree on and off,
//! the region's focus, its keys in `Layer::Tree` (open, close, show in the
//! panel, copy and move into the focused folder), and Tab and Shift+Tab
//! through panel, tree and other panel.
//!
//! Reserved by the contract step (lane P6): the command ids, their
//! catalog rows, the View menu's item and the tree's key layer; this
//! dispatch; the region's three routing hooks the shared `app.rs` calls
//! ([`App::in_tree`] for the key bar's bank, [`App::tree_key`] for a key
//! press, which also takes Tab and Shift+Tab while the tree is shown, and
//! [`App::tree_note`] for the runtime's answers); and
//! [`crate::tree::TreeAsk`] (a [`Request`](crate::Request) variant). Lane
//! TA works in this file, `crate::tree` and `runtime/tree.rs`, and draws
//! the region in the terminal through its own accessors here.
//!
//! What is said, one line a change:
//!
//! - "Folder tree on, shared by both panels." (38) or "Folder tree on, one
//!   for each panel." (35); "Folder tree off." (16).
//! - Going in with Tab, the focused row: "work, level 4, expanded, 2
//!   folders" (34). Leaving, the panel's line, as the quick view's.
//! - Right on a closed folder reads it, and its row is said once, when the
//!   read lands ("2026, level 5, expanded, 1 folder", 33); Right on an
//!   open one goes to its first folder and says that row. Left closes,
//!   then goes to the parent. A move by line is the row under the cursor,
//!   as in a panel.
//! - A folder that cannot be read says why ("Could not read private:
//!   access denied.") and stays closed.
//! - Enter shows the folder in the panel, with the panel's own arrival
//!   line; F5 and F6 copy or move the active panel's marked entries into
//!   the focused folder, through the ordinary plan and its question.
//!
//! The tree opens no dialog of its own, so it hosts none under `Wants`.
//! The settings are read when the app starts ([`App::tree_start`], called
//! by the shared start): `tree.mode` each time the tree is turned on,
//! `tree.show` once.

use diroxide_config::settings::TreeMode;
use diroxide_core::format::count;
use diroxide_core::{
    Command, CommandId, JobKind, Key, KeyCode, Layer, Message, Move, Place, Redraw, Side,
};

use super::{Action, App, Effect};
use crate::commands::ids;
use crate::keymap::Lookup;
use crate::panel::place_leaf;
use crate::tree::{
    Arrived, Collapse, Expand, FolderTree, TREE_LINK_NOT_FOLLOWED, TREE_TITLE, TreeAsk, TreeCancel,
    TreeItem, TreeNote, TreeRowFacts,
};

/// "Folder tree on, shared by both panels." (38).
pub(crate) const TREE_ON_SHARED: &str = "Folder tree on, shared by both panels.";

/// "Folder tree on, one for each panel." (35).
pub(crate) const TREE_ON_PER_PANEL: &str = "Folder tree on, one for each panel.";

/// "Folder tree off." (16).
pub(crate) const TREE_OFF: &str = "Folder tree off.";

/// "All folders shown." (18): Escape after typing narrowed the tree.
pub(crate) const TREE_NARROW_CLEARED: &str = "All folders shown.";

/// "Stopped reading folders." (24): Escape while a read runs.
pub(crate) const TREE_READ_STOPPED: &str = "Stopped reading folders.";

/// A folder-tree command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    Toggle,
    Focus,
    Expand,
    Collapse,
    ShowInPanel,
    CopyInto,
    MoveInto,
}

const ROUTES: [(CommandId, Do); 7] = [
    (ids::VIEW_TREE, Do::Toggle),
    (ids::TREE_FOCUS, Do::Focus),
    (ids::TREE_EXPAND, Do::Expand),
    (ids::TREE_COLLAPSE, Do::Collapse),
    (ids::TREE_SHOW_IN_PANEL, Do::ShowInPanel),
    (ids::TREE_COPY_INTO, Do::CopyInto),
    (ids::TREE_MOVE_INTO, Do::MoveInto),
];

fn route(id: &CommandId) -> Option<Do> {
    ROUTES
        .iter()
        .find(|(route, _)| route == id)
        .map(|(_, action)| *action)
}

/// Which way Tab goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    Forward,
    Back,
}

impl App {
    /// The folder-tree commands; `None` for any other.
    pub(super) fn tree_dispatch(&mut self, command: &Command) -> Option<Vec<Effect>> {
        let action = route(&command.id)?;
        Some(match action {
            Do::Toggle => self.toggle_tree(command),
            Do::Focus => self.focus_tree(command),
            Do::Expand => self.tree_expand(command),
            Do::Collapse => self.tree_collapse(command),
            Do::ShowInPanel => self.tree_show_in_panel(command),
            Do::CopyInto => self.tree_copy_into(command),
            Do::MoveInto => self.tree_move_into(command),
        })
    }

    /// The tree's first use: `tree.show` turns it on, once, quietly (the
    /// panels' own start lines are what is heard). Called by the shared
    /// start; the tree's hooks call it too, and the `begun` flag keeps it
    /// to one run.
    pub(crate) fn tree_start(&mut self) -> Vec<Effect> {
        if self.tree.begun {
            return Vec::new();
        }
        self.tree.begun = true;
        self.tree.per_panel = self.settings.tree.mode == TreeMode::PerPanel;
        if !self.settings.tree.show {
            return Vec::new();
        }
        self.tree.shown = true;
        self.tree_follow();
        vec![Effect::Redraw(Redraw::All)]
    }

    /// Folder tree: shows or hides the region. Shown, it opens from the
    /// volume's top down to the active panel's folder.
    fn toggle_tree(&mut self, command: &Command) -> Vec<Effect> {
        let _ = command;
        let mut effects = self.tree_start();
        if self.tree.shown {
            self.tree_hide();
            effects.push(Effect::Redraw(Redraw::All));
            effects.push(self.say(Message::info(TREE_OFF)));
            return effects;
        }
        self.tree_show();
        let line = if self.tree.per_panel {
            TREE_ON_PER_PANEL
        } else {
            TREE_ON_SHARED
        };
        effects.push(Effect::Redraw(Redraw::All));
        effects.push(self.say(Message::info(line)));
        effects
    }

    /// Shows the region, the mode read again from the settings.
    fn tree_show(&mut self) {
        let per_panel = self.settings.tree.mode == TreeMode::PerPanel;
        if per_panel != self.tree.per_panel {
            for tree in self.tree.trees.iter_mut().flatten() {
                tree.cancel_reads();
            }
            self.tree.trees = [None, None];
            self.tree.per_panel = per_panel;
        }
        self.tree.shown = true;
        self.tree_follow();
    }

    /// Hides the region: its reads stop, the focus goes back to the panel.
    fn tree_hide(&mut self) {
        self.tree.shown = false;
        self.tree.focused = false;
        for tree in self.tree.trees.iter_mut().flatten() {
            tree.cancel_reads();
        }
    }

    /// Go to the folder tree: the focus into the region, shown first if it
    /// was not; the focused row is said.
    fn focus_tree(&mut self, command: &Command) -> Vec<Effect> {
        let _ = command;
        let mut effects = self.tree_start();
        if !self.tree.shown {
            self.tree_show();
        }
        effects.extend(self.tree_enter());
        effects
    }

    /// Into the region: the focused row said ("work, level 4, expanded, 2
    /// folders").
    fn tree_enter(&mut self) -> Vec<Effect> {
        self.tree.focused = true;
        self.tree_follow();
        // The panel's folder still on its way: its row is said once, when
        // its read lands, never a row the focus is about to leave.
        if self
            .tree
            .tree(self.active)
            .is_some_and(|tree| tree.waits_for_focus() || tree.focused_is_reading())
        {
            return vec![Effect::Redraw(Redraw::All)];
        }
        let words = self.tree_focused_words();
        vec![Effect::Redraw(Redraw::All), self.say(Message::info(words))]
    }

    /// The focused row's words, or the tree's empty line.
    fn tree_focused_words(&self) -> String {
        let Some(tree) = self.tree.tree(self.active) else {
            return TREE_TITLE.to_owned();
        };
        tree.focused_words()
            .unwrap_or_else(|| tree.list().empty_text().to_owned())
    }

    /// Out of the region to a side's panel, as the quick view's leaving:
    /// "Left panel: work, 3 items"; to the other side, the panels' own
    /// switch.
    fn tree_leave_to(&mut self, side: Side) -> Vec<Effect> {
        self.tree.focused = false;
        if side != self.active {
            return self.switch_panel();
        }
        let panel = self.panel(side);
        let text = format!(
            "{} panel: {}, {}",
            super::capitalized(side.word()),
            place_leaf(panel.place()),
            count(panel.list().len() as u64, "item", "items")
        );
        vec![Effect::Redraw(Redraw::All), self.say(Message::info(text))]
    }

    /// The tree follows its panel: the shared one the active panel, each
    /// of one per panel its own. When the panel's place changed since,
    /// it opens down to the new place and reads what it does not know.
    fn tree_follow(&mut self) {
        if !self.tree.shown {
            return;
        }
        let side = self.active;
        // Where the panel is going, while it lists, so the tree does not
        // jump back to where it was.
        let panel = self.panel(side);
        let place = panel.loading_place().unwrap_or(panel.place()).clone();
        let tree = self.tree.tree_mut(side);
        tree.set_side(side);
        if tree.follows() == Some(&place) {
            return;
        }
        let reads = tree.open_down_to(&place);
        self.tree_read(side, reads);
    }

    /// Asks the runtime to read these folders for a side's tree, on one
    /// worker, cancelled with the tree. Gives the read's number.
    fn tree_read(&mut self, side: Side, places: Vec<Place>) -> Option<u64> {
        if places.is_empty() {
            return None;
        }
        let read = self.tree.take_read();
        let cancel = TreeCancel::new();
        self.tree
            .tree_mut(side)
            .reading(read, &places, cancel.clone());
        let hidden = self.panel(side).shows_hidden();
        self.request(crate::Request::Tree(Box::new(TreeAsk::Read {
            side,
            read,
            places,
            hidden,
            cancel,
        })));
        Some(read)
    }

    /// The tree's word when it is not shown, for its commands.
    fn tree_not_shown(&mut self) -> Vec<Effect> {
        let key = self.key(&ids::VIEW_TREE);
        let text = if key.is_empty() {
            "The folder tree is off. Folder tree in the View menu shows it.".to_owned()
        } else {
            format!("The folder tree is off. {key} shows it.")
        };
        vec![self.say(Message::info(text))]
    }

    /// Open in the tree; pressed again, its first folder.
    fn tree_expand(&mut self, command: &Command) -> Vec<Effect> {
        let _ = command;
        if !self.tree.shown {
            return self.tree_not_shown();
        }
        let side = self.active;
        let outcome = self.tree.tree_mut(side).expand();
        match outcome {
            Expand::Nothing => self.tree_empty_line(),
            Expand::Link => vec![self.say(Message::info(TREE_LINK_NOT_FOLLOWED))],
            Expand::Read(place) => {
                // Said once, when the read lands.
                self.tree_read(side, vec![place]);
                vec![Effect::Redraw(Redraw::All)]
            }
            Expand::Moved => self.tree_say_focused(),
            Expand::NoFolders => {
                let name = self.tree_focused_name();
                let text = format!("No folders inside {name}.");
                vec![self.say(Message::info(text))]
            }
            Expand::StillReading => {
                let name = self.tree_focused_name();
                let text = format!("Still reading {name}.");
                vec![self.say(Message::status(text))]
            }
        }
    }

    /// Close in the tree; pressed again, its parent.
    fn tree_collapse(&mut self, command: &Command) -> Vec<Effect> {
        let _ = command;
        if !self.tree.shown {
            return self.tree_not_shown();
        }
        let side = self.active;
        match self.tree.tree_mut(side).collapse() {
            Collapse::Nothing => self.tree_empty_line(),
            Collapse::Closed | Collapse::Moved => self.tree_say_focused(),
            Collapse::Top => {
                let name = self.tree_focused_name();
                let text = format!("Top of the tree: {name}");
                vec![self.say(Message::info(text))]
            }
        }
    }

    /// The focused folder's name as shown.
    fn tree_focused_name(&self) -> String {
        self.tree
            .tree(self.active)
            .and_then(FolderTree::focused_place)
            .map(|place| place_leaf(&place))
            .unwrap_or_default()
    }

    /// The focused row, said.
    fn tree_say_focused(&mut self) -> Vec<Effect> {
        let words = self.tree_focused_words();
        vec![Effect::Redraw(Redraw::All), self.say(Message::info(words))]
    }

    /// The tree's empty line, said (an archive, a read under way).
    fn tree_empty_line(&mut self) -> Vec<Effect> {
        let words = self.tree_focused_words();
        vec![self.say(Message::info(words))]
    }

    /// The focused folder, unless it is a link (never followed); the
    /// effects that say why not otherwise.
    fn tree_target(&mut self) -> Result<Place, Vec<Effect>> {
        if !self.tree.shown {
            return Err(self.tree_not_shown());
        }
        let Some(tree) = self.tree.tree(self.active) else {
            return Err(self.tree_empty_line());
        };
        if tree.focused_is_link() {
            return Err(vec![self.say(Message::info(TREE_LINK_NOT_FOLLOWED))]);
        }
        match tree.focused_place() {
            Some(place) => Ok(place),
            None => Err(self.tree_empty_line()),
        }
    }

    /// Show in the panel: the active panel goes to the focused folder,
    /// with its own arrival line; the focus stays in the tree.
    fn tree_show_in_panel(&mut self, command: &Command) -> Vec<Effect> {
        let _ = command;
        let place = match self.tree_target() {
            Ok(place) => place,
            Err(effects) => return effects,
        };
        let side = self.active;
        // The tree is already there: the panel's arrival does not move it.
        self.tree.tree_mut(side).set_follows(&place);
        self.open(side, place, None)
    }

    /// Copy into this folder: the active panel's marked entries, through
    /// the ordinary plan and its question.
    fn tree_copy_into(&mut self, command: &Command) -> Vec<Effect> {
        let _ = command;
        self.tree_copy_or_move_into(JobKind::Copy)
    }

    /// Move into this folder: the active panel's marked entries.
    fn tree_move_into(&mut self, command: &Command) -> Vec<Effect> {
        let _ = command;
        self.tree_copy_or_move_into(JobKind::Move)
    }

    fn tree_copy_or_move_into(&mut self, kind: JobKind) -> Vec<Effect> {
        let destination = match self.tree_target() {
            Ok(place) => place,
            Err(effects) => return effects,
        };
        let side = self.active;
        let Some((sources, note)) = self.frozen(side) else {
            let empty = self.panel(side).list().empty_text().to_owned();
            return vec![self.say(Message::status(empty))];
        };
        self.copy_or_move_to(side, kind, sources, note, destination)
    }

    /// Whether the folder tree has the focus: the key bar shows the tree's
    /// bank then.
    pub fn in_tree(&self) -> bool {
        self.tree.shown && self.tree.focused
    }

    /// Whether the folder tree is shown.
    pub fn tree_shown(&self) -> bool {
        self.tree.shown
    }

    /// The tree a frontend draws, its rows meaning first and the focus
    /// among them: the active panel's (the shared one, or the active
    /// side's own). `None` while the tree is off.
    pub fn tree_rows(&self) -> Option<&diroxide_core::ListModel> {
        if !self.tree.shown {
            return None;
        }
        self.tree.tree(self.active).map(FolderTree::list)
    }

    /// A frontend's screen reader asks to focus or click a tree row: the
    /// focus goes into the tree, onto the row with this id, and the row is
    /// said once, as a move by key says it. An id not shown, a hidden
    /// tree or an open dialog changes nothing.
    pub fn focus_tree_row(&mut self, id: &str) -> Vec<Effect> {
        if !self.tree.shown || !self.dialogs.is_empty() {
            return Vec::new();
        }
        let side = self.active;
        if !self.tree.tree_mut(side).focus_row(id) {
            return Vec::new();
        }
        self.tree.focused = true;
        let words = self.tree_focused_words();
        vec![
            Effect::Redraw(Redraw::All),
            Effect::Announce(Message::status(words)),
        ]
    }

    /// A frontend takes the focus out of the tree: back to the panel. With
    /// `say`, the panel's line, as Escape's last step says it; without, in
    /// silence, for a panel action that speaks for itself right after (a
    /// screen reader's click on a panel row). Nothing while the tree does
    /// not have the focus or a dialog is open.
    pub fn leave_tree(&mut self, say: bool) -> Vec<Effect> {
        if !self.in_tree() || !self.dialogs.is_empty() {
            return Vec::new();
        }
        if say {
            return self.tree_leave_to(self.active);
        }
        self.tree.focused = false;
        vec![Effect::Redraw(Redraw::All)]
    }

    /// A row's level and state, for indentation and for a frontend that
    /// gives them through the platform (the window's tree roles).
    pub fn tree_row_facts(&self, id: &str) -> Option<TreeRowFacts> {
        self.tree.tree(self.active)?.facts(id)
    }

    /// Whether typing has narrowed the tree shown: its rows are then the
    /// matches alone, some without the folder they are in.
    pub fn tree_narrowed(&self) -> bool {
        self.tree.shown
            && self
                .tree
                .tree(self.active)
                .is_some_and(|tree| !tree.narrow().is_empty())
    }

    /// The rows of `range` as the items of a system's tree, their
    /// ancestors above the range before them ([`FolderTree::items`]).
    /// Empty while the tree is off or narrowed.
    pub fn tree_items(&self, range: std::ops::Range<usize>) -> Vec<TreeItem> {
        if !self.tree.shown {
            return Vec::new();
        }
        self.tree
            .tree(self.active)
            .map(|tree| tree.items(range))
            .unwrap_or_default()
    }

    /// A screen reader's Expand on the tree row with this id: the folder
    /// is read, the focus stays where it is. The row is said when the read
    /// lands, as for Right, if the focus is on it; a read that fails is
    /// said wherever the focus is. Nothing for a folder already open or
    /// with none inside, a hidden tree or an open dialog.
    pub fn expand_tree_row(&mut self, id: &str) -> Vec<Effect> {
        if !self.tree.shown || !self.dialogs.is_empty() {
            return Vec::new();
        }
        let side = self.active;
        let Some(place) = self.tree.tree_mut(side).open_row(id) else {
            return Vec::new();
        };
        if let Some(read) = self.tree_read(side, vec![place]) {
            self.tree.tree_mut(side).say_if_it_fails(read);
        }
        vec![Effect::Redraw(Redraw::All)]
    }

    /// A screen reader's Collapse on the tree row with this id: the folder
    /// closes. The focus stays, except from a folder inside it: then it is
    /// on the closed folder. The row is said when the focus is on it.
    /// Nothing for a folder already closed, a hidden tree or an open
    /// dialog.
    pub fn collapse_tree_row(&mut self, id: &str) -> Vec<Effect> {
        if !self.tree.shown || !self.dialogs.is_empty() {
            return Vec::new();
        }
        let tree = self.tree.tree_mut(self.active);
        if !tree.close_row(id) {
            return Vec::new();
        }
        let on_it = tree.focused_key().as_deref() == Some(id);
        if on_it && self.in_tree() {
            return self.tree_say_focused();
        }
        vec![Effect::Redraw(Redraw::All)]
    }

    /// The title line while the tree has the focus: the focused folder,
    /// then the tree, then where the folder is ("work, folder tree, in
    /// D:\set\tree", 33), cut to `cells`; `None` while the focus is
    /// elsewhere. One tree per panel names the panel: "work, folder tree,
    /// left panel, in ...".
    pub(super) fn tree_title_line(&self, cells: usize) -> Option<String> {
        if !self.in_tree() {
            return None;
        }
        let place = self.tree.tree(self.active)?.focused_place()?;
        let mut line = format!("{}, folder tree", place_leaf(&place));
        if self.tree.per_panel {
            line.push_str(&format!(", {} panel", self.active.word()));
        }
        if let Some(parent) = place.parent() {
            let parent =
                diroxide_core::place::strip_extended_prefix(&parent.to_string()).into_owned();
            let parent = diroxide_core::names::display_name(&parent).into_owned();
            line.push_str(&format!(", in {parent}"));
        }
        Some(line.chars().take(cells).collect())
    }

    /// The region's header line: "Folder tree", or with one tree per panel
    /// "Folder tree, left panel".
    pub fn tree_title(&self) -> String {
        if self.tree.per_panel {
            format!("{TREE_TITLE}, {} panel", self.active.word())
        } else {
            TREE_TITLE.to_owned()
        }
    }

    /// What the region shows in screen-reader mode while the focus is
    /// elsewhere, in place of the rows: "Tab goes into the folder tree",
    /// with the key that does it.
    pub fn tree_placeholder(&self) -> String {
        let key = self.key(&ids::SWITCH_PANEL);
        if key.is_empty() {
            "Switch panels goes into the folder tree".to_owned()
        } else {
            format!("{key} goes into the folder tree")
        }
    }

    /// The terminal's tree region, in columns (`tree.width`, 16 to 80).
    pub fn tree_width(&self) -> u16 {
        u16::try_from(self.settings.tree.width.clamp(16, 80)).unwrap_or(30)
    }

    /// A key while the tree is shown: with the focus in the tree, its own
    /// layer first (`Layer::Tree`, then a list's, then everywhere); with
    /// the tree shown, Tab and Shift+Tab move through panel, tree and
    /// other panel. `None` passes the key on.
    pub(super) fn tree_key(&mut self, key: &Key) -> Option<Vec<Effect>> {
        // The first key's start: a shown tree is drawn by this key's own
        // redraw, so its effects are not needed.
        let _ = self.tree_start();
        if !self.tree.shown || self.viewing.is_some() {
            return None;
        }
        self.tree_follow();
        let mut effects = Vec::new();
        let way = self.tab_way(key);
        if !self.tree.focused {
            return match way {
                // Left panel, tree, right panel: Tab from the right panel
                // goes on to the left one, as without the tree.
                Some(Way::Forward) if self.active == Side::Right => None,
                Some(Way::Back) if self.active == Side::Left => Some(self.switch_panel()),
                Some(_) => Some(self.tree_enter()),
                None => None,
            };
        }
        match way {
            Some(Way::Forward) => {
                if self.quick_view_on() {
                    self.tree.focused = false;
                    effects.extend(self.enter_preview());
                } else {
                    effects.extend(self.tree_leave_to(Side::Right));
                }
                return Some(effects);
            }
            Some(Way::Back) => {
                effects.extend(self.tree_leave_to(Side::Left));
                return Some(effects);
            }
            None => {}
        }
        effects.extend(self.tree_press(key));
        Some(effects)
    }

    /// Whether a key is Tab (the switch-panels key) or Shift+Tab.
    fn tab_way(&self, key: &Key) -> Option<Way> {
        let plain = !key.mods.ctrl && !key.mods.alt && !key.mods.meta;
        if key.code == KeyCode::Tab && key.mods.shift && plain {
            return Some(Way::Back);
        }
        let layers = [Layer::Panel, Layer::List, Layer::Global];
        match self.keymap.lookup(&layers, key) {
            Lookup::Command(id) if id == ids::SWITCH_PANEL => Some(Way::Forward),
            _ => None,
        }
    }

    /// A key with the focus in the tree: the tree's keys, a list's moves,
    /// those that work everywhere; typing narrows; a panel's key says how
    /// to get back to the panel.
    fn tree_press(&mut self, key: &Key) -> Vec<Effect> {
        let layers = [Layer::Tree, Layer::List, Layer::Global];
        match self.keymap.lookup(&layers, key) {
            Lookup::Command(id) => self.tree_command(&id),
            Lookup::NoMatch => {
                if key.code == KeyCode::Backspace && !key.mods.ctrl && !key.mods.alt {
                    return self.tree_narrow(None);
                }
                if let Some(letter) = key.typed_char()
                    && self.settings.single_letters.types_ahead()
                {
                    return self.tree_narrow(Some(letter));
                }
                match self.keymap.lookup(&[Layer::Panel], key) {
                    Lookup::Command(_) => {
                        let text = self.tree_leave_first();
                        vec![self.say(Message::info(text))]
                    }
                    Lookup::NoMatch => Vec::new(),
                }
            }
        }
    }

    /// A command found on a key while the tree has the focus.
    /// A command from the palette or a menu while the tree has the focus
    /// and no dialog is open: Say Status, a move and Escape act on the
    /// tree, as their keys do; every other command, and the tree's own
    /// ids, pass on (`None`). Only these three, because `tree_command`
    /// dispatches the rest again, and would come back here.
    pub(super) fn tree_palette_dispatch(
        &mut self,
        action: Option<Action>,
        id: &CommandId,
    ) -> Option<Vec<Effect>> {
        if !self.dialogs.is_empty() || !self.in_tree() || route(id).is_some() {
            return None;
        }
        match action? {
            Action::SayStatus => Some(self.tree_say_status()),
            Action::Focus(movement) => Some(self.tree_move(movement)),
            Action::Cancel => Some(self.tree_escape()),
            _ => None,
        }
    }

    /// Say Status in the tree: the row and its place among its siblings
    /// ("q3, level 6, collapsed, 1 of 1 in 2026", 38).
    fn tree_say_status(&mut self) -> Vec<Effect> {
        let side = self.active;
        let words = self
            .tree
            .tree(side)
            .and_then(FolderTree::status)
            .unwrap_or_else(|| self.tree_focused_words());
        vec![self.say(Message::info(words))]
    }

    fn tree_command(&mut self, id: &CommandId) -> Vec<Effect> {
        if route(id).is_some() {
            self.status.clear();
            return self.dispatch(&Command::new(id.clone()));
        }
        match super::route(id) {
            Some(Action::Focus(movement)) => self.tree_move(movement),
            Some(Action::SayStatus) => self.tree_say_status(),
            Some(Action::Cancel) => self.tree_escape(),
            Some(
                Action::SayOther
                | Action::QuickView
                | Action::Help
                | Action::Palette
                | Action::MenuBar
                | Action::Menu
                | Action::Quit
                | Action::QuitToFolder
                | Action::QuitKeepFolder
                | Action::SayKeyBar
                | Action::SwitchBank
                | Action::Settings
                | Action::KeyTest
                | Action::Layout
                | Action::NextTheme
                | Action::JobHistory
                | Action::Problems
                | Action::Undo
                | Action::Yes
                | Action::No
                | Action::Accept,
            ) => {
                self.status.clear();
                self.dispatch(&Command::new(id.clone()))
            }
            Some(_) => {
                let text = self.tree_leave_first();
                vec![self.say(Message::info(text))]
            }
            // The commands that are no panel action (the View menu's,
            // the lists over the panels): as anywhere.
            None => {
                self.status.clear();
                self.dispatch(&Command::new(id.clone()))
            }
        }
    }

    /// A move in the tree: the row under the cursor is its words, as in a
    /// panel, announced but not put on the status line.
    fn tree_move(&mut self, movement: Move) -> Vec<Effect> {
        let side = self.active;
        let tree = self.tree.tree_mut(side);
        if !tree.move_focus(movement) {
            return Vec::new();
        }
        let words = self.tree_focused_words();
        vec![
            Effect::Redraw(Redraw::All),
            Effect::Announce(Message::status(words)),
        ]
    }

    /// Escape in the tree: the narrowing cleared first, then a read under
    /// way stopped, then back to the panel.
    fn tree_escape(&mut self) -> Vec<Effect> {
        let side = self.active;
        let tree = self.tree.tree_mut(side);
        if tree.narrow_clear() {
            return vec![
                Effect::Redraw(Redraw::All),
                self.say(Message::info(TREE_NARROW_CLEARED)),
            ];
        }
        if tree.cancel_reads() {
            return vec![
                Effect::Redraw(Redraw::All),
                self.say(Message::info(TREE_READ_STOPPED)),
            ];
        }
        self.tree_leave_to(side)
    }

    /// Typing narrows the tree to the folders whose name holds the text;
    /// Backspace takes a letter back. Says the row then the count: "q3,
    /// level 6, collapsed. 1 match".
    fn tree_narrow(&mut self, letter: Option<char>) -> Vec<Effect> {
        let side = self.active;
        let tree = self.tree.tree_mut(side);
        if letter.is_none() && tree.narrow().is_empty() {
            return Vec::new();
        }
        let shown = match letter {
            Some(letter) => tree.narrow_by(letter),
            None => tree.narrow_back(),
        };
        let text = match tree.focused_words() {
            Some(words) if shown > 0 => {
                format!("{words}. {}", count(shown as u64, "match", "matches"))
            }
            _ => tree.list().empty_text().to_owned(),
        };
        vec![Effect::Redraw(Redraw::All), self.say(Message::info(text))]
    }

    /// "Leave the folder tree first. Escape returns to the panel."
    fn tree_leave_first(&self) -> String {
        let leave = self.key(&ids::CANCEL);
        if leave.is_empty() {
            "Leave the folder tree first.".to_owned()
        } else {
            format!("Leave the folder tree first. {leave} returns to the panel.")
        }
    }

    /// What the runtime answered a [`crate::tree::TreeAsk`]: a level read,
    /// said once when it is the focused folder's and the focus is in the
    /// tree.
    pub(super) fn tree_note(&mut self, note: TreeNote) -> Vec<Effect> {
        match note {
            TreeNote::Read {
                side,
                read,
                place,
                result,
            } => {
                let slot = self.tree.slot(side);
                let Some(tree) = self.tree.trees[slot].as_mut() else {
                    return Vec::new();
                };
                let asked = tree.take_asked(read);
                let arrived = tree.arrived(read, &place, result);
                let mut effects = vec![Effect::Redraw(Redraw::All)];
                // Said only for the tree the focus is in.
                let speak = self.in_tree() && self.tree.slot(self.active) == slot;
                match arrived {
                    Arrived::Nothing => {}
                    Arrived::Read { focused } => {
                        if focused && speak {
                            let words = self.tree_focused_words();
                            effects.push(self.say(Message::info(words)));
                        }
                    }
                    Arrived::Failed { focused, name, why } => {
                        if (focused && speak) || asked {
                            let shown = diroxide_core::names::display_name(&name).into_owned();
                            effects.push(self.say(Message::could_not("read", &shown, &why, "")));
                        }
                    }
                }
                effects
            }
        }
    }
}

#[cfg(test)]
mod tests;
