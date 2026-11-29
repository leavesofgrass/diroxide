//! Batch rename's types in the app (alpha 5, lane RA): the rules list,
//! the preview, apply and the editor door, over the engine half in
//! `diroxide_ops::rename_rules`.
//!
//! Reserved by the pre-wiring step (lane P5): [`RenameAsk`] travels as
//! [`Request::RenameBatch`](crate::Request::RenameBatch) to the runtime,
//! which answers in `runtime/renaming.rs`, and [`RenameNote`] comes back
//! as [`AppEvent::Renaming`](crate::AppEvent::Renaming), handled in
//! `app/renaming.rs`.
//!
//! Each ask names its batch by a number, which is the job number the
//! batch took when it opened; a note for a batch whose dialogs are
//! closed is dropped. The editor buffer is `rename-NUMBER.txt` in the
//! state folder and the presets are `rename-presets.toml` in the config
//! folder; the last rules used are `rename-last.toml` in the state
//! folder. Every file is written whole, through a temporary file.

use std::sync::Arc;

use diroxide_core::{JobId, Place, UtcOffset};
use diroxide_ops::rename_rules::{
    Choices, FolderFacts, Presets, Recipe, RecipeError, RenamePlan, RenameSource,
};

use crate::request::SharedTools;

/// Each folder's facts, as a batch holds them.
pub type FolderFactsList = Vec<(Place, FolderFacts)>;

/// Everything a rename plan is made from, sent to a worker (lane SF):
/// the plan is never made on the app's thread. The round is the batch's
/// at the moment of the ask; an answer of an older round is dropped.
#[derive(Clone, Debug, PartialEq)]
pub struct RenamePlanAsk {
    /// The batch.
    pub batch: u64,
    /// The batch's round when asked.
    pub round: u64,
    /// The entries, in the panel's order.
    pub sources: Arc<Vec<RenameSource>>,
    /// Each folder's facts; `None` reads them (and the sources) again
    /// first, as the Yes does.
    pub facts: Option<Arc<FolderFactsList>>,
    /// The rules.
    pub recipe: Recipe,
    /// The owner's own names and skips.
    pub choices: Choices,
    /// The offset of the app's clock, for the dates in names.
    pub offset: UtcOffset,
    /// Whether names must be portable.
    pub portable: bool,
    /// The runner the details' readers go through, when the rules name a
    /// `{meta:...}` field.
    pub tools: Option<SharedTools>,
    /// The job of the details read, when the rules name a `{meta:...}`
    /// field: on the Jobs line, and Cancel reaches it.
    pub job: Option<JobId>,
}

/// What came of a plan's ask.
#[derive(Debug)]
pub enum RenamePlanOutcome {
    /// Every detail was read and the plan made: the sources and facts it
    /// was made from (read again, for a Yes), and the plan or the rule
    /// that cannot run.
    Ready {
        /// The sources the plan was made from.
        sources: Arc<Vec<RenameSource>>,
        /// The folders' facts it was made from.
        facts: Arc<FolderFactsList>,
        /// The plan, or the rule that cannot run.
        plan: Arc<Result<RenamePlan, RecipeError>>,
    },
    /// The details read was cancelled: no plan was made at all.
    Cancelled,
    /// The details could not be read: the cause in words.
    Failed(String),
}

/// The presets file's name, in the config folder.
pub const PRESETS_FILE: &str = "rename-presets.toml";

/// The last rules used, in the state folder.
pub const LAST_FILE: &str = "rename-last.toml";

/// The editor buffer's name for a batch: `rename-12.txt`.
pub fn buffer_name(batch: u64) -> String {
    format!("rename-{batch}.txt")
}

/// What the app asks the runtime for a batch rename: reading the
/// folders' facts, the editor buffer, the presets.
#[derive(Clone, Debug, PartialEq)]
pub enum RenameAsk {
    /// The facts of every source's folder, the presets and the last rules
    /// used, as the dialog opens.
    Open {
        /// The batch.
        batch: u64,
        /// The entries to rename.
        sources: Vec<RenameSource>,
    },
    /// A plan made on a worker, the details read first when the rules
    /// name any (lane SF).
    Plan(Box<RenamePlanAsk>),
    /// The sources, their folders and their details read again, at the
    /// owner's yes, and the plan made again against them on the worker.
    Recheck(Box<RenamePlanAsk>),
    /// The editor buffer written, before the editor opens on it.
    WriteBuffer {
        /// The batch, which names the file.
        batch: u64,
        /// The text.
        text: String,
    },
    /// The editor buffer read back, once the owner is done editing.
    ReadBuffer {
        /// The batch.
        batch: u64,
        /// The buffer.
        place: Place,
    },
    /// The editor buffer removed: its names are read, or the batch closed.
    DropBuffer {
        /// The buffer.
        place: Place,
    },
    /// The presets file written whole.
    SavePresets(Presets),
    /// The rules of the batch that ran, kept for the next one.
    SaveLast(Recipe),
}

/// What the runtime answers a [`RenameAsk`].
#[derive(Debug)]
pub enum RenameNote {
    /// The facts, the presets and the last rules used.
    Opened {
        /// The batch.
        batch: u64,
        /// Each folder's facts.
        facts: Vec<(Place, FolderFacts)>,
        /// The presets, or why the file could not be read.
        presets: Result<Presets, String>,
        /// The last rules used, when there are any.
        last: Option<Recipe>,
    },
    /// A plan's ask answered (lane SF).
    Planned {
        /// The batch.
        batch: u64,
        /// The round of the ask.
        round: u64,
        /// The job of the details read, when there was one.
        job: Option<JobId>,
        /// Whether it answers the Yes's read again.
        recheck: bool,
        /// What came of it.
        outcome: RenamePlanOutcome,
    },
    /// How far a details read is.
    DetailsRead {
        /// The batch.
        batch: u64,
        /// The round of the ask.
        round: u64,
        /// Files read so far.
        done: usize,
        /// Files in all.
        total: usize,
    },
    /// The editor buffer is written, or why not.
    BufferWritten {
        /// The batch.
        batch: u64,
        /// The buffer, or the cause in words.
        result: Result<Place, String>,
    },
    /// The editor buffer's text, or why it could not be read.
    BufferRead {
        /// The batch.
        batch: u64,
        /// The text, or the cause in words.
        result: Result<String, String>,
    },
    /// The presets file could not be written: the cause in words.
    PresetsNotSaved(String),
}
