//! The undo journal in the state folder (research/bulk-rename.md, "The
//! journal"; research/file-management-lessons.md, "Interrupted processes").
//!
//! Before a job's first step the engine writes a header (the job, its
//! kind, its origin, its step count) and makes it durable; after each step
//! it appends one line with the step's outcome and what it added to the
//! undo record; at the end it appends an end line with what the job left
//! behind. A job whose journal has no end line was interrupted (a crash,
//! a kill, a power cut): the next start reads it and says so in words, and
//! its record can still be undone. Finished journals are the undo log
//! after a restart; the oldest beyond twenty are removed.
//!
//! One file per job, `journal/job-00000000000000000042.jsonl`, plain names
//! only. The folder is the app's state folder, injected; tests give a
//! temporary folder and never touch the real one.
//!
//! A journal file is only ever made new, never opened over (ruling R8):
//! the app, a `diro task run` from a schedule line and a watched folder
//! can share one state folder, each numbering its own jobs, so a start
//! whose name is taken moves on to the next free one rather than truncate
//! another process's journal.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use diroxide_core::format::count;
use diroxide_core::{JobId, JobKind, JobOrigin, Timestamp};
use serde::{Deserialize, Serialize};

use crate::undo::{LeftAs, UndoRecord};

/// How many finished journals are kept.
pub const KEEP_FINISHED: usize = 20;

/// How long an empty journal (a claimed id whose job never wrote its
/// header) is kept before a start removes it.
const KEEP_EMPTY: Duration = Duration::from_secs(24 * 60 * 60);

/// Names tried past the highest seen before giving up in words.
const TRIES: u64 = 10_000;

/// The journal files this process claimed with [`Journal::claim_next_id`]
/// and has not started yet: the one case in which a start opens a file
/// that exists, and only while it is still empty. Another process's claim
/// is not here, so a start passes over it.
static CLAIMED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

fn claimed() -> std::sync::MutexGuard<'static, BTreeSet<PathBuf>> {
    CLAIMED.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The job id in a journal's file name, `job-NNN.jsonl`.
fn id_in_name(name: &str) -> Option<u64> {
    name.strip_prefix("job-")?
        .strip_suffix(".jsonl")?
        .parse::<u64>()
        .ok()
}

/// The journal folder inside a state folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Journal {
    folder: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Header {
    journal: u32,
    job: JobId,
    kind: JobKind,
    #[serde(default)]
    origin: JobOrigin,
    steps: u64,
    #[serde(default)]
    started: Option<Timestamp>,
}

#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Line {
    End {
        end: String,
        #[serde(default)]
        left: Vec<LeftAs>,
    },
    Step {
        step: u64,
        outcome: String,
        #[serde(default)]
        moves: Vec<(diroxide_core::Place, diroxide_core::Place)>,
        #[serde(default)]
        trashed: Vec<diroxide_core::Place>,
        #[serde(default)]
        created: Vec<diroxide_core::Place>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attributes: Vec<(diroxide_core::Place, diroxide_vfs::AttributeChange)>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        relinked: Vec<crate::undo::Relinked>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        extended: Vec<crate::undo::ExtendedBefore>,
    },
    /// A write begun: its target and the unfinished name its bytes go to
    /// until the commit (`FileWriter::unfinished_place`).
    Writing {
        writing: diroxide_core::Place,
        unfinished: diroxide_core::Place,
    },
}

/// A job the last session did not finish, as its journal tells it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interrupted {
    /// The job.
    pub job: JobId,
    /// What kind of job it was.
    pub kind: JobKind,
    /// The steps it planned.
    pub steps: u64,
    /// The steps that finished, done or not.
    pub finished: u64,
    /// The steps done.
    pub done: u64,
    /// What it did that can be undone.
    pub record: UndoRecord,
    /// The write it was in the middle of, as (target, unfinished name):
    /// the unfinished file is the job's, left beside its target. It is
    /// never removed on its own; the next start lists it.
    pub unfinished: Vec<(diroxide_core::Place, diroxide_core::Place)>,
}

impl Interrupted {
    /// The notice for the next start, the fact first: "Last session ended
    /// during a move: 3 of 5 done."
    pub fn sentence(&self) -> String {
        let noun = match self.kind {
            JobKind::Copy => "a copy",
            JobKind::Move => "a move",
            JobKind::Rename => "a rename",
            JobKind::Trash => "a move to the trash",
            JobKind::DeletePermanently => "a permanent delete",
            JobKind::Duplicate => "a duplicate",
            JobKind::MakeFolder => "making folders",
            JobKind::Link => "making links",
            JobKind::Pack => "a pack",
            JobKind::Unpack => "an unpack",
            JobKind::TestArchive => "an archive test",
            JobKind::Split => "a split",
            JobKind::Join => "a join",
            JobKind::Undo => "an undo",
            JobKind::Restore => "a restore from the trash",
            JobKind::Purge => "a delete from the trash",
            JobKind::Synchronize => "a synchronize",
            _ => "a job",
        };
        format!(
            "Last session ended during {noun}: {} of {} done.",
            self.done,
            count(self.steps, "step", "steps")
        )
    }
}

/// Writes one job's journal, a line per step.
#[derive(Debug)]
pub(crate) struct JournalWriter {
    file: File,
}

impl JournalWriter {
    fn line<T: Serialize>(&mut self, line: &T) -> io::Result<()> {
        let mut text = serde_json::to_string(line).map_err(io::Error::other)?;
        text.push('\n');
        self.file.write_all(text.as_bytes())?;
        self.file.flush()
    }

    /// Appends a step's outcome and what it added to the undo record.
    pub(crate) fn step(&mut self, step: u64, outcome: &str, delta: &UndoRecord) -> io::Result<()> {
        self.line(&Line::Step {
            step,
            outcome: outcome.to_owned(),
            moves: delta.moves.clone(),
            trashed: delta.trashed.clone(),
            created: delta.created.clone(),
            attributes: delta.attributes.clone(),
            relinked: delta.relinked.clone(),
            extended: delta.extended.clone(),
        })
    }

    /// Appends a write begun: the target, and the unfinished name its
    /// bytes go to until the commit, so an interrupted job's journal says
    /// which unfinished file belongs to which target.
    pub(crate) fn writing(
        &mut self,
        target: &diroxide_core::Place,
        unfinished: &diroxide_core::Place,
    ) -> io::Result<()> {
        self.line(&Line::Writing {
            writing: target.clone(),
            unfinished: unfinished.clone(),
        })
    }

    /// Appends the end line, with what the job left behind, and makes the
    /// journal durable.
    pub(crate) fn end(&mut self, how: &str, left: &[LeftAs]) -> io::Result<()> {
        self.line(&Line::End {
            end: how.to_owned(),
            left: left.to_vec(),
        })?;
        self.file.sync_data()
    }
}

impl Journal {
    /// The journal of a state folder: its `journal` folder.
    pub fn new(state_folder: impl Into<PathBuf>) -> Self {
        Self {
            folder: state_folder.into().join("journal"),
        }
    }

    /// The journal folder.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    fn path_of(&self, job: JobId) -> PathBuf {
        self.folder.join(format!("job-{:020}.jsonl", job.get()))
    }

    /// The highest job id among the journal files in the folder, 0 when
    /// there is none.
    fn highest_id(&self) -> io::Result<u64> {
        Ok(fs::read_dir(&self.folder)?
            .filter_map(|item| item.ok())
            .filter_map(|item| id_in_name(item.file_name().to_str()?))
            .max()
            .unwrap_or(0))
    }

    /// Makes a new, empty journal file at the first free id above `after`
    /// and above every journal in the folder, by `create_new`: a name
    /// another process took first is passed over, never opened.
    fn create_free(&self, after: u64) -> io::Result<(JobId, File)> {
        let first = self.highest_id()?.max(after).saturating_add(1);
        let last = first.saturating_add(TRIES);
        for raw in first..last {
            let job = JobId::new(raw);
            match OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(self.path_of(job))
            {
                Ok(file) => return Ok((job, file)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        if last - first < TRIES {
            // The ids ran out at the top, not because names were taken.
            Err(io::Error::other("No free journal id."))
        } else {
            Err(io::Error::other("No free journal name: 10,000 were taken."))
        }
    }

    /// Claims the next free job id for a process that numbers its jobs
    /// on its own, such as the command line (alpha 6, ruling R8). The id
    /// is above `after` and above every journal in the folder; its file is
    /// made with `create_new`, so a name another process took first is
    /// passed over, never opened. The claimed file is empty until the
    /// engine, running the job on that id in this process, writes its
    /// header into it; an empty journal is read as nothing, and a start
    /// removes one left empty for over a day.
    ///
    /// Lane CL calls it for every command-line job. The app need not: every
    /// start makes its file new (see [`Journal`]'s module documentation),
    /// so its own ids can never open another process's journal either.
    pub fn claim_next_id(&self, after: JobId) -> io::Result<JobId> {
        fs::create_dir_all(&self.folder)?;
        let (job, _file) = self.create_free(after.get())?;
        claimed().insert(self.path_of(job));
        Ok(job)
    }

    /// The file a job's journal goes to, new: the job's own name when it
    /// is free, or when this process claimed it and it is still empty;
    /// otherwise the next free name above it. Never an existing journal.
    fn open_new(&self, job: JobId) -> io::Result<(JobId, File)> {
        let path = self.path_of(job);
        if claimed().remove(&path) {
            let file = OpenOptions::new().write(true).open(&path)?;
            if file.metadata()?.len() == 0 {
                return Ok((job, file));
            }
        } else {
            match OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(file) => return Ok((job, file)),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        self.create_free(job.get())
    }

    /// Starts a job's journal: the header, durable before the first step.
    ///
    /// The file is always made new (ruling R8). When the job's own name is
    /// taken, by another process's job or claim, the journal goes to the
    /// next free name and its header names that id, so a later
    /// [`Journal::settle`] finds it; nothing is said, since the job runs
    /// the same either way.
    pub(crate) fn start(
        &self,
        job: JobId,
        kind: JobKind,
        origin: &JobOrigin,
        steps: u64,
    ) -> io::Result<JournalWriter> {
        fs::create_dir_all(&self.folder)?;
        self.prune();
        let (job, file) = self.open_new(job)?;
        let mut writer = JournalWriter { file };
        writer.line(&Header {
            journal: 1,
            job,
            kind,
            origin: origin.clone(),
            steps,
            started: Some(Timestamp::from_system_time(SystemTime::now())),
        })?;
        writer.file.sync_data()?;
        Ok(writer)
    }

    /// Every journal, oldest job first, read leniently: a line that cannot
    /// be read (the last, half written, after a crash) ends that journal.
    fn read_all(&self) -> Vec<(PathBuf, Interrupted, bool)> {
        let Ok(items) = fs::read_dir(&self.folder) else {
            return Vec::new();
        };
        let mut paths: Vec<PathBuf> = items
            .filter_map(|item| item.ok().map(|i| i.path()))
            .filter(|path| {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("job-") && n.ends_with(".jsonl"))
            })
            .collect();
        paths.sort();
        paths
            .into_iter()
            .filter_map(|path| Self::read_one(&path).map(|(job, ended)| (path, job, ended)))
            .collect()
    }

    fn read_one(path: &Path) -> Option<(Interrupted, bool)> {
        let file = File::open(path).ok()?;
        let mut lines = BufReader::new(file).lines();
        let header: Header = serde_json::from_str(&lines.next()?.ok()?).ok()?;
        let mut job = Interrupted {
            job: header.job,
            kind: header.kind,
            steps: header.steps,
            finished: 0,
            done: 0,
            record: UndoRecord {
                origin: header.origin,
                ..UndoRecord::for_job(header.job, header.kind)
            },
            unfinished: Vec::new(),
        };
        let mut ended = false;
        let mut writing = None;
        for line in lines {
            let Ok(text) = line else { break };
            match serde_json::from_str::<Line>(&text) {
                Ok(Line::Step {
                    outcome,
                    moves,
                    trashed,
                    created,
                    attributes,
                    relinked,
                    extended,
                    ..
                }) => {
                    job.finished += 1;
                    writing = None;
                    if outcome == "done" {
                        job.done += 1;
                    }
                    job.record.moves.extend(moves);
                    job.record.trashed.extend(trashed);
                    job.record.created.extend(created);
                    job.record.attributes.extend(attributes);
                    job.record.relinked.extend(relinked);
                    job.record.extended.extend(extended);
                }
                Ok(Line::End { left, .. }) => {
                    job.record.left = left;
                    ended = true;
                    writing = None;
                }
                Ok(Line::Writing {
                    writing: target,
                    unfinished,
                }) => writing = Some((target, unfinished)),
                Err(_) => break,
            }
        }
        job.unfinished.extend(writing);
        Some((job, ended))
    }

    /// The jobs the last session did not finish, oldest first: the next
    /// start says each one's sentence before anything else.
    pub fn interrupted(&self) -> Vec<Interrupted> {
        self.read_all()
            .into_iter()
            .filter(|(_, _, ended)| !ended)
            .map(|(_, job, _)| job)
            .collect()
    }

    /// The undo records of the finished jobs, oldest first, to fill the
    /// undo log after a restart: every finished job, those that left
    /// nothing to undo included, so an undo after a restart can be matched
    /// with the record it reversed even when the undo itself left nothing
    /// to undo (an undo of a trash restores and records nothing). The app
    /// pairs them (each undo takes away the record before it) and drops the
    /// empty ones, as [`crate::UndoLog::record`] does.
    pub fn records(&self) -> Vec<UndoRecord> {
        self.read_all()
            .into_iter()
            .filter(|(_, _, ended)| *ended)
            .map(|(_, job, _)| job.record)
            .collect()
    }

    /// Marks an interrupted job as settled, once the user has heard about
    /// it: its journal gets the end line it never wrote.
    pub fn settle(&self, job: JobId) -> io::Result<()> {
        let file = OpenOptions::new().append(true).open(self.path_of(job))?;
        JournalWriter { file }.end("settled", &[])
    }

    /// Removes the oldest finished journals beyond [`KEEP_FINISHED`], and
    /// empty ones left for over a day. Interrupted ones stay until settled.
    fn prune(&self) {
        self.prune_empty(SystemTime::now());
        self.prune_finished();
    }

    /// Removes the empty journals older than [`KEEP_EMPTY`] at `now`: a
    /// claimed id whose run ended, or whose disk filled, before its header
    /// was written. One this process claimed and has not started stays.
    fn prune_empty(&self, now: SystemTime) {
        let Ok(items) = fs::read_dir(&self.folder) else {
            return;
        };
        for item in items.filter_map(|item| item.ok()) {
            let path = item.path();
            let named = item.file_name().to_str().and_then(id_in_name).is_some();
            let Ok(meta) = item.metadata() else { continue };
            let old = meta
                .modified()
                .ok()
                .and_then(|at| now.duration_since(at).ok())
                .is_some_and(|age| age >= KEEP_EMPTY);
            if named
                && meta.is_file()
                && meta.len() == 0
                && old
                && path.starts_with(&self.folder)
                && !claimed().contains(&path)
            {
                let _ = fs::remove_file(&path);
            }
        }
    }

    /// Removes the oldest finished journals beyond [`KEEP_FINISHED`].
    fn prune_finished(&self) {
        let finished: Vec<PathBuf> = self
            .read_all()
            .into_iter()
            .filter(|(_, _, ended)| *ended)
            .map(|(path, _, _)| path)
            .collect();
        let extra = finished.len().saturating_sub(KEEP_FINISHED);
        for path in finished.into_iter().take(extra) {
            if path.starts_with(&self.folder) {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

#[cfg(test)]
mod claim_tests {
    use super::*;

    /// Ruling R8: a claimed id is above every journal and every earlier
    /// claim, a header alpha 5 wrote still reads beside it, and the job
    /// started on a claimed id writes into its own file.
    #[test]
    fn a_claimed_id_is_never_shared_and_alpha_5_headers_still_read() {
        let root = tempfile::tempdir().unwrap();
        let journal = Journal::new(root.path());
        fs::create_dir_all(journal.folder()).unwrap();
        // A finished journal as alpha 5 wrote it, job 7, a hot folder's.
        let old = concat!(
            r#"{"journal":1,"job":7,"kind":"trash","origin":{"hot-folder":"scans"},"steps":1}"#,
            "\n",
            r#"{"step":0,"outcome":"done","moves":[],"trashed":[],"created":[]}"#,
            "\n",
            r#"{"end":"finished","left":[]}"#,
            "\n",
        );
        fs::write(journal.path_of(JobId::new(7)), old).unwrap();

        let first = journal.claim_next_id(JobId::new(1)).unwrap();
        assert_eq!(first, JobId::new(8));
        let second = journal.claim_next_id(JobId::new(1)).unwrap();
        assert_eq!(second, JobId::new(9));
        assert_eq!(
            journal.claim_next_id(JobId::new(40)).unwrap(),
            JobId::new(41)
        );
        // Empty claims read as nothing; the old journal reads whole.
        let records = journal.records();
        assert_eq!(records.len(), 1);
        assert_eq!(records[0].origin, JobOrigin::HotFolder("scans".to_owned()));
        assert!(journal.interrupted().is_empty());

        let mut writer = journal
            .start(
                second,
                JobKind::Copy,
                &JobOrigin::Task("photos-to-nas".to_owned()),
                0,
            )
            .unwrap();
        writer.end("finished", &[]).unwrap();
        let records = journal.records();
        assert_eq!(records.len(), 2);
        assert_eq!(
            records[1].origin,
            JobOrigin::Task("photos-to-nas".to_owned())
        );
    }

    fn lines_of(journal: &Journal, job: u64) -> Vec<String> {
        fs::read_to_string(journal.path_of(JobId::new(job)))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    /// Ruling R8, the whole of it: the app's job whose id a command-line
    /// run took first never truncates that run's journal; it moves to the
    /// next free name, and its header names that id, so settling finds it.
    #[test]
    fn a_start_on_a_taken_name_moves_on_and_never_truncates() {
        let root = tempfile::tempdir().unwrap();
        let journal = Journal::new(root.path());
        fs::create_dir_all(journal.folder()).unwrap();
        // A command-line run's journal at id 5, still running.
        let running = concat!(
            r#"{"journal":1,"job":5,"kind":"copy","origin":{"task":"photos-to-nas"},"steps":2}"#,
            "\n",
            r#"{"step":0,"outcome":"done","moves":[],"trashed":[],"created":[]}"#,
            "\n",
        );
        fs::write(journal.path_of(JobId::new(5)), running).unwrap();
        // Another process's claim at id 6, its header not yet written.
        fs::write(journal.path_of(JobId::new(6)), b"").unwrap();

        let writer = journal
            .start(JobId::new(5), JobKind::Trash, &JobOrigin::User, 1)
            .unwrap();
        drop(writer);
        assert_eq!(
            fs::read_to_string(journal.path_of(JobId::new(5))).unwrap(),
            running,
            "the running journal is whole"
        );
        assert!(
            fs::read(journal.path_of(JobId::new(6))).unwrap().is_empty(),
            "another process's claim is passed over"
        );
        let moved = lines_of(&journal, 7);
        assert_eq!(moved.len(), 1);
        assert!(moved[0].contains(r#""job":7"#), "{}", moved[0]);
        assert!(moved[0].contains(r#""kind":"trash""#), "{}", moved[0]);
        let interrupted = journal.interrupted();
        assert_eq!(interrupted.len(), 2);
        journal.settle(JobId::new(7)).unwrap();
        assert_eq!(journal.interrupted()[0].job, JobId::new(5));
        // A start on this process's own claim writes into that file.
        let claim = journal.claim_next_id(JobId::new(1)).unwrap();
        assert_eq!(claim, JobId::new(8));
        drop(
            journal
                .start(claim, JobKind::Copy, &JobOrigin::User, 0)
                .unwrap(),
        );
        assert_eq!(lines_of(&journal, 8).len(), 1);
        // The claim is used once: a second start on it moves on.
        drop(
            journal
                .start(claim, JobKind::Copy, &JobOrigin::User, 0)
                .unwrap(),
        );
        assert_eq!(lines_of(&journal, 8).len(), 1, "not opened twice");
        assert_eq!(lines_of(&journal, 9).len(), 1);
    }

    /// Two journals started at once on one id, as two processes or two
    /// runs would: each gets a file of its own, one header each.
    #[test]
    fn two_journals_started_at_once_never_share_a_file() {
        const RUNS: usize = 8;
        let root = tempfile::tempdir().unwrap();
        let journal = Journal::new(root.path());
        let gate = std::sync::Barrier::new(RUNS);
        let writers: Vec<JournalWriter> = std::thread::scope(|scope| {
            let started: Vec<_> = (0..RUNS)
                .map(|_| {
                    scope.spawn(|| {
                        gate.wait();
                        journal
                            .start(JobId::new(3), JobKind::Copy, &JobOrigin::User, 0)
                            .unwrap()
                    })
                })
                .collect();
            started.into_iter().map(|run| run.join().unwrap()).collect()
        });
        drop(writers);
        let mut ids: Vec<u64> = fs::read_dir(journal.folder())
            .unwrap()
            .map(|item| id_in_name(item.unwrap().file_name().to_str().unwrap()).unwrap())
            .collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), RUNS, "a file each: {ids:?}");
        assert_eq!(ids[0], 3, "one has the job's own name");
        for id in ids {
            let lines = lines_of(&journal, id);
            assert_eq!(lines.len(), 1, "job {id}: one header");
            assert!(
                lines[0].contains(&format!(r#""job":{id},"#)),
                "{}",
                lines[0]
            );
        }
        assert_eq!(journal.interrupted().len(), RUNS);
    }

    /// An empty journal (a claim whose run ended before its header) is
    /// removed once it is over a day old; a younger one, one with a
    /// header, and this process's own unstarted claim stay.
    #[test]
    fn empty_journals_older_than_a_day_are_pruned() {
        let root = tempfile::tempdir().unwrap();
        let journal = Journal::new(root.path());
        fs::create_dir_all(journal.folder()).unwrap();
        fs::write(journal.path_of(JobId::new(2)), b"").unwrap();
        fs::write(
            journal.path_of(JobId::new(3)),
            concat!(r#"{"journal":1,"job":3,"kind":"copy","steps":1}"#, "\n"),
        )
        .unwrap();
        let own = journal.claim_next_id(JobId::new(1)).unwrap();
        assert_eq!(own, JobId::new(4));
        let now = SystemTime::now();
        journal.prune_empty(now);
        assert!(
            journal.path_of(JobId::new(2)).exists(),
            "younger than a day"
        );
        journal.prune_empty(now + KEEP_EMPTY + Duration::from_secs(60));
        assert!(!journal.path_of(JobId::new(2)).exists(), "removed");
        assert!(journal.path_of(JobId::new(3)).exists(), "has a header");
        assert!(journal.path_of(own).exists(), "this process's claim");
    }

    /// At the highest id there is no free name, and the words say so,
    /// not that 10,000 were taken.
    #[test]
    fn no_free_id_at_the_top_is_said_plainly() {
        let root = tempfile::tempdir().unwrap();
        let journal = Journal::new(root.path());
        fs::create_dir_all(journal.folder()).unwrap();
        fs::write(journal.path_of(JobId::new(u64::MAX)), b"").unwrap();
        let error = journal.claim_next_id(JobId::new(1)).unwrap_err();
        assert_eq!(error.to_string(), "No free journal id.");
    }
}
