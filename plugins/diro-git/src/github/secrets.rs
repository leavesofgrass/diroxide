//! Files that look like secrets (plan section 5.16): before a new
//! repository is sent, every file it holds is checked by its name
//! (`.env` files, private keys, certificate and key stores, credentials
//! files) and by the start of its text (a private key block, tokens by
//! their known prefixes), and what was found is said in the question,
//! which starts on No. The scan reads files on this computer only and
//! says what kind of secret each looks like, never the secret.

use std::io::Read;
use std::path::Path;

/// How much of each file the scan reads.
pub const READ: u64 = 1024 * 1024;

/// A file that looks like a secret: its path from the folder and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// The path, with forward slashes.
    pub path: String,
    /// What it looks like, in words: "a private key".
    pub why: &'static str,
}

/// What a file's name says it holds, if it looks like a secret.
pub fn by_name(path: &str) -> Option<&'static str> {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let lower = name.to_ascii_lowercase();
    let examples = [".example", ".sample", ".template", ".dist"];
    if lower == ".env"
        || (lower.starts_with(".env.") && !examples.iter().any(|e| lower.ends_with(e)))
    {
        return Some("an environment file");
    }
    if matches!(
        lower.as_str(),
        "id_rsa" | "id_dsa" | "id_ecdsa" | "id_ed25519" | "id_ecdsa_sk" | "id_ed25519_sk"
    ) {
        return Some("a private key");
    }
    if matches!(
        lower.as_str(),
        ".netrc"
            | "_netrc"
            | ".npmrc"
            | ".pypirc"
            | ".git-credentials"
            | "credentials"
            | "credentials.json"
            | ".htpasswd"
    ) {
        return Some("a credentials file");
    }
    let extension = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match extension {
        "pem" | "key" | "p12" | "pfx" | "jks" | "keystore" | "ppk" | "p8" => {
            Some("a key or certificate file")
        }
        "kdbx" => Some("a password database"),
        _ => None,
    }
}

/// Whether `text` holds `prefix` at a word's start, followed by at least
/// `least` characters that `tail` accepts.
fn has_token(text: &[u8], prefix: &[u8], least: usize, tail: fn(u8) -> bool) -> bool {
    let mut from = 0;
    while let Some(at) = find(&text[from..], prefix) {
        let start = from + at;
        let starts_word = start == 0 || !text[start - 1].is_ascii_alphanumeric();
        let rest = &text[start + prefix.len()..];
        let run = rest.iter().take_while(|b| tail(**b)).count();
        if starts_word && run >= least {
            return true;
        }
        from = start + 1;
    }
    false
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

fn upper_or_digit(b: u8) -> bool {
    b.is_ascii_uppercase() || b.is_ascii_digit()
}

/// What a file's text says it holds, if it looks like a secret.
pub fn by_content(text: &[u8]) -> Option<&'static str> {
    if let Some(at) = find(text, b"-----BEGIN ") {
        let line_end = text[at..]
            .iter()
            .position(|b| *b == b'\n')
            .map_or(text.len(), |n| at + n);
        if find(&text[at..line_end], b"PRIVATE KEY").is_some() {
            return Some("a private key");
        }
    }
    for prefix in [b"ghp_", b"gho_", b"ghu_", b"ghs_", b"ghr_"] {
        if has_token(text, prefix, 36, token_char) {
            return Some("a GitHub token");
        }
    }
    if has_token(text, b"github_pat_", 22, token_char) {
        return Some("a GitHub token");
    }
    for prefix in [b"AKIA", b"ASIA"] {
        if has_token(text, prefix, 16, upper_or_digit) {
            return Some("a cloud access key");
        }
    }
    for prefix in [b"xoxb-", b"xoxp-", b"xoxa-", b"xoxs-"] {
        if has_token(text, prefix, 10, |b| token_char(b) || b == b'-') {
            return Some("a chat service token");
        }
    }
    if has_token(text, b"sk_live_", 16, token_char) {
        return Some("a payment service key");
    }
    None
}

/// Scans the files a repository will send, by their paths from `root`:
/// each by its name, then by the start of its text. A file that cannot be
/// read is passed over.
pub fn scan(root: &Path, paths: &[String]) -> Vec<Finding> {
    let mut found = Vec::new();
    for path in paths {
        if let Some(why) = by_name(path) {
            found.push(Finding {
                path: path.clone(),
                why,
            });
            continue;
        }
        let mut text = Vec::new();
        let read = std::fs::File::open(root.join(path))
            .and_then(|file| file.take(READ).read_to_end(&mut text));
        if read.is_ok()
            && let Some(why) = by_content(&text)
        {
            found.push(Finding {
                path: path.clone(),
                why,
            });
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_that_look_like_secrets_are_found_and_examples_are_not() {
        assert_eq!(by_name(".env"), Some("an environment file"));
        assert_eq!(by_name("config/.env.local"), Some("an environment file"));
        assert_eq!(by_name(".env.example"), None);
        assert_eq!(by_name("keys/id_ed25519"), Some("a private key"));
        assert_eq!(by_name("keys/id_ed25519.pub"), None);
        assert_eq!(by_name("server.PEM"), Some("a key or certificate file"));
        assert_eq!(by_name("store.p12"), Some("a key or certificate file"));
        assert_eq!(by_name(".npmrc"), Some("a credentials file"));
        assert_eq!(by_name("vault.kdbx"), Some("a password database"));
        assert_eq!(by_name("README.md"), None);
        assert_eq!(by_name("keyboard.txt"), None);
    }

    #[test]
    fn texts_that_look_like_secrets_are_found_by_their_shape() {
        // Made-up values of the right shape, built here so no file of the
        // project holds one whole.
        let key = format!("-----BEGIN {} PRIVATE KEY-----\nAAAA\n", "OPENSSH");
        assert_eq!(by_content(key.as_bytes()), Some("a private key"));
        let token = format!("token = \"gh{}_{}\"", "p", "A".repeat(36));
        assert_eq!(by_content(token.as_bytes()), Some("a GitHub token"));
        let short = format!("gh{}_{}", "p", "A".repeat(10));
        assert_eq!(by_content(short.as_bytes()), None);
        let inside = format!("xgh{}_{}", "p", "A".repeat(36));
        assert_eq!(by_content(inside.as_bytes()), None);
        let cloud = format!("id={}{}", "AKIA", "EXAMPLE0EXAMPLE0");
        assert_eq!(by_content(cloud.as_bytes()), Some("a cloud access key"));
        let public = "-----BEGIN PUBLIC KEY-----\nAAAA\n";
        assert_eq!(by_content(public.as_bytes()), None);
        assert_eq!(by_content(b"fn main() {}\n"), None);
    }
}
