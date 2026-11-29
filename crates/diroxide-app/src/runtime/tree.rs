//! The runtime half of the folder tree (alpha 6, lane TA): the folders of
//! each place asked for, read one level at a time on a worker through the
//! place's provider, answered as [`crate::tree::TreeNote`], one note a
//! folder, and stopped by the ask's cancel between folders and inside a
//! listing.
//!
//! Reserved by the contract step (lane P6): `Request::Tree` reaches
//! [`Runtime::tree_request`].
//!
//! Only folders are kept, and links to folders, which the tree shows and
//! never follows: nothing here lists a link's target. Hidden folders are
//! kept only when the panel shows hidden entries. The names are sorted
//! without regard to case, the same name in two cases kept apart.

use std::sync::Arc;

use diroxide_core::{Entry, EntryKind, Place};
use diroxide_vfs::{OpContext, Registry, VfsError};

use super::Runtime;
use crate::app::AppEvent;
use crate::tree::{TreeAsk, TreeChild, TreeNote};

/// The folders inside one place, or why it could not be read, in words.
fn tree_level(
    registry: &Registry,
    place: &Place,
    hidden: bool,
    ctx: &OpContext,
) -> Result<Vec<TreeChild>, VfsError> {
    registry
        .resolve(place)
        .and_then(|provider| provider.list(place, ctx))
        .map(|entries| tree_children(entries, hidden))
}

/// The folders among a listing's entries, sorted.
fn tree_children(entries: Vec<Entry>, hidden: bool) -> Vec<TreeChild> {
    let mut children: Vec<TreeChild> = entries
        .into_iter()
        .filter(|entry| hidden || !entry.hidden)
        .filter_map(|entry| {
            let link = match entry.kind {
                EntryKind::Folder => false,
                EntryKind::Link => {
                    let to_folder = entry
                        .link
                        .as_ref()
                        .and_then(|link| link.points_to)
                        .is_some_and(|kind| kind == EntryKind::Folder);
                    if !to_folder {
                        return None;
                    }
                    true
                }
                _ => return None,
            };
            Some(TreeChild {
                name: entry.name,
                link,
            })
        })
        .collect();
    children.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.name.cmp(&b.name))
    });
    children
}

impl Runtime {
    /// Carries out one ask of lane TA.
    pub(super) fn tree_request(&mut self, ask: TreeAsk) {
        match ask {
            TreeAsk::Read {
                side,
                read,
                places,
                hidden,
                cancel,
            } => {
                let registry = Arc::clone(&self.registry);
                self.worker(move |shared| {
                    let ctx = OpContext::new().with_cancel(cancel.0.clone());
                    for place in places {
                        if cancel.0.is_cancelled() {
                            return;
                        }
                        let result = tree_level(&registry, &place, hidden, &ctx);
                        // A read stopped partway says nothing: the tree
                        // forgot it when it was cancelled.
                        if cancel.0.is_cancelled() || matches!(result, Err(VfsError::Cancelled)) {
                            return;
                        }
                        let note = TreeNote::Read {
                            side,
                            read,
                            place,
                            result: result.map_err(|error| error.to_string()),
                        };
                        shared.send(AppEvent::Tree(Box::new(note)));
                    }
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use diroxide_core::Link;

    use super::*;

    fn folder(name: &str) -> Entry {
        Entry::new(name, EntryKind::Folder)
    }

    /// Folders only, links to folders marked, hidden ones by the panel's
    /// choice, sorted without regard to case.
    #[test]
    fn a_level_keeps_folders_and_links_to_folders_sorted() {
        let mut hidden = folder(".cache");
        hidden.hidden = true;
        let mut to_folder = Entry::new("photos-link", EntryKind::Link);
        to_folder.link = Some(Link {
            target: "photos".to_owned(),
            points_to: Some(EntryKind::Folder),
        });
        let mut to_file = Entry::new("notes-link", EntryKind::Link);
        to_file.link = Some(Link {
            target: "notes.txt".to_owned(),
            points_to: Some(EntryKind::File),
        });
        let entries = vec![
            folder("work"),
            Entry::new("readme.txt", EntryKind::File),
            folder("Archive"),
            hidden,
            to_folder,
            to_file,
            Entry::new("old.zip", EntryKind::Archive),
        ];
        let names = |kids: &[TreeChild]| {
            kids.iter()
                .map(|k| (k.name.clone(), k.link))
                .collect::<Vec<_>>()
        };
        let shown = tree_children(entries.clone(), false);
        assert_eq!(
            names(&shown),
            [
                ("Archive".to_owned(), false),
                ("photos-link".to_owned(), true),
                ("work".to_owned(), false)
            ]
        );
        let all = tree_children(entries, true);
        assert_eq!(all.first().map(|k| k.name.as_str()), Some(".cache"));
        assert_eq!(all.len(), 4);
    }
}
