//! A phone's place as text: `mtp://device/storage/path`.
//!
//! - `device` is the phone's word, made from its model (`pixel-7`), with
//!   a tag of four hex digits when two of one model are plugged in
//!   (`pixel-7-a1b2`); never its serial number.
//! - `storage` is the storage's word (`internal-shared-storage`).
//! - `path` is the folders and the file inside it, `/`-separated.
//!
//! One function reads the text ([`MtpPlace::parse`]); it refuses `.` and
//! `..` and an empty part, a user, a port, and any other scheme, so no
//! place can climb out of the folder it names. The fuzz target feeds it
//! any text.

use std::fmt;

/// The scheme the plugin serves.
pub const SCHEME: &str = "mtp";

/// A phone's place, read.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MtpPlace {
    /// The phone's word.
    pub device: String,
    /// The storage's word; `None` at the phone's own root.
    pub storage: Option<String>,
    /// The names inside the storage, the last one the entry itself.
    pub path: Vec<String>,
}

/// Why a place's text could not be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceProblem {
    /// Not `mtp://`.
    Scheme,
    /// No phone word, or one with a user or a port.
    Device,
    /// An empty part, `.` or `..`, or a character no name may hold.
    Part,
}

impl MtpPlace {
    /// Reads `mtp://device/storage/path`; a trailing `/` is allowed.
    pub fn parse(text: &str) -> Result<Self, PlaceProblem> {
        let rest = text.strip_prefix("mtp://").ok_or(PlaceProblem::Scheme)?;
        let (device, path) = match rest.split_once('/') {
            Some((device, path)) => (device, path),
            None => (rest, ""),
        };
        if device.is_empty() || !device.bytes().all(is_word_byte) {
            return Err(PlaceProblem::Device);
        }
        let path = match path.strip_suffix('/') {
            // `mtp://phone//`: an empty storage part.
            Some("") => return Err(PlaceProblem::Part),
            Some(path) => path,
            None => path,
        };
        let mut parts = Vec::new();
        if !path.is_empty() {
            for part in path.split('/') {
                if part.is_empty()
                    || part == "."
                    || part == ".."
                    || part.contains(['\\', '\0'])
                    || part.chars().any(char::is_control)
                {
                    return Err(PlaceProblem::Part);
                }
                parts.push(part.to_owned());
            }
        }
        let mut parts = parts.into_iter();
        let storage = parts.next();
        if storage
            .as_deref()
            .is_some_and(|s| !s.bytes().all(is_word_byte))
        {
            return Err(PlaceProblem::Part);
        }
        Ok(Self {
            device: device.to_owned(),
            storage,
            path: parts.collect(),
        })
    }

    /// The phone's own root: `mtp://pixel-7/`.
    pub fn device_root(device: &str) -> Self {
        Self {
            device: device.to_owned(),
            storage: None,
            path: Vec::new(),
        }
    }

    /// A storage's root: `mtp://pixel-7/internal-shared-storage`.
    pub fn storage_root(device: &str, storage: &str) -> Self {
        Self {
            device: device.to_owned(),
            storage: Some(storage.to_owned()),
            path: Vec::new(),
        }
    }

    /// The authority, as the host names it: `mtp://pixel-7`.
    pub fn authority(&self) -> String {
        format!("{SCHEME}://{}", self.device)
    }

    /// The last name, if the place is inside a storage.
    pub fn name(&self) -> Option<&str> {
        self.path.last().map(String::as_str)
    }

    /// The folder that holds this place, inside the same storage.
    pub fn parent(&self) -> Option<Self> {
        if self.path.is_empty() {
            return None;
        }
        let mut parent = self.clone();
        parent.path.pop();
        Some(parent)
    }

    /// A place inside this one.
    pub fn child(&self, name: &str) -> Self {
        let mut child = self.clone();
        child.path.push(name.to_owned());
        child
    }

    /// The folder's own name for a progress line: the last name, or the
    /// storage's word, or the phone's.
    pub fn shown(&self) -> &str {
        self.name()
            .or(self.storage.as_deref())
            .unwrap_or(&self.device)
    }
}

impl fmt::Display for MtpPlace {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{SCHEME}://{}/", self.device)?;
        if let Some(storage) = &self.storage {
            f.write_str(storage)?;
            for part in &self.path {
                write!(f, "/{part}")?;
            }
        }
        Ok(())
    }
}

/// A byte of a phone's or a storage's word: a lowercase letter, a digit
/// or `-`.
fn is_word_byte(b: u8) -> bool {
    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'
}

/// A plain word from a name: lowercase letters and digits, every other
/// run of characters one `-`, none at either end; "phone" when nothing is
/// left. "Pixel 7" is `pixel-7`; "Internal shared storage" is
/// `internal-shared-storage`.
pub fn word_of(name: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push(c.to_ascii_lowercase());
        } else {
            gap = true;
        }
    }
    out.truncate(48);
    while out.ends_with('-') {
        out.pop();
    }
    if out.is_empty() {
        "phone".to_owned()
    } else {
        out
    }
}

/// A word with a tag of four hex digits: `pixel-7-a1b2`.
pub fn tagged(word: &str, tag: u16) -> String {
    format!("{word}-{tag:04x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_reads_and_writes_back() {
        let place = MtpPlace::parse("mtp://pixel-7/internal-shared-storage/DCIM/Camera").unwrap();
        assert_eq!(place.device, "pixel-7");
        assert_eq!(place.storage.as_deref(), Some("internal-shared-storage"));
        assert_eq!(place.path, ["DCIM", "Camera"]);
        assert_eq!(
            place.to_string(),
            "mtp://pixel-7/internal-shared-storage/DCIM/Camera"
        );
        assert_eq!(MtpPlace::parse(&place.to_string()).unwrap(), place);
        let root = MtpPlace::parse("mtp://pixel-7/").unwrap();
        assert_eq!(root, MtpPlace::device_root("pixel-7"));
        assert_eq!(MtpPlace::parse("mtp://pixel-7").unwrap(), root);
        assert_eq!(root.to_string(), "mtp://pixel-7/");
        assert_eq!(root.authority(), "mtp://pixel-7");
        let spaced = MtpPlace::parse("mtp://p/s/My photos/a b.jpg").unwrap();
        assert_eq!(spaced.name(), Some("a b.jpg"));
    }

    #[test]
    fn dots_empty_parts_and_strangers_are_refused() {
        for bad in [
            "mtp://pixel-7/s/../x",
            "mtp://pixel-7/s/./x",
            "mtp://pixel-7/s//x",
            "mtp://pixel-7//",
            "mtp:///s",
            "mtp://user@pixel-7/s",
            "mtp://pixel-7:9/s",
            "mtp://Pixel/s",
            "sftp://pixel-7/s",
            "mtp://pixel-7/Storage/x",
            "mtp://pixel-7/s/a\\b",
            "",
        ] {
            assert!(MtpPlace::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn words_are_plain() {
        assert_eq!(word_of("Pixel 7"), "pixel-7");
        assert_eq!(word_of("  Galaxy S24+ "), "galaxy-s24");
        assert_eq!(
            word_of("Internal shared storage"),
            "internal-shared-storage"
        );
        assert_eq!(word_of("***"), "phone");
        assert_eq!(tagged("pixel-7", 0xa1b2), "pixel-7-a1b2");
        assert_eq!(tagged("pixel-7", 0x1), "pixel-7-0001");
        assert!(MtpPlace::parse(&format!("mtp://{}/", word_of("Ünïcode Phone X"))).is_ok());
    }
}
