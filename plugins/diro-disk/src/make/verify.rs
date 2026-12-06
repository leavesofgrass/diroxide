//! The read back: a new image is opened by the plugin's own reader, the
//! one that opens images for the owner, and every folder, name, size and
//! byte is compared with what went in, before the image is given its
//! name. A difference names the first entry that differs.

use std::fs::File;
use std::io::Read;

use crate::image::fs::{FileSystem, Node, NodeKind};
use crate::make::source::{Entry, Kind};

/// How much of a file is compared at once.
const CHUNK: usize = 1024 * 1024;

/// Why a read back did not pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Differs {
    /// The image differs at this entry, by its path in the image.
    At(String),
    /// The image's top folder cannot be listed, or holds other entries
    /// than went in; told apart from a name, never passed as one.
    Top,
    /// The command was cancelled.
    Cancelled,
}

/// The read back's watch: a cancel to obey and a progress to tell, in
/// bytes compared of all.
pub struct Watch<'a> {
    /// Whether the command was cancelled.
    pub cancelled: &'a dyn Fn() -> bool,
    /// Bytes compared so far.
    pub progress: &'a mut dyn FnMut(u64),
}

/// Compares the image's tree with `top`. FAT's names are compared without
/// case when `case_sensitive` is false, since FAT may store a short name
/// in upper case.
pub fn verify(
    fs: &mut dyn FileSystem,
    top: &[Entry],
    case_sensitive: bool,
    watch: &mut Watch<'_>,
) -> Result<(), Differs> {
    let root = Node::new(Vec::new(), NodeKind::Folder);
    let mut done = 0u64;
    let mut path = Vec::new();
    folder(
        fs,
        &mut path,
        &root,
        top,
        "",
        case_sensitive,
        watch,
        &mut done,
    )
}

fn same(a: &[u8], b: &str, case_sensitive: bool) -> bool {
    if case_sensitive {
        return a == b.as_bytes();
    }
    std::str::from_utf8(a).is_ok_and(|a| a.to_lowercase() == b.to_lowercase())
}

#[allow(clippy::too_many_arguments)]
fn folder(
    fs: &mut dyn FileSystem,
    path: &mut Vec<Vec<u8>>,
    node: &Node,
    entries: &[Entry],
    shown: &str,
    case_sensitive: bool,
    watch: &mut Watch<'_>,
    done: &mut u64,
) -> Result<(), Differs> {
    let at = |name: &str| {
        if shown.is_empty() {
            name.to_owned()
        } else {
            format!("{shown}/{name}")
        }
    };
    let here = || {
        if shown.is_empty() {
            Differs::Top
        } else {
            Differs::At(shown.to_owned())
        }
    };
    let listed: Vec<Node> = fs
        .list(path, node)
        .map_err(|_| here())?
        .into_iter()
        .filter(|n| n.name != b"." && n.name != b"..")
        .collect();
    if listed.len() != entries.len() {
        return Err(here());
    }
    for entry in entries {
        if (watch.cancelled)() {
            return Err(Differs::Cancelled);
        }
        let shown = at(&entry.name);
        let Some(found) = listed
            .iter()
            .find(|n| same(&n.name, &entry.name, case_sensitive))
        else {
            return Err(Differs::At(shown));
        };
        path.push(found.name.clone());
        let result = match &entry.kind {
            Kind::Folder(children) if found.kind == NodeKind::Folder => folder(
                fs,
                path,
                found,
                children,
                &shown,
                case_sensitive,
                watch,
                done,
            ),
            Kind::File { from, size }
                if found.kind == NodeKind::File && found.size == Some(*size) =>
            {
                contents(fs, path, found, from, *size, &shown, watch, done)
            }
            _ => Err(Differs::At(shown.clone())),
        };
        path.pop();
        result?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn contents(
    fs: &mut dyn FileSystem,
    path: &[Vec<u8>],
    node: &Node,
    from: &std::path::Path,
    size: u64,
    shown: &str,
    watch: &mut Watch<'_>,
    done: &mut u64,
) -> Result<(), Differs> {
    let differs = || Differs::At(shown.to_owned());
    let mut source = File::open(from).map_err(|_| differs())?;
    let mut offset = 0u64;
    let mut ours = vec![0u8; CHUNK];
    while offset < size {
        if (watch.cancelled)() {
            return Err(Differs::Cancelled);
        }
        let want = usize::try_from((size - offset).min(CHUNK as u64)).unwrap_or(CHUNK);
        let theirs = fs.read(path, node, offset, want).map_err(|_| differs())?;
        if theirs.len() != want {
            return Err(differs());
        }
        source
            .read_exact(&mut ours[..want])
            .map_err(|_| differs())?;
        if theirs != ours[..want] {
            return Err(differs());
        }
        offset += want as u64;
        *done += want as u64;
        (watch.progress)(*done);
    }
    // The file must not have grown since the plan read it.
    let mut more = [0u8; 1];
    match source.read(&mut more) {
        Ok(0) => Ok(()),
        _ => Err(differs()),
    }
}
