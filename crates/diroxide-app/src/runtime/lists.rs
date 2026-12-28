//! The runtime half of the flat view, collections and recent files
//! (alpha 5, lane LA): walks, reads and writes on workers, answered as
//! [`crate::lists::ListsNote`].
//!
//! `Request::Lists` reaches [`Runtime::lists_request`]. The flat view's
//! walk takes the search's place in the runtime, so the results lister's
//! Escape stops it and its rows arrive as a search's do; the collections
//! and the recent files are read and written in the state folder only.

use std::sync::Arc;
use std::time::Instant;

use diroxide_config::{Paths, RecentFiles};
use diroxide_core::{Entry, EntryKind, Message, Place};
use diroxide_search::{
    CollectionError, Collections, Freshness, SearchControl, SearchHit, item_freshness,
};
use diroxide_vfs::{OpContext, Registry, VfsError};

use super::{BatchSink, Runtime};
use crate::app::AppEvent;
use crate::lists::{CollectionRow, ListPurpose, ListsAsk, ListsNote};

/// The sentence when there is no state folder (a test, or a run that
/// could not make one).
pub(super) const NO_STATE: &str = "Lists need a state folder, and this run has none.";

/// How places looked up came out: there, gone, not checked.
#[derive(Default)]
pub(super) struct Looked {
    pub(super) hits: Vec<SearchHit>,
    pub(super) gone: Vec<Place>,
    pub(super) unknown: u64,
}

/// Looks each place up through its provider: the ones there with their
/// entries, the gone ones, and a count of those that could not be
/// checked (listed as plain files, so they still show).
pub(super) fn look_up(registry: &Registry, places: Vec<Place>) -> Looked {
    let ctx = OpContext::new();
    let mut looked = Looked::default();
    for place in places {
        match registry
            .resolve(&place)
            .and_then(|provider| provider.stat(&place, &ctx))
        {
            Ok(entry) => looked.hits.push(SearchHit::new(place, entry)),
            Err(VfsError::NotFound) => looked.gone.push(place),
            Err(_) => {
                looked.unknown += 1;
                let name = place.name().unwrap_or_default().to_owned();
                looked
                    .hits
                    .push(SearchHit::new(place, Entry::new(name, EntryKind::File)));
            }
        }
    }
    looked
}

fn failed(error: &CollectionError) -> ListsNote {
    ListsNote::Say(Message::error(error.to_string()))
}

impl Runtime {
    /// Sends a note back to the app.
    fn lists_send(shared: &Arc<super::Shared>, note: ListsNote) {
        shared.send(AppEvent::Lists(Box::new(note)));
    }

    /// Carries out one ask of lane LA.
    pub(super) fn lists_request(&mut self, ask: ListsAsk) {
        if let ListsAsk::Flat {
            list,
            root,
            options,
        } = ask
        {
            self.flat_walk(list, root, options);
            return;
        }
        if let ListsAsk::CheckItems { list, name, places } = ask {
            self.check_items(list, name, places);
            return;
        }
        if let ListsAsk::PlanCopies { request, copies } = ask {
            // Planned by the engine as moves into several folders are
            // (`Request::PlanMoves`), so the checks and the queue's note
            // of a planned job are any copy's.
            self.scheduler.planned(&request);
            let engine = self.engine.clone();
            let control = diroxide_ops::JobControl::new();
            self.worker(move |shared| {
                let sink = super::forward_sink(request.id, shared, &engine, &control);
                let result = engine
                    .plan_copies(&request, &copies, &control, &sink)
                    .map(Box::new);
                shared.send(AppEvent::Planned {
                    job: request.id,
                    result,
                });
            });
            return;
        }
        if let ListsAsk::Places {
            side,
            title,
            start,
            places,
        } = ask
        {
            let registry = Arc::clone(&self.registry);
            self.worker(move |shared| {
                let looked = look_up(&registry, places);
                let note = ListsNote::Places {
                    side,
                    title,
                    start,
                    hits: looked.hits,
                    gone: looked.gone,
                };
                Self::lists_send(shared, note);
            });
            return;
        }
        let Some(paths) = self.paths.clone() else {
            // Recording a recent file without a state folder is quiet.
            if !matches!(ask, ListsAsk::Record { .. }) {
                let note = ListsNote::Say(Message::status(NO_STATE));
                self.queue.push_back(AppEvent::Lists(Box::new(note)));
            }
            return;
        };
        let registry = Arc::clone(&self.registry);
        self.worker(move |shared| {
            if let Some(note) = state_work(&paths, &registry, ask) {
                Self::lists_send(shared, note);
            }
        });
    }

    /// The flat view's walk: it takes the search's place, so Escape in
    /// the results lister stops it, and its rows reach the list as a
    /// search's do.
    fn flat_walk(&mut self, list: u64, root: Place, options: diroxide_search::FlatOptions) {
        if let Some((_, old)) = self.search.take() {
            old.cancel();
        }
        let control = SearchControl::new();
        self.search = Some((list, control.clone()));
        let registry = Arc::clone(&self.registry);
        self.worker(move |shared| {
            let mut sink = BatchSink {
                shared: Arc::clone(shared),
                search: list,
                batch: Vec::new(),
                sent: Instant::now(),
                progress_sent: None,
            };
            let result =
                diroxide_search::flat_view(&root, &options, &registry, &control, &mut sink);
            sink.flush();
            let leaf = crate::panel::place_leaf(&root);
            let result = result
                .map(Box::new)
                .map_err(|error| Message::from_error("list", &leaf, &error));
            Self::lists_send(shared, ListsNote::FlatDone { list, result });
        });
    }

    /// A collection's items checked in batches for its open list (alpha
    /// 6, lane FA): it takes the search's place, so Escape in the lister
    /// stops it and F2 holds it, between two batches; each batch answers as
    /// it is checked.
    fn check_items(&mut self, list: u64, name: String, places: Vec<Place>) {
        if let Some((_, old)) = self.search.take() {
            old.cancel();
        }
        let control = SearchControl::new();
        self.search = Some((list, control.clone()));
        let registry = Arc::clone(&self.registry);
        self.worker(move |shared| {
            check_batches(&registry, &control, (list, name), &places, &mut |note| {
                Self::lists_send(shared, note);
            });
        });
    }
}

/// Checks a collection's items a batch at a time, each batch sent as it is
/// checked and the counts at the end. Between two batches it waits while it
/// is paused, and ends when it was stopped.
fn check_batches(
    registry: &Registry,
    control: &SearchControl,
    (list, name): (u64, String),
    places: &[Place],
    send: &mut dyn FnMut(ListsNote),
) {
    let items = places.len() as u64;
    let (mut checked, mut gone, mut unknown) = (0u64, 0u64, 0u64);
    let mut stopped = false;
    for batch in places.chunks(CHECK_BATCH) {
        if super::held_or_stopped(control) {
            stopped = true;
            break;
        }
        let (hits, lost, not_known) = check_in_order(registry, batch);
        checked += batch.len() as u64;
        gone += lost.len() as u64;
        unknown += not_known;
        send(ListsNote::ItemsChecked {
            list,
            hits,
            gone: lost,
        });
    }
    send(ListsNote::ItemsDone {
        list,
        name,
        checked,
        items,
        gone,
        unknown,
        stopped,
    });
}

/// How many of a collection's items are checked in one batch.
const CHECK_BATCH: usize = 50;

/// Checks a batch of items, keeping their order: each there with its
/// entry, each gone or not checked with a bare entry; the gone ones, and
/// how many could not be checked.
fn check_in_order(registry: &Registry, batch: &[Place]) -> (Vec<SearchHit>, Vec<Place>, u64) {
    let ctx = OpContext::new();
    let mut hits = Vec::with_capacity(batch.len());
    let mut gone = Vec::new();
    let mut unknown = 0;
    for place in batch {
        let bare = || {
            let name = place.name().unwrap_or_default().to_owned();
            SearchHit::new(place.clone(), Entry::new(name, EntryKind::File))
        };
        match registry
            .resolve(place)
            .and_then(|provider| provider.stat(place, &ctx))
        {
            Ok(entry) => hits.push(SearchHit::new(place.clone(), entry)),
            Err(VfsError::NotFound) => {
                gone.push(place.clone());
                hits.push(bare());
            }
            Err(_) => {
                unknown += 1;
                hits.push(bare());
            }
        }
    }
    (hits, gone, unknown)
}

/// The asks that read or write the state folder, on a worker. `None`
/// when there is nothing to say (a recent file kept).
fn state_work(paths: &Paths, registry: &Registry, ask: ListsAsk) -> Option<ListsNote> {
    let collections = Collections::in_state_folder(&paths.state_dir);
    let note = match ask {
        ListsAsk::Collections { side, purpose } => {
            let (listed, problems) = collections.list();
            let rows = listed
                .into_iter()
                .filter(|item| purpose == ListPurpose::Open || !item.is_live())
                .map(|item| CollectionRow {
                    words: item.saved.row_words(),
                    live: item.is_live(),
                    name: item.saved.name,
                })
                .collect();
            ListsNote::Collections {
                side,
                purpose,
                rows,
                problems,
            }
        }
        ListsAsk::Open { side, name } => match collections.find(&name) {
            None => failed(&CollectionError::NotFound(name)),
            Some(found) if found.is_live() => ListsNote::Live {
                saved: Box::new(found.saved),
            },
            // The list opens at once; its items are checked after, in
            // batches (alpha 6).
            Some(found) => ListsNote::CollectionItems {
                side,
                name: found.saved.name,
                places: found.saved.items.iter().map(|i| i.place.clone()).collect(),
            },
        },
        ListsAsk::Add {
            name,
            places,
            clock,
        } => match collections.add(&name, places, clock.0.as_ref()) {
            Ok((listed, added)) => ListsNote::Added {
                words: listed.saved.added_words(added),
            },
            Err(error) => failed(&error),
        },
        ListsAsk::Remove { name, places } => match collections.remove(&name, &places) {
            Ok((listed, removed)) => ListsNote::Removed {
                words: listed.saved.removed_words(removed),
                name: listed.saved.name,
                places,
            },
            Err(error) => failed(&error),
        },
        ListsAsk::RemoveGone { name } => remove_gone(&collections, registry, &name),
        ListsAsk::Rename { old, new } => match collections.rename(&old, &new) {
            Ok(listed) => ListsNote::Renamed {
                words: Collections::renamed_words(&old, &listed),
            },
            Err(error) => failed(&error),
        },
        ListsAsk::FileOf { name } => match collections.load(&name) {
            Ok(listed) => ListsNote::FileOf {
                name: listed.saved.name,
                path: listed.path,
            },
            Err(error) => failed(&error),
        },
        ListsAsk::Recent { side } => {
            let loaded = RecentFiles::load(paths);
            let places = loaded.value.items.iter().map(|i| i.place.clone()).collect();
            let looked = look_up(registry, places);
            ListsNote::Recent {
                side,
                recent: Box::new(loaded.value),
                hits: looked.hits,
                gone: looked.gone,
            }
        }
        ListsAsk::Record { place, action, now } => {
            let mut recent = RecentFiles::load(paths).value;
            recent.record(place, action, now, true);
            match recent.save(paths) {
                Ok(()) => return None,
                Err(error) => {
                    ListsNote::Say(Message::warning(format!("Recent files not kept: {error}")))
                }
            }
        }
        ListsAsk::ClearRecent => match diroxide_config::clear_recent(paths) {
            Ok(cleared) => ListsNote::RecentCleared { cleared },
            Err(error) => ListsNote::Say(Message::error(format!(
                "Could not clear the recent files: {error}"
            ))),
        },
        // Answered on the runtime's own thread above.
        ListsAsk::Flat { .. }
        | ListsAsk::Places { .. }
        | ListsAsk::PlanCopies { .. }
        | ListsAsk::CheckItems { .. } => {
            return None;
        }
    };
    Some(note)
}

/// Remove missing items: the gone ones found first, so the list on the
/// screen loses exactly those rows; the ones that could not be checked
/// stay.
fn remove_gone(collections: &Collections, registry: &Registry, name: &str) -> ListsNote {
    let listed = match collections.load(name) {
        Ok(listed) => listed,
        Err(error) => return failed(&error),
    };
    let ctx = OpContext::new();
    let gone: Vec<Place> = listed
        .saved
        .items
        .iter()
        .filter(|item| item_freshness(item, registry, &ctx) == Freshness::Gone)
        .map(|item| item.place.clone())
        .collect();
    if gone.is_empty() {
        let name = diroxide_core::names::display_name(&listed.saved.name).into_owned();
        return ListsNote::Say(Message::status(format!("Nothing missing in {name}.")));
    }
    match collections.remove(name, &gone) {
        Ok((listed, removed)) => ListsNote::Removed {
            words: listed.saved.removed_words(removed),
            name: listed.saved.name,
            places: gone,
        },
        Err(error) => failed(&error),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::thread;

    use super::*;

    /// Lane RP6: Pause on a collection whose items are being checked holds
    /// the check, until it goes on or is stopped.
    #[test]
    fn a_paused_check_of_items_waits_until_it_may_go_on_or_is_stopped() {
        let places: Vec<Place> = (0..120)
            .map(|n| Place::parse(&format!("sftp://made-up.example/{n}.txt")).unwrap())
            .collect();
        for stop in [false, true] {
            let control = SearchControl::new();
            control.pause();
            let (tell, told) = mpsc::channel();
            let (held, places) = (control.clone(), places.clone());
            let checking = thread::spawn(move || {
                let named = (7, "Trip".to_owned());
                check_batches(&Registry::new(), &held, named, &places, &mut |note| {
                    let _ = tell.send(note);
                });
            });
            // Nothing comes while it is held.
            assert!(told.recv_timeout(super::super::HELD_LOOK * 5).is_err());
            if stop {
                control.cancel();
            } else {
                control.resume();
            }
            checking.join().unwrap();
            let notes: Vec<ListsNote> = told.iter().collect();
            assert_eq!(notes.len(), if stop { 1 } else { 4 });
            let Some(ListsNote::ItemsDone {
                checked, stopped, ..
            }) = notes.last()
            else {
                panic!("no end: {notes:?}");
            };
            assert_eq!((*checked, *stopped), (if stop { 0 } else { 120 }, stop));
        }
    }
}
