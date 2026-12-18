//! The core model of diroxide.
//!
//! Every other crate speaks in these types: where things are ([`Place`]),
//! what is there ([`Entry`]), how a list reads aloud ([`ListModel`]), what
//! the user asked for ([`Command`]), what a frontend must do about it
//! ([`Effect`]), what is said ([`Message`]) and what time it is ([`Clock`]).
//!
//! This crate does no I/O; the one thing it reads from the process is
//! the `DIRO_NO_START` switch ([`no_start`]). It is finished in Phase 0
//! and changes only through a contract change request
//! (docs/adr/0002-the-core-model.md).

pub mod access;
pub mod catalog;
pub mod clock;
pub mod command;
pub mod details;
pub mod effect;
pub mod entry;
pub mod error;
pub mod filter;
pub mod format;
pub mod ids;
pub mod job;
pub mod keys;
pub mod list;
pub mod message;
pub mod names;
pub mod no_start;
pub mod pattern;
pub mod place;
pub mod secret;
pub mod sort;

pub use access::{
    AttributeEdit, LinkEdit, LinkForm, LinkKind, ModeChange, Recursion, ValueTextError,
    WindowsChange,
};
pub use clock::{CivilTime, Clock, FixedClock, SystemClock, Timestamp, UtcOffset, Weekday};
pub use command::{ArgValue, Command, CommandId, CommandTextError};
pub use details::{DetailGroup, DetailRow};
pub use effect::{Effect, PluginCall, Redraw};
pub use entry::{Attributes, Entry, EntryKind, Link};
pub use error::{CoreError, Explain, PlaceError};
pub use filter::{Filter, FilterError, FilterOptions};
pub use ids::{DialogId, IdSource, JobId, RequestId, Side, TabId};
pub use job::{
    ConflictAction, ConflictAnswer, ConflictKind, ConflictPolicy, ErrorAction, ErrorPolicy,
    JobKind, JobOrigin, JobRequest, JobState, PartSize,
};
pub use keys::{Key, KeyCode, KeyColumn, Layer, Modifiers};
pub use list::{FrozenSelection, ListModel, ListRow, Move, RowsReplaced};
pub use message::{Importance, Message, MessageKind};
pub use pattern::{CaseRule, Pattern, PatternError};
pub use place::{Place, PlaceKind, Remote};
pub use secret::{Secret, SecretKind, SecretRequest};
pub use sort::{FolderOrder, NameCase, SortDirection, SortKey, SortSpec};
