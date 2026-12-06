//! The runtime half of tag editing and labels as text (alpha 6, lane GA):
//! the tags read, the staged copies written and read back, and the swaps
//! planned, each on a worker, answered as [`crate::tags_ui::TagsNote`].
//!
//! Reading and staging are jobs: each one's cancel token is kept with the
//! metadata jobs' (`meta_runs`), so Cancel in the Jobs list stops it
//! between files. `diroxide_meta::tags::write_tags` is ruling R16's order
//! (the original never opened for writing, a copy written, read back and
//! compared); this file only calls it, one file after another, and swaps
//! nothing: the swaps are one engine plan the app runs (ruling R34).
//!
//! The labels-as-text buffer is a small file in the state folder, written
//! whole through a temporary file (`write_atomic`) on the runtime's
//! thread, as batch rename's buffer is.

use std::path::Path;
use std::sync::Arc;

use diroxide_config::{Paths, write_atomic};
use diroxide_core::{JobId, Place};
use diroxide_meta::tags::{
    TagLeftover, read_tags, tag_leftover, tag_link_count, tag_swap_plan, write_tags,
};
use diroxide_vfs::{CancelToken, Registry};

use super::{Runtime, lock};
use crate::app::AppEvent;
use crate::tags_ui::{
    TagChanges, TagsAsk, TagsNote, TagsRead, is_labels_buffer_name, labels_buffer_name,
};

/// The refusal for a place that is not a file of this computer (30
/// cells for `song.mp3`).
pub(crate) fn not_here_line(place: &Place) -> String {
    let name = place.name().map(diroxide_core::names::display_name);
    format!("{}: not on this computer.", name.unwrap_or_default())
}

/// The lines of what an interrupted tag write left beside a file: every
/// name in its folder that is a staged copy or an old file of it (ruling
/// R36), each "song.mp3.diro-old-1: left by a tag write".
pub(crate) fn leftovers_beside(path: &Path) -> Vec<String> {
    let (Some(folder), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str()))
    else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut found: Vec<(String, TagLeftover)> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().to_str().map(str::to_owned))
        .filter_map(|other| tag_leftover(&other).map(|left| (other, left)))
        .filter(|(_, left)| match left {
            TagLeftover::Copy { of } | TagLeftover::Old { of } => of.as_str() == name,
            _ => false,
        })
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
        .into_iter()
        .map(|(other, left)| left.tag_leftover_line(&other))
        .collect()
}

/// One file read for the form.
fn read_one(place: &Place) -> TagsRead {
    let Some(path) = place.local_path() else {
        return TagsRead {
            place: place.clone(),
            result: Err(not_here_line(place)),
            leftovers: Vec::new(),
            hard_links: None,
            streams: 0,
        };
    };
    let path = Path::new(path);
    TagsRead {
        place: place.clone(),
        result: read_tags(path).map_err(|refused| refused.line()),
        leftovers: leftovers_beside(path),
        hard_links: tag_link_count(path),
        streams: streams_not_kept(place),
    }
}

/// How many streams the file carries that a tag write's copy would not
/// keep: the streams only, never the file's own data and never an item
/// the system manages. A place that cannot list them counts none; off
/// Windows the count is none.
fn streams_not_kept(place: &Place) -> usize {
    #[cfg(windows)]
    {
        use diroxide_vfs::{ExtendedKind, LocalProvider, OpContext, Provider};
        let local = LocalProvider::new();
        let Some(extended) = local.as_extended() else {
            return 0;
        };
        extended
            .list_extended(place, &OpContext::new())
            .map(|items| {
                items
                    .iter()
                    .filter(|item| item.kind == ExtendedKind::Stream && !item.system_managed)
                    .count()
            })
            .unwrap_or(0)
    }
    #[cfg(not(windows))]
    {
        let _ = place;
        0
    }
}

/// Every file read, in order, until Cancel.
pub(crate) fn read_all(places: &[Place], cancel: &CancelToken) -> (Vec<TagsRead>, bool) {
    let mut files = Vec::new();
    for place in places {
        if cancel.is_cancelled() {
            return (files, true);
        }
        files.push(read_one(place));
    }
    (files, cancel.is_cancelled())
}

/// Every file staged, in order, and the swaps planned when all staged
/// (ruling R34). A refusal does not stop the others, so every refusal is
/// said at once; Cancel stops between files. Nothing is swapped here.
pub(crate) fn stage_all(
    registry: &Registry,
    job: JobId,
    swap_job: JobId,
    files: &[(Place, TagChanges)],
    trash_allowed: bool,
    cancel: &CancelToken,
) -> TagsNote {
    let mut staged = Vec::new();
    let mut refused = Vec::new();
    let mut cancelled = false;
    for (place, changes) in files {
        if cancel.is_cancelled() {
            cancelled = true;
            break;
        }
        let Some(path) = place.local_path() else {
            refused.push(not_here_line(place));
            continue;
        };
        match write_tags(Path::new(path), changes) {
            Ok(copy) => staged.push((place.clone(), copy)),
            Err(why) => refused.push(why.line()),
        }
    }
    cancelled |= cancel.is_cancelled();
    // The trash is the place's own: every file's folder must have one,
    // or every old file stays beside its new one.
    let trash = trash_allowed
        && files.iter().all(|(place, _)| {
            registry
                .resolve(place)
                .is_ok_and(|provider| provider.capabilities(place).trash)
        });
    let mut swaps = Vec::new();
    if refused.is_empty() && !cancelled {
        for (_, copy) in &staged {
            match tag_swap_plan(swap_job, copy, trash) {
                Ok(swap) => swaps.push(swap),
                Err(why) => refused.push(why.line()),
            }
        }
    }
    let copies = if refused.is_empty() && !cancelled {
        Vec::new()
    } else {
        swaps.clear();
        staged
            .iter()
            .filter_map(|(_, copy)| Place::parse(&copy.staged.display().to_string()).ok())
            .collect()
    };
    TagsNote::Staged {
        job,
        swap_job,
        swaps,
        refused,
        copies,
        trash,
        cancelled,
    }
}

/// An I/O error in lowercase words.
fn error_words(error: &std::io::Error) -> String {
    let text = error.to_string();
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_lowercase().chain(chars).collect(),
        None => text,
    }
}

/// Writes a labels buffer into the state folder and gives its place.
fn write_labels_buffer(paths: Option<&Paths>, id: u64, text: &str) -> Result<Place, String> {
    let paths = paths.ok_or_else(|| "diroxide has no state folder".to_owned())?;
    let path = paths.state_dir.join(labels_buffer_name(id));
    write_atomic(&path, text).map_err(|error| error_words(&error))?;
    let shown = path
        .to_str()
        .ok_or_else(|| "the state folder's name is not valid Unicode".to_owned())?;
    Place::parse(shown).map_err(|error| error.to_string())
}

impl Runtime {
    /// Carries out one ask of lane GA.
    pub(super) fn tags_request(&mut self, ask: TagsAsk) {
        match ask {
            TagsAsk::Read { job, form, places } => {
                let token = CancelToken::new();
                lock(&self.meta_runs).insert(job, token.clone());
                let runs = Arc::clone(&self.meta_runs);
                self.worker(move |shared| {
                    let (files, cancelled) = read_all(&places, &token);
                    lock(&runs).remove(&job);
                    shared.send(AppEvent::Tags(Box::new(TagsNote::Read {
                        job,
                        form,
                        files,
                        cancelled,
                    })));
                });
            }
            TagsAsk::Stage {
                job,
                swap_job,
                files,
                trash_allowed,
            } => {
                let token = CancelToken::new();
                lock(&self.meta_runs).insert(job, token.clone());
                let runs = Arc::clone(&self.meta_runs);
                let registry = Arc::clone(&self.registry);
                self.worker(move |shared| {
                    let note = stage_all(&registry, job, swap_job, &files, trash_allowed, &token);
                    lock(&runs).remove(&job);
                    shared.send(AppEvent::Tags(Box::new(note)));
                });
            }
            TagsAsk::WriteLabelsBuffer { id, text } => {
                let result = write_labels_buffer(self.paths.as_ref(), id, &text);
                self.queue
                    .push_back(AppEvent::Tags(Box::new(TagsNote::LabelsBufferWritten {
                        id,
                        result,
                    })));
            }
            TagsAsk::ReadLabelsBuffer { id, place } => {
                let result = match place.local_path() {
                    Some(path) => {
                        std::fs::read_to_string(path).map_err(|error| error_words(&error))
                    }
                    None => Err("the buffer is not on this computer".to_owned()),
                };
                self.queue
                    .push_back(AppEvent::Tags(Box::new(TagsNote::LabelsBufferRead {
                        id,
                        result,
                    })));
            }
            TagsAsk::DropLabelsBuffer { place } => {
                // Only a buffer this lane made: a file named as one,
                // directly in the state folder, as batch rename's.
                if let (Some(paths), Some(path)) = (&self.paths, place.local_path()) {
                    let path = Path::new(path);
                    let ours = path.parent() == Some(paths.state_dir.as_path())
                        && path
                            .file_name()
                            .and_then(|name| name.to_str())
                            .is_some_and(is_labels_buffer_name);
                    if ours {
                        // A buffer already gone needs nothing more.
                        let _ = std::fs::remove_file(path);
                    }
                }
            }
        }
    }
}
