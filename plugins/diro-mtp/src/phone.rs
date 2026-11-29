//! The seam between the plugin and the phones: a [`Source`] of devices and
//! the [`Phone`] each opens to.
//!
//! - **The real source is in one file,** `src/real.rs`, the only file that
//!   lists or opens real hardware; only the program's `main` builds it.
//!   Every test gets its phones from the crate's virtual device or from a
//!   fake source of its own.
//! - **A serial number never crosses this seam.** A source gives each
//!   device its model's name and a tag of four hex digits made from a hash
//!   of the serial number inside the source; the serial itself stays
//!   there.
//! - **Every call is blocking** and runs on a thread of its own, under the
//!   plugin's limit on stillness ([`crate::calls`]); it tells its
//!   [`Motion`] whenever bytes or entries move, and looks at it to stop
//!   when the host cancels.
//! - **Errors are kinds, never text.** The crate's own words never leave
//!   [`crate::device`]: an error here is a [`Kind`], said as a plain
//!   sentence of the plugin's own.

use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::lines;

/// A device the source found, before it is opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// The source's own key for it, opaque and never shown.
    pub key: u64,
    /// The model's name: "Pixel 7".
    pub model: String,
    /// Four hex digits from a hash of the serial number; `None` when the
    /// device gives no serial number.
    pub tag: Option<u16>,
}

/// Where devices come from.
pub trait Source: Send + Sync {
    /// The devices plugged in now. Never opens one.
    fn scan(&self) -> Result<Vec<Found>, Kind>;

    /// Opens one found device by its key.
    fn open(&self, key: u64, motion: &Motion) -> Result<Arc<dyn Phone>, Kind>;
}

/// What a phone says it can do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Caps {
    /// It renames objects.
    pub rename: bool,
    /// It reads a byte range of a file.
    pub ranged_read: bool,
    /// It takes new files and folders.
    pub upload: bool,
    /// It deletes objects.
    pub delete: bool,
}

/// One storage of a phone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    /// The phone's id for it.
    pub id: u64,
    /// Its own name: "Internal shared storage".
    pub name: String,
    /// The bytes free.
    pub free: u64,
    /// Its size.
    pub total: u64,
    /// Whether it takes writes.
    pub writable: bool,
    /// Whether it can be taken out (an SD card).
    pub removable: bool,
}

/// One object on a phone: a file or a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Obj {
    /// The phone's handle for it.
    pub handle: u64,
    /// Its name.
    pub name: String,
    /// Whether it is a folder.
    pub folder: bool,
    /// Its size in bytes (0 for a folder).
    pub size: u64,
    /// When it last changed, in seconds since 1970, when the phone says.
    pub modified: Option<i64>,
}

/// A phone, opened.
pub trait Phone: Send + Sync {
    /// The model's name, as the phone itself says it.
    fn model(&self) -> String;

    /// What it can do.
    fn caps(&self) -> Caps;

    /// Its storages.
    fn storages(&self, motion: &Motion) -> Result<Vec<Store>, Kind>;

    /// The objects in a folder (`None`: the storage's root).
    fn list(&self, storage: u64, parent: Option<u64>, motion: &Motion) -> Result<Vec<Obj>, Kind>;

    /// One object by its handle.
    fn object(&self, storage: u64, handle: u64, motion: &Motion) -> Result<Obj, Kind>;

    /// `len` bytes of a file from `offset`.
    fn read_range(
        &self,
        storage: u64,
        handle: u64,
        offset: u64,
        len: u32,
        motion: &Motion,
    ) -> Result<Vec<u8>, Kind>;

    /// The whole file, written to `out`; the number of bytes.
    fn download(
        &self,
        storage: u64,
        handle: u64,
        out: &mut dyn Write,
        motion: &Motion,
    ) -> Result<u64, Kind>;

    /// A new file of `size` bytes from `data`, under `parent`; its handle.
    fn upload(
        &self,
        storage: u64,
        parent: Option<u64>,
        name: &str,
        size: u64,
        data: Box<dyn Read + Send>,
        motion: &Motion,
    ) -> Result<u64, UploadFailure>;

    /// A new folder; its handle.
    fn create_folder(
        &self,
        storage: u64,
        parent: Option<u64>,
        name: &str,
        motion: &Motion,
    ) -> Result<u64, Kind>;

    /// Deletes one object; never a folder's contents.
    fn delete(&self, storage: u64, handle: u64, motion: &Motion) -> Result<(), Kind>;

    /// Gives one object a new name in its own folder.
    fn rename(&self, storage: u64, handle: u64, name: &str, motion: &Motion) -> Result<(), Kind>;
}

/// An upload that did not finish: why, and the partial object the phone
/// may keep (the USB route leaves one; Windows' route never does).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UploadFailure {
    /// Why.
    pub kind: Kind,
    /// The handle of the partial object, when the phone kept one.
    pub partial: Option<u64>,
}

/// What went wrong on a phone, by kind; never the crate's own text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// No such object or storage.
    NotFound,
    /// A handle the phone no longer knows (it re-keyed it).
    Stale,
    /// The phone refused: read only, write protected, or denied.
    Refused,
    /// Another program holds the phone (macOS's camera daemon).
    Exclusive,
    /// The system does not let this account open it (Linux's rule).
    NotAllowed,
    /// The phone cannot do this.
    Unsupported,
    /// The phone said it is busy.
    Busy,
    /// Its storage is full.
    Full,
    /// Cancelled.
    Cancelled,
    /// Unplugged, or it stopped answering.
    Disconnected,
    /// The session ended; the phone opens again.
    Reset,
    /// The crate's own time limit.
    Slow,
    /// No such device.
    NoDevice,
    /// A name longer than 254 UTF-16 units.
    NameTooLong,
    /// A name is already in the folder.
    Exists,
    /// An answer that could not be read.
    BadAnswer,
    /// Anything else on the way to the phone.
    Io,
}

impl Kind {
    /// The plain sentence the owner hears for it.
    pub fn sentence(self) -> &'static str {
        match self {
            Kind::NotFound | Kind::Stale => "Not found on the phone",
            Kind::Refused => lines::REFUSED,
            Kind::Exclusive => lines::EXCLUSIVE,
            Kind::NotAllowed => lines::NOT_ALLOWED,
            Kind::Unsupported => lines::UNSUPPORTED,
            Kind::Busy => lines::PHONE_BUSY,
            Kind::Full => lines::STORAGE_FULL,
            Kind::Cancelled => "Cancelled",
            Kind::Disconnected => lines::LOST_UNPLUGGED,
            Kind::Reset => lines::LOST_SESSION,
            Kind::Slow => lines::SLOW,
            Kind::NoDevice => lines::NO_PHONE,
            Kind::NameTooLong => lines::NAME_TOO_LONG,
            Kind::Exists => "A file of this name is there",
            Kind::BadAnswer => lines::NOT_UNDERSTOOD,
            Kind::Io => lines::UNREACHABLE,
        }
    }

    /// Whether the phone is gone for this session.
    pub fn is_lost(self) -> bool {
        matches!(self, Kind::Disconnected | Kind::Reset)
    }

    /// The kind's name for the debug log.
    pub fn log_name(self) -> &'static str {
        match self {
            Kind::NotFound => "not found",
            Kind::Stale => "stale handle",
            Kind::Refused => "refused",
            Kind::Exclusive => "exclusive access",
            Kind::NotAllowed => "permission denied",
            Kind::Unsupported => "unsupported",
            Kind::Busy => "busy",
            Kind::Full => "storage full",
            Kind::Cancelled => "cancelled",
            Kind::Disconnected => "disconnected",
            Kind::Reset => "session reset",
            Kind::Slow => "timeout",
            Kind::NoDevice => "no device",
            Kind::NameTooLong => "name too long",
            Kind::Exists => "exists",
            Kind::BadAnswer => "invalid data",
            Kind::Io => "io",
        }
    }
}

/// What a phone call tells the plugin while it runs: how much has moved,
/// and whether it should stop. Shared between the call's own thread and
/// the thread that waits for it.
#[derive(Clone, Debug, Default)]
pub struct Motion {
    moved: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
}

impl Motion {
    /// Nothing moved, not cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// `n` more bytes or entries moved.
    pub fn moved(&self, n: u64) {
        self.moved.fetch_add(n.max(1), Ordering::SeqCst);
    }

    /// How much has moved since the call began.
    pub fn count(&self) -> u64 {
        self.moved.load(Ordering::SeqCst)
    }

    /// Whether the host cancelled the request.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    /// Asks the call to stop at its next step.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    /// The flag itself, for the crate's own cancel token.
    pub fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }
}

/// FNV-1a over bytes, its low 16 bits: the tag of a serial number or of a
/// storage's id. Fixed, so a tag is the same after every build (never the
/// standard library's hasher, whose values are not promised to stay).
pub fn tag_of(bytes: &[u8]) -> u16 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        hash ^= u64::from(*b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    (hash & 0xffff) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tag_is_fixed_fnv1a() {
        // FNV-1a of "a" is 0xaf63dc4c8601ec8c.
        assert_eq!(tag_of(b"a"), 0xec8c);
        assert_eq!(tag_of(b""), 0x2325);
        assert_eq!(tag_of(b"made-up-001"), tag_of(b"made-up-001"));
        assert_ne!(tag_of(b"made-up-001"), tag_of(b"made-up-002"));
    }

    #[test]
    fn every_kind_has_a_plain_sentence_inside_forty_cells() {
        for kind in [
            Kind::NotFound,
            Kind::Stale,
            Kind::Refused,
            Kind::Exclusive,
            Kind::NotAllowed,
            Kind::Unsupported,
            Kind::Busy,
            Kind::Full,
            Kind::Cancelled,
            Kind::Disconnected,
            Kind::Reset,
            Kind::Slow,
            Kind::NoDevice,
            Kind::NameTooLong,
            Kind::Exists,
            Kind::BadAnswer,
            Kind::Io,
        ] {
            let line = kind.sentence();
            assert!(lines::cells(line) <= 40, "{line}");
            assert!(line.chars().next().is_some_and(char::is_alphabetic));
        }
        assert_eq!(lines::cells(Kind::NotFound.sentence()), 22);
        assert_eq!(lines::cells(Kind::Exists.sentence()), 28);
    }
}
