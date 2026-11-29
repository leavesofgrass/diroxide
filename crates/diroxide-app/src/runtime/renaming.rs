//! The runtime half of batch rename (alpha 5, lane RA): the folders'
//! facts read on a worker, the editor buffer, the presets and the last
//! rules used, answered as [`crate::rename_batch::RenameNote`].
//!
//! Folders are listed on a worker, since a folder can be slow or remote.
//! The buffer and the presets are small files in diroxide's own folders,
//! written whole through a temporary file (`write_atomic`) on the runtime's
//! thread, as the labels and bookmarks are.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use diroxide_config::{Paths, write_atomic};
use diroxide_core::Place;
use diroxide_meta::ReadLimits;
use diroxide_meta::lookup::DetailsLookup;
use diroxide_ops::rename_rules::{
    FieldLookup, FolderFacts, Presets, Recipe, RenameContext, RenameSource, plan_rename_with,
};
use diroxide_vfs::{CancelToken, OpContext, Provider, Registry};

use super::{Runtime, lock};
use crate::app::AppEvent;
use crate::rename_batch::{
    LAST_FILE, PRESETS_FILE, RenameAsk, RenameNote, RenamePlanAsk, RenamePlanOutcome, buffer_name,
};

/// The facts of each source's folder, in the order first met: the names
/// there now, whether case matters, the place's name rules. A folder that
/// cannot be read gets [`FolderFacts::unknown`], the stricter guess.
pub(crate) fn folder_facts(
    registry: &Registry,
    sources: &[RenameSource],
) -> Vec<(Place, FolderFacts)> {
    let ctx = OpContext::new();
    let mut seen: HashSet<Place> = HashSet::new();
    let mut facts = Vec::new();
    for source in sources {
        let Some(folder) = source.place.parent() else {
            continue;
        };
        if !seen.insert(folder.clone()) {
            continue;
        }
        let read = registry.resolve(&folder).ok().and_then(|provider| {
            let capabilities = provider.capabilities(&folder);
            provider.list(&folder, &ctx).ok().map(|entries| {
                FolderFacts::from_capabilities(
                    entries.into_iter().map(|entry| entry.name).collect(),
                    &capabilities,
                )
            })
        });
        facts.push((folder, read.unwrap_or_else(FolderFacts::unknown)));
    }
    facts
}

/// Each source read again through its provider; one that cannot be read
/// is marked gone, so its row says "source is gone".
fn fresh_sources(registry: &Registry, sources: &[RenameSource]) -> Vec<RenameSource> {
    let ctx = OpContext::new();
    sources
        .iter()
        .map(|source| {
            registry
                .resolve(&source.place)
                .and_then(|provider| provider.stat(&source.place, &ctx))
                .map(|entry| RenameSource::new(source.place.clone(), entry))
                .unwrap_or_else(|_| source.clone().gone())
        })
        .collect()
}

/// The presets file's text read, or why not; no file is no presets.
fn read_presets(paths: Option<&Paths>) -> Result<Presets, String> {
    let Some(paths) = paths else {
        return Ok(Presets::default());
    };
    match std::fs::read_to_string(paths.config_dir.join(PRESETS_FILE)) {
        Ok(text) => Presets::from_toml(&text).map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Presets::default()),
        Err(error) => Err(format!("Rename presets not read: {}", error_words(&error))),
    }
}

/// The last rules used, when they can be read.
fn read_last(paths: Option<&Paths>) -> Option<Recipe> {
    let text = std::fs::read_to_string(paths?.state_dir.join(LAST_FILE)).ok()?;
    Recipe::from_toml(&text).ok()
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

/// The buffer's path for a batch, in the state folder.
fn buffer_path(paths: &Paths, batch: u64) -> PathBuf {
    paths.state_dir.join(buffer_name(batch))
}

/// Writes a buffer and gives its place.
fn write_buffer(paths: Option<&Paths>, batch: u64, text: &str) -> Result<Place, String> {
    let paths = paths.ok_or_else(|| "diroxide has no state folder".to_owned())?;
    let path = buffer_path(paths, batch);
    write_atomic(&path, text).map_err(|error| error_words(&error))?;
    place_of(&path)
}

/// The place of a local path.
fn place_of(path: &Path) -> Result<Place, String> {
    let text = path
        .to_str()
        .ok_or_else(|| "the state folder's name is not valid Unicode".to_owned())?;
    Place::parse(text).map_err(|error| error.to_string())
}

/// How many files a details read takes between two progress notes.
const RENAME_DETAILS_BATCH: usize = 16;

/// The lookups of a details read, one a batch of files, asked in turn
/// (a [`DetailsLookup`] cannot be joined).
struct RenameLookups(Vec<DetailsLookup>);

impl FieldLookup for RenameLookups {
    fn field(&self, source: &RenameSource, key: &str) -> Option<String> {
        self.0.iter().find_map(|lookup| lookup.field(source, key))
    }
}

/// The files one provider serves.
type RenameGroup = (Arc<dyn Provider>, Vec<RenameSource>);

/// The files whose details are read, grouped by the provider that
/// serves them, in the order first met; or why one cannot be reached.
fn rename_by_provider(
    registry: &Registry,
    sources: &[RenameSource],
) -> Result<Vec<RenameGroup>, String> {
    let mut groups: Vec<RenameGroup> = Vec::new();
    for source in sources.iter().filter(|s| !s.gone && !s.is_folder()) {
        let provider = registry
            .resolve(&source.place)
            .map_err(|error| error.to_string())?;
        match groups.iter_mut().find(|(p, _)| Arc::ptr_eq(p, &provider)) {
            Some((_, group)) => group.push(source.clone()),
            None => groups.push((provider, vec![source.clone()])),
        }
    }
    Ok(groups)
}

/// Makes a rename plan off the app's thread (lane SF): the sources and
/// facts read again when the ask has none, then every detail the rules
/// name, then the plan. A cancel is checked after every read, the last
/// one too, so a partial lookup never makes a plan: a name is never made
/// from a value that was not read.
fn rename_plan_work(
    registry: &Registry,
    ask: &RenamePlanAsk,
    cancel: &CancelToken,
    progress: &dyn Fn(usize, usize),
) -> RenamePlanOutcome {
    let (sources, facts) = match &ask.facts {
        Some(facts) => (Arc::clone(&ask.sources), Arc::clone(facts)),
        None => {
            let sources = fresh_sources(registry, &ask.sources);
            let facts = folder_facts(registry, &sources);
            (Arc::new(sources), Arc::new(facts))
        }
    };
    let keys = ask.recipe.meta_field_keys();
    let mut lookups = RenameLookups(Vec::new());
    if !keys.is_empty() {
        let Some(tools) = &ask.tools else {
            return RenamePlanOutcome::Failed("no reader for file details".to_owned());
        };
        let groups = match rename_by_provider(registry, &sources) {
            Ok(groups) => groups,
            Err(cause) => return RenamePlanOutcome::Failed(cause),
        };
        let pipeline = crate::details::pipeline(tools);
        let ctx = OpContext::new()
            .with_cancel(cancel.clone())
            .with_tools(Arc::clone(&tools.0));
        let limits = ReadLimits::default();
        let total: usize = groups.iter().map(|(_, group)| group.len()).sum();
        let mut done = 0;
        for (provider, group) in &groups {
            for chunk in group.chunks(RENAME_DETAILS_BATCH) {
                if cancel.is_cancelled() {
                    return RenamePlanOutcome::Cancelled;
                }
                lookups.0.push(DetailsLookup::read_rename_fields(
                    &pipeline,
                    provider.as_ref(),
                    chunk,
                    &keys,
                    &limits,
                    &ctx,
                ));
                // The read returns normally when cancelled, with what it
                // had: checked after every call, the last one too.
                if cancel.is_cancelled() {
                    return RenamePlanOutcome::Cancelled;
                }
                done += chunk.len();
                progress(done, total);
            }
        }
        // Once more before the plan is made: a cancel that came after the
        // last read still makes no plan.
        if cancel.is_cancelled() {
            return RenamePlanOutcome::Cancelled;
        }
    }
    let mut context = RenameContext::new()
        .with_offset(ask.offset)
        .portable(ask.portable);
    for (folder, folder_facts) in facts.iter() {
        context = context.with_folder(folder.clone(), folder_facts.clone());
    }
    if !keys.is_empty() {
        context = context.with_lookup(&lookups);
    }
    let plan = plan_rename_with(&sources, &ask.recipe, &context, &ask.choices);
    RenamePlanOutcome::Ready {
        sources,
        facts,
        plan: Arc::new(plan),
    }
}

impl Runtime {
    /// A rename plan's ask, on a worker; a details read is a job whose
    /// control Cancel reaches, removed before the answer goes.
    fn rename_plan_ask(&mut self, ask: RenamePlanAsk, recheck: bool) {
        let registry = Arc::clone(&self.registry);
        let jobs = Arc::clone(&self.jobs);
        let control = ask.job.map(|job| self.register(job));
        self.worker(move |shared| {
            let cancel = control
                .as_ref()
                .map(|control| control.cancel.clone())
                .unwrap_or_default();
            let (batch, round) = (ask.batch, ask.round);
            let speaker = Arc::clone(shared);
            let progress = move |done: usize, total: usize| {
                speaker.send(AppEvent::Renaming(Box::new(RenameNote::DetailsRead {
                    batch,
                    round,
                    done,
                    total,
                })));
            };
            let outcome = rename_plan_work(&registry, &ask, &cancel, &progress);
            if let Some(job) = ask.job {
                lock(&jobs).remove(&job);
            }
            shared.send(AppEvent::Renaming(Box::new(RenameNote::Planned {
                batch,
                round,
                job: ask.job,
                recheck,
                outcome,
            })));
        });
    }

    /// Carries out one ask of lane RA.
    pub(super) fn rename_request(&mut self, ask: RenameAsk) {
        match ask {
            RenameAsk::Open { batch, sources } => {
                let registry = Arc::clone(&self.registry);
                let presets = read_presets(self.paths.as_ref());
                let last = read_last(self.paths.as_ref());
                self.worker(move |shared| {
                    let facts = folder_facts(&registry, &sources);
                    shared.send(AppEvent::Renaming(Box::new(RenameNote::Opened {
                        batch,
                        facts,
                        presets,
                        last,
                    })));
                });
            }
            RenameAsk::Plan(ask) => self.rename_plan_ask(*ask, false),
            RenameAsk::Recheck(ask) => self.rename_plan_ask(*ask, true),
            RenameAsk::WriteBuffer { batch, text } => {
                let result = write_buffer(self.paths.as_ref(), batch, &text);
                self.queue
                    .push_back(AppEvent::Renaming(Box::new(RenameNote::BufferWritten {
                        batch,
                        result,
                    })));
            }
            RenameAsk::ReadBuffer { batch, place } => {
                let result = match place.local_path() {
                    Some(path) => {
                        std::fs::read_to_string(path).map_err(|error| error_words(&error))
                    }
                    None => Err("the buffer is not on this computer".to_owned()),
                };
                self.queue
                    .push_back(AppEvent::Renaming(Box::new(RenameNote::BufferRead {
                        batch,
                        result,
                    })));
            }
            RenameAsk::DropBuffer { place } => {
                // Only a buffer this lane made: a file named as a buffer,
                // directly in the state folder.
                if let (Some(paths), Some(path)) = (&self.paths, place.local_path()) {
                    let path = Path::new(path);
                    let ours =
                        path.parent() == Some(paths.state_dir.as_path())
                            && path.file_name().and_then(|name| name.to_str()).is_some_and(
                                |name| name.starts_with("rename-") && name.ends_with(".txt"),
                            );
                    if ours {
                        // A buffer already gone needs nothing more.
                        let _ = std::fs::remove_file(path);
                    }
                }
            }
            RenameAsk::SavePresets(presets) => {
                let Some(paths) = &self.paths else {
                    return;
                };
                let written = presets
                    .to_toml()
                    .map_err(|error| error.to_string())
                    .and_then(|text| {
                        write_atomic(&paths.config_dir.join(PRESETS_FILE), &text)
                            .map_err(|error| error_words(&error))
                    });
                if let Err(cause) = written {
                    self.queue.push_back(AppEvent::Renaming(Box::new(
                        RenameNote::PresetsNotSaved(cause),
                    )));
                }
            }
            RenameAsk::SaveLast(recipe) => {
                if let Some(paths) = &self.paths
                    && let Ok(text) = recipe.to_toml()
                {
                    // The last rules are a convenience: a failed write
                    // costs only the next batch's starting rules.
                    let _ = write_atomic(&paths.state_dir.join(LAST_FILE), &text);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! The worker's details read over the fake provider: a cancel at any
    //! point of it, the last batch too, makes no plan.

    use std::cell::Cell;

    use diroxide_core::{Entry, EntryKind, UtcOffset};
    use diroxide_ops::FakeProvider;
    use diroxide_ops::rename_rules::{Choices, Rule};

    use super::*;
    use crate::request::SharedTools;

    fn local(path: &str) -> Place {
        if cfg!(windows) {
            Place::parse(&format!("D:{}", path.replace('/', "\\"))).unwrap()
        } else {
            Place::parse(path).unwrap()
        }
    }

    /// `n` photos in a folder of the fake, and the ask that reads their
    /// date taken.
    fn photos(n: usize) -> (Registry, RenamePlanAsk) {
        let fake = FakeProvider::new();
        fake.add_folder(&local("/p"));
        let mut sources = Vec::new();
        for i in 0..n {
            let name = format!("IMG_{i:04}.jpg");
            let place = local(&format!("/p/{name}"));
            fake.add_file(&place, b"not a picture");
            sources.push(RenameSource::new(place, Entry::new(&name, EntryKind::File)));
        }
        let mut registry = Registry::new();
        registry.set_local(Arc::new(fake));
        let facts = folder_facts(&registry, &sources);
        let ask = RenamePlanAsk {
            batch: 1,
            round: 1,
            sources: Arc::new(sources),
            facts: Some(Arc::new(facts)),
            recipe: Recipe::of(vec![Rule::template("{meta:image.taken_second}")]),
            choices: Choices::new(),
            offset: UtcOffset::UTC,
            portable: false,
            tools: Some(SharedTools(Arc::new(diroxide_vfs::NoTools))),
            job: None,
        };
        (registry, ask)
    }

    #[test]
    fn a_cancel_between_batches_makes_no_plan() {
        let (registry, ask) = photos(RENAME_DETAILS_BATCH + 4);
        let cancel = CancelToken::new();
        let seen = Cell::new(0);
        let progress = |done: usize, _total: usize| {
            seen.set(done);
            cancel.cancel();
        };
        let outcome = rename_plan_work(&registry, &ask, &cancel, &progress);
        assert!(
            matches!(outcome, RenamePlanOutcome::Cancelled),
            "{outcome:?}"
        );
        assert_eq!(seen.get(), RENAME_DETAILS_BATCH, "stopped after one batch");
    }

    #[test]
    fn a_cancel_after_the_last_batch_still_makes_no_plan() {
        let (registry, ask) = photos(3);
        let cancel = CancelToken::new();
        let progress = |done: usize, total: usize| {
            if done == total {
                cancel.cancel();
            }
        };
        let outcome = rename_plan_work(&registry, &ask, &cancel, &progress);
        assert!(
            matches!(outcome, RenamePlanOutcome::Cancelled),
            "{outcome:?}"
        );
    }

    #[test]
    fn with_no_cancel_every_file_is_read_and_the_plan_made() {
        let (registry, ask) = photos(RENAME_DETAILS_BATCH + 4);
        let cancel = CancelToken::new();
        let steps = Cell::new(Vec::new());
        let progress = |done: usize, total: usize| {
            let mut seen = steps.take();
            seen.push((done, total));
            steps.set(seen);
        };
        let outcome = rename_plan_work(&registry, &ask, &cancel, &progress);
        let total = RENAME_DETAILS_BATCH + 4;
        assert_eq!(
            steps.take(),
            [(RENAME_DETAILS_BATCH, total), (total, total)]
        );
        // No value was read from these bytes: every row is its problem,
        // never a name made from an empty value.
        match outcome {
            RenamePlanOutcome::Ready { plan, .. } => {
                let plan = plan.as_ref().as_ref().unwrap();
                assert_eq!(plan.problems(), total);
            }
            other => panic!("{other:?}"),
        }
    }
}
