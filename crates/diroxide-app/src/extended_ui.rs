//! The extended-attribute editor, its types in the app (alpha 6, lane XA):
//! the list of a file's extended items ("Streams of f1.txt: 2, 1 by the
//! system" on Windows, "Extended attributes of f1.txt: 3" elsewhere), Add,
//! Edit value and Remove, each one job (`JobKind::EditExtended`) with one
//! undo, over the file system crate's extended items and the engine's
//! plan of extended steps.
//!
//! Reserved by the contract step (lane P6): [`ExtendedAsk`] travels as
//! [`Request::Extended`](crate::Request::Extended) to the runtime, which
//! answers in `runtime/extended.rs`, and [`ExtendedNote`] comes back as
//! [`AppEvent::Extended`](crate::AppEvent::Extended), handled in
//! `app/extended.rs`. Both are empty until lane XA adds its variants here.

/// What the app asks the runtime for extended items. Lane XA adds the
/// variants.
#[derive(Clone, Debug, PartialEq)]
pub enum ExtendedAsk {}

/// What the runtime answers an [`ExtendedAsk`]. Lane XA adds the variants.
#[derive(Debug)]
pub enum ExtendedNote {}
