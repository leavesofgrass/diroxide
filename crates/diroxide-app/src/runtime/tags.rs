//! The runtime half of tag editing and labels as text (alpha 6, lane GA):
//! the tags read, the staged copies written and read back, and the write
//! as a job on a worker, answered as [`crate::tags_ui::TagsNote`].
//!
//! Reserved by the contract step (lane P6): `Request::Tags` reaches
//! [`Runtime::tags_request`]; lane GA fills it as [`TagsAsk`] gains
//! variants.

use super::Runtime;
use crate::tags_ui::TagsAsk;

impl Runtime {
    /// Carries out one ask of lane GA.
    pub(super) fn tags_request(&mut self, ask: TagsAsk) {
        match ask {}
    }
}
