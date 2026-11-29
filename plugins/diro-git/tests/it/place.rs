//! The read-only `github:` place through the fake host and a fake GitHub
//! CLI with recorded answers: the top lists `your_repositories` and the
//! organizations, an owner's repositories say their visibility in words,
//! a repository's tree lists folder by folder, a file reads in ranges
//! from one call, and no place or line holds the account's name.

use std::sync::{Arc, Mutex};

use diroxide_plugins::base64;
use serde_json::{Value, json};

use super::support::{FakeHost, host, ran, signed_in_gh};
use diro_git::github::lines;

const REPOS: &str = r#"[
  {"name":"notes","private":true,"description":"Shared notes","pushed_at":"2026-11-20T10:00:00Z"},
  {"name":"tools","private":false,"description":null,"pushed_at":"2026-11-18T08:00:00Z"}
]"#;

const ROOT: &str = r#"[
  {"name":"README.md","path":"README.md","type":"file","size":12},
  {"name":"src","path":"src","type":"dir","size":0}
]"#;

/// A fake gh that knows one account, one organization and one
/// repository, and counts its reads of the file.
fn place_host() -> (Arc<super::support::Git>, FakeHost, Arc<Mutex<usize>>) {
    let (git, mut host) = host();
    let reads = Arc::new(Mutex::new(0usize));
    let count = Arc::clone(&reads);
    host.gh = Some(signed_in_gh(move |args: &[String], _: &Value| {
        let line = args.join(" ");
        match line.as_str() {
            "api --hostname example.invalid user/orgs --jq .[].login" => {
                ran(0, "example-team\n", "")
            }
            "api --hostname example.invalid user --jq .login" => ran(0, "ada-example\n", ""),
            "api --hostname example.invalid user/repos?affiliation=owner&per_page=100 --paginate" => {
                ran(0, REPOS, "")
            }
            "api --hostname example.invalid repos/ada-example/notes/contents" => ran(0, ROOT, ""),
            "api --hostname example.invalid repos/ada-example/notes/contents/README.md" => ran(
                0,
                r#"{"name":"README.md","path":"README.md","type":"file","size":12}"#,
                "",
            ),
            "api --hostname example.invalid -H Accept: application/vnd.github.raw repos/ada-example/notes/contents/README.md" =>
            {
                *count.lock().unwrap() += 1;
                ran(0, "# Notes\nhello\n", "")
            }
            "api --hostname example.invalid repos/ada-example/notes/contents/missing" => {
                ran(1, "", "gh: Not Found (HTTP 404)\n")
            }
            _ => ran(1, "", &format!("unexpected: {line}")),
        }
    }));
    (git, host, reads)
}

fn names(answer: &Value) -> Vec<String> {
    answer["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["name"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn the_top_and_the_owner_list_in_words_without_the_account_s_name() {
    let (_git, mut host, _) = place_host();
    let opened = host
        .request(
            "provider/connect",
            json!({"place": "github://example.invalid/"}),
        )
        .unwrap();
    assert_eq!(opened["capabilities"]["writable"], false);
    assert_eq!(host.seen.last_said(), "Read only here: clone to edit");
    let top = host
        .request(
            "provider/list",
            json!({"place": "github://example.invalid/"}),
        )
        .unwrap();
    assert_eq!(names(&top), ["your_repositories", "example-team"]);
    assert_eq!(top["entries"][0]["extra"]["git.about"], "Your repositories");
    assert_eq!(top["entries"][1]["extra"]["git.about"], "Organization");
    let mine = host
        .request(
            "provider/list",
            json!({"place": "github://example.invalid/your_repositories/"}),
        )
        .unwrap();
    assert_eq!(names(&mine), ["notes", "tools"]);
    assert_eq!(mine["entries"][0]["kind"], "folder");
    assert_eq!(
        mine["entries"][0]["extra"]["git.about"],
        "Private: Shared notes"
    );
    assert_eq!(mine["entries"][1]["extra"]["git.about"], "Public");
    assert_eq!(mine["entries"][0]["modified"], "2026-11-20T10:00:00Z");
    // Nothing said and nothing answered names the account.
    assert!(!host.seen.all_said().contains("ada-example"));
    assert!(!top.to_string().contains("ada-example"));
    assert!(!mine.to_string().contains("ada-example"));
}

#[test]
fn a_repository_lists_its_tree_and_reads_a_file_in_ranges_from_one_call() {
    let (_git, mut host, reads) = place_host();
    let root = host
        .request(
            "provider/list",
            json!({"place": "github://example.invalid/your_repositories/notes/"}),
        )
        .unwrap();
    assert_eq!(names(&root), ["README.md", "src"]);
    assert_eq!(root["entries"][0]["kind"], "file");
    assert_eq!(root["entries"][0]["size"], 12);
    assert_eq!(root["entries"][1]["kind"], "folder");
    let place = "github://example.invalid/your_repositories/notes/README.md";
    let stat = host
        .request("provider/stat", json!({"place": place}))
        .unwrap();
    assert_eq!(stat["entry"]["name"], "README.md");
    assert_eq!(stat["entry"]["size"], 12);
    let first = host
        .request(
            "provider/read",
            json!({"place": place, "offset": 0, "length": 8}),
        )
        .unwrap();
    assert_eq!(
        base64::decode(first["data"].as_str().unwrap()).unwrap(),
        b"# Notes\n"
    );
    assert_eq!(first["eof"], false);
    let rest = host
        .request(
            "provider/read",
            json!({"place": place, "offset": 8, "length": 100}),
        )
        .unwrap();
    assert_eq!(
        base64::decode(rest["data"].as_str().unwrap()).unwrap(),
        b"hello\n"
    );
    assert_eq!(rest["eof"], true);
    // One call to GitHub served both ranges.
    assert_eq!(*reads.lock().unwrap(), 1);
    // A spooled read is not offered; a folder does not read.
    let spooled = host
        .request(
            "provider/read",
            json!({"place": place, "transfer": "file", "spool_path": "x.bin"}),
        )
        .unwrap_err();
    assert_eq!(spooled["code"], -32017);
    let folder = host
        .request(
            "provider/read",
            json!({"place": "github://example.invalid/your_repositories/notes/"}),
        )
        .unwrap_err();
    assert_eq!(folder["code"], -32014);
}

#[test]
fn a_missing_name_is_not_found_and_a_signed_out_gh_needs_a_sign_in() {
    let (_git, mut host, _) = place_host();
    let missing = host
        .request(
            "provider/stat",
            json!({"place": "github://example.invalid/your_repositories/notes/missing"}),
        )
        .unwrap_err();
    assert_eq!(missing["code"], -32010);
    // A host gh is not signed in to.
    let other = host
        .request(
            "provider/list",
            json!({"place": "github://other.example.invalid/"}),
        )
        .unwrap_err();
    assert_eq!(other["code"], -32019);
    assert_eq!(
        other["message"],
        "GitHub CLI is not signed in to other.example.invalid"
    );
    assert_eq!(other["data"]["hint"], lines::SIGN_IN_GH);
    // No gh at all: sign-in needed, with the way to get gh.
    let (_git, mut host) = super::support::host();
    let none = host
        .request(
            "provider/list",
            json!({"place": "github://example.invalid/"}),
        )
        .unwrap_err();
    assert_eq!(none["code"], -32019);
    assert_eq!(none["message"], lines::GH_NOT_FOUND);
}

#[test]
fn the_repositories_command_opens_the_place_at_its_top() {
    let (git, mut host, _) = place_host();
    host.command("gh_repos", git.path(), &[]).unwrap();
    assert_eq!(
        host.seen.panel_sets[0]["place"],
        "github://example.invalid/"
    );
    assert_eq!(host.seen.panel_sets[0]["panel"], "active");
}
