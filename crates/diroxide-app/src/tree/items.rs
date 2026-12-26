//! The folder tree as the system's tree sees it (alpha 7, lane TR1): each
//! row as an item with its name alone, its parent, its place among its
//! siblings and its state, for a frontend whose platform says the level
//! and the open or closed state by itself; and a row opened or closed by
//! its id, for a screen reader's Expand and Collapse. The rows' own words
//! ([`FolderTree::list`]) are what they were.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use diroxide_core::Place;
use diroxide_core::names::display_name;

use super::{FolderTree, Kids, chain_of, tree_key};

/// What a tree row's state is, where no system state says it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TreeRowState {
    /// Nothing to add: open, or closed.
    #[default]
    Plain,
    /// It could not be listed.
    CannotBeRead,
    /// A link to a folder, never followed.
    Link,
    /// Open, its folders still on their way.
    Reading,
    /// Read, with no folders inside.
    NoFolders,
}

impl TreeRowState {
    /// The state in words, as the row says it: "cannot be read"; `None`
    /// when there is nothing to add.
    pub const fn words(self) -> Option<&'static str> {
        match self {
            Self::Plain => None,
            Self::CannotBeRead => Some("cannot be read"),
            Self::Link => Some("link, not followed"),
            Self::Reading => Some("reading"),
            Self::NoFolders => Some("no folders inside"),
        }
    }
}

/// One row of the tree as an item of a system's tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TreeItem {
    /// The row's id.
    pub id: String,
    /// Where the row is among the rows shown, from 0.
    pub index: usize,
    /// The folder's name, with no level and no state.
    pub name: String,
    /// 1 at the volume.
    pub level: usize,
    /// The id of the row it is in; `None` at the top.
    pub parent: Option<String>,
    /// Its place among its siblings, from 0.
    pub position: usize,
    /// How many siblings there are, itself among them.
    pub siblings: usize,
    /// As [`TreeRowFacts::expanded`](super::TreeRowFacts::expanded).
    pub expanded: Option<bool>,
    /// How many folders are inside, as far as they were read.
    pub folders: usize,
    /// What no system state says.
    pub state: TreeRowState,
    /// Whether a read of it is under way.
    pub reading: bool,
}

impl FolderTree {
    /// The rows of `range` as items, in their order, with every ancestor
    /// that is above the range before them, the outermost first: so an
    /// item's parent is always there. Empty while the tree is narrowed,
    /// when a row's parent may not be shown at all.
    pub fn items(&self, range: Range<usize>) -> Vec<TreeItem> {
        if !self.narrow.is_empty() {
            return Vec::new();
        }
        let rows = self.list.rows();
        let end = range.end.min(rows.len());
        let start = range.start.min(end);
        let mut shown: Vec<(usize, &str)> = Vec::new();
        // Only the first row's ancestors can be above the range: the rows
        // are in the tree's order.
        let mut wanted = rows[start..end]
            .first()
            .and_then(|row| self.nodes.get(&row.id))
            .and_then(|node| node.parent.as_deref());
        for (index, row) in rows[..start].iter().enumerate().rev() {
            let Some(parent) = wanted else {
                break;
            };
            if row.id == parent {
                shown.push((index, &row.id));
                wanted = self.nodes.get(parent).and_then(|n| n.parent.as_deref());
            }
        }
        shown.reverse();
        shown.extend((start..end).map(|index| (index, rows[index].id.as_str())));
        // Where the last sibling of each parent was found: the next one is
        // after it, so a long folder is walked once.
        let mut found: HashMap<&str, usize> = HashMap::new();
        shown
            .into_iter()
            .filter_map(|(index, id)| {
                let node = self.nodes.get(id)?;
                let facts = self.facts(id)?;
                let parent = node.parent.as_deref();
                let (position, siblings) = match parent.and_then(|p| Some((p, self.nodes.get(p)?)))
                {
                    Some((key, parent)) => {
                        let from = found.get(key).copied().unwrap_or(0);
                        let known = &parent.known;
                        let position = known[from.min(known.len())..]
                            .iter()
                            .position(|k| k == id)
                            .map_or(0, |at| at + from);
                        found.insert(key, position);
                        (position, known.len())
                    }
                    None => (0, 1),
                };
                let reading = matches!(node.kids, Kids::Reading(_));
                let state = if node.link {
                    TreeRowState::Link
                } else {
                    match &node.kids {
                        Kids::Failed(_) => TreeRowState::CannotBeRead,
                        Kids::Read(kids) if kids.is_empty() => TreeRowState::NoFolders,
                        Kids::Reading(_) if node.open && node.known.is_empty() => {
                            TreeRowState::Reading
                        }
                        _ => TreeRowState::Plain,
                    }
                };
                Some(TreeItem {
                    id: id.to_owned(),
                    index,
                    name: display_name(&node.name).into_owned(),
                    level: facts.level,
                    parent: parent.map(str::to_owned),
                    position,
                    siblings,
                    expanded: facts.expanded,
                    folders: node.known.len(),
                    state,
                    reading,
                })
            })
            .collect()
    }

    /// Opens the closed folder with this id, the focus staying where it
    /// is: the folder to read. `None`, and nothing changed, for a folder
    /// already open, a link, one with no folders inside, one that cannot
    /// be read, or an id the tree does not hold.
    pub fn open_row(&mut self, id: &str) -> Option<Place> {
        if self.facts(id)?.expanded != Some(false) {
            return None;
        }
        let node = self.nodes.get_mut(id)?;
        node.open = true;
        let place = node.place.clone();
        self.rebuild();
        Some(place)
    }

    /// Closes the open folder with this id. The focus stays, except from
    /// a folder inside it, whose row goes: then it is on the closed
    /// folder. Whether it closed.
    pub fn close_row(&mut self, id: &str) -> bool {
        if self.facts(id).and_then(|facts| facts.expanded) != Some(true) {
            return false;
        }
        let inside = self
            .focused_key()
            .is_some_and(|focused| focused != id && self.is_inside(&focused, id));
        let Some(node) = self.nodes.get_mut(id) else {
            return false;
        };
        node.open = false;
        let read = match node.kids {
            Kids::Reading(read) => {
                node.kids = Kids::Unread;
                Some(read)
            }
            _ => None,
        };
        // The way down to the panel's folder goes through it: the focus no
        // longer waits for a row that will not come.
        let on_the_way = self
            .follows
            .as_ref()
            .is_some_and(|place| chain_of(place).iter().any(|at| tree_key(at) == id));
        if on_the_way {
            self.opening.clear();
            self.wanted = None;
        }
        if let Some(read) = read {
            self.drop_read(read);
        }
        self.rebuild();
        if inside {
            self.list.focus_id(id);
        }
        true
    }

    /// Whether the row `id` is somewhere inside the folder `ancestor`.
    fn is_inside(&self, id: &str, ancestor: &str) -> bool {
        let mut at = self.nodes.get(id).and_then(|n| n.parent.as_deref());
        while let Some(key) = at {
            if key == ancestor {
                return true;
            }
            at = self.nodes.get(key).and_then(|n| n.parent.as_deref());
        }
        false
    }

    /// A read asked for by a row's id: said when it fails, wherever the
    /// focus is.
    pub(crate) fn say_if_it_fails(&mut self, read: u64) {
        let under_way: HashSet<u64> = self.reads.iter().map(|(r, _)| *r).collect();
        self.asked.retain(|r| under_way.contains(r));
        self.asked.push(read);
    }

    /// Whether this read was asked for by a row's id; asked once.
    pub(crate) fn take_asked(&mut self, read: u64) -> bool {
        let before = self.asked.len();
        self.asked.retain(|r| *r != read);
        self.asked.len() != before
    }
}
