//! The folder tree, its types in the app (alpha 6, lane TA): folders
//! only, one level read at a time on a worker through the provider, rows
//! keyed by the folder's place and never its name, each with its level
//! and its state in words ("Documents, level 2, collapsed").
//!
//! Reserved by the contract step (lane P6): [`TreeAsk`] travels as
//! [`Request::Tree`](crate::Request::Tree) to the runtime, which answers
//! in `runtime/tree.rs`, and [`TreeNote`] comes back as
//! [`AppEvent::Tree`](crate::AppEvent::Tree), handled in `app/tree.rs`.
//! The key layer is `Layer::Tree`; the settings are `tree.show`,
//! `tree.mode`, `tree.roles` and `tree.width`.
//!
//! The model here does no reading of its own. [`FolderTree`] holds the
//! folders read so far, by place, and builds the rows a frontend draws
//! as a [`ListModel`]: a list first, whose every row says its name, then
//! its level, then whether it is open or closed, inside 40 cells. The
//! tree starts at the place's volume, level 1, and opens down to the
//! panel's folder. A link to a folder is a row that says so and is never
//! opened: nothing in the tree follows a link.

use std::collections::HashMap;

use diroxide_core::format::count;
use diroxide_core::names::display_name;
use diroxide_core::{ListModel, ListRow, Move, Place, PlaceKind, Side};
use diroxide_vfs::CancelToken;

mod items;

pub use items::{TreeItem, TreeRowState};

/// "Folder tree: not available in an archive" (40): the tree's only line
/// while its panel shows an archive.
pub const TREE_IN_ARCHIVE: &str = "Folder tree: not available in an archive";

/// "Links are not followed in the tree." (35): Right, Enter, F5 or F6 on
/// a link's row.
pub const TREE_LINK_NOT_FOLLOWED: &str = "Links are not followed in the tree.";

/// The list's title, and the region's header line.
pub const TREE_TITLE: &str = "Folder tree";

/// The cancel of a level read: shared by the tree, which cancels it, and
/// the worker, which checks it between folders and inside the provider's
/// listing.
#[derive(Clone, Debug, Default)]
pub struct TreeCancel(pub CancelToken);

impl TreeCancel {
    /// A new cancel, not cancelled.
    pub fn new() -> Self {
        Self(CancelToken::new())
    }
}

impl PartialEq for TreeCancel {
    /// Two cancels are alike when both are cancelled or both are not: a
    /// request is compared by what it asks, never by its flag's address.
    fn eq(&self, other: &Self) -> bool {
        self.0.is_cancelled() == other.0.is_cancelled()
    }
}

/// What the app asks the runtime for the folder tree.
#[derive(Clone, Debug, PartialEq)]
pub enum TreeAsk {
    /// Read the folders inside each place, in order, on one worker: each
    /// answered by its own [`TreeNote::Read`], so a level shows as soon
    /// as it is read.
    Read {
        /// The side whose tree asked, given back in every answer.
        side: Side,
        /// The read's number, given back in every answer.
        read: u64,
        /// The folders to list, the outermost first.
        places: Vec<Place>,
        /// Whether hidden folders are listed: the panel's own choice.
        hidden: bool,
        /// Stops the read between folders and inside a listing.
        cancel: TreeCancel,
    },
}

/// A folder inside a folder, as the runtime read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeChild {
    /// Its name as stored.
    pub name: String,
    /// Whether it is a link to a folder: shown, never followed.
    pub link: bool,
}

/// What the runtime answers a [`TreeAsk`].
#[derive(Debug)]
pub enum TreeNote {
    /// One folder of a [`TreeAsk::Read`]: the folders inside it, sorted,
    /// or why it could not be read, in words ("access denied").
    Read {
        /// The side whose tree asked.
        side: Side,
        /// The read's number.
        read: u64,
        /// The folder listed.
        place: Place,
        /// Its folders, or the reason it could not be read.
        result: Result<Vec<TreeChild>, String>,
    },
}

/// What is known of a folder's own folders.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kids {
    /// Not read yet.
    Unread,
    /// A read is under way, with this number.
    Reading(u64),
    /// Read: the keys of its folders, in order.
    Read(Vec<String>),
    /// It could not be read, and why.
    Failed(String),
}

/// One folder of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Node {
    place: Place,
    /// The name said first: the folder's name, or the volume's place at
    /// the top.
    name: String,
    /// 1 at the volume.
    level: usize,
    /// A link to a folder: shown, never opened.
    link: bool,
    /// Whether it is open (expanded).
    open: bool,
    kids: Kids,
    /// Its folders as last read, kept while it is read again, so its
    /// rows stay where they are.
    known: Vec<String>,
    /// The key of the folder it is in; `None` at the top.
    parent: Option<String>,
}

impl Node {
    /// The row's words: "Documents, level 2, collapsed" (29), "Documents,
    /// level 2, expanded, 4 folders" (39), "q3, level 4, no folders
    /// inside" (30), "private, level 3, cannot be read" (32). The level is
    /// always after the name.
    fn words(&self) -> String {
        let name = display_name(&self.name);
        let level = self.level;
        let state = if self.link {
            "link, not followed".to_owned()
        } else {
            match (&self.kids, self.open) {
                (Kids::Failed(_), _) => "cannot be read".to_owned(),
                (Kids::Read(kids), _) if kids.is_empty() => "no folders inside".to_owned(),
                (Kids::Read(kids), true) => {
                    format!(
                        "expanded, {}",
                        count(kids.len() as u64, "folder", "folders")
                    )
                }
                (Kids::Reading(_), true) if self.known.is_empty() => "expanded, reading".to_owned(),
                (Kids::Reading(_), true) => format!(
                    "expanded, {}",
                    count(self.known.len() as u64, "folder", "folders")
                ),
                _ => "collapsed".to_owned(),
            }
        };
        format!("{name}, level {level}, {state}")
    }
}

/// The key a place is kept under: its full text, never its name alone, so
/// two folders of the same name are two rows.
pub fn tree_key(place: &Place) -> String {
    place.to_string()
}

/// The place's name in the tree: its last name, or the whole place at a
/// top ("D:\", "/").
fn node_name(place: &Place) -> String {
    match place.name() {
        Some(name) if !name.is_empty() => name.to_owned(),
        _ => place.to_string(),
    }
}

/// The places from the volume's top down to `place`, the top first.
fn chain_of(place: &Place) -> Vec<Place> {
    let mut chain = vec![place.clone()];
    let mut at = place.clone();
    while let Some(parent) = at.parent() {
        chain.push(parent.clone());
        at = parent;
    }
    chain.reverse();
    chain
}

/// What a row of the tree is, for a frontend that gives the level and
/// the state through the platform (the window's tree roles, lane TW).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TreeRowFacts {
    /// 1 at the volume.
    pub level: usize,
    /// `Some(true)` open, `Some(false)` closed with folders inside or not
    /// read yet, `None` when it has none, cannot be read, or is a link.
    pub expanded: Option<bool>,
}

/// What a level read changed, for the app to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arrived {
    /// Nothing the tree waits for (an old read, a folder closed since).
    Nothing,
    /// The folder was read; `focused` when it is the row with the focus.
    Read {
        /// Whether the focus is on it.
        focused: bool,
    },
    /// The folder could not be read: why, in words.
    Failed {
        /// Whether the focus is on it.
        focused: bool,
        /// The folder's name.
        name: String,
        /// Why.
        why: String,
    },
}

/// One folder tree: the folders read so far, the focus, the narrowing
/// text, and the rows built from them.
#[derive(Clone, Debug)]
pub struct FolderTree {
    /// The panel whose place it follows.
    side: Side,
    /// The volume's top, level 1.
    root: Option<String>,
    /// The panel's place it last opened down to.
    follows: Option<Place>,
    nodes: HashMap<String, Node>,
    /// Places to open as soon as their parent's read shows them: the way
    /// down to the panel's folder.
    opening: Vec<String>,
    /// Where the focus goes once that row exists.
    wanted: Option<String>,
    /// Typing narrows the rows to the names holding this text.
    narrow: String,
    /// The reads under way, each with its cancel.
    reads: Vec<(u64, TreeCancel)>,
    /// The reads asked for by a row's id (a screen reader's Expand).
    asked: Vec<u64>,
    /// The line said in place of rows (an archive); `None` normally.
    unavailable: Option<&'static str>,
    list: ListModel,
}

impl FolderTree {
    /// An empty tree for a side's panel.
    pub fn new(side: Side) -> Self {
        let mut list = ListModel::new(TREE_TITLE);
        list.set_empty_text("Reading folders");
        Self {
            side,
            root: None,
            follows: None,
            nodes: HashMap::new(),
            opening: Vec::new(),
            wanted: None,
            narrow: String::new(),
            reads: Vec::new(),
            asked: Vec::new(),
            unavailable: None,
            list,
        }
    }

    /// The side whose panel it follows.
    pub fn side(&self) -> Side {
        self.side
    }

    /// Changes the side it follows (the shared tree follows the active
    /// panel).
    pub fn set_side(&mut self, side: Side) {
        self.side = side;
    }

    /// The panel's place the tree last opened down to.
    pub fn follows(&self) -> Option<&Place> {
        self.follows.as_ref()
    }

    /// Takes `place` as the panel's place it follows, without opening it:
    /// Show in the panel sends the panel where the tree already is.
    pub fn set_follows(&mut self, place: &Place) {
        self.follows = Some(place.clone());
    }

    /// The rows as drawn, the focus among them.
    pub fn list(&self) -> &ListModel {
        &self.list
    }

    /// The line said in place of the rows, if any.
    pub fn unavailable(&self) -> Option<&'static str> {
        self.unavailable
    }

    /// The narrowing text typed so far.
    pub fn narrow(&self) -> &str {
        &self.narrow
    }

    /// Whether the focus waits for the panel's folder's row, still on its
    /// way.
    pub fn waits_for_focus(&self) -> bool {
        self.wanted.is_some()
    }

    /// Whether a read is under way.
    pub fn is_reading(&self) -> bool {
        !self.reads.is_empty()
    }

    /// Opens the tree down to `place`: from its volume's top, each folder
    /// on the way open, the focus on `place` once its row exists. Gives
    /// the folders to read, outermost first; empty when they are known.
    /// An archive gives none and makes the tree say
    /// [`TREE_IN_ARCHIVE`].
    pub fn open_down_to(&mut self, place: &Place) -> Vec<Place> {
        self.follows = Some(place.clone());
        if place.kind() == PlaceKind::Archive {
            self.cancel_reads();
            self.nodes.clear();
            self.root = None;
            self.opening.clear();
            self.wanted = None;
            self.unavailable = Some(TREE_IN_ARCHIVE);
            self.rebuild();
            return Vec::new();
        }
        self.unavailable = None;
        let chain = chain_of(place);
        let top = tree_key(&chain[0]);
        if self.root.as_deref() != Some(top.as_str()) {
            // Another volume: a new tree.
            self.cancel_reads();
            self.nodes.clear();
            self.narrow.clear();
            self.nodes.insert(
                top.clone(),
                Node {
                    place: chain[0].clone(),
                    name: node_name(&chain[0]),
                    level: 1,
                    link: false,
                    open: false,
                    kids: Kids::Unread,
                    known: Vec::new(),
                    parent: None,
                },
            );
            self.root = Some(top);
        }
        let mut reads = Vec::new();
        self.opening.clear();
        for at in &chain {
            let key = tree_key(at);
            match self.nodes.get_mut(&key) {
                Some(node) => {
                    node.open = true;
                    // Read again: what is inside may have changed.
                    if !matches!(node.kids, Kids::Reading(_)) {
                        reads.push(at.clone());
                    }
                }
                None => {
                    self.opening.push(key);
                    reads.push(at.clone());
                }
            }
        }
        let wanted = tree_key(place);
        self.wanted = Some(wanted.clone());
        self.rebuild();
        if self.list.focus_id(&wanted) {
            self.wanted = None;
        }
        reads
    }

    /// Marks these folders as read by `read`, with its cancel kept.
    pub fn reading(&mut self, read: u64, places: &[Place], cancel: TreeCancel) {
        for place in places {
            if let Some(node) = self.nodes.get_mut(&tree_key(place)) {
                node.kids = Kids::Reading(read);
            }
        }
        self.reads.push((read, cancel));
        self.rebuild();
    }

    /// Stops every read under way; a folder being read goes back to not
    /// read and closed, except on the way to the panel's folder.
    pub fn cancel_reads(&mut self) -> bool {
        let any = !self.reads.is_empty();
        for (_, cancel) in self.reads.drain(..) {
            cancel.0.cancel();
        }
        for node in self.nodes.values_mut() {
            if matches!(node.kids, Kids::Reading(_)) {
                // A folder read before keeps what it showed.
                if node.known.is_empty() {
                    node.kids = Kids::Unread;
                    node.open = false;
                } else {
                    node.kids = Kids::Read(node.known.clone());
                }
            }
        }
        self.opening.clear();
        self.rebuild();
        any
    }

    /// A read's answer for one folder.
    pub fn arrived(
        &mut self,
        read: u64,
        place: &Place,
        result: Result<Vec<TreeChild>, String>,
    ) -> Arrived {
        let key = tree_key(place);
        let Some(node) = self.nodes.get(&key) else {
            return Arrived::Nothing;
        };
        if node.kids != Kids::Reading(read) {
            return Arrived::Nothing;
        }
        let level = node.level;
        // A row the focus only rests on while it waits for the panel's
        // folder is not said: the panel's folder is, when it lands.
        let focused = self.wanted.is_none() && self.focused_key().as_deref() == Some(key.as_str());
        let outcome = match result {
            Ok(children) => {
                let mut keys = Vec::new();
                for child in children {
                    let Ok(at) = place.join(&child.name) else {
                        continue;
                    };
                    let child_key = tree_key(&at);
                    let opening = self.opening.contains(&child_key);
                    let entry = self.nodes.entry(child_key.clone()).or_insert_with(|| Node {
                        place: at.clone(),
                        name: child.name.clone(),
                        level: level + 1,
                        link: child.link,
                        open: false,
                        kids: Kids::Unread,
                        known: Vec::new(),
                        parent: Some(key.clone()),
                    });
                    entry.link = child.link;
                    if opening && !child.link {
                        entry.open = true;
                        if entry.kids == Kids::Unread {
                            entry.kids = Kids::Reading(read);
                        }
                    }
                    keys.push(child_key);
                }
                // The way down to the panel's folder holds even a folder
                // its parent did not list (a hidden one while hidden
                // folders are off): the panel is in it, so it exists.
                for wanted in self.opening.clone() {
                    let Some(at) = self.place_of_opening(&wanted, place) else {
                        continue;
                    };
                    if keys.contains(&wanted) {
                        continue;
                    }
                    self.nodes.entry(wanted.clone()).or_insert_with(|| Node {
                        place: at.clone(),
                        name: node_name(&at),
                        level: level + 1,
                        link: false,
                        open: true,
                        kids: Kids::Reading(read),
                        known: Vec::new(),
                        parent: Some(key.clone()),
                    });
                    keys.push(wanted);
                }
                if let Some(node) = self.nodes.get_mut(&key) {
                    node.known = keys.clone();
                    node.kids = Kids::Read(keys);
                }
                Arrived::Read { focused }
            }
            Err(why) => {
                let name = node.name.clone();
                if let Some(node) = self.nodes.get_mut(&key) {
                    node.kids = Kids::Failed(why.clone());
                    node.open = false;
                }
                Arrived::Failed { focused, name, why }
            }
        };
        self.opening.retain(|k| *k != key);
        let still = self.nodes.values().any(|n| n.kids == Kids::Reading(read));
        if !still {
            self.reads.retain(|(r, _)| *r != read);
        }
        self.rebuild();
        if let Some(wanted) = self.wanted.clone()
            && self.list.focus_id(&wanted)
        {
            self.wanted = None;
        }
        outcome
    }

    /// The child of `parent` among the places still to open, if `key` is
    /// one.
    fn place_of_opening(&self, key: &str, parent: &Place) -> Option<Place> {
        let follows = self.follows.as_ref()?;
        chain_of(follows)
            .into_iter()
            .find(|p| tree_key(p) == key && p.parent().as_ref() == Some(parent))
    }

    /// The focused row's key.
    pub fn focused_key(&self) -> Option<String> {
        self.list.focused().map(|row| row.id.clone())
    }

    /// The focused folder's place.
    pub fn focused_place(&self) -> Option<Place> {
        let key = self.focused_key()?;
        self.nodes.get(&key).map(|n| n.place.clone())
    }

    /// Whether the focused row is a link.
    pub fn focused_is_link(&self) -> bool {
        self.focused_node().is_some_and(|n| n.link)
    }

    fn focused_node(&self) -> Option<&Node> {
        let key = self.focused_key()?;
        self.nodes.get(&key)
    }

    /// The focused row's words.
    pub fn focused_words(&self) -> Option<String> {
        self.focused_node().map(Node::words)
    }

    /// A row's level and state, for a frontend that gives them through the
    /// platform.
    pub fn facts(&self, id: &str) -> Option<TreeRowFacts> {
        let node = self.nodes.get(id)?;
        let expanded = match (&node.kids, node.link) {
            (_, true) | (Kids::Failed(_), _) => None,
            (Kids::Read(kids), _) if kids.is_empty() => None,
            _ => Some(node.open),
        };
        Some(TreeRowFacts {
            level: node.level,
            expanded,
        })
    }

    /// Whether the focused folder is being read: its row is said when the
    /// read lands.
    pub fn focused_is_reading(&self) -> bool {
        self.focused_node()
            .is_some_and(|node| matches!(node.kids, Kids::Reading(_)))
    }

    /// What Right does to the focused row.
    pub fn expand(&mut self) -> Expand {
        let Some(key) = self.focused_key() else {
            return Expand::Nothing;
        };
        let Some(node) = self.nodes.get_mut(&key) else {
            return Expand::Nothing;
        };
        if node.link {
            return Expand::Link;
        }
        if node.open {
            return match &node.kids {
                Kids::Read(kids) => match kids.first() {
                    Some(first) => {
                        let first = first.clone();
                        self.narrow.clear();
                        self.rebuild();
                        self.list.focus_id(&first);
                        Expand::Moved
                    }
                    None => Expand::NoFolders,
                },
                Kids::Reading(_) => match node.known.first() {
                    Some(first) => {
                        let first = first.clone();
                        self.narrow.clear();
                        self.rebuild();
                        self.list.focus_id(&first);
                        Expand::Moved
                    }
                    None => Expand::StillReading,
                },
                _ => Expand::Nothing,
            };
        }
        node.open = true;
        let place = node.place.clone();
        self.rebuild();
        Expand::Read(place)
    }

    /// What Left does to the focused row.
    pub fn collapse(&mut self) -> Collapse {
        let Some(key) = self.focused_key() else {
            return Collapse::Nothing;
        };
        let Some(node) = self.nodes.get_mut(&key) else {
            return Collapse::Nothing;
        };
        let has_kids = !matches!(&node.kids, Kids::Read(kids) if kids.is_empty())
            && !matches!(node.kids, Kids::Failed(_));
        if node.open && has_kids && !node.link {
            node.open = false;
            if let Kids::Reading(read) = node.kids {
                node.kids = Kids::Unread;
                self.drop_read(read);
            }
            self.rebuild();
            return Collapse::Closed;
        }
        match node.parent.clone() {
            Some(parent) => {
                self.narrow.clear();
                self.rebuild();
                self.list.focus_id(&parent);
                Collapse::Moved
            }
            None => Collapse::Top,
        }
    }

    /// Forgets a read's cancel once nothing waits for it, and cancels it.
    fn drop_read(&mut self, read: u64) {
        let still = self.nodes.values().any(|n| n.kids == Kids::Reading(read));
        if !still && let Some(at) = self.reads.iter().position(|(r, _)| *r == read) {
            let (_, cancel) = self.reads.remove(at);
            cancel.0.cancel();
        }
    }

    /// A move of the focus; whether it moved.
    pub fn move_focus(&mut self, movement: Move) -> bool {
        self.list.move_focus(movement)
    }

    /// The focus onto the shown row with this id; whether there is one.
    pub fn focus_row(&mut self, id: &str) -> bool {
        self.list.focus_id(id)
    }

    /// Say Status: the row, then its place among its siblings ("q3, level
    /// 6, collapsed, 1 of 2 in 2026"), or "top of the tree".
    pub fn status(&self) -> Option<String> {
        let node = self.focused_node()?;
        let words = node.words();
        let Some(parent) = node.parent.as_ref().and_then(|p| self.nodes.get(p)) else {
            return Some(format!("{words}, top of the tree"));
        };
        let kids = &parent.known;
        let key = tree_key(&node.place);
        let at = kids.iter().position(|k| *k == key).map_or(0, |i| i + 1);
        Some(format!(
            "{words}, {at} of {} in {}",
            kids.len(),
            display_name(&parent.name)
        ))
    }

    /// Typing narrows: the rows become those whose name holds the text,
    /// the focus on the first from where it is. Gives how many match.
    pub fn narrow_by(&mut self, letter: char) -> usize {
        self.narrow.push(letter);
        self.rebuild_narrowed()
    }

    /// Backspace in the narrowing text; how many match.
    pub fn narrow_back(&mut self) -> usize {
        self.narrow.pop();
        self.rebuild_narrowed()
    }

    /// Clears the narrowing text; whether there was any.
    pub fn narrow_clear(&mut self) -> bool {
        if self.narrow.is_empty() {
            return false;
        }
        self.narrow.clear();
        self.rebuild();
        true
    }

    fn rebuild_narrowed(&mut self) -> usize {
        let before = self.list.focus_index().unwrap_or(0);
        self.rebuild();
        let shown = self.list.len();
        if shown > 0 && self.list.focus_index().is_none() {
            self.list.move_focus(Move::To(before.min(shown - 1)));
        }
        shown
    }

    /// The rows, open folders' folders under them, narrowed when text was
    /// typed. The focus stays on its folder by key.
    fn rebuild(&mut self) {
        let mut rows = Vec::new();
        if let Some(root) = self.root.clone() {
            let needle = self.narrow.to_lowercase();
            let mut stack = vec![root];
            while let Some(key) = stack.pop() {
                let Some(node) = self.nodes.get(&key) else {
                    continue;
                };
                if needle.is_empty() || node.name.to_lowercase().contains(&needle) {
                    rows.push(ListRow::new(key.clone(), node.words()));
                }
                // Read, or read again with its last folders kept.
                if node.open && matches!(node.kids, Kids::Read(_) | Kids::Reading(_)) {
                    stack.extend(node.known.iter().rev().cloned());
                }
            }
        }
        let empty = match self.unavailable {
            Some(line) => line.to_owned(),
            None if !self.narrow.is_empty() => format!("No folder name holds {}", self.narrow),
            None => "Reading folders".to_owned(),
        };
        self.list.set_empty_text(empty);
        let _ = self.list.set_rows(rows);
    }
}

/// What Right did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expand {
    /// Nothing focused.
    Nothing,
    /// The row is a link: never followed.
    Link,
    /// The folder opened: read it.
    Read(Place),
    /// It was open: the focus is on its first folder.
    Moved,
    /// It is open and has no folders inside.
    NoFolders,
    /// It is open and still being read.
    StillReading,
}

/// What Left did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Collapse {
    /// Nothing focused.
    Nothing,
    /// The folder closed.
    Closed,
    /// It was closed: the focus is on its parent.
    Moved,
    /// It was closed and is the volume's top.
    Top,
}

/// The folder tree's state in the app, held by `App` from its start
/// (reserved by lane P6, so lane TA adds no field to `app.rs`): whether
/// it is shown, where the focus is, and the trees read so far.
#[derive(Debug, Default)]
#[non_exhaustive]
pub struct TreeState {
    /// Whether the region is shown.
    pub(crate) shown: bool,
    /// Whether the focus is in it.
    pub(crate) focused: bool,
    /// Whether the settings were read (the tree's first use).
    pub(crate) begun: bool,
    /// One tree per panel (`tree.mode = "per_panel"`), else one shared.
    pub(crate) per_panel: bool,
    /// The trees: the shared one in the first slot, or one per side.
    pub(crate) trees: [Option<FolderTree>; 2],
    /// The next read's number.
    pub(crate) next_read: u64,
}

impl TreeState {
    /// The slot of the tree that serves a side.
    pub(crate) fn slot(&self, side: Side) -> usize {
        if self.per_panel { side.index() } else { 0 }
    }

    /// The tree that serves a side, if made.
    pub(crate) fn tree(&self, side: Side) -> Option<&FolderTree> {
        self.trees[self.slot(side)].as_ref()
    }

    /// The tree that serves a side, made on first use.
    pub(crate) fn tree_mut(&mut self, side: Side) -> &mut FolderTree {
        let slot = self.slot(side);
        self.trees[slot].get_or_insert_with(|| FolderTree::new(side))
    }

    /// A new read's number.
    pub(crate) fn take_read(&mut self) -> u64 {
        self.next_read += 1;
        self.next_read
    }
}

#[cfg(test)]
mod tests;
