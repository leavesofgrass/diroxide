//! The plugin's one file in the host's spool folder: a copy of a phone's
//! file for a phone that reads no byte ranges, or an upload's bytes until
//! `write_end` sends them (the lead's rulings 4 and 15).
//!
//! - **A spool exists only in a real folder:** the host's `dirs.spool` as
//!   an absolute path that is a folder now. An empty or a relative value
//!   means there is no spool: a read or an upload that needs one is
//!   refused in words, and nothing is listed or removed anywhere.
//! - **One file at a time.** A new need takes the place of a held copy
//!   that nothing is reading, and that copy is removed; while the held
//!   file is an upload, or is being read or filled, the new need is
//!   refused in words. Nothing waits in silence.
//! - **2 GiB stay free** on the spool's volume ([`KEEP_FREE`]): a copy is
//!   refused before its first byte when its size would cross the line, an
//!   upload at the chunk that would. A volume whose free space cannot be
//!   read gets no copy.
//! - **Removed when done:** an upload's file after its `write_end`, a
//!   copy once nothing has read it for [`SPOOL_IDLE`], when its phone is
//!   lost, and at shutdown. The host's idle stop can end the process
//!   without that, so at its next start the plugin removes its own
//!   leftovers: regular files directly in the spool folder whose names fit
//!   its one pattern exactly (`diro-mtp-NUMBER.spool`), never a folder, a
//!   link, or anything anywhere else.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::lines;

/// How long a copy may sit unread before it is removed.
pub const SPOOL_IDLE: Duration = Duration::from_secs(30);

/// The free space that must stay on the spool's volume: 2 GiB.
pub const KEEP_FREE: u64 = 2 * 1024 * 1024 * 1024;

/// The start of every spool file's name.
pub const PREFIX: &str = "diro-mtp-";

/// The end of every spool file's name.
pub const SUFFIX: &str = ".spool";

/// Reads a volume's free bytes at a path; `None` when it cannot be read.
pub type FreeSpace = Arc<dyn Fn(&Path) -> Option<u64> + Send + Sync>;

/// The free space of the local volume that holds `path`, through the
/// local provider's own `space`.
pub fn local_free(path: &Path) -> Option<u64> {
    use diroxide_vfs::{LocalProvider, OpContext, Provider};
    let place = diroxide_core::Place::parse(&path.display().to_string()).ok()?;
    LocalProvider::new()
        .space(&place, &OpContext::new())
        .ok()?
        .free_to_user
}

/// Whether a file name is one of the plugin's own: `diro-mtp-` then only
/// digits, then `.spool`.
pub fn is_ours(name: &str) -> bool {
    name.strip_prefix(PREFIX)
        .and_then(|rest| rest.strip_suffix(SUFFIX))
        .is_some_and(|n| !n.is_empty() && n.len() <= 20 && n.bytes().all(|b| b.is_ascii_digit()))
}

/// Who a held copy belongs to: a phone's key, a storage and a handle.
pub type CopyKey = (u64, u64, u64);

/// What the slot holds.
enum Held {
    /// A copy of a phone's file.
    Copy {
        key: CopyKey,
        path: PathBuf,
        file: File,
        size: u64,
        ready: bool,
        readers: usize,
        last_used: Instant,
    },
    /// An upload's bytes, by its write id.
    Upload {
        id: String,
        path: PathBuf,
        file: File,
        size: u64,
    },
}

/// The plugin's spool.
pub struct Spool {
    dir: Option<PathBuf>,
    free: FreeSpace,
    idle: Duration,
    held: Mutex<Option<Held>>,
    next: AtomicU64,
}

/// What a read of a copy finds.
pub enum Copy {
    /// The copy is there: read ranges from it.
    Ready,
    /// The slot is the caller's to fill: write the file to this handle,
    /// then call [`Spool::filled`] or [`Spool::unfilled`].
    Fill(File),
}

impl Spool {
    /// The spool in the folder the host named; none unless `text` is an
    /// absolute path that is a folder now.
    pub fn new(text: &str, free: FreeSpace, idle: Duration) -> Self {
        let path = Path::new(text);
        let dir =
            (!text.is_empty() && path.is_absolute() && path.is_dir()).then(|| path.to_path_buf());
        Self {
            dir,
            free,
            idle,
            held: Mutex::new(None),
            next: AtomicU64::new(1),
        }
    }

    /// No spool at all.
    pub fn none() -> Self {
        Self::new("", Arc::new(|_| None), SPOOL_IDLE)
    }

    /// The spool folder, when there is one.
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    /// Removes the plugin's own leftovers from an earlier run, and nothing
    /// else; the number removed.
    pub fn remove_leftovers(&self) -> usize {
        let Some(dir) = &self.dir else {
            return 0;
        };
        let Ok(entries) = fs::read_dir(dir) else {
            return 0;
        };
        let mut removed = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if !is_ours(name) || path.parent() != Some(dir.as_path()) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_file() && fs::remove_file(&path).is_ok() {
                removed += 1;
            }
        }
        removed
    }

    fn new_file(&self) -> Result<(PathBuf, File), &'static str> {
        let dir = self.dir.as_ref().ok_or(lines::NO_SPOOL)?;
        let n =
            u64::from(std::process::id()) * 1_000_000 + self.next.fetch_add(1, Ordering::SeqCst);
        let path = dir.join(format!("{PREFIX}{n}{SUFFIX}"));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|_| lines::NO_SPOOL)?;
        Ok((path, file))
    }

    /// Whether `more` bytes fit with [`KEEP_FREE`] left over.
    fn room_for(&self, more: u64) -> Result<(), &'static str> {
        let dir = self.dir.as_ref().ok_or(lines::NO_SPOOL)?;
        let free = (self.free)(dir).ok_or(lines::SPOOL_FREE_UNKNOWN)?;
        if free.saturating_sub(more) < KEEP_FREE || free < more {
            return Err(lines::SPOOL_ROOM);
        }
        Ok(())
    }

    /// Makes the slot free for a new file, removing an idle copy; refused
    /// while the held file is in use.
    fn free_slot(held: &mut Option<Held>) -> Result<(), &'static str> {
        match held {
            None => Ok(()),
            Some(Held::Copy {
                readers: 0,
                ready: true,
                ..
            }) => {
                remove(held.take());
                Ok(())
            }
            Some(_) => Err(lines::SPOOL_HELD),
        }
    }

    /// A copy of a phone's file of `size` bytes, to read ranges from:
    /// the held one, or the slot to fill. Counted as being read until
    /// [`Spool::done_reading`].
    pub fn copy(&self, key: CopyKey, size: u64) -> Result<Copy, &'static str> {
        if self.dir.is_none() {
            return Err(lines::NO_SPOOL);
        }
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(Held::Copy {
            key: k,
            ready: true,
            readers,
            last_used,
            ..
        }) = held.as_mut()
            && *k == key
        {
            *readers += 1;
            *last_used = Instant::now();
            return Ok(Copy::Ready);
        }
        Self::free_slot(&mut held)?;
        self.room_for(size)?;
        let (path, file) = self.new_file()?;
        let writer = file.try_clone().map_err(|_| lines::NO_SPOOL)?;
        *held = Some(Held::Copy {
            key,
            path,
            file,
            size,
            ready: false,
            readers: 1,
            last_used: Instant::now(),
        });
        Ok(Copy::Fill(writer))
    }

    /// The copy is complete.
    pub fn filled(&self, key: CopyKey) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(Held::Copy { key: k, ready, .. }) = held.as_mut()
            && *k == key
        {
            *ready = true;
        }
    }

    /// The copy could not be made: it is removed.
    pub fn unfilled(&self, key: CopyKey) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(held.as_ref(), Some(Held::Copy { key: k, .. }) if *k == key) {
            remove(held.take());
        }
    }

    /// One range of the held copy.
    pub fn read(
        &self,
        key: CopyKey,
        offset: u64,
        len: usize,
    ) -> Result<(Vec<u8>, bool), &'static str> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(Held::Copy {
            key: k,
            file,
            size,
            last_used,
            ..
        }) = held.as_mut()
        else {
            return Err(lines::SPOOL_HELD);
        };
        if *k != key {
            return Err(lines::SPOOL_HELD);
        }
        *last_used = Instant::now();
        if offset >= *size {
            return Ok((Vec::new(), true));
        }
        let want = usize::try_from((*size - offset).min(len as u64)).unwrap_or(len);
        let mut out = vec![0u8; want];
        file.seek(SeekFrom::Start(offset))
            .and_then(|_| file.read_exact(&mut out))
            .map_err(|_| lines::NOT_UNDERSTOOD)?;
        let eof = offset + want as u64 >= *size;
        Ok((out, eof))
    }

    /// A read of the copy ended.
    pub fn done_reading(&self, key: CopyKey) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(Held::Copy {
            key: k,
            readers,
            last_used,
            ..
        }) = held.as_mut()
            && *k == key
        {
            *readers = readers.saturating_sub(1);
            *last_used = Instant::now();
        }
    }

    /// Starts an upload's file, by its write id.
    pub fn begin_upload(&self, id: &str) -> Result<(), &'static str> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        Self::free_slot(&mut held)?;
        let (path, file) = self.new_file()?;
        *held = Some(Held::Upload {
            id: id.to_owned(),
            path,
            file,
            size: 0,
        });
        Ok(())
    }

    /// Adds a chunk at `offset`, which must be where the file ends; at a
    /// chunk that would cross the free-space line the file is removed.
    pub fn append(&self, id: &str, offset: u64, data: &[u8]) -> Result<(), &'static str> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(Held::Upload {
            id: i, file, size, ..
        }) = held.as_mut()
        else {
            return Err(lines::OUT_OF_ORDER);
        };
        if i != id {
            return Err(lines::OUT_OF_ORDER);
        }
        if offset != *size {
            remove(held.take());
            return Err(lines::OUT_OF_ORDER);
        }
        if let Err(words) = self.room_for(data.len() as u64) {
            remove(held.take());
            return Err(words);
        }
        if file.write_all(data).is_err() {
            remove(held.take());
            return Err(lines::NO_SPOOL);
        }
        *size += data.len() as u64;
        Ok(())
    }

    /// An upload's bytes, to send: a reader from the start, and the size.
    pub fn upload_reader(&self, id: &str) -> Result<(File, u64), &'static str> {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(Held::Upload {
            id: i, file, size, ..
        }) = held.as_mut()
        else {
            return Err(lines::OUT_OF_ORDER);
        };
        if i != id {
            return Err(lines::OUT_OF_ORDER);
        }
        file.flush().map_err(|_| lines::NO_SPOOL)?;
        let mut reader = file.try_clone().map_err(|_| lines::NO_SPOOL)?;
        reader
            .seek(SeekFrom::Start(0))
            .map_err(|_| lines::NO_SPOOL)?;
        Ok((reader, *size))
    }

    /// Whether this write id holds the slot.
    pub fn is_upload(&self, id: &str) -> bool {
        matches!(
            self.held.lock().unwrap_or_else(PoisonError::into_inner).as_ref(),
            Some(Held::Upload { id: i, .. }) if i == id
        )
    }

    /// Ends an upload: its file is removed.
    pub fn end_upload(&self, id: &str) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(held.as_ref(), Some(Held::Upload { id: i, .. }) if i == id) {
            remove(held.take());
        }
    }

    /// Removes a copy nothing has read for the idle time.
    pub fn sweep(&self) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(Held::Copy {
            readers: 0,
            ready: true,
            last_used,
            ..
        }) = held.as_ref()
            && last_used.elapsed() >= self.idle
        {
            remove(held.take());
        }
    }

    /// Removes the copy of a phone that was lost.
    pub fn drop_phone(&self, phone: u64) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        if matches!(held.as_ref(), Some(Held::Copy { key, .. }) if key.0 == phone) {
            remove(held.take());
        }
    }

    /// Removes whatever the spool holds.
    pub fn clear(&self) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        remove(held.take());
    }

    /// Whether the spool holds a file now.
    pub fn holds_a_file(&self) -> bool {
        self.held
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .is_some()
    }

    /// How often the sweeper looks.
    pub fn sweep_every(&self) -> Duration {
        (self.idle / 4).clamp(Duration::from_millis(5), Duration::from_secs(1))
    }
}

/// Removes a held file by the path the plugin made, only when it is one
/// of the plugin's own names.
fn remove(held: Option<Held>) {
    let path = match held {
        Some(Held::Copy { path, file, .. } | Held::Upload { path, file, .. }) => {
            drop(file);
            path
        }
        None => return,
    };
    if path
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(is_ours)
    {
        let _ = fs::remove_file(&path);
    }
}
