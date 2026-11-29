//! gh found and signed in (plan section 5.16): `gh --version` once a
//! session, and `gh auth status` once a session while it says signed in.
//! The plugin learns only whether gh is signed in and to which hosts. It
//! never asks for, sees or keeps a token: `--show-token` is never passed,
//! and gh's words are read line by line in memory and dropped at once. The
//! account's name is never kept from this call, and never written to a
//! file or a log by the plugin.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};

use super::gh::{self, GhRun, GhVersion, Missing};
use super::lines;
use crate::error::GitError;
use crate::host::Host;
use crate::plugin::Plugin;

/// Why gh cannot be used now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotReady {
    /// The host found no gh.
    NotFound,
    /// The gh found is older than the plugin needs.
    TooOld(GhVersion),
    /// gh is not signed in to any host.
    SignedOut,
    /// The call to gh itself failed: cancelled, timed out, refused.
    Call(GitError),
    /// gh ran and did not say its version.
    NoVersion,
}

impl NotReady {
    /// The refusal a command says: the cause first, the next step after.
    pub fn for_command(&self) -> GitError {
        match self {
            NotReady::NotFound => GitError::refused(lines::GH_NOT_FOUND, Some(lines::GET_GH)),
            NotReady::TooOld(version) => {
                GitError::refused(lines::gh_too_old(*version), Some(lines::GET_GH))
            }
            NotReady::SignedOut => GitError::refused(lines::NOT_SIGNED_IN, Some(lines::SIGN_IN_GH)),
            NotReady::NoVersion => GitError::refused(lines::GH_NO_VERSION, None),
            NotReady::Call(error) => error.clone(),
        }
    }

    /// The error a place's call answers: sign-in needed, with the cause
    /// and the next step, so the host says it and offers nothing else.
    pub fn for_place(&self) -> GitError {
        use diroxide_plugins::protocol::{ErrorKind, RpcError};
        let (cause, hint) = match self {
            NotReady::NotFound => (lines::GH_NOT_FOUND.to_owned(), lines::GET_GH),
            NotReady::TooOld(version) => (lines::gh_too_old(*version), lines::GET_GH),
            NotReady::SignedOut => (lines::NOT_SIGNED_IN.to_owned(), lines::SIGN_IN_GH),
            NotReady::NoVersion => (lines::GH_NO_VERSION.to_owned(), lines::GET_GH),
            NotReady::Call(GitError::Cancelled) => return GitError::Cancelled,
            NotReady::Call(error) => (lines::gh_could_not_run(&error.to_string()), lines::GET_GH),
        };
        // "GitHub" is a name, so the cause keeps its capital.
        GitError::Host(RpcError::with_hint(ErrorKind::AuthRequired, cause, hint))
    }
}

/// Where gh is signed in: the hosts only.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SignIn {
    /// The hosts gh says it is signed in to, in its order.
    pub hosts: Vec<String>,
}

impl SignIn {
    /// The host the commands use: gh's first, which is its default when
    /// there is one.
    pub fn host(&self) -> Option<&str> {
        self.hosts.first().map(String::as_str)
    }

    /// Whether gh is signed in to a host.
    pub fn knows(&self, host: &str) -> bool {
        self.hosts.iter().any(|h| h.eq_ignore_ascii_case(host))
    }
}

/// Reads `gh auth status`'s words, from either stream, for the hosts
/// signed in. Old gh says "Logged in to HOST as NAME (...)", new gh
/// "Logged in to HOST account NAME (...)"; only HOST is taken, and every
/// other word of the line is dropped. A line that says a sign-in failed
/// ("Failed to log in to HOST") does not count.
pub fn read_status(text: &str) -> SignIn {
    let mut hosts: Vec<String> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.contains("Failed to log in") {
            continue;
        }
        let Some((_, rest)) = line.split_once("Logged in to ") else {
            continue;
        };
        let Some(host) = rest.split_whitespace().next() else {
            continue;
        };
        let host = host.trim_end_matches([',', '.', ':']);
        let plain = !host.is_empty()
            && host
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | ':'));
        if plain && !hosts.iter().any(|h| h == host) {
            hosts.push(host.to_owned());
        }
    }
    SignIn { hosts }
}

/// What the plugin keeps about gh for the session: its version, its
/// sign-in once it said yes, and, for the `github:` place, the signed-in
/// account's name by host, in memory only. Its debug form shows none of
/// the names.
#[derive(Default)]
pub struct GhState {
    version: Mutex<Option<GhVersion>>,
    sign_in: Mutex<Option<SignIn>>,
    accounts: Mutex<Vec<(String, String)>>,
    files: Mutex<VecDeque<(String, Arc<Vec<u8>>)>>,
}

impl std::fmt::Debug for GhState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GhState").finish_non_exhaustive()
    }
}

impl GhState {
    /// The signed-in account's name on a host, if read this session.
    pub fn account(&self, host: &str) -> Option<String> {
        self.accounts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(h, _)| h.eq_ignore_ascii_case(host))
            .map(|(_, name)| name.clone())
    }

    /// Keeps the account's name on a host, in memory.
    pub fn keep_account(&self, host: &str, name: &str) {
        let mut accounts = self.accounts.lock().unwrap_or_else(PoisonError::into_inner);
        accounts.retain(|(h, _)| !h.eq_ignore_ascii_case(host));
        accounts.push((host.to_owned(), name.to_owned()));
    }

    /// Forgets the sign-in, so the next command reads it again.
    pub fn forget(&self) {
        *self.sign_in.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }

    /// A file of the `github:` place read this session, by its place.
    pub fn file(&self, place: &str) -> Option<Arc<Vec<u8>>> {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .find(|(p, _)| p == place)
            .map(|(_, bytes)| Arc::clone(bytes))
    }

    /// Keeps a file's bytes for the next ranges of a read; the oldest go
    /// past [`KEPT_FILES`].
    pub fn keep_file(&self, place: &str, bytes: Arc<Vec<u8>>) {
        let mut files = self.files.lock().unwrap_or_else(PoisonError::into_inner);
        files.retain(|(p, _)| p != place);
        if files.len() >= KEPT_FILES {
            files.pop_front();
        }
        files.push_back((place.to_owned(), bytes));
    }
}

/// How many files of the `github:` place stay read for their next
/// ranges: each is at most the 5 MiB a run of gh may print.
pub const KEPT_FILES: usize = 8;

/// gh found, new enough and signed in: the hosts. The version is read
/// once a session; the sign-in once a session while it is signed in, and
/// again after a "not signed in", so a sign-in in a terminal counts at
/// the next try.
pub fn ready(plugin: &Plugin, host: Host<'_>) -> Result<SignIn, NotReady> {
    let state = &plugin.github;
    let known = *state.version.lock().unwrap_or_else(PoisonError::into_inner);
    let version = match known {
        Some(version) => version,
        None => {
            let out = gh::run(
                host.peer,
                Some(host.cancel),
                &GhRun::new(&["--version"]).with_timeout(crate::git::AUTOMATIC_TIMEOUT),
            )
            .map_err(missing)?;
            let version = GhVersion::parse(&out.text())
                .or_else(|| GhVersion::parse(&out.stderr))
                .ok_or(NotReady::NoVersion)?;
            *state.version.lock().unwrap_or_else(PoisonError::into_inner) = Some(version);
            version
        }
    };
    if !version.is_enough() {
        return Err(NotReady::TooOld(version));
    }
    if let Some(known) = state
        .sign_in
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
    {
        return Ok(known);
    }
    let out = gh::run(
        host.peer,
        Some(host.cancel),
        &GhRun::new(&["auth", "status"]).with_timeout(crate::git::AUTOMATIC_TIMEOUT),
    )
    .map_err(missing)?;
    // Both streams, read here and dropped: old gh writes to standard
    // error, new gh to standard output.
    let sign_in = {
        let mut text = out.text();
        text.push('\n');
        text.push_str(&out.stderr);
        read_status(&text)
    };
    if sign_in.hosts.is_empty() {
        return Err(NotReady::SignedOut);
    }
    *state.sign_in.lock().unwrap_or_else(PoisonError::into_inner) = Some(sign_in.clone());
    Ok(sign_in)
}

fn missing(missing: Missing) -> NotReady {
    match missing {
        Missing::NotFound => NotReady::NotFound,
        Missing::Call(error) => NotReady::Call(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hosts_are_read_and_nothing_else_is_kept() {
        let new_gh = "example.invalid\n  \u{2713} Logged in to example.invalid account ada-example (keyring)\n  - Active account: true\n  - Git operations protocol: https\n  - Token: gho_************************************\n  - Token scopes: 'gist', 'repo'\n";
        let sign_in = read_status(new_gh);
        assert_eq!(sign_in.hosts, ["example.invalid"]);
        assert_eq!(sign_in.host(), Some("example.invalid"));
        assert!(sign_in.knows("EXAMPLE.invalid"));
        let kept = format!("{sign_in:?}");
        assert!(!kept.contains("ada-example"), "{kept}");
        assert!(!kept.contains("gho_"), "{kept}");
        let old_gh = "example.invalid\n  \u{2713} Logged in to example.invalid as ada-example (/home/x/.config/gh/hosts.yml)\n  \u{2713} Git operations for example.invalid configured to use https protocol.\n  \u{2713} Token: *******************\n";
        assert_eq!(read_status(old_gh).hosts, ["example.invalid"]);
        let two = "a.example.invalid\n  Logged in to a.example.invalid account x (keyring)\nb.example.invalid\n  X Failed to log in to b.example.invalid account y (keyring)\n  - The token in keyring is invalid.\n";
        assert_eq!(read_status(two).hosts, ["a.example.invalid"]);
        let out = "You are not logged into any GitHub hosts. To log in, run: gh auth login\n";
        assert!(read_status(out).hosts.is_empty());
    }

    #[test]
    fn the_state_shows_no_name_in_its_debug_form() {
        let state = GhState::default();
        state.keep_account("example.invalid", "ada-example");
        assert_eq!(
            state.account("example.invalid").as_deref(),
            Some("ada-example")
        );
        assert!(!format!("{state:?}").contains("ada-example"));
    }

    #[test]
    fn a_refusal_says_the_cause_then_the_next_step() {
        let error = NotReady::SignedOut.for_command().to_rpc();
        assert_eq!(error.message, lines::NOT_SIGNED_IN);
        assert_eq!(error.hint(), Some(lines::SIGN_IN_GH));
        let place = NotReady::NotFound.for_place().to_rpc();
        assert_eq!(
            place.code,
            diroxide_plugins::protocol::ErrorKind::AuthRequired.code()
        );
        assert_eq!(place.message, lines::GH_NOT_FOUND);
        assert_eq!(place.hint(), Some(lines::GET_GH));
    }
}
