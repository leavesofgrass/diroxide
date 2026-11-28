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
//! Both are empty until lane GA adds its variants here.

/// What the app asks the runtime for tags or labels as text. Lane GA adds
/// the variants.
#[derive(Clone, Debug, PartialEq)]
pub enum TagsAsk {}

/// What the runtime answers a [`TagsAsk`]. Lane GA adds the variants.
#[derive(Debug)]
pub enum TagsNote {}
