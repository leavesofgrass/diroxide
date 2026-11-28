//! The hash cache of the duplicate search (alpha 6, lane XL): a file's
//! size, modified time and identity to its full hash, in the state folder,
//! bounded, dropped whole when its version changes, and off by the setting
//! `duplicates.hash_cache`. It holds paths, so the privacy page names it.
//!
//! Reserved by the contract step (lane P6, ruling R6): [`HashCache`] and
//! its `mod` line, so lane XL adds no line to `dups/mod.rs`. Until lane XL
//! fills it, [`HashCache::open`] says it is not built.
//!
//! Ruling R12: the cache serves only the search. Linking and deleting
//! duplicates ([`super::link_plan`], [`super::delete_plan`]) never read
//! it.

use std::path::{Path, PathBuf};

use crate::error::OpsError;

/// The hash cache in a state folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HashCache {
    /// The cache's file.
    file: PathBuf,
}

impl HashCache {
    /// The cache of a state folder.
    pub fn open(state_folder: &Path) -> Result<Self, OpsError> {
        let _ = state_folder;
        Err(OpsError::NotBuilt("hash cache".to_owned()))
    }

    /// The cache's file.
    pub fn file(&self) -> &Path {
        &self.file
    }
}
