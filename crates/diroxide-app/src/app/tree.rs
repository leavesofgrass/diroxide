//! The folder tree in the app (alpha 6, lane TA): Folder tree on and off,
//! the region's focus, its keys in `Layer::Tree` (open, close, show in the
//! panel, copy and move into the focused folder), and Tab and Shift+Tab
//! through panel, tree and other panel.
//!
//! Reserved by the contract step (lane P6): the command ids, their
//! catalog rows, the View menu's item and the tree's key layer; this
//! dispatch, whose functions say "Not built yet: NAME." until lane TA
//! fills them; the region's three routing hooks the shared `app.rs` calls
//! ([`App::in_tree`] for the key bar's bank, [`App::tree_key`] for a key
//! press, which also takes Tab and Shift+Tab while the tree is shown, and
//! [`App::tree_note`] for the runtime's answers); and
//! [`crate::tree::TreeAsk`] (a [`Request`](crate::Request) variant). Lane
//! TA works in this file, `crate::tree` and `runtime/tree.rs`, and draws
//! the region in the terminal through its own accessors here.
//!
//! The tree opens no dialog of its own, so it hosts none under `Wants`.

use diroxide_core::{Command, CommandId, Key};

use super::{App, Effect};
use crate::commands::ids;
use crate::tree::TreeNote;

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

    /// Folder tree: shows or hides the region.
    fn toggle_tree(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Go to the folder tree: the focus into the region.
    fn focus_tree(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Open in the tree; pressed again, its first folder.
    fn tree_expand(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Close in the tree; pressed again, its parent.
    fn tree_collapse(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Show in the panel: the active panel goes to the focused folder.
    fn tree_show_in_panel(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Copy into this folder: the active panel's marked entries.
    fn tree_copy_into(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Move into this folder: the active panel's marked entries.
    fn tree_move_into(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Whether the folder tree has the focus: the key bar shows the tree's
    /// bank then. Never, until lane TA builds the region.
    pub fn in_tree(&self) -> bool {
        false
    }

    /// A key while the tree is shown: with the focus in the tree, its own
    /// layer first (`Layer::Tree`, then a list's, then everywhere); with
    /// the tree shown, Tab and Shift+Tab move through panel, tree and
    /// other panel. `None` passes the key on, as now.
    pub(super) fn tree_key(&mut self, key: &Key) -> Option<Vec<Effect>> {
        let _ = key;
        None
    }

    /// What the runtime answered a [`crate::tree::TreeAsk`].
    pub(super) fn tree_note(&mut self, note: TreeNote) -> Vec<Effect> {
        match note {}
    }
}
