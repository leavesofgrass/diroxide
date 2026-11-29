//! The runtime half of duplicates (alpha 5, lane DA; alpha 6, lane FA):
//! the search, the check before the trash, and the plans to link or
//! delete for good, each a job on a worker, answered as [`DupsNote`].
//! Each job's control is registered as any job's, so Pause, Resume and
//! Cancel in the Jobs list reach it.
//!
//! A search that would hash more than the setup allows asks on the
//! worker: the app is told ([`DupsNote::Asked`]) and the worker waits,
//! counted idle, for the owner's answer through the runtime's
//! `dup_answers`; Yes goes on from where it stopped, so the listing and
//! the quick check are not run again. The search reads the hash cache of
//! the state folder when its setup asks for it, and saves it after; the
//! acts and the recheck never read it (ruling R12).

use std::collections::HashMap;
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use diroxide_core::{JobId, JobKind, JobRequest, Side};
use diroxide_meta::MetaError;
use diroxide_meta::checksum::{Algorithm, compute_reader};
use diroxide_ops::dups::{
    ActPlan, ContentHasher, DupEnv, DupEstimate, DupProgress, DupSink, HashCache, delete_plan,
    find_duplicates, link_plan, recheck_selection,
};
use diroxide_ops::{Engine, JobControl, SystemPacer};
use diroxide_search::{CollectionError, Collections};
use diroxide_vfs::{CancelToken, Registry, VfsError};

use super::{Runtime, Shared, lock};
use crate::app::AppEvent;
use crate::dups_ui::{CACHE_NOT_READ, CACHE_NOT_SAVED, DupSetup, DupsAsk, DupsNote};

/// BLAKE3 over `diroxide-meta`'s checksum reader: the full hash of the
/// duplicate search, the same the Checksum command computes and the same
/// the command line uses.
#[derive(Clone, Copy, Debug, Default)]
struct Blake3Hasher;

impl ContentHasher for Blake3Hasher {
    fn name(&self) -> &'static str {
        "BLAKE3"
    }

    fn hash(
        &self,
        reader: &mut dyn std::io::Read,
        cancel: &CancelToken,
        on_step: &mut dyn FnMut(u64),
    ) -> Result<Vec<u8>, VfsError> {
        let digests =
            compute_reader(reader, &[Algorithm::Blake3], cancel, on_step).map_err(|e| match e {
                MetaError::Place(error) => error,
                other => VfsError::Corrupt {
                    what: other.to_string(),
                },
            })?;
        Ok(digests
            .into_iter()
            .next()
            .map(|digest| digest.bytes)
            .unwrap_or_default())
    }
}

/// The searches waiting for the owner's answer, by job.
type Answers = Arc<Mutex<HashMap<JobId, Sender<bool>>>>;

/// How long the waiting worker sleeps between two looks at its cancel.
const ANSWER_LOOK: Duration = Duration::from_millis(50);

/// What a search's sink needs to ask the large-read question.
struct Asking {
    answers: Answers,
    setup: Box<DupSetup>,
    cancel: CancelToken,
}

/// Sends a job's progress to the app, and for a search asks the
/// large-read question and waits for the owner's answer.
struct Sink {
    shared: Arc<Shared>,
    job: JobId,
    asking: Option<Asking>,
}

impl Sink {
    /// A sink that tells progress and answers No to any question.
    fn telling(shared: &Arc<Shared>, job: JobId) -> Self {
        Self {
            shared: Arc::clone(shared),
            job,
            asking: None,
        }
    }
}

impl DupSink for Sink {
    fn progress(&self, progress: &DupProgress) {
        self.shared
            .send(AppEvent::Duplicates(Box::new(DupsNote::Progress {
                job: self.job,
                progress: progress.clone(),
            })));
    }

    /// The large-read question: the app is told, and the worker waits,
    /// counted idle, until the owner answers. Cancel, a dropped channel
    /// and a second question for the same job all answer No; the wait
    /// never ends by a clock.
    fn confirm(&self, estimate: &DupEstimate) -> bool {
        let Some(asking) = &self.asking else {
            return false;
        };
        let (answer, replies) = mpsc::channel();
        {
            let mut answers = lock(&asking.answers);
            if answers.contains_key(&self.job) {
                return false;
            }
            answers.insert(self.job, answer);
        }
        self.shared
            .send(AppEvent::Duplicates(Box::new(DupsNote::Asked {
                job: self.job,
                setup: asking.setup.clone(),
                estimate: estimate.clone(),
            })));
        self.shared.end();
        loop {
            match replies.recv_timeout(ANSWER_LOOK) {
                // The answerer counted this worker busy again.
                Ok(yes) => return yes,
                Err(RecvTimeoutError::Timeout) if !asking.cancel.is_cancelled() => {}
                Err(_) => {
                    let still_waiting = lock(&asking.answers).remove(&self.job).is_some();
                    if still_waiting {
                        self.shared.begin();
                        return false;
                    }
                    // An answer is on its way, already counted busy.
                    return replies.recv().unwrap_or(false);
                }
            }
        }
    }
}

impl Runtime {
    /// Carries out one ask of duplicates on a worker. Each job's control
    /// is registered as any job's, so Pause, Resume and Cancel in the
    /// Jobs list reach it.
    pub(super) fn dups_request(&mut self, ask: DupsAsk) {
        let job = match &ask {
            DupsAsk::Find { job, .. }
            | DupsAsk::Recheck { job, .. }
            | DupsAsk::Link { job, .. }
            | DupsAsk::Preview { job, .. }
            | DupsAsk::DeleteForGood { job, .. } => *job,
            DupsAsk::Answer { job, yes } => {
                self.dups_answer(*job, *yes);
                return;
            }
            DupsAsk::CollectionRoots { side, name } => {
                self.dups_collection_roots(*side, name.clone());
                return;
            }
        };
        let control = self.register(job);
        let jobs = Arc::clone(&self.jobs);
        let answers = Arc::clone(&self.dup_answers);
        let registry = Arc::clone(&self.registry);
        let engine = self.engine.clone();
        let state = self.paths.as_ref().map(|paths| paths.state_dir.clone());
        self.worker(move |shared| {
            let around = Around {
                registry: &registry,
                engine: &engine,
                answers: &answers,
                state: state.as_deref(),
            };
            let note = run(shared, &around, ask, &control);
            // Every path out of the job drops its waiting answer.
            lock(&answers).remove(&job);
            lock(&jobs).remove(&job);
            if let Some(note) = note {
                shared.send(AppEvent::Duplicates(Box::new(note)));
            }
        });
    }

    /// A collection's items looked up for a search, in the state folder:
    /// the ones there are the roots, the gone ones counted.
    fn dups_collection_roots(&mut self, side: Side, name: String) {
        let Some(paths) = self.paths.clone() else {
            let note = DupsNote::CollectionRoots {
                side,
                name,
                roots: Vec::new(),
                gone: 0,
                problem: Some(super::lists::NO_STATE.to_owned()),
            };
            self.queue.push_back(AppEvent::Duplicates(Box::new(note)));
            return;
        };
        let registry = Arc::clone(&self.registry);
        self.worker(move |shared| {
            let collections = Collections::in_state_folder(&paths.state_dir);
            let note = match collections.find(&name) {
                Some(found) if !found.is_live() => {
                    let places = found.saved.items.iter().map(|i| i.place.clone()).collect();
                    let looked = super::lists::look_up(&registry, places);
                    DupsNote::CollectionRoots {
                        side,
                        name: found.saved.name,
                        roots: looked.hits.into_iter().map(|hit| hit.place).collect(),
                        gone: looked.gone.len() as u64,
                        problem: None,
                    }
                }
                _ => DupsNote::CollectionRoots {
                    side,
                    problem: Some(CollectionError::NotFound(name.clone()).to_string()),
                    name,
                    roots: Vec::new(),
                    gone: 0,
                },
            };
            shared.send(AppEvent::Duplicates(Box::new(note)));
        });
    }

    /// How many searches wait for an answer, for the tests.
    #[cfg(test)]
    pub(crate) fn dup_answers_waiting(&self) -> usize {
        lock(&self.dup_answers).len()
    }

    /// The owner's answer to a waiting search: the worker is counted busy
    /// again before it wakes. A search that no longer waits hears
    /// nothing.
    fn dups_answer(&mut self, job: JobId, yes: bool) {
        let waiting = lock(&self.dup_answers).remove(&job);
        if let Some(answer) = waiting {
            self.shared.begin();
            if answer.send(yes).is_err() {
                self.shared.end();
            }
        }
    }
}

/// What a worker of duplicates reads with.
struct Around<'a> {
    registry: &'a Registry,
    engine: &'a Engine,
    answers: &'a Answers,
    /// The state folder, when this run has one: the hash cache's home.
    state: Option<&'a Path>,
}

/// The hash cache of the state folder for a search, when its setup asks
/// for it (ruling R21); a cache that cannot be opened is a warning and
/// the search goes on without it. With the setting off, or with no state
/// folder, no cache file is opened.
fn open_cache(
    setup: &DupSetup,
    state: Option<&Path>,
    warnings: &mut Vec<String>,
) -> Option<Mutex<HashCache>> {
    if !setup.cache {
        return None;
    }
    let state = state?;
    match HashCache::open(state) {
        Ok(cache) => Some(Mutex::new(cache)),
        Err(_) => {
            // The cache's path is never said.
            warnings.push(CACHE_NOT_READ.to_owned());
            None
        }
    }
}

/// One ask, on the worker it runs on.
fn run(
    shared: &Arc<Shared>,
    around: &Around<'_>,
    ask: DupsAsk,
    control: &JobControl,
) -> Option<DupsNote> {
    let pacer = SystemPacer::new();
    let hasher = Blake3Hasher;
    let (registry, engine) = (around.registry, around.engine);
    Some(match ask {
        DupsAsk::Find { job, setup } => {
            let sink = Sink {
                shared: Arc::clone(shared),
                job,
                asking: Some(Asking {
                    answers: Arc::clone(around.answers),
                    setup: setup.clone(),
                    cancel: control.cancel.clone(),
                }),
            };
            let mut warnings = Vec::new();
            let cache = open_cache(&setup, around.state, &mut warnings);
            let env = DupEnv {
                registry,
                sink: &sink,
                hasher: &hasher,
                pacer: &pacer,
                cache: cache.as_ref(),
            };
            // Hidden files follow the setup inside the engine (question
            // 136): they are never hashed nor counted in the estimate.
            let found = find_duplicates(&setup.roots, &setup.options(), control, &env);
            if let Some(cache) = cache {
                let saved = cache
                    .into_inner()
                    .unwrap_or_else(PoisonError::into_inner)
                    .save();
                if saved.is_err() {
                    warnings.push(CACHE_NOT_SAVED.to_owned());
                }
            }
            let hidden_left_out = found.as_ref().map_or(0, |r| r.hidden_left_out);
            let result = found.map(Box::new);
            DupsNote::Found {
                job,
                setup,
                result,
                hidden_left_out,
                warnings,
            }
        }
        DupsAsk::Recheck { job, view } => {
            let sink = Sink::telling(shared, job);
            // The recheck never reads the hash cache (ruling R12).
            let env = DupEnv {
                registry,
                sink: &sink,
                hasher: &hasher,
                pacer: &pacer,
                cache: None,
            };
            let selection = view.selection();
            let result = recheck_selection(&view.result, &selection, control, &env);
            DupsNote::Rechecked { job, view, result }
        }
        DupsAsk::Link {
            job,
            plan_job,
            kind,
            view,
        } => {
            let sink = Sink::telling(shared, job);
            // The acts never read the hash cache (ruling R12): the run
            // compares the bytes itself.
            let env = DupEnv {
                registry,
                sink: &sink,
                hasher: &hasher,
                pacer: &pacer,
                cache: None,
            };
            let selection = view.selection();
            let request = JobRequest::new(plan_job, JobKind::Deduplicate, selection.marked.clone());
            let result = link_plan(
                engine,
                &request,
                &view.result,
                &selection,
                kind,
                control,
                &env,
            )
            .map(Box::new);
            DupsNote::Linked {
                job,
                kind,
                view,
                result,
            }
        }
        DupsAsk::Preview { job, view } => {
            let selection = view.selection();
            let result = ActPlan::delete_preview(engine, &view.result, &selection, control);
            DupsNote::Previewed { job, view, result }
        }
        DupsAsk::DeleteForGood {
            job,
            plan_job,
            typed,
            listed,
            view,
        } => {
            let sink = Sink::telling(shared, job);
            let env = DupEnv {
                registry,
                sink: &sink,
                hasher: &hasher,
                pacer: &pacer,
                cache: None,
            };
            let selection = view.selection();
            let request = JobRequest::new(plan_job, JobKind::Deduplicate, selection.marked.clone());
            let result = delete_plan(
                engine,
                &request,
                &view.result,
                &selection,
                typed,
                control,
                &env,
            )
            .map(Box::new);
            DupsNote::Deleting {
                job,
                listed,
                view,
                result,
            }
        }
        // Answered on the runtime's own thread, never here.
        DupsAsk::Answer { .. } | DupsAsk::CollectionRoots { .. } => return None,
    })
}
