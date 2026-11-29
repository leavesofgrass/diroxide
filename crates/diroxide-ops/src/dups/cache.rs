//! The hash cache of the duplicate search (alpha 6, lane XL's commit 35;
//! rulings R12 and R21): a file's place, size, modified time and identity
//! to its full hash, in the state folder, bounded, dropped whole when its
//! version changes, and off by the setting `duplicates.hash_cache` (the
//! caller then gives no cache). It holds paths, so the privacy page names
//! it.
//!
//! Two rules keep a stale entry from ever grouping two different files
//! (R21):
//!
//! - A hit needs all four equal: the place, the size, the modified time
//!   and the identity (volume and file number), and the same hash. A file
//!   with no identity or no modified time (FAT, exFAT, many network
//!   places) is never stored and never served: it is hashed every time.
//! - An entry is not stored when the file's modified time is within
//!   [`HashCache::SETTLE`] of the moment it was hashed, since a change
//!   right after could keep the same time on a coarse clock. Such a file
//!   is hashed again next time.
//!
//! Ruling R12: the cache serves only the search's full hash. The quick
//! check, the byte compare, the check before the trash
//! ([`super::recheck_selection`]) and the act ([`super::link_plan`],
//! [`super::delete_plan`]) never read it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use diroxide_core::{Place, Timestamp};
use diroxide_vfs::VfsError;
use serde::{Deserialize, Serialize};

use crate::error::OpsError;

/// A file's facts for the cache: its size, its modified time and its
/// identity (volume, file number), when known.
pub type FileFacts = (u64, Option<Timestamp>, Option<(u64, u64)>);

/// The cache file's name in the state folder.
const FILE_NAME: &str = "duplicates-hash-cache.json";

/// The cache file's version: a file of another version is dropped whole.
const VERSION: u32 = 1;

/// One file's hash, as kept.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Cached {
    size: u64,
    modified: Timestamp,
    volume: u64,
    inode: u64,
    hasher: String,
    digest: Vec<u8>,
    /// The order it was put in, for the bound: the oldest go first.
    order: u64,
}

/// The cache file.
#[derive(Serialize, Deserialize)]
struct Stored {
    version: u32,
    entries: Vec<(String, Cached)>,
}

/// The hash cache in a state folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HashCache {
    /// The cache's file.
    file: PathBuf,
    entries: HashMap<String, Cached>,
    next: u64,
    most: usize,
}

impl HashCache {
    /// The most files the cache keeps; past it, the oldest half goes.
    pub const MOST: usize = 200_000;

    /// How close to its hashing moment a file's modified time may be and
    /// still be stored: 2 seconds, FAT's own step.
    pub const SETTLE: Duration = Duration::from_secs(2);

    /// The cache of a state folder, read from its file. A missing file is
    /// an empty cache; a file of another version, or one that cannot be
    /// read as a cache, is dropped whole (it is written over at the next
    /// [`HashCache::save`]). Reading a file that is there but cannot be
    /// opened is the one error.
    pub fn open(state_folder: &Path) -> Result<Self, OpsError> {
        let file = state_folder.join(FILE_NAME);
        let mut cache = Self {
            file,
            entries: HashMap::new(),
            next: 0,
            most: Self::MOST,
        };
        let text = match std::fs::read(&cache.file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(cache),
            Err(error) => return Err(OpsError::Vfs(VfsError::from(error))),
        };
        if let Ok(stored) = serde_json::from_slice::<Stored>(&text)
            && stored.version == VERSION
        {
            for (place, cached) in stored.entries {
                cache.next = cache.next.max(cached.order + 1);
                cache.entries.insert(place, cached);
            }
        }
        Ok(cache)
    }

    /// The cache's file.
    pub fn file(&self) -> &Path {
        &self.file
    }

    /// How many files the cache holds.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether the cache holds nothing.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The same cache with a smaller bound, for tests and small machines.
    pub fn with_most(mut self, most: usize) -> Self {
        self.most = most.max(2);
        self
    }

    /// The full hash kept for this file under `hasher`, when the place,
    /// the size, the modified time and the identity all match; `None`
    /// otherwise, and always for a file with no identity or no time.
    pub fn get(&self, place: &Place, facts: FileFacts, hasher: &str) -> Option<Vec<u8>> {
        let (size, Some(modified), Some((volume, inode))) = facts else {
            return None;
        };
        let cached = self.entries.get(&place.to_string())?;
        (cached.size == size
            && cached.modified == modified
            && cached.volume == volume
            && cached.inode == inode
            && cached.hasher == hasher)
            .then(|| cached.digest.clone())
    }

    /// Keeps a file's full hash, hashed at `hashed_at`. Not kept, and
    /// `false`: a file with no identity or no time, or one whose modified
    /// time is within [`HashCache::SETTLE`] of `hashed_at` (or after it).
    pub fn put(
        &mut self,
        place: &Place,
        facts: FileFacts,
        hasher: &str,
        digest: &[u8],
        hashed_at: Timestamp,
    ) -> bool {
        let key = place.to_string();
        let (size, Some(modified), Some((volume, inode))) = facts else {
            self.entries.remove(&key);
            return false;
        };
        let settle = i64::try_from(Self::SETTLE.as_secs()).unwrap_or(i64::MAX);
        let settled = modified.plus_seconds(settle) <= hashed_at;
        if !settled {
            self.entries.remove(&key);
            return false;
        }
        if self.entries.len() >= self.most && !self.entries.contains_key(&key) {
            self.drop_oldest_half();
        }
        let order = self.next;
        self.next += 1;
        self.entries.insert(
            key,
            Cached {
                size,
                modified,
                volume,
                inode,
                hasher: hasher.to_owned(),
                digest: digest.to_vec(),
                order,
            },
        );
        true
    }

    fn drop_oldest_half(&mut self) {
        let mut orders: Vec<u64> = self.entries.values().map(|c| c.order).collect();
        orders.sort_unstable();
        let keep_from = orders.get(orders.len() / 2).copied().unwrap_or(0);
        self.entries.retain(|_, cached| cached.order >= keep_from);
    }

    /// Writes the cache to its file, whole: to a temporary file beside
    /// it, then renamed over it, so a cut-off write leaves the old file.
    /// The state folder is made when it is not there.
    pub fn save(&self) -> Result<(), OpsError> {
        let io = |error: std::io::Error| OpsError::Vfs(VfsError::from(error));
        if let Some(folder) = self.file.parent() {
            std::fs::create_dir_all(folder).map_err(io)?;
        }
        let mut entries: Vec<(String, Cached)> = self
            .entries
            .iter()
            .map(|(place, cached)| (place.clone(), cached.clone()))
            .collect();
        entries.sort_by_key(|(_, cached)| cached.order);
        let stored = Stored {
            version: VERSION,
            entries,
        };
        let text = serde_json::to_vec(&stored).map_err(|e| io(std::io::Error::other(e)))?;
        let staged = self.file.with_extension("json.part");
        std::fs::write(&staged, text).map_err(io)?;
        std::fs::rename(&staged, &self.file).map_err(io)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::p;

    fn at(secs: i64) -> Timestamp {
        Timestamp::from_unix(secs, 0)
    }

    fn facts(modified: i64) -> FileFacts {
        (10, Some(at(modified)), Some((7, 42)))
    }

    #[test]
    fn a_hit_needs_place_size_time_identity_and_hash_all_equal() {
        let folder = tempfile::tempdir().unwrap();
        let mut cache = HashCache::open(folder.path()).unwrap();
        assert!(cache.is_empty());
        let place = p("/a/report.pdf");
        assert!(cache.put(&place, facts(1_000), "BLAKE3", b"digest", at(5_000)));
        assert_eq!(
            cache.get(&place, facts(1_000), "BLAKE3"),
            Some(b"digest".to_vec())
        );
        // Any one fact different is a miss.
        assert_eq!(cache.get(&p("/a/other.pdf"), facts(1_000), "BLAKE3"), None);
        assert_eq!(
            cache.get(&place, (11, Some(at(1_000)), Some((7, 42))), "BLAKE3"),
            None
        );
        assert_eq!(cache.get(&place, facts(1_001), "BLAKE3"), None);
        assert_eq!(
            cache.get(&place, (10, Some(at(1_000)), Some((7, 43))), "BLAKE3"),
            None
        );
        assert_eq!(
            cache.get(&place, (10, Some(at(1_000)), Some((8, 42))), "BLAKE3"),
            None
        );
        assert_eq!(cache.get(&place, facts(1_000), "SHA-256"), None);
    }

    #[test]
    fn a_file_with_no_identity_or_no_time_is_never_stored_nor_served() {
        let folder = tempfile::tempdir().unwrap();
        let mut cache = HashCache::open(folder.path()).unwrap();
        let place = p("/stick/photo.jpg");
        let no_identity = (10, Some(at(1_000)), None);
        let no_time = (10, None, Some((7, 42)));
        let mut stored = 0;
        for facts in [no_identity, no_time] {
            stored += usize::from(cache.put(&place, facts, "BLAKE3", b"d", at(5_000)));
            assert_eq!(cache.get(&place, facts, "BLAKE3"), None);
        }
        assert_eq!(stored, 0);
        assert!(cache.is_empty());
    }

    #[test]
    fn a_file_changed_within_two_seconds_of_its_hash_is_not_stored() {
        let folder = tempfile::tempdir().unwrap();
        let mut cache = HashCache::open(folder.path()).unwrap();
        let place = p("/a/busy.log");
        // Hashed at 1,001: changed 1 second before, not settled.
        let mut stored = 0;
        for (modified, hashed) in [(1_000, 1_001), (1_000, 1_000), (1_005, 1_000)] {
            stored += usize::from(cache.put(&place, facts(modified), "BLAKE3", b"d", at(hashed)));
        }
        assert_eq!(stored, 0, "too fresh, or a time ahead of the hash");
        assert_eq!(cache.get(&place, facts(1_000), "BLAKE3"), None);
        // Exactly two seconds settles it.
        assert!(cache.put(&place, facts(1_000), "BLAKE3", b"d", at(1_002)));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn the_cache_is_saved_whole_and_another_version_is_dropped() {
        let folder = tempfile::tempdir().unwrap();
        let mut cache = HashCache::open(folder.path()).unwrap();
        cache.put(&p("/a/x"), facts(1_000), "BLAKE3", b"one", at(9_000));
        cache.put(&p("/a/y"), facts(1_000), "BLAKE3", b"two", at(9_000));
        cache.save().unwrap();
        assert_eq!(
            cache.file().file_name().and_then(|n| n.to_str()),
            Some("duplicates-hash-cache.json")
        );
        let again = HashCache::open(folder.path()).unwrap();
        assert_eq!(again.len(), 2);
        assert_eq!(
            again.get(&p("/a/y"), facts(1_000), "BLAKE3"),
            Some(b"two".to_vec())
        );
        std::fs::write(cache.file(), br#"{"version":99,"entries":[]}"#).unwrap();
        assert!(HashCache::open(folder.path()).unwrap().is_empty());
        std::fs::write(cache.file(), b"not a cache").unwrap();
        assert!(HashCache::open(folder.path()).unwrap().is_empty());
    }

    /// SHA-256 that counts the bytes it hashes.
    #[derive(Default)]
    struct Counting(std::sync::atomic::AtomicU64);

    impl super::super::ContentHasher for Counting {
        fn name(&self) -> &'static str {
            "SHA-256"
        }

        fn hash(
            &self,
            reader: &mut dyn std::io::Read,
            cancel: &diroxide_vfs::CancelToken,
            on_step: &mut dyn FnMut(u64),
        ) -> Result<Vec<u8>, VfsError> {
            let mut all = Vec::new();
            reader.read_to_end(&mut all)?;
            self.0
                .fetch_add(all.len() as u64, std::sync::atomic::Ordering::SeqCst);
            super::super::Sha256Hasher.hash(&mut all.as_slice(), cancel, on_step)
        }
    }

    #[test]
    fn the_search_reads_a_file_whole_once_and_then_from_the_cache() {
        use super::super::{DupEnv, DupOptions, QuietSink, find_duplicates};
        use crate::engine::JobControl;
        use crate::fake::FakeProvider;
        use crate::pace::FakePacer;
        use std::sync::atomic::Ordering;
        let fake = FakeProvider::new();
        // Changed long before it is hashed: settled.
        fake.switches_mut().now = Some(at(1_000));
        let body = vec![7u8; 100];
        for name in ["/d/a.bin", "/d/b.bin", "/d/c.bin"] {
            fake.add_file(&p(name), &body);
        }
        let mut registry = diroxide_vfs::Registry::new();
        registry.set_local(std::sync::Arc::new(fake.clone()));
        let folder = tempfile::tempdir().unwrap();
        let cache = std::sync::Mutex::new(HashCache::open(folder.path()).unwrap());
        let options = DupOptions {
            partial_block: 1,
            ..DupOptions::default()
        };
        let pacer = FakePacer::new();
        let search = |hasher: &Counting| {
            let env = DupEnv {
                registry: &registry,
                sink: &QuietSink,
                hasher,
                pacer: &pacer,
                cache: Some(&cache),
            };
            find_duplicates(&[p("/d")], &options, &JobControl::new(), &env).unwrap()
        };
        // The quick check hashes 2 bytes and the size (8) of each file.
        let first = Counting::default();
        let found = search(&first);
        assert_eq!(found.groups.len(), 1);
        assert_eq!(found.groups[0].files.len(), 3);
        assert_eq!(first.0.load(Ordering::SeqCst), 3 * (10 + 100));
        assert_eq!(cache.lock().unwrap().len(), 3);
        let second = Counting::default();
        let again = search(&second);
        assert_eq!(again.groups, found.groups);
        assert_eq!(
            second.0.load(Ordering::SeqCst),
            3 * 10,
            "no file read whole"
        );
        // A file put back under its name is another file: read whole.
        fake.add_file(&p("/d/b.bin"), &body);
        let third = Counting::default();
        search(&third);
        assert_eq!(third.0.load(Ordering::SeqCst), 3 * 10 + 100);
    }

    #[test]
    fn the_cache_is_bounded_and_the_oldest_go_first() {
        let folder = tempfile::tempdir().unwrap();
        let mut cache = HashCache::open(folder.path()).unwrap().with_most(4);
        for n in 0..4 {
            cache.put(
                &p(&format!("/a/{n}")),
                facts(1_000),
                "BLAKE3",
                b"d",
                at(9_000),
            );
        }
        assert_eq!(cache.len(), 4);
        cache.put(&p("/a/new"), facts(1_000), "BLAKE3", b"d", at(9_000));
        assert!(cache.len() <= 4, "{}", cache.len());
        assert_eq!(cache.get(&p("/a/0"), facts(1_000), "BLAKE3"), None);
        assert!(cache.get(&p("/a/new"), facts(1_000), "BLAKE3").is_some());
    }
}
