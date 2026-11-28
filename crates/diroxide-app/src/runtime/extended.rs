//! The runtime half of the extended-attribute editor (alpha 6, lane XA):
//! the items read and the edits run as jobs on a worker, answered as
//! [`crate::extended_ui::ExtendedNote`].
//!
//! Reserved by the contract step (lane P6): `Request::Extended` reaches
//! [`Runtime::extended_request`]; lane XA fills it as [`ExtendedAsk`]
//! gains variants.

use super::Runtime;
use crate::extended_ui::ExtendedAsk;

impl Runtime {
    /// Carries out one ask of lane XA.
    pub(super) fn extended_request(&mut self, ask: ExtendedAsk) {
        match ask {}
    }
}
