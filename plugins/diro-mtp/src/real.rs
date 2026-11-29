//! The real source of phones: the only file that lists or opens real
//! hardware. Only the program's `main` builds it; no test does, and the
//! guard test (`tests/it/guard.rs`) fails if a call that reaches hardware
//! is written in any other file of `src`.
//!
//! - **The serial number stays here.** Each device is given a key of this
//!   source's own and a tag made from a hash of its serial number
//!   ([`crate::phone::tag_of`]); the serial itself is never handed out,
//!   logged or shown.
//! - **Opening goes by the USB location,** which the crate matches to the
//!   Windows Portable Devices route on Windows and opens over USB
//!   elsewhere. The crate's own note: with two phones of one model on
//!   Windows it may open the other one, so the plugin refuses the bare
//!   word then and the owner uses the tagged one.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use futures::executor::block_on;
use mtp_rs::MtpDevice;

use crate::device::{MtpPhone, kind_of};
use crate::phone::{Found, Kind, Motion, Phone, Source, tag_of};

/// The phones plugged into this computer.
#[derive(Default)]
pub struct RealSource {
    /// A key of this source's own for each USB location seen.
    keys: Mutex<HashMap<u64, u64>>,
}

impl RealSource {
    /// A source that has listed nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    fn key_for(&self, location: u64) -> u64 {
        let mut keys = self.keys.lock().unwrap_or_else(PoisonError::into_inner);
        let next = keys.len() as u64 + 1;
        *keys.entry(location).or_insert(next)
    }

    fn location_of(&self, key: u64) -> Option<u64> {
        self.keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(_, k)| **k == key)
            .map(|(location, _)| *location)
    }
}

impl Source for RealSource {
    fn scan(&self) -> Result<Vec<Found>, Kind> {
        let devices = MtpDevice::list_devices().map_err(|e| kind_of(&e))?;
        Ok(devices
            .into_iter()
            .map(|d| Found {
                key: self.key_for(d.location_id),
                model: d
                    .product
                    .clone()
                    .filter(|p| !p.trim().is_empty())
                    .unwrap_or_else(|| "Phone".to_owned()),
                tag: d
                    .serial_number
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .map(|s| tag_of(s.as_bytes())),
            })
            .collect())
    }

    fn open(&self, key: u64, motion: &Motion) -> Result<Arc<dyn Phone>, Kind> {
        let location = self.location_of(key).ok_or(Kind::NoDevice)?;
        let device = block_on(MtpDevice::open_by_location(location)).map_err(|e| kind_of(&e))?;
        motion.moved(1);
        Ok(Arc::new(MtpPhone::new(device)))
    }
}
