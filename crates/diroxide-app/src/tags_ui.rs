//! Tag editing and labels as text, their types in the app (alpha 6, lane
//! GA): an audio file's tag form ("Tags of song.mp3: 5, ID3 version 2"),
//! the write plan of changed fields, one job (`JobKind::EditTags`) with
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
}
