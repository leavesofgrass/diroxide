//! The runtime half of Search locked archives (alpha 7, lane SA2): the
//! archives a search skipped as locked, each one's password asked in turn
//! and proved, then that archive alone searched with the same query.
//!
//! Each archive has its own [`JobSecrets`], as an archive opened in a
//! panel has: three tries, "Wrong password" said from the second, and
//! Escape gives up on that archive only. The password is proved before the
//! search starts, by opening the archive and reading from one locked
//! member, because the search itself never asks. When the archive is done
//! its password is wiped, and the archive provider forgets its index,
//! which can hold the password of an archive whose names are locked.

use std::io::{Read, copy, sink};
use std::sync::Arc;
use std::time::Instant;

use diroxide_archive::{
    Allowances, ArchiveError, ArchiveProvider, Index, JobSecrets, Opened, RecordFlags, RecordKind,
};
use diroxide_core::{Message, Place, Secret, SecretRequest};
use diroxide_search::{OnlineOnly, SearchControl, SearchQuery, run_search};
use diroxide_vfs::{CancelToken, OpContext, Registry, SecretSource, VfsError};

use super::{BatchSink, ForwardSecrets, OnlineAsker, Runtime, Shared};
use crate::app::{AppEvent, LockedOutcome};

/// The most read of one member to prove a password: a zip's old
/// encryption, and 7z's, show a wrong one only in the data.
const PROOF_BYTES: u64 = 16 << 20;

/// A job's passwords, given out only when one is already held: the
/// search's threads never make the app ask.
struct Held(Arc<JobSecrets>);

impl SecretSource for Held {
    fn ask(&self, request: &SecretRequest, cancel: &CancelToken) -> Option<Secret> {
        if self.0.holds_a_password() {
            self.0.ask(request, cancel)
        } else {
            None
        }
    }
}

/// What the searches of one Search locked archives share.
struct Again {
    search: u64,
    query: SearchQuery,
    clock: crate::request::SharedClock,
    control: SearchControl,
    registry: Arc<Registry>,
    archives: Arc<ArchiveProvider>,
}

impl Runtime {
    /// A new search's control, asking the app once before an online-only
    /// file is read when the scope says to read such files. It takes the
    /// place of the search before, which stops.
    pub(super) fn search_control(&mut self, search: u64, query: &SearchQuery) -> SearchControl {
        if let Some((_, old)) = self.search.take() {
            old.cancel();
        }
        let mut control = SearchControl::new();
        if query.scope.online_only == OnlineOnly::Read {
            let asker = OnlineAsker {
                shared: Arc::clone(&self.shared),
                cancel: control.cancel_token().clone(),
                answer: std::sync::Mutex::new(None),
            };
            control = control.with_guard(Arc::new(asker));
        }
        self.search = Some((search, control.clone()));
        control
    }

    /// Searches the locked archives of an ended search, one at a time, on
    /// a worker. Escape and Pause reach it as they reach a search.
    pub(super) fn search_locked(
        &mut self,
        search: u64,
        locked: Vec<Place>,
        query: SearchQuery,
        clock: crate::request::SharedClock,
    ) {
        let control = self.search_control(search, &query);
        let registry = Arc::clone(&self.registry);
        let provider = self.archives.clone();
        self.worker(move |shared| {
            if let Some(archives) = provider {
                let again = Again {
                    search,
                    query,
                    clock,
                    control: control.clone(),
                    registry,
                    archives,
                };
                for archive in locked {
                    if control.is_cancelled() {
                        break;
                    }
                    let outcome = again.one(shared, &archive);
                    // Stopped before its search: nothing to say of it.
                    if control.is_cancelled() && !matches!(outcome, LockedOutcome::Searched { .. })
                    {
                        break;
                    }
                    shared.send(AppEvent::LockedSearched {
                        search,
                        archive,
                        outcome,
                    });
                }
            }
            shared.send(AppEvent::LockedDone {
                search,
                stopped: control.is_cancelled(),
            });
        });
    }
}

impl Again {
    /// One archive: its password, its search, and both forgotten.
    fn one(&self, shared: &Arc<Shared>, archive: &Place) -> LockedOutcome {
        let source: Arc<dyn SecretSource> = Arc::new(ForwardSecrets {
            job: None,
            shared: Arc::clone(shared),
        });
        let secrets = JobSecrets::new(source);
        let outcome = self.searched(shared, archive, &secrets);
        secrets.forget();
        self.archives.forget(archive);
        outcome
    }

    fn searched(
        &self,
        shared: &Arc<Shared>,
        archive: &Place,
        secrets: &Arc<JobSecrets>,
    ) -> LockedOutcome {
        let name = crate::panel::place_leaf(archive);
        // Whether a password was needed only to open the archive: then
        // the first search saw nothing in it.
        let mut names_were_locked = None;
        let proved = secrets.with_tries(&self.control.op_context(), |ctx| {
            let opened = self
                .archives
                .open_archive(archive, ctx, Allowances::default())?;
            names_were_locked.get_or_insert(secrets.asked() > 0);
            prove(&self.archives, &opened, ctx)
        });
        match proved {
            Ok(()) => {}
            Err(_) if secrets.gave_up() => {
                return LockedOutcome::Skipped {
                    wrong_passwords: secrets.wrong_tries(),
                };
            }
            // A limit is said as the reason, not asked about.
            Err(error) => {
                let error = ArchiveError::Vfs(error.into_vfs());
                return LockedOutcome::Failed(error.message("search", &name));
            }
        }
        let control = self
            .control
            .clone()
            .with_secrets(Arc::new(Held(Arc::clone(secrets))))
            .with_only_in(archive.clone());
        let mut sink = BatchSink {
            shared: Arc::clone(shared),
            search: self.search,
            batch: Vec::new(),
            sent: Instant::now(),
            progress_sent: None,
        };
        let result = run_search(
            &self.query,
            &self.registry,
            self.clock.0.as_ref(),
            &control,
            &mut sink,
        );
        sink.flush();
        match result {
            Ok(summary) => LockedOutcome::Searched {
                summary: Box::new(summary),
                names_were_locked: names_were_locked.unwrap_or(false),
            },
            Err(error) => LockedOutcome::Failed(Message::from_error("search", &name, &error)),
        }
    }
}

/// The member a password is proved on: in a zip the smallest one that
/// holds data, in an archive read from its start the first one, so as
/// little as can be is unpacked.
fn proof_member(opened: &Opened) -> Option<u32> {
    let index = opened.index();
    let locked = (0..u32::try_from(index.len()).unwrap_or(u32::MAX)).filter(|&id| {
        index.record(id).is_some_and(|record| {
            record.kind == RecordKind::File
                && record.flags.contains(RecordFlags::ENCRYPTED)
                && !record.flags.contains(RecordFlags::UNREADABLE)
                && !record.flags.contains(RecordFlags::MISMATCH)
        })
    });
    if opened.random_read() {
        locked.min_by_key(|&id| {
            let size = index.record(id).map_or(0, |record| record.size);
            (size == 0, size)
        })
    } else {
        locked.min()
    }
}

/// Proves the password on one locked member: [`VfsError::WrongPassword`]
/// when it does not fit. An archive with no locked member has nothing to
/// prove. A limit met here proves nothing either way; the search counts
/// what it cannot read.
fn prove(archives: &ArchiveProvider, opened: &Opened, ctx: &OpContext) -> Result<(), ArchiveError> {
    let Some(member) = proof_member(opened) else {
        return Ok(());
    };
    // Zip's old encryption checks one byte: past it, a wrong password
    // looks like damaged data.
    let weak = opened
        .index()
        .record(member)
        .is_some_and(|record| record.flags.contains(RecordFlags::WEAK_CRYPTO));
    let mut read_some = |_: &Index, _: u32, data: &mut dyn Read| {
        copy(&mut data.take(PROOF_BYTES), &mut sink())
            .map(|_| false)
            .map_err(diroxide_archive::guard::from_io)
    };
    let read = archives.visit_some(
        opened,
        ctx,
        Allowances::default(),
        None,
        &|id| id == member,
        &mut read_some,
    );
    match read {
        Err(ArchiveError::Ask(_) | ArchiveError::Vfs(VfsError::LimitReached { .. })) => Ok(()),
        Err(ArchiveError::Vfs(VfsError::Corrupt { .. })) if weak => {
            Err(VfsError::WrongPassword.into())
        }
        other => other,
    }
}
