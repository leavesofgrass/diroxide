//! The folder tree, its types in the app (alpha 6, lane TA): folders
//! only, one level read at a time on a worker through the provider, rows
//! keyed by the folder's place and never its name, each with its level
//! and its state in words ("Documents, level 2, collapsed").
//!
//! Reserved by the contract step (lane P6): [`TreeAsk`] travels as
//! [`Request::Tree`](crate::Request::Tree) to the runtime, which answers
//! in `runtime/tree.rs`, and [`TreeNote`] comes back as
//! [`AppEvent::Tree`](crate::AppEvent::Tree), handled in `app/tree.rs`.
//! Both are empty until lane TA adds its variants here; lane TA keeps the
//! tree's model in this file too. The key layer is `Layer::Tree`; the
//! settings are `tree.show`, `tree.mode`, `tree.roles` and `tree.width`.

/// The folder tree's state in the app, held by `App` from its start
/// (reserved by lane P6, so lane TA adds no field to `app.rs`): whether
/// it is shown, where the focus is, and the rows read so far. Lane TA
/// adds the fields.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct TreeState {}

/// What the app asks the runtime for the folder tree (a level read).
/// Lane TA adds the variants.
#[derive(Clone, Debug, PartialEq)]
pub enum TreeAsk {}

/// What the runtime answers a [`TreeAsk`]. Lane TA adds the variants.
#[derive(Debug)]
pub enum TreeNote {}
