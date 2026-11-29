//! A [`Phone`] over mtp-rs's [`MtpDevice`]: the one wrapper both the real
//! phones and the tests' virtual ones go through, so the tests prove the
//! same code the owner's phone runs (all but the Windows Portable Devices
//! route inside the crate, which has no fake).
//!
//! - Every call drives the crate's future with `block_on` on the thread
//!   the plugin gave it ([`crate::calls`]), and tells its [`Motion`] as
//!   entries and bytes move.
//! - The crate's errors become a [`Kind`] here; their text goes nowhere.
//! - A phone's [`Storage`] values are kept from the first listing of its
//!   storages, so a call by storage id needs no extra round trip.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::ops::ControlFlow;
use std::sync::{Mutex, PoisonError};

use futures::executor::block_on;
use mtp_rs::{
    ByteRange, CancelToken, Error, ListingItem, MtpDevice, NewObjectInfo, ObjectHandle, ObjectInfo,
    Storage, StorageId, StorageType, UtcOffset,
};

use crate::phone::{Caps, Kind, Motion, Obj, Phone, Store, UploadFailure};

/// How much of an upload is read from the spool at a time.
const UPLOAD_PIECE: usize = 256 * 1024;

/// An opened phone.
pub struct MtpPhone {
    device: MtpDevice,
    storages: Mutex<HashMap<u64, Storage>>,
}

impl MtpPhone {
    /// Wraps an opened device.
    pub fn new(device: MtpDevice) -> Self {
        Self {
            device,
            storages: Mutex::new(HashMap::new()),
        }
    }

    /// Runs `f` with the storage of this id, looked up once.
    fn with_storage<R>(
        &self,
        id: u64,
        f: impl FnOnce(&Storage) -> Result<R, Kind>,
    ) -> Result<R, Kind> {
        let mut storages = self.storages.lock().unwrap_or_else(PoisonError::into_inner);
        if let std::collections::hash_map::Entry::Vacant(slot) = storages.entry(id) {
            let storage = block_on(self.device.storage(StorageId(id))).map_err(|e| kind_of(&e))?;
            slot.insert(storage);
        }
        let storage = storages.get(&id).ok_or(Kind::NotFound)?;
        f(storage)
    }
}

/// The kind of a crate error; its text is never kept.
pub fn kind_of(error: &Error) -> Kind {
    match error {
        Error::NotFound => Kind::NotFound,
        Error::StaleHandle => Kind::Stale,
        Error::AccessDenied => Kind::Refused,
        Error::ExclusiveAccess => Kind::Exclusive,
        Error::PermissionDenied => Kind::NotAllowed,
        Error::Unsupported => Kind::Unsupported,
        Error::Busy => Kind::Busy,
        Error::StorageFull => Kind::Full,
        Error::Cancelled => Kind::Cancelled,
        Error::Disconnected => Kind::Disconnected,
        Error::DeviceReset => Kind::Reset,
        Error::Timeout => Kind::Slow,
        Error::NoDevice => Kind::NoDevice,
        Error::NameTooLong { .. } => Kind::NameTooLong,
        Error::AlreadyExists => Kind::Exists,
        Error::InvalidData { .. } => Kind::BadAnswer,
        _ => Kind::Io,
    }
}

fn obj_of(info: &ObjectInfo) -> Obj {
    Obj {
        handle: info.handle.0,
        name: info.filename.clone(),
        folder: info.is_folder(),
        size: if info.is_folder() { 0 } else { info.size },
        modified: info
            .modified
            .and_then(|t| t.to_unix_seconds_with_fallback(UtcOffset::UTC)),
    }
}

impl Phone for MtpPhone {
    fn model(&self) -> String {
        self.device.device_info().model.clone()
    }

    fn caps(&self) -> Caps {
        let caps = self.device.capabilities();
        Caps {
            rename: caps.can_rename,
            ranged_read: caps.supports_partial_download,
            upload: caps.can_upload,
            delete: caps.can_delete,
        }
    }

    fn storages(&self, motion: &Motion) -> Result<Vec<Store>, Kind> {
        let found = block_on(self.device.storages()).map_err(|e| kind_of(&e))?;
        motion.moved(1);
        let mut out = Vec::new();
        let mut kept = self.storages.lock().unwrap_or_else(PoisonError::into_inner);
        kept.clear();
        for storage in found {
            let info = storage.info();
            out.push(Store {
                id: storage.id().0,
                name: info.description.clone(),
                free: info.free_space,
                total: info.total_capacity,
                writable: info.is_writable,
                removable: matches!(
                    info.storage_type,
                    StorageType::RemovableRam | StorageType::RemovableRom
                ),
            });
            kept.insert(storage.id().0, storage);
        }
        Ok(out)
    }

    fn list(&self, storage: u64, parent: Option<u64>, motion: &Motion) -> Result<Vec<Obj>, Kind> {
        self.with_storage(storage, |s| {
            let token = CancelToken::from_arc(motion.flag());
            let mut listing =
                block_on(s.list_objects_stream_with_cancel(parent.map(ObjectHandle), Some(&token)))
                    .map_err(|e| kind_of(&e))?;
            motion.moved(1);
            let mut out = Vec::new();
            while let Some(item) = block_on(listing.next()) {
                match item.map_err(|e| kind_of(&e))? {
                    ListingItem::Object(info) => out.push(obj_of(&info)),
                    // A handle the phone would not describe: left out, as
                    // the crate's own tolerant listing does.
                    ListingItem::Skipped(_) => {}
                }
                motion.moved(1);
            }
            Ok(out)
        })
    }

    fn object(&self, storage: u64, handle: u64, motion: &Motion) -> Result<Obj, Kind> {
        self.with_storage(storage, |s| {
            let info =
                block_on(s.get_object_info(ObjectHandle(handle))).map_err(|e| kind_of(&e))?;
            motion.moved(1);
            Ok(obj_of(&info))
        })
    }

    fn read_range(
        &self,
        storage: u64,
        handle: u64,
        offset: u64,
        len: u32,
        motion: &Motion,
    ) -> Result<Vec<u8>, Kind> {
        self.with_storage(storage, |s| {
            let bytes = block_on(s.read_range(ObjectHandle(handle), offset, len))
                .map_err(|e| kind_of(&e))?;
            motion.moved(bytes.len() as u64);
            Ok(bytes)
        })
    }

    fn download(
        &self,
        storage: u64,
        handle: u64,
        out: &mut dyn Write,
        motion: &Motion,
    ) -> Result<u64, Kind> {
        self.with_storage(storage, |s| {
            let mut download = block_on(s.download(ObjectHandle(handle), ByteRange::Full))
                .map_err(|e| kind_of(&e))?;
            let mut total = 0u64;
            while let Some(chunk) = block_on(download.next_chunk()) {
                let chunk = chunk.map_err(|e| kind_of(&e))?;
                out.write_all(&chunk).map_err(|_| Kind::Io)?;
                total += chunk.len() as u64;
                motion.moved(chunk.len() as u64);
                if motion.is_cancelled() {
                    let _ = block_on(download.cancel(mtp_rs::DEFAULT_CANCEL_TIMEOUT));
                    return Err(Kind::Cancelled);
                }
            }
            Ok(total)
        })
    }

    fn upload(
        &self,
        storage: u64,
        parent: Option<u64>,
        name: &str,
        size: u64,
        mut data: Box<dyn Read + Send>,
        motion: &Motion,
    ) -> Result<u64, UploadFailure> {
        let fail = |kind| UploadFailure {
            kind,
            partial: None,
        };
        self.with_storage(storage, |s| {
            let pieces = std::iter::from_fn(move || {
                let mut piece = vec![0u8; UPLOAD_PIECE];
                match data.read(&mut piece) {
                    Ok(0) => None,
                    Ok(n) => {
                        piece.truncate(n);
                        Some(Ok(piece.into()))
                    }
                    Err(e) => Some(Err(e)),
                }
            });
            let stream = futures::stream::iter(pieces);
            let motion_cb = motion.clone();
            let mut sent = 0u64;
            let progress = move |p: mtp_rs::Progress| {
                if p.bytes_transferred > sent {
                    motion_cb.moved(p.bytes_transferred - sent);
                    sent = p.bytes_transferred;
                }
                if motion_cb.is_cancelled() {
                    ControlFlow::Break(())
                } else {
                    ControlFlow::Continue(())
                }
            };
            let info = NewObjectInfo::file(name, size);
            Ok(block_on(s.upload_with_progress(
                parent.map(ObjectHandle),
                info,
                stream,
                progress,
            )))
        })
        .map_err(fail)?
        .map(|h| h.0)
        .map_err(|e| UploadFailure {
            kind: kind_of(&e.source),
            partial: e.partial.map(|h| h.0),
        })
    }

    fn create_folder(
        &self,
        storage: u64,
        parent: Option<u64>,
        name: &str,
        motion: &Motion,
    ) -> Result<u64, Kind> {
        self.with_storage(storage, |s| {
            let handle = block_on(s.create_folder(parent.map(ObjectHandle), name))
                .map_err(|e| kind_of(&e))?;
            motion.moved(1);
            Ok(handle.0)
        })
    }

    fn delete(&self, storage: u64, handle: u64, motion: &Motion) -> Result<(), Kind> {
        self.with_storage(storage, |s| {
            block_on(s.delete(ObjectHandle(handle))).map_err(|e| kind_of(&e))?;
            motion.moved(1);
            Ok(())
        })
    }

    fn rename(&self, storage: u64, handle: u64, name: &str, motion: &Motion) -> Result<(), Kind> {
        self.with_storage(storage, |s| {
            block_on(s.rename(ObjectHandle(handle), name)).map_err(|e| kind_of(&e))?;
            motion.moved(1);
            Ok(())
        })
    }
}
