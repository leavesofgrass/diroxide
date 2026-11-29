//! The GitHub CLI through the host's `tools/run` (plan section 5.16), as
//! git is: an argument list, never a shell; the host finds `gh` by the
//! tools registry and the owner's `tools.toml`, runs it with no window,
//! kills its tree on cancel, and hands back its output in base64.
//!
//! Every call carries `GH_PROMPT_DISABLED=1`, so gh never asks a
//! question, `GH_NO_UPDATE_NOTIFIER=1`, `NO_COLOR=1` and `PAGER=cat`. gh
//! keeps its own sign-in; the plugin never passes a token, never asks for
//! one, and never keeps gh's output past the call that read it.

use std::path::Path;
use std::time::Duration;

use diroxide_plugins::protocol::{ErrorKind, Params, methods};
use serde_json::json;

use crate::error::GitError;
use crate::git::{MAX_OUTPUT, Output, read_output};
use crate::rpc::{Cancel, Peer};

/// The tool's name in the registry and the manifest.
pub const TOOL: &str = "gh";

/// How long a call to gh may take by default: it talks to GitHub.
pub const TIMEOUT: Duration = Duration::from_secs(120);

/// How long the plugin waits for the host's answer beyond the run's own
/// limit.
const ANSWER_MARGIN: Duration = Duration::from_secs(30);

/// One run of gh.
#[derive(Clone, Debug, Default)]
pub struct GhRun {
    /// gh's arguments.
    pub args: Vec<String>,
    /// The folder gh runs in, when it reads a repository there.
    pub cwd: Option<String>,
    /// Text on standard input: a gist's text, never a secret.
    pub stdin: Option<String>,
    /// How long it may take.
    pub timeout: Option<Duration>,
}

impl GhRun {
    /// A run of gh with these arguments.
    pub fn new<S: AsRef<str>>(args: &[S]) -> Self {
        Self {
            args: args.iter().map(|a| a.as_ref().to_owned()).collect(),
            ..Self::default()
        }
    }

    /// The same run, in a folder.
    pub fn in_folder(mut self, cwd: &Path) -> Self {
        self.cwd = Some(cwd.display().to_string());
        self
    }

    /// The same run, with text on standard input.
    pub fn with_stdin(mut self, text: impl Into<String>) -> Self {
        self.stdin = Some(text.into());
        self
    }

    /// The same run, with another time limit.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// The `tools/run` request's parameters.
    pub fn params(&self) -> Params {
        let timeout = self.timeout.unwrap_or(TIMEOUT);
        let mut params = json!({
            "tool": TOOL,
            "args": self.args,
            "encoding": "base64",
            "env": {
                "GH_PROMPT_DISABLED": "1",
                "GH_NO_UPDATE_NOTIFIER": "1",
                "NO_COLOR": "1",
                "PAGER": "cat",
            },
            "timeout_ms": u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX),
            "max_output_bytes": MAX_OUTPUT,
        });
        if let Some(cwd) = &self.cwd {
            params["cwd"] = json!(cwd);
        }
        if let Some(stdin) = &self.stdin {
            params["stdin"] = json!(stdin);
        }
        match params {
            serde_json::Value::Object(map) => map,
            _ => Params::new(),
        }
    }
}

/// What can stop a run of gh before it says anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Missing {
    /// The host found no gh.
    NotFound,
    /// Another failure of the call: cancelled, timed out, refused by the
    /// host.
    Call(GitError),
}

/// Runs gh through the host. A gh that ran and failed is an [`Output`]
/// with its code, for the caller to word.
pub fn run(peer: &Peer, cancel: Option<&Cancel>, run: &GhRun) -> Result<Output, Missing> {
    let wait = run.timeout.unwrap_or(TIMEOUT).saturating_add(ANSWER_MARGIN);
    match peer.call(methods::TOOLS_RUN, run.params(), cancel, wait) {
        Ok(answer) => Ok(read_output(&answer)),
        Err(error) if error.code == ErrorKind::NotFound.code() => Err(Missing::NotFound),
        Err(error) => Err(Missing::Call(GitError::from(error))),
    }
}

/// gh's reason in its own words: the first line of standard error that
/// says something, without gh's "X " mark, "gh: " or "error: ", and with
/// no trailing stop; else the first line of standard output.
pub fn reason(out: &Output) -> String {
    let pick = |text: &str| -> Option<String> {
        text.lines()
            .map(str::trim)
            .map(|l| l.trim_start_matches(['X', '!', '\u{2717}']).trim_start())
            .find(|l| !l.is_empty() && !l.starts_with("- "))
            .map(|l| {
                ["gh: ", "error: ", "failed: "]
                    .iter()
                    .fold(l, |l, p| l.strip_prefix(p).unwrap_or(l))
                    .trim_end_matches(['.', ':'])
                    .to_owned()
            })
    };
    pick(&out.stderr)
        .or_else(|| pick(&out.text()))
        .unwrap_or_else(|| "the GitHub CLI gave no reason".to_owned())
}

/// The address gh printed: the last line of its output that is one.
pub fn printed_address(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .map(str::trim)
        .rev()
        .find(|l| l.starts_with("https://") || l.starts_with("http://"))
        .map(str::to_owned)
}

/// Whether gh's words say GitHub has no such thing (HTTP 404).
pub fn not_found(out: &Output) -> bool {
    out.stderr.contains("HTTP 404") || out.stderr.contains("Not Found")
}

/// gh's version, read once a session from `gh --version`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GhVersion {
    /// The major number, 2.
    pub major: u32,
    /// The minor number, 63.
    pub minor: u32,
}

/// The least gh this plugin runs: 2.0, the first with `gh api --jq` and
/// JSON output throughout.
pub const MINIMUM: GhVersion = GhVersion { major: 2, minor: 0 };

impl GhVersion {
    /// Reads `gh --version`'s first line: "gh version 2.63.2
    /// (2024-12-05)". `None` for anything else.
    pub fn parse(text: &str) -> Option<Self> {
        let line = text.lines().find(|l| l.trim().starts_with("gh version "))?;
        let number = line.trim().strip_prefix("gh version ")?;
        let number = number.split_whitespace().next()?;
        let mut parts = number.split('.');
        let mut next = || -> Option<u32> {
            let digits: String = parts
                .next()?
                .chars()
                .take_while(char::is_ascii_digit)
                .collect();
            digits.parse().ok()
        };
        let major = next()?;
        let minor = next().unwrap_or(0);
        Some(Self { major, minor })
    }

    /// Whether this plugin can work with it.
    pub fn is_enough(self) -> bool {
        self >= MINIMUM
    }
}

impl std::fmt::Display for GhVersion {
    /// "2.63".
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// Percent-encodes one name for a path of GitHub's API: everything but
/// letters, digits, `-`, `_`, `.` and `~`.
pub fn encode_segment(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use diroxide_plugins::base64;

    #[test]
    fn a_call_never_asks_and_carries_no_secret() {
        let run = GhRun::new(&["gist", "create", "--", "notes.txt"]).in_folder(Path::new("work"));
        let params = run.params();
        assert_eq!(params["tool"], "gh");
        assert_eq!(params["env"]["GH_PROMPT_DISABLED"], "1");
        assert_eq!(params["env"]["GH_NO_UPDATE_NOTIFIER"], "1");
        assert_eq!(params["cwd"], "work");
        assert_eq!(params["encoding"], "base64");
        assert!(params.get("stdin").is_none());
        // Every variable is one the host lets a plugin set.
        for key in params["env"].as_object().unwrap().keys() {
            assert!(
                diroxide_plugins::tools::ENV_ALLOWED.contains(&key.as_str()),
                "{key}"
            );
        }
    }

    #[test]
    fn the_version_reads_and_two_point_oh_is_enough() {
        let v = GhVersion::parse("gh version 2.63.2 (2024-12-05)\nhttps://example.invalid/x\n")
            .unwrap();
        assert_eq!(
            v,
            GhVersion {
                major: 2,
                minor: 63
            }
        );
        assert_eq!(v.to_string(), "2.63");
        assert!(v.is_enough());
        let old = GhVersion::parse("gh version 1.14.0 (2021-08-04)").unwrap();
        assert!(!old.is_enough());
        assert!(GhVersion::parse("git version 2.47.3").is_none());
        assert!(GhVersion::parse("").is_none());
    }

    #[test]
    fn gh_s_reason_reads_plainly() {
        let out = |stderr: &str| Output {
            code: Some(1),
            stdout: Vec::new(),
            stderr: stderr.to_owned(),
            truncated: false,
        };
        assert_eq!(
            reason(&out(
                "- Creating gist notes.txt\nX Failed to create gist: HTTP 422: Validation Failed\n"
            )),
            "Failed to create gist: HTTP 422: Validation Failed"
        );
        assert_eq!(
            reason(&out("gh: Not Found (HTTP 404)\n")),
            "Not Found (HTTP 404)"
        );
        assert!(not_found(&out("gh: Not Found (HTTP 404)\n")));
        assert_eq!(reason(&out("")), "the GitHub CLI gave no reason");
        let mut both = out("");
        both.stdout = base64::decode(&base64::encode(b"error: no such gist\n")).unwrap();
        assert_eq!(reason(&both), "no such gist");
    }

    #[test]
    fn a_name_is_encoded_for_the_api_path() {
        assert_eq!(encode_segment("lib.rs"), "lib.rs");
        assert_eq!(encode_segment("two words"), "two%20words");
        assert_eq!(encode_segment("a/b"), "a%2Fb");
        assert_eq!(encode_segment("caf\u{e9}"), "caf%C3%A9");
        assert_eq!(encode_segment("x?y#z"), "x%3Fy%23z");
    }
}
