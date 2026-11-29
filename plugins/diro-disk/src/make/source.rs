//! What goes into a new image: the marked entries, or the active folder's
//! own entries, read from this computer into a tree of names, sizes and
//! times before anything is written.
//!
//! - **Links are never followed** and never put in an image; they are
//!   counted and said. So are devices, pipes and sockets.
//! - **A name that is not Unicode** cannot be held by ISO's or FAT's
//!   names; it is kept as a problem for the plan, not dropped quietly.
//! - **The walk is capped** at [`MAX_ENTRIES`] entries and [`MAX_DEPTH`]
//!   folders deep, and it stops when the command is cancelled.

use std::path::{Path, PathBuf};

use diroxide_core::Timestamp;

/// The most entries one image is made of.
pub const MAX_ENTRIES: u64 = 200_000;

/// The most folders deep a path in an image goes.
pub const MAX_DEPTH: usize = 64;

/// What an entry is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A folder and what it holds, sorted by name.
    Folder(Vec<Entry>),
    /// A file, read from `from` when the image is written.
    File {
        /// Its path on this computer.
        from: PathBuf,
        /// Its size in bytes, as the plan read it.
        size: u64,
    },
}

/// One entry of the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// Its name.
    pub name: String,
    /// When its contents last changed.
    pub modified: Option<Timestamp>,
    /// What it is.
    pub kind: Kind,
}

impl Entry {
    /// A file entry, for the tests and the builders.
    pub fn file(name: &str, from: PathBuf, size: u64) -> Self {
        Self {
            name: name.to_owned(),
            modified: None,
            kind: Kind::File { from, size },
        }
    }

    /// A folder entry.
    pub fn folder(name: &str, entries: Vec<Entry>) -> Self {
        Self {
            name: name.to_owned(),
            modified: None,
            kind: Kind::Folder(entries),
        }
    }
}

/// The tree read for an image, with what was left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gathered {
    /// The entries at the image's top, sorted by name.
    pub top: Vec<Entry>,
    /// Folders in the tree, the top not counted.
    pub folders: u64,
    /// Files in the tree.
    pub files: u64,
    /// The files' bytes.
    pub bytes: u64,
    /// Links left out.
    pub links: u64,
    /// Devices, pipes and sockets left out.
    pub specials: u64,
    /// Entries that could not be read, by their path in the image.
    pub unreadable: Vec<String>,
    /// Names that are not Unicode, as shown.
    pub odd_names: Vec<String>,
    /// Whether the walk passed [`MAX_ENTRIES`].
    pub too_many: bool,
    /// Whether a path went deeper than [`MAX_DEPTH`].
    pub too_deep: bool,
    /// Whether the walk was cancelled.
    pub cancelled: bool,
}

impl Gathered {
    /// Whether nothing would go in the image.
    pub fn is_empty(&self) -> bool {
        self.top.is_empty()
    }
}

/// Reads the tree of `roots` (each a name for the image's top and its
/// path here), stopping when `cancelled` says so.
pub fn gather(roots: &[(String, PathBuf)], cancelled: &dyn Fn() -> bool) -> Gathered {
    let mut out = Gathered::default();
    let mut top = Vec::new();
    for (name, path) in roots {
        if let Some(entry) = read_entry(name, path, "", 1, &mut out, cancelled) {
            top.push(entry);
        }
    }
    top.sort_by(|a, b| a.name.cmp(&b.name));
    out.top = top;
    out
}

/// The entries of a folder as roots: each child, named as it is.
pub fn children_of(folder: &Path) -> std::io::Result<Vec<(String, PathBuf)>> {
    let mut roots = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        roots.push((
            entry.file_name().to_string_lossy().into_owned(),
            entry.path(),
        ));
    }
    roots.sort();
    Ok(roots)
}

fn shown(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

fn read_entry(
    name: &str,
    path: &Path,
    parent: &str,
    depth: usize,
    out: &mut Gathered,
    cancelled: &dyn Fn() -> bool,
) -> Option<Entry> {
    if out.cancelled || cancelled() {
        out.cancelled = true;
        return None;
    }
    let counted = out.folders + out.files + out.links + out.specials;
    if counted >= MAX_ENTRIES {
        out.too_many = true;
        return None;
    }
    let at = shown(parent, name);
    let meta = match std::fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(_) => {
            out.unreadable.push(at);
            return None;
        }
    };
    let kind = meta.file_type();
    if kind.is_symlink() {
        out.links += 1;
        return None;
    }
    let modified = meta.modified().ok().map(Timestamp::from_system_time);
    if kind.is_file() {
        out.files += 1;
        out.bytes = out.bytes.saturating_add(meta.len());
        return Some(Entry {
            name: name.to_owned(),
            modified,
            kind: Kind::File {
                from: path.to_path_buf(),
                size: meta.len(),
            },
        });
    }
    if !kind.is_dir() {
        out.specials += 1;
        return None;
    }
    if depth > MAX_DEPTH {
        out.too_deep = true;
        return None;
    }
    out.folders += 1;
    let children = match std::fs::read_dir(path) {
        Ok(children) => children,
        Err(_) => {
            out.unreadable.push(at);
            return None;
        }
    };
    let mut entries = Vec::new();
    for child in children {
        let Ok(child) = child else {
            out.unreadable.push(at.clone());
            continue;
        };
        let raw = child.file_name();
        let Some(child_name) = raw.to_str() else {
            out.odd_names.push(shown(&at, &raw.to_string_lossy()));
            continue;
        };
        if let Some(entry) = read_entry(child_name, &child.path(), &at, depth + 1, out, cancelled) {
            entries.push(entry);
        }
    }
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    Some(Entry {
        name: name.to_owned(),
        modified,
        kind: Kind::Folder(entries),
    })
}

/// Calls `f` on every entry, parents before children, with its path in
/// the image's names.
pub fn walk<'a>(
    entries: &'a [Entry],
    parent: &mut Vec<&'a str>,
    f: &mut dyn FnMut(&[&'a str], &'a Entry),
) {
    for entry in entries {
        parent.push(&entry.name);
        f(parent, entry);
        if let Kind::Folder(children) = &entry.kind {
            walk(children, parent, f);
        }
        parent.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tree_is_read_sorted_with_its_counts() {
        let base = std::env::current_exe()
            .unwrap()
            .parent()
            .and_then(Path::parent)
            .unwrap()
            .join("disk-unit-tmp");
        std::fs::create_dir_all(&base).unwrap();
        let dir = tempfile::Builder::new()
            .prefix("gather-")
            .tempdir_in(base)
            .unwrap();
        std::fs::create_dir(dir.path().join("docs")).unwrap();
        std::fs::write(dir.path().join("docs").join("b.txt"), b"bb").unwrap();
        std::fs::write(dir.path().join("a.txt"), b"a").unwrap();
        let roots = children_of(dir.path()).unwrap();
        let got = gather(&roots, &|| false);
        assert_eq!(got.files, 2);
        assert_eq!(got.folders, 1);
        assert_eq!(got.bytes, 3);
        assert_eq!(got.top[0].name, "a.txt");
        assert_eq!(got.top[1].name, "docs");
        let mut seen = Vec::new();
        walk(&got.top, &mut Vec::new(), &mut |path, _| {
            seen.push(path.join("/"))
        });
        assert_eq!(seen, ["a.txt", "docs", "docs/b.txt"]);
        let stopped = gather(&roots, &|| true);
        assert!(stopped.cancelled && stopped.is_empty());
    }
}
