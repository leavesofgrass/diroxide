//! What a new repository's first commit would hold, listed before the
//! question and without writing a byte in the owner's folder (alpha 6,
//! lane GH2).
//!
//! git is asked with a git folder of the plugin's own: an empty bare
//! repository, a throwaway, made under the plugin's state folder for one
//! flow ([`Probe`]). With the owner's folder as the work tree, `git
//! ls-files --others` lists what `git add --all` would take, honoring the
//! folder's `.gitignore` files and the owner's global ignore file, and
//! `git hash-object --stdin-paths` (which writes nothing) gives each
//! file's content id, git's own. After the Yes, the commit is checked
//! against this listing by name and by content id ([`check_commit`]):
//! what is sent is what was scanned and shown.
//!
//! The throwaway folder is the one thing the plugin removes: exactly the
//! path it made, after checking that its parent is the state folder and
//! its name is the plugin's own ([`remove_probe`]), when the guard is
//! dropped, on every path.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use super::lines;
use crate::commands::git_refused;
use crate::error::GitError;
use crate::git::{self, Run};
use crate::host::Host;

/// The start of every throwaway folder's name; a number follows.
pub const PROBE_PREFIX: &str = "github-list-";

/// The words of a listing that could not be made.
const LIST_FAILED: &str = "Could not list the files";

/// The throwaway git folder of one flow, removed when dropped.
pub struct Probe<'a> {
    state: PathBuf,
    path: PathBuf,
    host: Option<Host<'a>>,
}

impl<'a> Probe<'a> {
    /// Makes a new folder under `state`, named by the plugin
    /// (`github-list-1`, then the next number when that name is taken);
    /// `create_dir` fails on a taken name, so it is always new. A failed
    /// removal is said through `host` when one is given.
    pub fn make(state: &Path, host: Option<Host<'a>>) -> io::Result<Self> {
        std::fs::create_dir_all(state)?;
        for n in 1..=10_000u32 {
            let path = state.join(format!("{PROBE_PREFIX}{n}"));
            match std::fs::create_dir(&path) {
                Ok(()) => {
                    return Ok(Self {
                        state: state.to_path_buf(),
                        path,
                        host,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::other("no free name for the scratch folder"))
    }

    /// The folder it made.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Probe<'_> {
    fn drop(&mut self) {
        if remove_probe(&self.state, &self.path).is_err()
            && let Some(host) = self.host
        {
            let name = self
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            host.announce(&lines::scratch_not_removed(&name), "warning");
        }
    }
}

/// Removes one throwaway folder: `probe` must sit directly in `state` and
/// carry the plugin's own name, or nothing is removed. One call of the
/// standard library on that one path.
pub fn remove_probe(state: &Path, probe: &Path) -> io::Result<()> {
    let own_name = probe
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix(PROBE_PREFIX))
        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    if probe.parent() != Some(state) || !own_name {
        return Err(io::Error::other("not the plugin's scratch folder"));
    }
    std::fs::remove_dir_all(probe)
}

/// What a listed path is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A file, with git's id of its content.
    File(String),
    /// A symbolic link.
    Link,
    /// A folder that is a repository of its own (a submodule's place).
    Repository,
}

/// One path the first commit would hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// Its path from the folder, with forward slashes.
    pub path: String,
    /// Its bytes on disk, read without following a link.
    pub bytes: u64,
    /// What it is.
    pub kind: Kind,
}

/// What the first commit would hold, by path.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listing {
    /// The paths, in byte order.
    pub entries: BTreeMap<String, Listed>,
    /// Whether the template's `.gitignore` is among them, to be written.
    pub ignore_written: bool,
}

impl Listing {
    /// How many paths.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether it lists nothing.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Their bytes in all.
    pub fn bytes(&self) -> u64 {
        self.entries
            .values()
            .fold(0u64, |all, e| all.saturating_add(e.bytes))
    }

    /// The paths the secrets scan reads: files on disk now, not the
    /// `.gitignore` still to be written.
    pub fn scan_paths(&self) -> Vec<String> {
        self.entries
            .values()
            .filter(|e| matches!(e.kind, Kind::File(_)))
            .filter(|e| !(self.ignore_written && e.path == ".gitignore"))
            .map(|e| e.path.clone())
            .collect()
    }

    /// Adds an entry.
    pub fn add(&mut self, entry: Listed) {
        self.entries.insert(entry.path.clone(), entry);
    }
}

/// The names in `ls-files -z`'s output: a name ending in `/` is a
/// repository of its own, kept as one path without the slash.
pub fn read_others(raw: &[u8]) -> Vec<(String, bool)> {
    raw.split(|b| *b == 0)
        .filter(|r| !r.is_empty())
        .map(|r| {
            let text = String::from_utf8_lossy(r).into_owned();
            match text.strip_suffix('/') {
                Some(path) => (path.to_owned(), true),
                None => (text, false),
            }
        })
        .collect()
}

/// How to list.
pub struct Ask<'p> {
    /// The work tree: the owner's folder, or the active folder for marked
    /// entries.
    pub root: &'p Path,
    /// The marked names, directly in `root`; `None` for the whole folder.
    pub marked: Option<&'p [String]>,
    /// Pattern lines given to git as excludes (a template's, for a folder).
    pub excludes: &'p [String],
}

fn run(host: Host<'_>, run: &Run) -> Result<git::Output, GitError> {
    git::run(host.peer, Some(host.cancel), run)
}

/// Makes the throwaway an empty bare repository.
pub fn init_probe(host: Host<'_>, probe: &Probe<'_>) -> Result<(), GitError> {
    let out = run(
        host,
        &Run::new(probe.path(), &["init", "--bare", "-q", "."]),
    )?;
    if !out.ok() {
        return Err(git_refused(LIST_FAILED, &out.reason()));
    }
    Ok(())
}

/// Lists what a first commit would hold, by asking git with the
/// throwaway as its git folder. A marked entry that is, or holds, a link
/// or a repository of its own is refused; so is a cut list.
pub fn list(host: Host<'_>, probe: &Probe<'_>, ask: &Ask<'_>) -> Result<Listing, GitError> {
    let git_dir = format!("--git-dir={}", probe.path().display());
    let work_tree = format!("--work-tree={}", ask.root.display());
    let mut args = vec![
        git_dir.clone(),
        work_tree.clone(),
        "ls-files".to_owned(),
        "--others".to_owned(),
        "-z".to_owned(),
    ];
    if ask.marked.is_none() {
        args.push("--exclude-standard".to_owned());
    }
    for pattern in ask.excludes {
        args.push(format!("--exclude={pattern}"));
    }
    let mut call = Run::new(ask.root, &args);
    if let Some(marked) = ask.marked {
        call = call.with_paths(marked);
    }
    let out = run(host, &call)?;
    if out.truncated {
        return Err(GitError::refused(lines::LIST_CUT, None));
    }
    if !out.ok() {
        return Err(git_refused(LIST_FAILED, &out.reason()));
    }
    let mut listing = Listing::default();
    let mut files = Vec::new();
    for (path, repository) in read_others(&out.stdout) {
        let on_disk = ask.root.join(&path);
        let meta = std::fs::symlink_metadata(&on_disk)
            .map_err(|e| git_refused(LIST_FAILED, &e.to_string()))?;
        let link = meta.file_type().is_symlink();
        if ask.marked.is_some() && (repository || link) {
            return Err(GitError::refused(lines::LINK_OR_REPO, None));
        }
        if path.contains('\n') {
            return Err(git_refused(LIST_FAILED, "a name holds a line break"));
        }
        let kind = if repository {
            Kind::Repository
        } else if link {
            Kind::Link
        } else {
            files.push(path.clone());
            Kind::File(String::new())
        };
        let bytes = if repository { 0 } else { meta.len() };
        listing.add(Listed { path, bytes, kind });
    }
    if !files.is_empty() {
        let mut input = files.join("\n");
        input.push('\n');
        let out = run(
            host,
            &Run::new(
                ask.root,
                &[
                    git_dir.as_str(),
                    work_tree.as_str(),
                    "hash-object",
                    "--stdin-paths",
                ],
            )
            .with_stdin(input),
        )?;
        if !out.ok() {
            return Err(git_refused(LIST_FAILED, &out.reason()));
        }
        let text = out.text();
        let ids: Vec<&str> = text.lines().map(str::trim).collect();
        if ids.len() != files.len() {
            return Err(git_refused(LIST_FAILED, "git gave too few ids"));
        }
        for (path, id) in files.iter().zip(ids) {
            if let Some(entry) = listing.entries.get_mut(path) {
                entry.kind = Kind::File(id.to_owned());
            }
        }
    }
    Ok(listing)
}

/// Adds the template's `.gitignore`, still to be written, with git's id
/// of its text.
pub fn add_template(
    host: Host<'_>,
    probe: &Probe<'_>,
    listing: &mut Listing,
    body: &str,
) -> Result<(), GitError> {
    let git_dir = format!("--git-dir={}", probe.path().display());
    let out = run(
        host,
        &Run::new(probe.path(), &[git_dir.as_str(), "hash-object", "--stdin"])
            .with_stdin(body.to_owned()),
    )?;
    let id = out.text().trim().to_owned();
    if !out.ok() || id.is_empty() {
        return Err(git_refused(LIST_FAILED, &out.reason()));
    }
    listing.add(Listed {
        path: ".gitignore".to_owned(),
        bytes: body.len() as u64,
        kind: Kind::File(id),
    });
    listing.ignore_written = true;
    Ok(())
}

/// The template's pattern lines, as git excludes.
pub fn patterns(body: &str) -> Vec<String> {
    body.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_owned)
        .collect()
}

/// Checks the commit (`git ls-tree -r -z --long HEAD`) against the
/// listing the owner was shown: every path in it must be listed, a file
/// with the same content id, a link as a link, a repository as one. The
/// commit may hold fewer. The first path that does not match is given.
pub fn check_commit(listing: &Listing, raw: &[u8]) -> Result<(), String> {
    for record in raw.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let text = String::from_utf8_lossy(record);
        let Some((head, path)) = text.split_once('\t') else {
            return Err(text.into_owned());
        };
        let path = path.strip_suffix('/').unwrap_or(path);
        let mut parts = head.split_whitespace();
        let (mode, kind, id) = (
            parts.next().unwrap_or(""),
            parts.next().unwrap_or(""),
            parts.next().unwrap_or(""),
        );
        let Some(listed) = listing.entries.get(path) else {
            return Err(path.to_owned());
        };
        let fits = match (&listed.kind, kind) {
            (Kind::File(shown), "blob") => mode != "120000" && shown == id,
            (Kind::Link, "blob") => mode == "120000",
            (Kind::Repository, "commit") => true,
            _ => false,
        };
        if !fits {
            return Err(path.to_owned());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> tempfile::TempDir {
        let base = std::env::current_exe()
            .unwrap()
            .parent()
            .and_then(Path::parent)
            .unwrap()
            .join("git-unit-tmp");
        std::fs::create_dir_all(&base).unwrap();
        tempfile::Builder::new()
            .prefix("listing-")
            .tempdir_in(base)
            .unwrap()
    }

    fn listing(entries: &[(&str, Kind)]) -> Listing {
        let mut out = Listing::default();
        for (path, kind) in entries {
            out.add(Listed {
                path: (*path).to_owned(),
                bytes: 1,
                kind: kind.clone(),
            });
        }
        out
    }

    fn tree(records: &[&str]) -> Vec<u8> {
        let mut raw = records.join("\0");
        raw.push('\0');
        raw.into_bytes()
    }

    #[test]
    fn the_guard_removes_its_own_folder_and_nothing_else() {
        let tmp = scratch();
        let state = tmp.path().join("state");
        let probe = Probe::make(&state, None).unwrap();
        let made = probe.path().to_path_buf();
        assert_eq!(made, state.join("github-list-1"));
        // A second flow gets the next number.
        let second = Probe::make(&state, None).unwrap();
        assert_eq!(second.path(), state.join("github-list-2"));
        std::fs::write(made.join("inside"), "x").unwrap();
        drop(probe);
        drop(second);
        assert!(!made.exists());
        assert!(state.is_dir(), "the state folder itself stays");
        assert_eq!(std::fs::read_dir(&state).unwrap().count(), 0);
        // A path whose parent is not the state folder is refused.
        let other = tmp.path().join("github-list-3");
        std::fs::create_dir_all(&other).unwrap();
        assert!(remove_probe(&state, &other).is_err());
        assert!(other.exists());
        // So is a folder in it with another name.
        let owners = state.join("notes");
        std::fs::create_dir_all(&owners).unwrap();
        assert!(remove_probe(&state, &owners).is_err());
        assert!(owners.exists());
        assert!(remove_probe(&state, &state.join("github-list-")).is_err());
    }

    #[test]
    fn a_repository_inside_is_one_path_without_its_slash() {
        let raw = b"a.txt\0vendor/lib/\0sub/c.txt\0";
        assert_eq!(
            read_others(raw),
            [
                ("a.txt".to_owned(), false),
                ("vendor/lib".to_owned(), true),
                ("sub/c.txt".to_owned(), false)
            ]
        );
        assert_eq!(
            patterns("/target\n# note\n\n*.rs.bk\n"),
            ["/target", "*.rs.bk"]
        );
    }

    #[test]
    fn the_commit_passes_only_with_what_was_listed() {
        let shown = listing(&[
            ("README.md", Kind::File("aaaa".into())),
            ("src/lib.rs", Kind::File("bbbb".into())),
            ("vendor/lib", Kind::Repository),
            ("link", Kind::Link),
        ]);
        // The same, and fewer, pass.
        let same = tree(&[
            "100644 blob aaaa       8\tREADME.md",
            "120000 blob cccc       4\tlink",
            "100644 blob bbbb      14\tsrc/lib.rs",
            "160000 commit dddd       -\tvendor/lib",
        ]);
        assert_eq!(check_commit(&shown, &same), Ok(()));
        let fewer = tree(&["100644 blob aaaa       8\tREADME.md"]);
        assert_eq!(check_commit(&shown, &fewer), Ok(()));
        assert_eq!(check_commit(&shown, b""), Ok(()));
        // A name with and without its slash is one path.
        let slashed = tree(&["160000 commit dddd       -\tvendor/lib/"]);
        assert_eq!(check_commit(&shown, &slashed), Ok(()));
        // A path that was not listed stops.
        let more = tree(&[
            "100644 blob aaaa       8\tREADME.md",
            "100644 blob eeee       9\t.env",
        ]);
        assert_eq!(check_commit(&shown, &more), Err(".env".to_owned()));
        // A listed name with other content stops.
        let changed = tree(&["100644 blob ffff      14\tsrc/lib.rs"]);
        assert_eq!(check_commit(&shown, &changed), Err("src/lib.rs".to_owned()));
        // A file listed as a link, or a folder that is no longer a
        // repository, stops.
        let unlinked = tree(&["100644 blob cccc       4\tlink"]);
        assert_eq!(check_commit(&shown, &unlinked), Err("link".to_owned()));
        let opened = tree(&["100644 blob aaaa       8\tvendor/lib"]);
        assert_eq!(check_commit(&shown, &opened), Err("vendor/lib".to_owned()));
    }

    #[test]
    fn the_listing_counts_and_scans_files_on_disk_only() {
        let mut shown = listing(&[
            ("a.txt", Kind::File("aaaa".into())),
            ("vendor/lib", Kind::Repository),
        ]);
        shown.add(Listed {
            path: ".gitignore".into(),
            bytes: 10,
            kind: Kind::File("gggg".into()),
        });
        shown.ignore_written = true;
        assert_eq!(shown.len(), 3);
        assert_eq!(shown.bytes(), 12);
        assert_eq!(shown.scan_paths(), ["a.txt"]);
    }
}
