//! Acting on duplicates (alpha 6, lane XL): replace the marked copies with
//! links to the copies kept, or delete them for good behind the owner's
//! typed count. The trash stays the default action, through the engine's
//! ordinary trash plan.
//!
//! Reserved by the contract step (lane P6): [`link_plan`] and
//! [`delete_plan`] return the engine's own [`OpsError::NotBuilt`] until
//! lane XL fills them, and [`ActPlan`] is what both give back.
//!
//! Ruling R12 binds lane XL here: both plans read the kept and the marked
//! copy byte for byte immediately before they link or delete, and never
//! read the hash cache ([`super::HashCache`]), which serves only the
//! search.
//!
//! Ruling R15 sets the order of a link in place: the link is made first,
//! under a temporary name beside the marked copy; the bytes are compared
//! (R12); only then does the link take the marked copy's place, and the
//! marked copy goes to the trash. A refused link leaves both files whole
//! and nothing in the trash. One job (`JobKind::Deduplicate`), one undo.

use diroxide_core::JobRequest;
use diroxide_core::access::LinkKind;

use super::{DupEnv, DupResult, LeftOut, Selection};
use crate::engine::{Engine, JobControl};
use crate::error::OpsError;
use crate::plan::Plan;

/// A plan to act on duplicates, with what it left out before the run.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ActPlan {
    /// The engine's plan.
    pub plan: Plan,
    /// The marked copies left out, each in words: "Not linked, other
    /// volume: 2 copies" (34).
    pub left_out: Vec<LeftOut>,
}

/// Plans links in place of the marked copies: for each, a link of `kind`
/// (hard or symbolic) to the kept copy under a temporary name beside the
/// marked one, the bytes of both compared, and only then the link put in
/// the marked copy's place, the marked copy to the trash (ruling R15).
pub fn link_plan(
    engine: &Engine,
    request: &JobRequest,
    result: &DupResult,
    selection: &Selection,
    kind: LinkKind,
    control: &JobControl,
    env: &DupEnv<'_>,
) -> Result<ActPlan, OpsError> {
    let _ = (engine, request, result, selection, kind, control, env);
    Err(OpsError::NotBuilt("deduplicate".to_owned()))
}

/// Plans a delete for good of the marked copies after the same reread.
/// `typed` is the count the owner typed, which must equal the copies the
/// plan deletes, or nothing is planned.
pub fn delete_plan(
    engine: &Engine,
    request: &JobRequest,
    result: &DupResult,
    selection: &Selection,
    typed: u64,
    control: &JobControl,
    env: &DupEnv<'_>,
) -> Result<ActPlan, OpsError> {
    let _ = (engine, request, result, selection, typed, control, env);
    Err(OpsError::NotBuilt("deduplicate".to_owned()))
}
