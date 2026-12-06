//! Tag editing and labels as text, their types in the app (alpha 6, lane
//! GA): an audio file's tag form ("Tags of song.mp3: 5 filled, ID3
//! version 2"), the write plan of changed fields, one job
//! (`JobKind::EditTags`) with
//! one undo, the old files to the trash; and Edit labels as text, one line
//! a file in the keyed editor buffer. Over the metadata crate's
//! `diroxide_meta::tags` (lane RT).
//!
//! Reserved by the contract step (lane P6): [`TagsAsk`] travels as
//! [`Request::Tags`](crate::Request::Tags) to the runtime, which answers
//! in `runtime/tags.rs`, and [`TagsNote`] comes back as
//! [`AppEvent::Tags`](crate::AppEvent::Tags), handled in `app/tags.rs`.
//!
//! The safety order is ruling R16's and R34's: nothing is staged before
//! the owner's Yes; every file is staged (a copy written, read back and
//! compared) off the input thread; only when every file is staged are the
//! swaps joined into one engine plan, one job, one undo. A refusal or a
//! cancel swaps nothing, and the copies already staged go to the trash as
//! one plan, or stay, each named, where there is no trash.

use std::collections::HashMap;

use diroxide_core::{JobId, Place};
use diroxide_meta::tags::{TagField, TagSwap, Tags};

/// The name of a labels-as-text buffer in the state folder:
/// `labels-12.txt`.
pub fn labels_buffer_name(id: u64) -> String {
    format!("labels-{id}.txt")
}

/// Whether a file name is one of the labels-as-text buffers this lane
/// writes: `labels-NUMBER.txt`.
pub fn is_labels_buffer_name(name: &str) -> bool {
    name.strip_prefix("labels-")
        .and_then(|rest| rest.strip_suffix(".txt"))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// One file's changed fields, as the stage asks them written.
pub type TagChanges = Vec<(TagField, Option<String>)>;

/// What the app asks the runtime for tags or labels as text.
#[derive(Clone, Debug, PartialEq)]
pub enum TagsAsk {
    /// Read the files' tags for the form, and what an interrupted tag
    /// write left beside each (ruling R36), as the job `job`.
    Read {
        /// The reading job, for Cancel.
        job: JobId,
        /// The form the answer is for.
        form: u64,
        /// The files, local places.
        places: Vec<Place>,
    },
    /// Stage every file's changes into a checked copy beside it (ruling
    /// R16), as the job `job`, then plan the swaps as the job `swap_job`.
    Stage {
        /// The staging job, for Cancel.
        job: JobId,
        /// The swap's job, whose plan the answer carries.
        swap_job: JobId,
        /// Each file and its changed fields.
        files: Vec<(Place, TagChanges)>,
        /// Whether a place's trash may be used: false keeps every old
        /// file beside its new one (the tests' switch; the owner's trash
        /// is never touched by a test).
        trash_allowed: bool,
    },
    /// Write a labels-as-text buffer into the state folder.
    WriteLabelsBuffer {
        /// The buffer's number.
        id: u64,
        /// Its text.
        text: String,
    },
    /// Read a labels-as-text buffer back.
    ReadLabelsBuffer {
        /// The buffer's number.
        id: u64,
        /// Its place.
        place: Place,
    },
    /// Remove a labels-as-text buffer this lane wrote, once read.
    DropLabelsBuffer {
        /// Its place.
        place: Place,
    },
}

/// One file's tags as read for the form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TagsRead {
    /// The file.
    pub place: Place,
    /// Its tags, or the refusal in words, the file's name first.
    pub result: Result<Tags, String>,
    /// The names an interrupted tag write left beside it, each as its
    /// line: "song.mp3.diro-old-1: left by a tag write".
    pub leftovers: Vec<String>,
    /// How many names (hard links) the file has; `None` when the count
    /// cannot be read, said before the write's question.
    pub hard_links: Option<u64>,
    /// How many streams it carries that the tag write's copy would not
    /// keep: not the file's own data, not the system's; none off Windows.
    pub streams: usize,
}

/// What the runtime answers a [`TagsAsk`].
#[derive(Debug)]
pub enum TagsNote {
    /// The files read for a form.
    Read {
        /// The reading job.
        job: JobId,
        /// The form.
        form: u64,
        /// Each file, in the order asked.
        files: Vec<TagsRead>,
        /// Whether Cancel stopped the reading.
        cancelled: bool,
    },
    /// Every file staged and its swap planned, or why not.
    Staged {
        /// The staging job.
        job: JobId,
        /// The swap's job.
        swap_job: JobId,
        /// Each file's swap, in the order asked, when every file staged.
        swaps: Vec<TagSwap>,
        /// Each refusal, the file's name first.
        refused: Vec<String>,
        /// The copies staged in this run that are still there, when
        /// nothing is swapped.
        copies: Vec<Place>,
        /// Whether the copies' place has a trash to take them.
        trash: bool,
        /// Whether Cancel stopped the staging.
        cancelled: bool,
    },
    /// A labels buffer written, or why not.
    LabelsBufferWritten {
        /// The buffer's number.
        id: u64,
        /// Its place, or the cause in words.
        result: Result<Place, String>,
    },
    /// A labels buffer read back, or why not.
    LabelsBufferRead {
        /// The buffer's number.
        id: u64,
        /// Its text, or the cause in words.
        result: Result<String, String>,
    },
}

/// A tag write the engine runs: its swaps, kept for the session's Undo
/// (ruling R33), and its counts for the result line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TagWrite {
    /// Each file's swap, in the order run.
    pub(crate) swaps: Vec<TagSwap>,
    /// How many tag values were written.
    pub(crate) tags: usize,
    /// Whether the job has ended.
    pub(crate) ended: bool,
}

/// A staging job's counts, until its answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TagStaging {
    /// How many tag values will be written.
    pub(crate) tags: usize,
    /// How many files.
    pub(crate) files: usize,
}

/// What the app holds for tags across its dialogs (ruling R37): the jobs
/// of this lane by number, and each write's swaps for Undo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct TagsState {
    /// The reading jobs, by job.
    pub(crate) reads: HashMap<JobId, u64>,
    /// The staging jobs, by job.
    pub(crate) staging: HashMap<JobId, TagStaging>,
    /// The swap jobs and their swaps, by job: kept for the session.
    pub(crate) writes: HashMap<JobId, TagWrite>,
    /// The undo jobs of a held swap, by job, with the swaps undone.
    pub(crate) undoing: HashMap<JobId, Vec<TagSwap>>,
    /// The engine's undo jobs of a tag write this session does not hold
    /// (after a restart), by job, with the newer copies' names it leaves.
    pub(crate) engine_undos: HashMap<JobId, Vec<String>>,
    /// The copies' trash jobs after a refusal, by job.
    pub(crate) cleanups: HashMap<JobId, usize>,
    /// Off in tests only: every old file and staged copy then stays
    /// beside its file, so no test touches a real trash.
    pub(crate) no_trash: bool,
    /// The labels-as-text buffers not yet read back, by number: Edit
    /// labels as text on the same files opens the same buffer again, so
    /// the owner's edits are kept.
    pub(crate) labels: HashMap<u64, LabelsBuffer>,
}

/// One labels-as-text buffer: the files written in it, one a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LabelsBuffer {
    /// The buffer's number.
    pub(crate) id: u64,
    /// The panel it started from.
    pub(crate) side: diroxide_core::Side,
    /// Each file written, with its name as written.
    pub(crate) files: Vec<(Place, String)>,
    /// The buffer's place, once written.
    pub(crate) place: Option<Place>,
}

/// The buffer's text: one line a file, the file's name first, then its
/// labels split by commas: "report.pdf: Work, Urgent".
pub fn labels_text(files: &[(String, Vec<String>)]) -> String {
    let mut text = String::new();
    for (name, labels) in files {
        text.push_str(name);
        text.push(':');
        if !labels.is_empty() {
            text.push(' ');
            text.push_str(&labels.join(", "));
        }
        text.push('\n');
    }
    text
}

/// Reads a buffer back against the names written: each line's file is
/// the longest name written that the line starts with, followed by a
/// colon (never guessed from a colon alone), its labels split on commas.
/// Every file must be read exactly once, or the whole text is refused
/// with the line that is wrong. Gives each file's labels in the names'
/// order.
pub fn read_labels_text(names: &[String], text: &str) -> Result<Vec<Vec<String>>, String> {
    let mut read: Vec<Option<Vec<String>>> = vec![None; names.len()];
    for (at, line) in text.lines().enumerate() {
        let number = at + 1;
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let found = names
            .iter()
            .enumerate()
            .filter(|(_, name)| {
                line.strip_prefix(name.as_str())
                    .is_some_and(|rest| rest.starts_with(':'))
            })
            .max_by_key(|(_, name)| name.len());
        let Some((index, name)) = found else {
            return Err(format!("Line {number}: not one of the files"));
        };
        if read[index].is_some() {
            return Err(format!(
                "Line {number}: {} is there twice",
                diroxide_core::names::display_name(name)
            ));
        }
        let rest = &line[name.len() + 1..];
        let mut labels: Vec<String> = Vec::new();
        for part in rest.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            let label =
                crate::labels::check_name(part).map_err(|why| format!("Line {number}: {why}"))?;
            if !labels.iter().any(|l| l.eq_ignore_ascii_case(&label)) {
                labels.push(label);
            }
        }
        read[index] = Some(labels);
    }
    let mut all = Vec::with_capacity(names.len());
    for (name, labels) in names.iter().zip(read) {
        match labels {
            Some(labels) => all.push(labels),
            None => {
                return Err(format!(
                    "{} has no line",
                    diroxide_core::names::display_name(name)
                ));
            }
        }
    }
    Ok(all)
}
