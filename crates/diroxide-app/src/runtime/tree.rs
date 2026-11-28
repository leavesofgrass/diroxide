//! The runtime half of the folder tree (alpha 6, lane TA): one level read
//! at a time on a worker, through the place's provider, cancelled when
//! the focus leaves it, answered as [`crate::tree::TreeNote`].
//!
//! Reserved by the contract step (lane P6): `Request::Tree` reaches
//! [`Runtime::tree_request`]; lane TA fills it as [`TreeAsk`] gains
//! variants.

use super::Runtime;
use crate::tree::TreeAsk;

impl Runtime {
    /// Carries out one ask of lane TA.
    pub(super) fn tree_request(&mut self, ask: TreeAsk) {
        match ask {}
    }
}
