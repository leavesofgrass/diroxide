//! The read-only `github:` place (plan section 5.16; alpha 6, commit 101,
//! its first cut): a provider served through `gh api`, so F3 views and F5
//! copies from a repository into a local panel without a clone.
//!
//! - `github://HOST/` lists `your_repositories` and the account's
//!   organizations. The account's own repositories sit under that word,
//!   so no place the host keeps in its history or session holds the
//!   account's name; the plugin reads the name from gh into memory only.
//! - `github://HOST/OWNER/` lists the owner's repositories, each with its
//!   visibility in words and its description.
//! - `github://HOST/OWNER/REPO/PATH` lists the default branch's tree,
//!   folder by folder, with sizes, and reads a file on demand.
//!
//! Nothing here writes: the place says "Read only here: clone to edit"
//! when it opens, and Git: clone into this panel is the way to edit.

use std::collections::BTreeMap;
use std::sync::Arc;

use diroxide_core::{EntryKind, Place};
use diroxide_plugins::base64;
use diroxide_plugins::protocol::{ErrorKind, Params, RpcError};
use diroxide_plugins::shapes::WireEntry;
use serde_json::{Value, json};

use super::gh::{self, GhRun, Missing, encode_segment};
use super::{NotReady, lines, ready};
use crate::error::GitError;
use crate::git::Output;
use crate::host::Host;
use crate::plugin::Plugin;

/// The place's scheme.
pub const SCHEME: &str = "github";

/// The custom column's key for a row's words.
pub const ABOUT: &str = "git.about";

/// The most one inline read answers: 4 MiB, under the host's 8 MiB line
/// once in base64.
pub const MAX_INLINE: u64 = 4 * 1024 * 1024;

/// The length read when the host names none.
pub const DEFAULT_LENGTH: u64 = 1024 * 1024;

/// How many repositories one page asks for.
const PAGE: &str = "per_page=100";

/// Where a place points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct At {
    /// The GitHub host, as gh knows it.
    pub host: String,
    /// The names after it.
    pub names: Vec<String>,
}

impl At {
    /// Reads a `github://HOST/...` place.
    pub fn parse(text: &str) -> Result<Self, GitError> {
        let place =
            Place::parse(text).map_err(|e| bad(&format!("the place cannot be used: {e}")))?;
        let remote = place
            .remote()
            .filter(|r| r.scheme() == SCHEME)
            .ok_or_else(|| bad("the place is not a github place"))?;
        let names = remote
            .path()
            .split('/')
            .filter(|n| !n.is_empty())
            .map(str::to_owned)
            .collect();
        Ok(Self {
            host: remote.host().to_owned(),
            names,
        })
    }
}

fn bad(why: &str) -> GitError {
    GitError::Host(RpcError::new(ErrorKind::InvalidParams, why.to_owned()))
}

fn rpc(kind: ErrorKind, why: impl Into<String>) -> GitError {
    GitError::Host(RpcError::new(kind, why))
}

/// A request's way in: the plugin, the host and the parameters.
pub struct Call<'a> {
    /// The plugin.
    pub plugin: &'a Plugin,
    /// The host.
    pub host: Host<'a>,
    /// The request's parameters.
    pub params: &'a Params,
}

impl Call<'_> {
    fn at(&self) -> Result<At, GitError> {
        let text = self
            .params
            .get("place")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("place is missing"))?;
        At::parse(text)
    }

    /// gh found and signed in to the place's host.
    fn ready(&self, at: &At) -> Result<(), GitError> {
        let sign_in = ready(self.plugin, self.host).map_err(|e| NotReady::for_place(&e))?;
        if sign_in.knows(&at.host) {
            Ok(())
        } else {
            Err(GitError::Host(RpcError::with_hint(
                ErrorKind::AuthRequired,
                lines::not_signed_in_to(&at.host),
                lines::SIGN_IN_GH,
            )))
        }
    }

    /// `gh api --hostname HOST` with these arguments.
    fn api(&self, at: &At, args: &[&str]) -> Result<Output, GitError> {
        let mut all = vec!["api", "--hostname", at.host.as_str()];
        all.extend_from_slice(args);
        gh::run(self.host.peer, Some(self.host.cancel), &GhRun::new(&all)).map_err(|missing| {
            match missing {
                Missing::NotFound => NotReady::NotFound.for_place(),
                Missing::Call(error) => error,
            }
        })
    }

    /// The JSON values of an API path, every page.
    fn json(&self, at: &At, path: &str, paginate: bool) -> Result<Vec<Value>, GitError> {
        let mut args = vec![path];
        if paginate {
            args.push("--paginate");
        }
        let out = self.api(at, &args)?;
        if !out.ok() {
            return Err(refusal(&out));
        }
        serde_json::Deserializer::from_slice(&out.stdout)
            .into_iter::<Value>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| {
                rpc(
                    ErrorKind::Failed,
                    format!("GitHub's answer did not read: {e}"),
                )
            })
    }

    /// The owner a name stands for: the account itself for
    /// `your_repositories`, read from gh once and kept in memory.
    fn owner(&self, at: &At, name: &str) -> Result<String, GitError> {
        if name != lines::YOUR_REPOSITORIES {
            return Ok(name.to_owned());
        }
        if let Some(known) = self.plugin.github.account(&at.host) {
            return Ok(known);
        }
        let out = self.api(at, &["user", "--jq", ".login"])?;
        if !out.ok() {
            return Err(refusal(&out));
        }
        let login = out.text().trim().to_owned();
        if login.is_empty() || !login.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(rpc(ErrorKind::Failed, "GitHub did not say the account"));
        }
        self.plugin.github.keep_account(&at.host, &login);
        Ok(login)
    }

    /// The account's organizations.
    fn organizations(&self, at: &At) -> Result<Vec<String>, GitError> {
        let out = self.api(at, &["user/orgs", "--jq", ".[].login"])?;
        if !out.ok() {
            return Err(refusal(&out));
        }
        Ok(out
            .text()
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect())
    }

    /// The API path of a repository's contents at its names.
    fn contents_path(&self, at: &At) -> Result<String, GitError> {
        let owner = self.owner(at, &at.names[0])?;
        let mut path = format!(
            "repos/{}/{}/contents",
            encode_segment(&owner),
            encode_segment(&at.names[1])
        );
        for name in &at.names[2..] {
            path.push('/');
            path.push_str(&encode_segment(name));
        }
        Ok(path)
    }
}

/// gh's refusal as the place's error: no such thing, or gh's words.
fn refusal(out: &Output) -> GitError {
    if gh::not_found(out) {
        rpc(ErrorKind::NotFound, "no such place on GitHub")
    } else {
        rpc(ErrorKind::Failed, gh::reason(out))
    }
}

/// An entry with words for its row.
pub fn entry(name: &str, kind: EntryKind, size: Option<u64>, about: Option<String>) -> WireEntry {
    let mut extra = BTreeMap::new();
    if let Some(about) = about {
        extra.insert(ABOUT.to_owned(), about);
    }
    WireEntry {
        name: name.to_owned(),
        name_raw: None,
        place: None,
        kind,
        size,
        modified: None,
        mode: None,
        attributes: Vec::new(),
        owner: None,
        link_target: None,
        mime: None,
        revision: None,
        extra,
    }
}

fn wire(entries: Vec<WireEntry>) -> Value {
    let entries: Vec<Value> = entries
        .into_iter()
        .map(|e| serde_json::to_value(e).unwrap_or(Value::Null))
        .collect();
    json!({"entries": entries, "complete": true})
}

/// A repository of GitHub's lists as a folder.
pub fn repo_entry(item: &Value) -> Option<WireEntry> {
    let name = item.get("name").and_then(Value::as_str)?;
    let private = item
        .get("private")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let description = item
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let mut found = entry(
        name,
        EntryKind::Folder,
        None,
        Some(lines::repo_about(private, description)),
    );
    found.modified = item
        .get("pushed_at")
        .or_else(|| item.get("updated_at"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    Some(found)
}

/// One item of a contents listing as an entry.
pub fn content_entry(item: &Value) -> Option<WireEntry> {
    let name = item.get("name").and_then(Value::as_str)?;
    let size = item.get("size").and_then(Value::as_u64);
    let found = match item.get("type").and_then(Value::as_str) {
        Some("dir") => entry(name, EntryKind::Folder, None, None),
        Some("symlink") => {
            let mut link = entry(name, EntryKind::Link, size, None);
            link.link_target = item
                .get("target")
                .and_then(Value::as_str)
                .map(str::to_owned);
            link
        }
        Some("submodule") => entry(
            name,
            EntryKind::Special,
            None,
            Some(lines::SUBMODULE.to_owned()),
        ),
        _ => entry(name, EntryKind::File, size, None),
    };
    Some(found)
}

/// `provider/connect`: gh ready for the host; read only.
pub fn connect(call: &Call<'_>) -> Result<Value, GitError> {
    let at = call.at()?;
    call.ready(&at)?;
    call.host.announce(lines::READ_ONLY, "status");
    Ok(json!({
        "display_name": lines::PLACE_NAME,
        "capabilities": {"writable": false, "case_sensitive": true},
    }))
}

/// `provider/list`: one folder of the place.
pub fn list(call: &Call<'_>) -> Result<Value, GitError> {
    let at = call.at()?;
    call.ready(&at)?;
    match at.names.len() {
        0 => {
            let mut entries = vec![entry(
                lines::YOUR_REPOSITORIES,
                EntryKind::Folder,
                None,
                Some(lines::YOUR_REPOSITORIES_ABOUT.to_owned()),
            )];
            for org in call.organizations(&at)? {
                entries.push(entry(
                    &org,
                    EntryKind::Folder,
                    None,
                    Some(lines::ORGANIZATION.to_owned()),
                ));
            }
            Ok(wire(entries))
        }
        1 => {
            let name = &at.names[0];
            let pages = if name == lines::YOUR_REPOSITORIES {
                call.json(&at, &format!("user/repos?affiliation=owner&{PAGE}"), true)?
            } else {
                let owner = encode_segment(name);
                match call.json(&at, &format!("orgs/{owner}/repos?{PAGE}"), true) {
                    Err(GitError::Host(e)) if e.code == ErrorKind::NotFound.code() => {
                        call.json(&at, &format!("users/{owner}/repos?{PAGE}"), true)?
                    }
                    other => other?,
                }
            };
            let entries = pages
                .iter()
                .flat_map(|p| p.as_array().cloned().unwrap_or_default())
                .filter_map(|item| repo_entry(&item))
                .collect();
            Ok(wire(entries))
        }
        _ => {
            let path = call.contents_path(&at)?;
            let pages = call.json(&at, &path, false)?;
            let Some(items) = pages.first().and_then(Value::as_array) else {
                return Err(rpc(ErrorKind::NotADirectory, "it is a file, not a folder"));
            };
            Ok(wire(items.iter().filter_map(content_entry).collect()))
        }
    }
}

/// `provider/stat`: one entry's details.
pub fn stat(call: &Call<'_>) -> Result<Value, GitError> {
    let at = call.at()?;
    call.ready(&at)?;
    let found = match at.names.len() {
        0 => entry(lines::PLACE_NAME, EntryKind::Folder, None, None),
        1 => {
            let name = &at.names[0];
            if name == lines::YOUR_REPOSITORIES {
                entry(
                    name,
                    EntryKind::Folder,
                    None,
                    Some(lines::YOUR_REPOSITORIES_ABOUT.to_owned()),
                )
            } else {
                call.json(&at, &format!("users/{}", encode_segment(name)), false)?;
                entry(name, EntryKind::Folder, None, None)
            }
        }
        2 => {
            let owner = call.owner(&at, &at.names[0])?;
            let path = format!(
                "repos/{}/{}",
                encode_segment(&owner),
                encode_segment(&at.names[1])
            );
            let pages = call.json(&at, &path, false)?;
            pages
                .first()
                .and_then(repo_entry)
                .ok_or_else(|| rpc(ErrorKind::NotFound, "no such place on GitHub"))?
        }
        _ => {
            let path = call.contents_path(&at)?;
            let pages = call.json(&at, &path, false)?;
            let name = at.names.last().cloned().unwrap_or_default();
            match pages.first() {
                Some(Value::Array(_)) => entry(&name, EntryKind::Folder, None, None),
                Some(item) => content_entry(item)
                    .ok_or_else(|| rpc(ErrorKind::NotFound, "no such place on GitHub"))?,
                None => return Err(rpc(ErrorKind::NotFound, "no such place on GitHub")),
            }
        }
    };
    Ok(json!({"entry": serde_json::to_value(found).unwrap_or(Value::Null)}))
}

/// `provider/read`: a range of a file, from its whole text read once
/// through gh and kept for the next ranges.
pub fn read(call: &Call<'_>) -> Result<Value, GitError> {
    let text = call
        .params
        .get("place")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("place is missing"))?
        .to_owned();
    let at = At::parse(&text)?;
    if at.names.len() < 3 {
        return Err(rpc(ErrorKind::IsADirectory, "it is a folder, not a file"));
    }
    if let Some(transfer) = call.params.get("transfer").and_then(Value::as_str)
        && transfer != "inline"
    {
        return Err(rpc(
            ErrorKind::Unsupported,
            format!("transfer {transfer} is not offered here; reads are inline"),
        ));
    }
    let offset = call
        .params
        .get("offset")
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let length = call
        .params
        .get("length")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_LENGTH)
        .min(MAX_INLINE);
    let bytes = match call.plugin.github.file(&text) {
        Some(bytes) => bytes,
        None => {
            call.ready(&at)?;
            let path = call.contents_path(&at)?;
            let out = call.api(
                &at,
                &["-H", "Accept: application/vnd.github.raw", path.as_str()],
            )?;
            if out.truncated {
                return Err(rpc(ErrorKind::TooLarge, lines::TOO_LARGE));
            }
            if !out.ok() {
                return Err(refusal(&out));
            }
            let bytes = Arc::new(out.stdout);
            call.plugin.github.keep_file(&text, Arc::clone(&bytes));
            bytes
        }
    };
    let start = usize::try_from(offset)
        .unwrap_or(usize::MAX)
        .min(bytes.len());
    let end = start
        .saturating_add(usize::try_from(length).unwrap_or(usize::MAX))
        .min(bytes.len());
    let piece = &bytes[start..end];
    Ok(json!({
        "data": base64::encode(piece),
        "length": piece.len(),
        "eof": end >= bytes.len(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_reads_as_its_host_and_names() {
        let at = At::parse("github://example.invalid/your_repositories/notes/src/lib.rs").unwrap();
        assert_eq!(at.host, "example.invalid");
        assert_eq!(at.names, ["your_repositories", "notes", "src", "lib.rs"]);
        assert!(
            At::parse("github://example.invalid/")
                .unwrap()
                .names
                .is_empty()
        );
        assert!(At::parse("sftp://example.invalid/x").is_err());
    }

    #[test]
    fn gh_s_items_become_entries_with_words() {
        let repo = repo_entry(&json!({"name": "notes", "private": true,
            "description": "Shared notes", "pushed_at": "2026-11-20T10:00:00Z"}))
        .unwrap();
        assert_eq!(repo.kind, EntryKind::Folder);
        assert_eq!(repo.extra[ABOUT], "Private: Shared notes");
        assert_eq!(repo.modified.as_deref(), Some("2026-11-20T10:00:00Z"));
        let file = content_entry(&json!({"name": "lib.rs", "type": "file", "size": 120})).unwrap();
        assert_eq!(file.kind, EntryKind::File);
        assert_eq!(file.size, Some(120));
        let dir = content_entry(&json!({"name": "src", "type": "dir", "size": 0})).unwrap();
        assert_eq!(dir.kind, EntryKind::Folder);
        assert_eq!(dir.size, None);
        let sub = content_entry(&json!({"name": "vendor", "type": "submodule"})).unwrap();
        assert_eq!(sub.extra[ABOUT], lines::SUBMODULE);
        assert!(content_entry(&json!({"type": "file"})).is_none());
    }
}
