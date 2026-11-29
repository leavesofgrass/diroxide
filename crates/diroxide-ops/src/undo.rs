//! The undo log: what the last jobs did that can be undone, which the
//! Undo command replays backwards. Records are serializable, so W1b's
//! journal in the state folder can write one before the first step and
//! update it per step, and Undo works after a restart.

use diroxide_core::{
    ConflictPolicy, Entry, EntryKind, JobId, JobKind, JobOrigin, Place, Timestamp,
};
use diroxide_vfs::{AttributeChange, LinkKind, LinkRequest};
use serde::{Deserialize, Serialize};

use crate::plan::{Plan, Step};

/// What an entry the job made or moved looked like when the job left it:
/// the undo-time check (research/file-operations.md, "Undo"). An entry
/// that changed since is kept, and the undo says why.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeftAs {
    /// Where the job left it.
    pub place: Place,
    /// What it was.
    pub kind: EntryKind,
    /// Its size, when known.
    #[serde(default)]
    pub size: Option<u64>,
    /// Its modified time, when known.
    #[serde(default)]
    pub modified: Option<Timestamp>,
}

impl LeftAs {
    /// The record of an entry at a place.
    pub fn of(place: &Place, entry: &Entry) -> Self {
        Self {
            place: place.clone(),
            kind: entry.kind,
            size: entry.size.filter(|_| entry.kind != EntryKind::Folder),
            modified: entry.modified.filter(|_| entry.kind != EntryKind::Folder),
        }
    }

    /// The entry the undo expects to find.
    pub fn expected(&self) -> Entry {
        let mut entry = Entry::new(self.place.name().unwrap_or_default(), self.kind);
        entry.size = self.size;
        entry.modified = self.modified;
        entry
    }
}

/// A link whose target a job changed in one step, by a replacing rename
/// (P2b, W2c's request 2), with what it pointed to before: nothing went to
/// the trash, so undo points it back the same way.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Relinked {
    /// The link.
    pub place: Place,
    /// Its old target, as the link stored it.
    pub target: String,
    /// Whether the old target was a folder.
    #[serde(default)]
    pub target_is_folder: bool,
}

impl Relinked {
    /// The request that points the link back at its old target.
    pub fn back(&self) -> LinkRequest {
        LinkRequest {
            kind: LinkKind::Symbolic,
            target: self.target.clone(),
            target_is_folder: self.target_is_folder,
        }
    }
}

/// One extended attribute or stream a job changed (the internet mark
/// removed, a tag written), with what it held before: undo writes the
/// old bytes back, or removes the item when it was not there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtendedBefore {
    /// The file that carries it.
    pub place: Place,
    /// Its name as the system gives it: `Zone.Identifier`,
    /// `com.apple.quarantine`.
    pub name: String,
    /// Its bytes before the job, `None` when it was not there.
    #[serde(default)]
    pub before: Option<Vec<u8>>,
}

impl ExtendedBefore {
    /// The step that puts it back.
    pub fn back(&self) -> Step {
        Step::SetExtended {
            place: self.place.clone(),
            name: self.name.clone(),
            value: self.before.clone(),
        }
    }
}

/// What one job did that can be undone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UndoRecord {
    /// The job.
    pub job: Option<JobId>,
    /// What kind of job it was, for "Undo rename of 47 files".
    pub kind: Option<JobKind>,
    /// Who started it.
    pub origin: JobOrigin,
    /// Entries moved or renamed, as (from, to), in the order done.
    pub moves: Vec<(Place, Place)>,
    /// Entries moved to the trash, by their former places, in the order
    /// done: deleted entries, and the old copies a replace sent to the
    /// trash first.
    pub trashed: Vec<Place>,
    /// Entries the job made, in the order made: copies, new folders,
    /// links, split parts, a joined file (R20). Undo trashes the files
    /// that are unchanged and removes the folders that are still empty,
    /// deepest first.
    pub created: Vec<Place>,
    /// What the made and moved entries looked like when the job ended,
    /// for the undo-time check. Older records have none, and undo then
    /// checks only that each entry is there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub left: Vec<LeftAs>,
    /// Attribute and time changes, as each entry's inverse (its old
    /// values, checked against the new ones), in the order done. Undo
    /// applies them backwards, and skips an entry changed since.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attributes: Vec<(Place, AttributeChange)>,
    /// Links whose target was changed in one step, each with its old
    /// target, in the order done. Undo points them back, newest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub relinked: Vec<Relinked>,
    /// Extended attributes and streams changed, each with its bytes
    /// before, in the order done (lane MA's request 5: the internet
    /// mark's removal is undone through the engine). Undo writes them
    /// back first, newest first, before any entry moves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extended: Vec<ExtendedBefore>,
}

impl UndoRecord {
    /// An empty record for a job.
    pub fn for_job(job: JobId, kind: JobKind) -> Self {
        Self {
            job: Some(job),
            kind: Some(kind),
            ..Self::default()
        }
    }

    /// Whether there is nothing to undo.
    pub fn is_empty(&self) -> bool {
        self.moves.is_empty()
            && self.trashed.is_empty()
            && self.created.is_empty()
            && self.attributes.is_empty()
            && self.relinked.is_empty()
            && self.extended.is_empty()
    }

    /// The trashed places a move had filled before they went to the trash,
    /// in the order trashed: a swap's aside name (the original renamed
    /// aside, the new file renamed into its place, the aside one trashed
    /// last; ruling R16). A reversed move takes its entry from there, so
    /// it is restored before the moves are reversed.
    ///
    /// The record keeps its lists apart, so which came first is read from
    /// what the job left: where a move filled a place and the job left an
    /// entry there, the trash came first (a replace: the old file trashed,
    /// the moved one put there), and its restore stays after the moves. A
    /// record with nothing left (older records, an interrupted job) keeps
    /// that order for every place.
    fn trashed_after_a_move(&self) -> Vec<&Place> {
        if self.left.is_empty() {
            return Vec::new();
        }
        self.trashed
            .iter()
            .filter(|place| self.moves.iter().any(|(_, to)| to == *place))
            .filter(|place| !self.left.iter().any(|left| &left.place == *place))
            .collect()
    }

    /// The plan that undoes this record: extended items written back,
    /// newest first; attribute changes put back and
    /// links changed in one step pointed back, newest first; then the
    /// files it made go, newest first, to the trash; then the places a
    /// move filled and the trash then took are restored
    /// (`trashed_after_a_move`, private to this file), since a reversed move needs
    /// them; then its moves backwards, in reverse order; then the folders
    /// it made, removed if still empty, deepest first; then the other
    /// restores from the trash. `folders` says which created places were
    /// folders. The undo-time checks (a changed copy is kept, a non-empty
    /// folder stays) are the engine's.
    ///
    /// A file that replaced another (made at a place whose old file went
    /// to the trash) is first renamed out of the way to a temporary name,
    /// the old file restored, and only then is the new one trashed: the
    /// trash restores the newest entry for a place, so trashing the new
    /// one first would bring it straight back.
    pub fn undo_plan(&self, job: JobId, folders: &[Place]) -> Plan {
        let mut set_aside: Vec<Place> = Vec::new();
        let mut steps: Vec<Step> = self
            .extended
            .iter()
            .rev()
            .map(ExtendedBefore::back)
            .collect();
        steps.extend(
            self.attributes
                .iter()
                .rev()
                .map(|(place, change)| Step::SetAttributes {
                    place: place.clone(),
                    change: change.clone(),
                }),
        );
        steps.extend(self.relinked.iter().rev().map(|relinked| Step::Relink {
            place: relinked.place.clone(),
            request: relinked.back(),
        }));
        let mut emptied: Vec<Step> = Vec::new();
        for place in self.created.iter().rev() {
            if folders.contains(place) {
                emptied.push(Step::RemoveEmptyFolder {
                    place: place.clone(),
                });
            } else if self.trashed.contains(place)
                && let Some(aside) = place.parent().and_then(|folder| {
                    folder
                        .join(&format!("diro-undo-{}-{}", job.get(), set_aside.len() + 1))
                        .ok()
                })
            {
                steps.push(Step::Rename {
                    from: place.clone(),
                    to: aside.clone(),
                });
                set_aside.push(aside);
            } else {
                steps.push(Step::Trash {
                    place: place.clone(),
                });
            }
        }
        let early = self.trashed_after_a_move();
        steps.extend(early.iter().map(|place| Step::Restore {
            place: (*place).clone(),
        }));
        steps.extend(self.moves.iter().rev().map(|(from, to)| Step::Move {
            from: to.clone(),
            to: from.clone(),
        }));
        steps.extend(emptied);
        steps.extend(
            self.trashed
                .iter()
                .filter(|place| !early.contains(place))
                .map(|place| Step::Restore {
                    place: place.clone(),
                }),
        );
        steps.extend(set_aside.into_iter().map(|place| Step::Trash { place }));
        let mut plan = Plan::new(job, JobKind::Undo, steps, ConflictPolicy::Skip);
        plan.facts.origin = JobOrigin::Undo;
        for left in &self.left {
            plan.expected.insert(left.place.clone(), left.expected());
        }
        plan
    }
}

/// The records of the last jobs, newest last, up to a limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UndoLog {
    records: Vec<UndoRecord>,
    limit: usize,
}

impl UndoLog {
    /// How many jobs are kept by default.
    pub const DEFAULT_LIMIT: usize = 20;

    /// An empty log that keeps at most `limit` jobs, at least one.
    pub fn new(limit: usize) -> Self {
        Self {
            records: Vec::new(),
            limit: limit.max(1),
        }
    }

    /// Adds a job's record, dropping the oldest past the limit. Empty
    /// records are not kept.
    pub fn record(&mut self, record: UndoRecord) {
        if record.is_empty() {
            return;
        }
        self.records.push(record);
        if self.records.len() > self.limit {
            self.records.remove(0);
        }
    }

    /// The newest record.
    pub fn last(&self) -> Option<&UndoRecord> {
        self.records.last()
    }

    /// Takes the newest record off the log, to undo it.
    pub fn pop(&mut self) -> Option<UndoRecord> {
        self.records.pop()
    }

    /// How many jobs can be undone.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Whether nothing can be undone.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }
}

impl Default for UndoLog {
    fn default() -> Self {
        Self::new(Self::DEFAULT_LIMIT)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use diroxide_core::place::PathStyle;

    fn p(text: &str) -> Place {
        Place::parse_with(text, PathStyle::Unix).unwrap()
    }

    #[test]
    fn undo_replays_backwards() {
        let record = UndoRecord {
            moves: vec![(p("/a/1"), p("/b/1")), (p("/a/2"), p("/b/2"))],
            trashed: vec![p("/a/3")],
            ..UndoRecord::for_job(JobId::new(4), JobKind::Move)
        };
        let plan = record.undo_plan(JobId::new(5), &[]);
        assert_eq!(plan.kind, JobKind::Undo);
        assert_eq!(
            plan.steps,
            vec![
                Step::Move {
                    from: p("/b/2"),
                    to: p("/a/2")
                },
                Step::Move {
                    from: p("/b/1"),
                    to: p("/a/1")
                },
                Step::Restore { place: p("/a/3") },
            ]
        );
    }

    #[test]
    fn undo_of_a_copy_and_a_make_folder_removes_what_was_made() {
        let record = UndoRecord {
            created: vec![p("/b/new"), p("/b/new/inner"), p("/b/copy.txt")],
            ..UndoRecord::for_job(JobId::new(6), JobKind::Copy)
        };
        assert!(!record.is_empty());
        let plan = record.undo_plan(JobId::new(7), &[p("/b/new"), p("/b/new/inner")]);
        assert_eq!(
            plan.steps,
            vec![
                Step::Trash {
                    place: p("/b/copy.txt")
                },
                Step::RemoveEmptyFolder {
                    place: p("/b/new/inner")
                },
                Step::RemoveEmptyFolder { place: p("/b/new") },
            ]
        );
    }

    #[test]
    fn undo_of_a_split_trashes_its_parts_and_of_a_join_the_whole() {
        let parts: Vec<Place> = (1..=3)
            .map(|n| p(&format!("/b/report.pdf.{n:03}")))
            .chain([p("/b/report.pdf.crc")])
            .collect();
        let split = UndoRecord {
            created: parts.clone(),
            ..UndoRecord::for_job(JobId::new(9), JobKind::Split)
        };
        let plan = split.undo_plan(JobId::new(10), &[]);
        let trashed: Vec<Place> = parts.iter().rev().cloned().collect();
        assert_eq!(
            plan.steps,
            trashed
                .into_iter()
                .map(|place| Step::Trash { place })
                .collect::<Vec<_>>(),
            "the sidecar first, then the parts, newest first, all to the trash"
        );
        let join = UndoRecord {
            created: vec![p("/c/report.pdf")],
            ..UndoRecord::for_job(JobId::new(11), JobKind::Join)
        };
        assert_eq!(
            join.undo_plan(JobId::new(12), &[]).steps,
            vec![Step::Trash {
                place: p("/c/report.pdf")
            }]
        );
    }

    #[test]
    fn a_record_travels_as_json() {
        let native = Place::parse(if cfg!(windows) { r"D:\b\x" } else { "/b/x" }).unwrap();
        let record = UndoRecord {
            created: vec![native],
            ..UndoRecord::for_job(JobId::new(8), JobKind::Split)
        };
        let json = serde_json::to_string(&record).unwrap();
        let back: UndoRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(back, record);
        let old: UndoRecord = serde_json::from_str(r#"{"job":2,"moves":[]}"#).unwrap();
        assert_eq!(old.origin, JobOrigin::User);
    }

    #[test]
    fn a_record_alpha_four_wrote_loads_with_no_extended_items() {
        // Every field alpha 4's journal and undo log wrote, written by
        // hand in its shape: no `extended` key.
        use crate::testing::p;
        let place = |text: &str| serde_json::to_string(&p(text)).unwrap();
        let kind = serde_json::to_string(&JobKind::Move).unwrap();
        let origin = serde_json::to_string(&JobOrigin::User).unwrap();
        let text = format!(
            r#"{{"job":7,"kind":{kind},"origin":{origin},"moves":[[{a},{b}]],"trashed":[{c}],"created":[],"relinked":[]}}"#,
            a = place("/a/x.txt"),
            b = place("/b/x.txt"),
            c = place("/a/old.txt"),
        );
        let old: UndoRecord = serde_json::from_str(&text).unwrap();
        assert_eq!(old.job, Some(JobId::new(7)));
        assert_eq!(old.moves, [(p("/a/x.txt"), p("/b/x.txt"))]);
        assert_eq!(old.trashed, [p("/a/old.txt")]);
        assert!(old.extended.is_empty());
        // And a record without extended items still writes alpha 4's shape.
        assert!(!serde_json::to_string(&old).unwrap().contains("extended"));
    }

    /// Runs a plan over the fake provider, then undoes it.
    fn run_then_undo(
        fake: &crate::fake::FakeProvider,
        plan: &Plan,
    ) -> (crate::engine::JobReport, crate::engine::JobReport) {
        use crate::engine::JobControl;
        use crate::testing::{Script, engine};
        let engine = engine(fake);
        let report = engine.run(plan, &JobControl::new(), &Script::default());
        assert!(report.failed.is_empty(), "{report:?}");
        let mut log = UndoLog::default();
        log.record(report.undo.clone());
        let undo = engine
            .undo_last(
                &mut log,
                JobId::new(plan.job.get() + 1),
                &JobControl::new(),
                &Script::default(),
            )
            .unwrap();
        (report, undo)
    }

    /// Ruling R16's swap, three steps in one plan: the original renamed
    /// aside, the staged copy renamed into its place, the aside one to the
    /// trash last. Undo restores the aside one before the moves go back,
    /// so the original's name holds the old file again (lane RT's
    /// finding).
    #[test]
    fn undo_of_a_three_step_swap_puts_the_original_back() {
        use crate::testing::p;
        let fake = crate::fake::FakeProvider::new();
        fake.add_file(&p("/m/song.mp3"), b"old tags");
        fake.add_file(&p("/m/song.mp3.staged"), b"new tags");
        let plan = Plan::new(
            JobId::new(1),
            JobKind::EditTags,
            vec![
                Step::Rename {
                    from: p("/m/song.mp3"),
                    to: p("/m/song.mp3.aside"),
                },
                Step::Rename {
                    from: p("/m/song.mp3.staged"),
                    to: p("/m/song.mp3"),
                },
                Step::Trash {
                    place: p("/m/song.mp3.aside"),
                },
            ],
            ConflictPolicy::Skip,
        );
        let (report, undo) = run_then_undo(&fake, &plan);
        assert_eq!(report.undo.trashed, [p("/m/song.mp3.aside")]);
        let steps = report.undo.undo_plan(JobId::new(2), &[]).steps;
        assert_eq!(
            steps.first(),
            Some(&Step::Restore {
                place: p("/m/song.mp3.aside")
            }),
            "{steps:?}"
        );
        assert!(undo.failed.is_empty(), "{undo:?}");
        assert_eq!(fake.contents(&p("/m/song.mp3")).unwrap(), b"old tags");
        assert_eq!(
            fake.contents(&p("/m/song.mp3.staged")).unwrap(),
            b"new tags"
        );
        assert!(!fake.exists(&p("/m/song.mp3.aside")));
    }

    /// A move that replaced a file (the old one trashed, then the moved
    /// one put at its name) is undone in the old order: the move back
    /// first, then the restore, so both files are where they were.
    #[test]
    fn undo_of_a_replacing_move_restores_after_the_move_back() {
        use crate::testing::p;
        let fake = crate::fake::FakeProvider::new();
        fake.add_file(&p("/a/x.txt"), b"moved");
        fake.add_file(&p("/b/x.txt"), b"replaced");
        let plan = Plan::new(
            JobId::new(4),
            JobKind::Move,
            vec![Step::Move {
                from: p("/a/x.txt"),
                to: p("/b/x.txt"),
            }],
            ConflictPolicy::Overwrite,
        );
        let (report, undo) = run_then_undo(&fake, &plan);
        assert_eq!(report.undo.trashed, [p("/b/x.txt")]);
        assert!(!report.undo.left.is_empty(), "{:?}", report.undo);
        assert!(undo.failed.is_empty(), "{undo:?}");
        assert_eq!(fake.contents(&p("/a/x.txt")).unwrap(), b"moved");
        assert_eq!(fake.contents(&p("/b/x.txt")).unwrap(), b"replaced");
    }

    #[test]
    fn the_log_keeps_the_newest() {
        let mut log = UndoLog::new(2);
        log.record(UndoRecord::default());
        assert!(log.is_empty());
        for n in 1..=3 {
            log.record(UndoRecord {
                trashed: vec![p("/x")],
                ..UndoRecord::for_job(JobId::new(n), JobKind::Trash)
            });
        }
        assert_eq!(log.len(), 2);
        assert_eq!(log.pop().unwrap().job, Some(JobId::new(3)));
        assert_eq!(log.last().unwrap().job, Some(JobId::new(2)));
    }
}
