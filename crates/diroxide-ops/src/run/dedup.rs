//! Deduplicate, in the run (alpha 6, lane XL, ruling R20): one marked
//! duplicate replaced by a link to the copy kept, or deleted for good.
//!
//! Every act reads both copies again first: the kept copy and the marked
//! one are checked against what the plan saw (kind, identity, size and
//! time), then compared byte for byte, the job's pause and cancel heard
//! between blocks (ruling R12; the hash cache is never read here).
//!
//! A link in place keeps ruling R15's order:
//!
//! 1. A free temporary name beside the marked copy is written to the
//!    job's journal, so a run that ends before the rename leaves a record
//!    of the extra name (the next start lists it as unfinished).
//! 2. The link to the kept copy is made under that name, and the bytes
//!    are compared through it with the marked copy's: the compare is the
//!    last read before anything is taken away.
//! 3. The marked copy goes to the trash, checked.
//! 4. The link is renamed into the marked copy's place.
//!
//! Any failure before step 3 removes the temporary name and leaves both
//! files whole and nothing in the trash. A failure between steps 3 and 4
//! brings the marked copy back from the trash and removes the temporary
//! name; what cannot be put back is said in words. The undo is the
//! engine's for a file that replaced another: the link set aside, the
//! marked copy restored, the link trashed.
//!
//! Delete for good does the same checks and the same compare, and removes
//! nothing when the kept copy cannot be read whole. It has no undo.

use std::sync::Arc;

use diroxide_core::{Entry, EntryKind, Place, catalog};
use diroxide_vfs::{LinkKind, LinkRequest, OpContext, Provider, TrashCheck, VfsError};

use super::{Check, Outcome, Run, name_of};
use crate::dups::STEP as STEP_BYTES;

/// The temporary names tried beside a marked copy.
const TEMPORARY_TRIES: u32 = 100;

impl Run<'_> {
    /// Carries out one [`crate::plan::Step::Deduplicate`].
    pub(super) fn deduplicate(
        &mut self,
        place: &Place,
        kept: &Place,
        request: Option<&LinkRequest>,
    ) -> Outcome {
        let verb = if request.is_some() {
            "Not linked"
        } else {
            "Not deleted"
        };
        let kept_entry = match self.dedup_recheck(place, kept, verb) {
            Ok(entry) => entry,
            Err(outcome) => return outcome,
        };
        match request {
            Some(request) => self.link_in_place(place, request, &kept_entry, verb),
            None => {
                // Nothing is removed unless the kept copy reads whole and
                // equal, immediately before.
                if let Err(outcome) = self.dedup_compare(kept, place, verb) {
                    return outcome;
                }
                self.remove(place, false)
            }
        }
    }

    /// Reads both copies again: each must be the file the plan saw, and
    /// the two must be two files. The kept copy's entry.
    fn dedup_recheck(&mut self, place: &Place, kept: &Place, verb: &str) -> Result<Entry, Outcome> {
        if place == kept {
            return Err(Outcome::Skipped(format!("{verb}: it is the kept copy")));
        }
        let kept_entry = match self.recheck(kept, Check::Exact) {
            Ok(entry) => entry,
            Err(Outcome::Failed(cause)) if cause.contains("does not exist") => {
                return Err(Outcome::Skipped(format!("{verb}, kept copy gone")));
            }
            Err(Outcome::Skipped(reason)) => {
                return Err(Outcome::Skipped(format!(
                    "{verb}, kept copy changed: {reason}"
                )));
            }
            Err(outcome) => return Err(outcome),
        };
        let marked_entry = self.recheck(place, Check::Exact)?;
        if kept_entry.kind != EntryKind::File || marked_entry.kind != EntryKind::File {
            return Err(Outcome::Skipped(format!("{verb}: not a file now")));
        }
        let same_identity = matches!(
            (
                kept_entry.volume.zip(kept_entry.inode),
                marked_entry.volume.zip(marked_entry.inode)
            ),
            (Some(a), Some(b)) if a == b
        );
        if same_identity {
            return Err(Outcome::Skipped(format!("{verb}: already the same file")));
        }
        Ok(kept_entry)
    }

    /// Compares two files byte for byte, hearing pause and cancel between
    /// blocks. `Ok` when they are equal; a difference, a read that fails
    /// or a cancel is the step's outcome, and nothing was changed.
    fn dedup_compare(&mut self, first: &Place, second: &Place, verb: &str) -> Result<(), Outcome> {
        let one = self.provider(first)?;
        let two = self.provider(second)?;
        let ctx = self.ctx.clone();
        let mut left = match one.read(first, &ctx) {
            Ok(reader) => reader,
            Err(VfsError::Cancelled) => return Err(Outcome::Cancelled),
            Err(VfsError::NotFound) => {
                return Err(Outcome::Skipped(format!("{verb}, kept copy gone")));
            }
            Err(error) => {
                return Err(Outcome::Failed(format!(
                    "{verb}: {} could not be read: {error}",
                    name_of(first)
                )));
            }
        };
        let mut right = match two.read(second, &ctx) {
            Ok(reader) => reader,
            Err(VfsError::Cancelled) => return Err(Outcome::Cancelled),
            Err(error) => {
                return Err(Outcome::Failed(format!(
                    "{verb}: {} could not be read: {error}",
                    name_of(second)
                )));
            }
        };
        let cancel = self.control.cancel.clone();
        let equality = diroxide_vfs::equal_with(
            left.as_mut(),
            right.as_mut(),
            STEP_BYTES,
            &cancel,
            &mut |_| {
                // Heard between blocks: the progress, a pause, a cancel.
                self.emit(diroxide_core::JobState::Running);
                if self.hold() {
                    Ok(())
                } else {
                    Err(VfsError::Cancelled)
                }
            },
        );
        match equality {
            Ok(equality) if equality.is_same() => Ok(()),
            Ok(_) => Err(Outcome::Skipped(format!(
                "{verb}, changed: copies differ now"
            ))),
            Err(stop) => match VfsError::from(stop) {
                VfsError::Cancelled => Err(Outcome::Cancelled),
                error => Err(Outcome::Failed(format!(
                    "{verb}: the copies could not be read whole: {error}"
                ))),
            },
        }
    }

    /// A free temporary name beside `place`: `diro-dedup-JOB-N`.
    fn dedup_temporary(&self, provider: &dyn Provider, place: &Place) -> Option<Place> {
        let folder = place.parent()?;
        let job = self.plan.job.get();
        let quiet = OpContext::new();
        (1..=TEMPORARY_TRIES)
            .filter_map(|n| folder.join(&format!("diro-dedup-{job}-{n}")).ok())
            .find(|candidate| provider.stat(candidate, &quiet) == Err(VfsError::NotFound))
    }

    /// Takes the temporary name away again; a name that stays is said.
    fn dedup_drop_temporary(&mut self, provider: &dyn Provider, temporary: &Place, place: &Place) {
        if provider.remove(temporary, &OpContext::new()).is_err() {
            self.warn(place, format!("left an extra name: {}", name_of(temporary)));
        }
    }

    fn link_in_place(
        &mut self,
        place: &Place,
        request: &LinkRequest,
        kept_entry: &Entry,
        verb: &str,
    ) -> Outcome {
        let provider: Arc<dyn Provider> = match self.provider(place) {
            Ok(provider) => provider,
            Err(stop) => return stop.into(),
        };
        let Some(temporary) = self.dedup_temporary(&*provider, place) else {
            return Outcome::Failed(format!("{verb}: no free temporary name beside it"));
        };
        // The extra name is in the journal before it exists.
        if let Some(journal) = &mut self.journal
            && let Err(error) = journal.writing(place, &temporary)
        {
            return Outcome::Failed(format!(
                "{verb}: the undo journal could not be written: {error}"
            ));
        }
        if let Err(outcome) = self.make_link(&temporary, request) {
            return match outcome {
                Outcome::Failed(cause) => Outcome::Failed(format!("{verb}: {cause}")),
                other => other,
            };
        }
        // A hard link is the kept file itself: its identity says so.
        if request.kind == LinkKind::Hard
            && let (Some(want), Ok(made)) = (
                kept_entry.volume.zip(kept_entry.inode),
                provider.stat(&temporary, &OpContext::new()),
            )
            && made.volume.zip(made.inode).is_some_and(|got| got != want)
        {
            self.dedup_drop_temporary(&*provider, &temporary, place);
            return Outcome::Failed(format!("{verb}: the link is not the kept copy"));
        }
        // The last read before anything is taken away: through the link.
        if let Err(outcome) = self.dedup_compare(&temporary, place, verb) {
            self.dedup_drop_temporary(&*provider, &temporary, place);
            return outcome;
        }
        let ctx = self.ctx.clone();
        let check = match provider.trash(place, &ctx) {
            Ok(check) => check,
            Err(error) => {
                self.dedup_drop_temporary(&*provider, &temporary, place);
                let why = match error {
                    VfsError::InUse => "in use".to_owned(),
                    VfsError::Cancelled => return Outcome::Cancelled,
                    other => format!("it could not go to the trash: {other}"),
                };
                return Outcome::Failed(format!("{verb}, {why}"));
            }
        };
        let in_trash = match self.post_check(&*provider, place, check) {
            TrashCheck::InTrash | TrashCheck::NotChecked => true,
            TrashCheck::GoneNotInTrash => {
                self.warn(place, catalog::TRASH_NOT_CONFIRMED);
                false
            }
            TrashCheck::StillThere => {
                self.dedup_drop_temporary(&*provider, &temporary, place);
                return Outcome::Failed(format!("{verb}: it is still there after the trash"));
            }
        };
        let quiet = OpContext::new();
        if let Err(error) = provider.rename(&temporary, place, &quiet) {
            let back = in_trash && provider.restore(place, &quiet).is_ok();
            self.dedup_drop_temporary(&*provider, &temporary, place);
            if in_trash && !back {
                self.warn(place, "the copy is in the trash; restore it from there");
            }
            return Outcome::Failed(format!("{verb}: the link could not take its name: {error}"));
        }
        if in_trash {
            self.report.undo.trashed.push(place.clone());
        }
        self.report.undo.created.push(place.clone());
        let kind = if request.kind == LinkKind::Hard {
            EntryKind::File
        } else {
            EntryKind::Link
        };
        self.made(place, kind, None);
        Outcome::Done
    }
}

#[cfg(test)]
mod tests {
    use diroxide_core::format::{BRAILLE_CELLS, within_cells};
    use diroxide_core::{ConflictPolicy, JobId, JobKind};
    use diroxide_vfs::{LinkKind, LinkRequest};

    use crate::engine::JobControl;
    use crate::fake::FakeProvider;
    use crate::plan::{Plan, Step};
    use crate::testing::{Script, engine, p};

    /// Whether any temporary name of the act is left in the tree.
    fn extra_names(fake: &FakeProvider) -> Vec<String> {
        fake.snapshot()
            .into_keys()
            .filter(|name| name.contains("diro-dedup-"))
            .collect()
    }

    fn fits(line: &str) -> bool {
        line.chars().count() <= BRAILLE_CELLS
    }

    fn tree() -> FakeProvider {
        let fake = FakeProvider::new();
        fake.add_file(&p("/k/a.txt"), b"same bytes");
        fake.add_file(&p("/m/a.txt"), b"same bytes");
        fake
    }

    fn hard(kept: &str) -> LinkRequest {
        LinkRequest {
            kind: LinkKind::Hard,
            target: p(kept).to_string(),
            target_is_folder: false,
        }
    }

    /// A plan of one step, with the entries seen now as the plan's, but
    /// without their identity, so a test may put other bytes of the same
    /// size under a name and only the byte compare can tell.
    fn one_step(
        fake: &FakeProvider,
        place: &str,
        kept: &str,
        request: Option<LinkRequest>,
    ) -> Plan {
        let mut plan = Plan::new(
            JobId::new(51),
            JobKind::Deduplicate,
            vec![Step::Deduplicate {
                place: p(place),
                kept: p(kept),
                request,
            }],
            ConflictPolicy::Skip,
        );
        for at in [place, kept] {
            let mut entry = fake.entry(&p(at)).unwrap();
            entry.inode = None;
            plan.expected.insert(p(at), entry);
        }
        plan
    }

    fn trash_len(fake: &FakeProvider) -> usize {
        fake.trashed()
    }

    #[test]
    fn the_steps_say_the_act_first_within_forty_cells() {
        let link = Step::Deduplicate {
            place: p("/m/a.txt"),
            kept: p("/k/a.txt"),
            request: Some(hard("/k/a.txt")),
        };
        let line = link.describe();
        assert_eq!(
            line,
            format!("link in place: a.txt, in {}, to {}", p("/m"), p("/k/a.txt"))
        );
        // The act and the name inside the first 40 cells; the places
        // after, as in every listing line.
        assert!(within_cells(&line, "link in place: a.txt, in "), "{line}");
        let gone = Step::Deduplicate {
            place: p("/m/a.txt"),
            kept: p("/k/a.txt"),
            request: None,
        };
        let line = gone.describe();
        assert_eq!(
            line,
            format!(
                "delete for good: a.txt, in {}, copy of {}",
                p("/m"),
                p("/k/a.txt")
            )
        );
        assert!(within_cells(&line, "delete for good: a.txt, in "), "{line}");
        assert!(link.removes() && gone.removes());
        assert_eq!(link.result(), Some(&p("/m/a.txt")));
        assert_eq!(gone.result(), None);
        assert_eq!(gone.subject(), &p("/m/a.txt"));
    }

    #[test]
    fn a_link_takes_the_marked_copys_place_and_the_copy_goes_to_the_trash() {
        let fake = tree();
        let engine = engine(&fake);
        let plan = one_step(&fake, "/m/a.txt", "/k/a.txt", Some(hard("/k/a.txt")));
        let report = engine.run(&plan, &JobControl::new(), &Script::default());
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(report.done, vec![p("/m/a.txt")]);
        assert_eq!(trash_len(&fake), 1);
        let kept = fake.entry(&p("/k/a.txt")).unwrap();
        let linked = fake.entry(&p("/m/a.txt")).unwrap();
        assert_eq!(kept.inode, linked.inode, "one file, two names");
        assert!(extra_names(&fake).is_empty(), "{:?}", extra_names(&fake));
        // One undo: the copy back from the trash, the link gone.
        let undo = engine.plan_undo(&report.undo, JobId::new(52)).unwrap();
        let undone = engine.run(&undo, &JobControl::new(), &Script::default());
        assert!(undone.failed.is_empty(), "{:?}", undone.failed);
        let back = fake.entry(&p("/m/a.txt")).unwrap();
        assert_ne!(
            back.inode, kept.inode,
            "the marked copy is its own file again"
        );
        assert_eq!(fake.contents(&p("/m/a.txt")).unwrap(), b"same bytes");
        assert!(fake.exists(&p("/k/a.txt")));
    }

    #[test]
    fn a_copy_that_changed_is_not_linked_and_nothing_is_in_the_trash() {
        let fake = tree();
        let engine = engine(&fake);
        let plan = one_step(&fake, "/m/a.txt", "/k/a.txt", Some(hard("/k/a.txt")));
        // Same size, other bytes, no time: only the bytes tell.
        fake.add_file(&p("/m/a.txt"), b"other byte");
        let report = engine.run(&plan, &JobControl::new(), &Script::default());
        assert!(report.done.is_empty());
        let (_, reason) = &report.skipped[0];
        assert_eq!(reason, "Not linked, changed: copies differ now");
        assert!(fits(reason), "{} cells", reason.chars().count());
        assert_eq!(trash_len(&fake), 0);
        assert_eq!(fake.contents(&p("/m/a.txt")).unwrap(), b"other byte");
        assert_eq!(fake.contents(&p("/k/a.txt")).unwrap(), b"same bytes");
        assert!(extra_names(&fake).is_empty(), "{:?}", extra_names(&fake));
    }

    #[test]
    fn a_refused_link_leaves_both_files_whole_and_nothing_in_the_trash() {
        let fake = tree();
        fake.switches_mut().no_links = true;
        let engine = engine(&fake);
        let plan = one_step(&fake, "/m/a.txt", "/k/a.txt", Some(hard("/k/a.txt")));
        let report = engine.run(&plan, &JobControl::new(), &Script::default());
        assert!(report.done.is_empty());
        assert_eq!(report.failed.len(), 1, "{:?}", report.failed);
        assert!(
            report.failed[0].1.starts_with("Not linked: "),
            "{}",
            report.failed[0].1
        );
        assert_eq!(trash_len(&fake), 0);
        assert_eq!(fake.contents(&p("/m/a.txt")).unwrap(), b"same bytes");
        assert_eq!(fake.contents(&p("/k/a.txt")).unwrap(), b"same bytes");
    }

    #[test]
    fn a_copy_in_use_stays_and_no_extra_name_is_left() {
        let fake = tree();
        let engine = engine(&fake);
        let plan = one_step(&fake, "/m/a.txt", "/k/a.txt", Some(hard("/k/a.txt")));
        fake.switches_mut().locked.push(p("/m/a.txt"));
        let report = engine.run(&plan, &JobControl::new(), &Script::default());
        assert!(report.done.is_empty());
        // Locked, the fake refuses the read through the link: the compare
        // fails before the trash.
        assert_eq!(report.failed.len(), 1, "{:?}", report.failed);
        assert_eq!(trash_len(&fake), 0);
        assert!(extra_names(&fake).is_empty(), "{:?}", extra_names(&fake));
        assert!(fake.exists(&p("/m/a.txt")));
    }

    #[test]
    fn a_kept_copy_gone_refuses_the_act() {
        for request in [None, Some(hard("/k/a.txt"))] {
            let linking = request.is_some();
            let fake = tree();
            let engine = engine(&fake);
            let plan = one_step(&fake, "/m/a.txt", "/k/a.txt", request);
            fake.vanish(&p("/k/a.txt"));
            let report = engine.run(&plan, &JobControl::new(), &Script::default());
            assert!(report.done.is_empty());
            assert!(
                fake.exists(&p("/m/a.txt")),
                "nothing goes without its keeper"
            );
            assert_eq!(trash_len(&fake), 0);
            let want = if linking {
                "Not linked, kept copy gone"
            } else {
                "Not deleted, kept copy gone"
            };
            assert_eq!(report.skipped, vec![(p("/m/a.txt"), want.to_owned())]);
            assert!(fits(want));
        }
    }

    #[test]
    fn delete_for_good_compares_first_and_has_no_trash() {
        let fake = tree();
        let engine = engine(&fake);
        let plan = one_step(&fake, "/m/a.txt", "/k/a.txt", None);
        let report = engine.run(&plan, &JobControl::new(), &Script::default());
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert!(!fake.exists(&p("/m/a.txt")));
        assert!(fake.exists(&p("/k/a.txt")));
        assert_eq!(trash_len(&fake), 0);
    }

    #[test]
    fn delete_for_good_removes_nothing_when_the_kept_copy_differs() {
        let fake = tree();
        let engine = engine(&fake);
        let plan = one_step(&fake, "/m/a.txt", "/k/a.txt", None);
        fake.add_file(&p("/k/a.txt"), b"other byte");
        let report = engine.run(&plan, &JobControl::new(), &Script::default());
        let reason = &report.skipped[0].1;
        assert_eq!(reason, "Not deleted, changed: copies differ now");
        assert!(fits(reason), "{} cells", reason.chars().count());
        assert!(fake.exists(&p("/m/a.txt")));
    }

    /// The compare's own report is the second said with the item named:
    /// the first is the step's start.
    fn at_compare(progress: &crate::progress::JobProgress, seen: &mut usize) -> bool {
        if progress.current.is_some() && progress.state == diroxide_core::JobState::Running {
            *seen += 1;
        }
        *seen == 2
    }

    #[test]
    fn a_cancel_during_the_compare_changes_nothing() {
        for request in [Some(hard("/k/a.txt")), None] {
            let fake = tree();
            let engine = engine(&fake);
            let plan = one_step(&fake, "/m/a.txt", "/k/a.txt", request);
            let control = JobControl::new();
            let cancel = control.clone();
            let mut seen = 0;
            let script = Script::default().on_progress(move |progress| {
                if at_compare(progress, &mut seen) {
                    cancel.cancel.cancel();
                }
            });
            let report = engine.run(&plan, &control, &script);
            assert!(report.done.is_empty());
            assert!(report.cancelled);
            assert_eq!(trash_len(&fake), 0);
            assert_eq!(fake.contents(&p("/m/a.txt")).unwrap(), b"same bytes");
            assert_eq!(fake.contents(&p("/k/a.txt")).unwrap(), b"same bytes");
            assert!(extra_names(&fake).is_empty(), "{:?}", extra_names(&fake));
        }
    }

    #[test]
    fn a_pause_during_the_compare_holds_and_the_act_goes_on() {
        let fake = tree();
        let engine = engine(&fake);
        let plan = one_step(&fake, "/m/a.txt", "/k/a.txt", Some(hard("/k/a.txt")));
        let control = JobControl::new();
        let switch = control.clone();
        let mut seen = 0;
        let script = Script::default().on_progress(move |progress| {
            if progress.state == diroxide_core::JobState::Paused {
                switch.resume();
            } else if at_compare(progress, &mut seen) {
                switch.pause();
            }
        });
        let report = engine.run(&plan, &control, &script);
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert_eq!(report.done, vec![p("/m/a.txt")]);
        assert!(
            script
                .state_changes()
                .contains(&diroxide_core::JobState::Paused),
            "the run said it was paused"
        );
    }
}
