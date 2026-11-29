//! New GitHub repositories through the fake host, real git under the
//! placeholder identity, and a fake GitHub CLI whose `repo create` makes
//! a bare repository of the test's own and adds it as a `file://`
//! remote, as gh adds its remote. The push is real git to that folder;
//! nothing reaches a network and no real gh runs.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use diroxide_core::format::within_cells;
use serde_json::{Value, json};

use super::support::{Git, host, ran, signed_in_gh, slashed};
use diro_git::github::lines;

fn cells(line: &str) -> usize {
    line.chars().count()
}

/// A fake gh whose `repo create` makes `remote-NAME.git` beside the
/// test's repositories and adds it to the run's folder as `origin`; the
/// arguments of each create are kept.
pub fn creating_gh(
    git: &Arc<Git>,
    created: &Arc<Mutex<Vec<Vec<String>>>>,
) -> super::support::FakeGh {
    let git = Arc::clone(git);
    let created = Arc::clone(created);
    signed_in_gh(move |args: &[String], params: &Value| {
        let line = args.join(" ");
        if line == "api user/orgs --jq .[].login" {
            return ran(0, "example-team\n", "");
        }
        if args.starts_with(&["repo".to_owned(), "create".to_owned()]) {
            created.lock().unwrap().push(args.to_vec());
            let name = args[2].rsplit('/').next().unwrap().to_owned();
            let cwd = PathBuf::from(params["cwd"].as_str().unwrap());
            let bare_name = format!("remote-{name}.git");
            git.run(
                git.path(),
                &["init", "-q", "--bare", "--initial-branch=main", &bare_name],
            );
            let address = format!("file://{}", slashed(&git.path().join(&bare_name)));
            git.run(&cwd, &["remote", "add", "origin", &address]);
            return ran(
                0,
                &format!("https://example.invalid/ada-example/{name}\n"),
                "",
            );
        }
        ran(1, "", &format!("unexpected: {line}"))
    })
}

/// A folder of the test's own with these files in it.
pub fn folder_with(git: &Git, name: &str, files: &[(&str, &str)]) -> PathBuf {
    let folder = git.path().join(name);
    for (path, text) in files {
        let path = folder.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    folder
}

/// The files a bare repository's `main` holds, one a line.
pub fn pushed_files(git: &Git, bare: &Path) -> String {
    git.run(bare, &["ls-tree", "-r", "--name-only", "main"])
}

#[test]
fn a_folder_becomes_a_private_repository_after_a_question_that_starts_on_no() {
    let (git, mut host) = host();
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let folder = folder_with(
        &git,
        "notes",
        &[
            ("README.md", "# Notes\n"),
            ("src/lib.rs", "pub fn a() {}\n"),
        ],
    );
    host.answers.push_back(json!({"values": {"name": "notes"}}));
    host.answers.push_back(json!({"answer": true}));
    host.command("gh_repo_new", &folder, &[]).unwrap();
    // The form: the name first, the folder's; Private the default; the
    // owners say "Your account", never a name.
    let form = host.seen.forms[0].clone();
    assert_eq!(form["focus"], "name");
    assert_eq!(form["fields"][0]["default"], "notes");
    assert_eq!(form["fields"][1]["default"], lines::PRIVATE);
    assert_eq!(
        form["fields"][3]["choices"],
        json!(["Your account", "example-team"])
    );
    assert_eq!(form["summary"], lines::NEW_FOLDER_SUMMARY);
    // The question: what changes and where, starting on No.
    let question = host.seen.asked[0].clone();
    assert_eq!(
        question["title"],
        "New repository: private, 2 files, 22 bytes"
    );
    assert!(within_cells(
        question["title"].as_str().unwrap(),
        "New repository: private, 2 files"
    ));
    assert_eq!(question["destructive"], true);
    assert_eq!(question["message"][0], lines::PRIVATE);
    assert_eq!(question["message"][1], "Owner: Your account");
    assert_eq!(question["message"][2], "Name: notes");
    assert_eq!(question["message"][3], "Sends the branch main");
    // gh made it from the folder, with origin as its remote; git pushed.
    let args = created.lock().unwrap()[0].clone();
    assert_eq!(&args[..4], ["repo", "create", "notes", "--private"]);
    assert_eq!(args[4], "--source");
    assert_eq!(PathBuf::from(&args[5]), folder);
    assert_eq!(&args[6..], ["--remote", "origin"]);
    let said: Vec<&str> = host.seen.said.iter().map(|(t, _)| t.as_str()).collect();
    let at = said.len() - 2;
    assert_eq!(said[at], "New repository pushed: 2 files");
    assert_eq!(cells(said[at]), 30);
    assert_eq!(
        said[at + 1],
        "Address: https://example.invalid/ada-example/notes"
    );
    let bare = git.path().join("remote-notes.git");
    assert_eq!(pushed_files(&git, &bare), "README.md\nsrc/lib.rs\n");
    assert_eq!(
        git.run(&folder, &["rev-parse", "--abbrev-ref", "main@{upstream}"])
            .trim(),
        "origin/main"
    );
    // The push said its progress in words at the host's interval.
    assert!(host.seen.progress.iter().any(|p| p["kind"] == "begin"));
}

#[test]
fn a_public_one_names_what_looks_like_a_secret_and_a_no_sends_nothing() {
    let (git, mut host) = host();
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let token = format!("TOKEN=gh{}_{}\n", "p", "B".repeat(36));
    let folder = folder_with(
        &git,
        "tools",
        &[
            ("README.md", "# Tools\n"),
            (".env", "KEY=1\n"),
            ("conf/settings.txt", &token),
        ],
    );
    host.answers
        .push_back(json!({"values": {"name": "tools", "visibility": lines::PUBLIC}}));
    host.answers.push_back(json!({"answer": false}));
    host.command("gh_repo_new", &folder, &[]).unwrap();
    let question = host.seen.asked[0].clone();
    assert!(
        question["title"]
            .as_str()
            .unwrap()
            .starts_with("New repository: public, 3 files")
    );
    assert_eq!(
        question["message"][0],
        "Found 2 files that look like secrets"
    );
    assert_eq!(cells(question["message"][0].as_str().unwrap()), 36);
    assert_eq!(question["message"][1], ".env: an environment file");
    assert_eq!(question["message"][2], "conf/settings.txt: a GitHub token");
    assert_eq!(
        question["message"][3],
        "Public: anyone online can read these"
    );
    assert_eq!(cells(question["message"][3].as_str().unwrap()), 36);
    assert_eq!(question["destructive"], true);
    // No: nothing sent, the folder stays a repository with its commit.
    assert!(created.lock().unwrap().is_empty());
    assert_eq!(host.seen.last_said(), lines::NOTHING_SENT_KEPT);
    assert_eq!(cells(lines::NOTHING_SENT_KEPT), 40);
    assert!(folder.join(".git").exists());
    // The token's text was never said or passed anywhere.
    assert!(!host.seen.all_said().contains(&"B".repeat(36)));
    assert!(
        !host
            .seen
            .tools
            .iter()
            .any(|args| args.iter().any(|a| a.contains(&"B".repeat(36))))
    );
}

#[test]
fn a_repository_with_a_remote_or_a_folder_inside_one_is_refused() {
    let (git, mut host) = host();
    host.gh = Some(signed_in_gh(|_: &[String], _: &Value| ran(0, "", "")));
    let repo = git.repo("work");
    git.remote_for(&repo, "origin.git");
    host.command("gh_repo_new", &repo, &[]).unwrap();
    assert_eq!(host.seen.said[0].0, lines::REMOTE_SET);
    assert_eq!(host.seen.said[1].0, lines::USE_PUSH);
    let inner = repo.join("sub");
    std::fs::create_dir_all(&inner).unwrap();
    host.command("gh_repo_new", &inner, &[]).unwrap();
    assert_eq!(host.seen.last_said(), lines::INSIDE_REPOSITORY);
    assert_eq!(cells(lines::INSIDE_REPOSITORY), 39);
    let empty = git.path().join("empty");
    std::fs::create_dir_all(&empty).unwrap();
    host.command("gh_repo_new", &empty, &[]).unwrap();
    assert_eq!(host.seen.last_said(), lines::NOTHING_TO_SEND);
    assert!(host.seen.forms.is_empty());
}

#[test]
fn gh_s_refusal_is_said_in_its_own_words_and_nothing_is_pushed() {
    let (git, mut host) = host();
    host.gh = Some(signed_in_gh(|args: &[String], _: &Value| {
        if args.iter().any(|a| a == "create") {
            ran(
                1,
                "",
                "GraphQL: Name already exists on this account (createRepository)\n",
            )
        } else {
            ran(0, "", "")
        }
    }));
    let repo = git.repo("work");
    host.answers.push_back(json!({"values": {}}));
    host.answers.push_back(json!({"answer": true}));
    host.command("gh_repo_new", &repo, &[]).unwrap();
    assert_eq!(
        host.seen.last_said(),
        "Repository not made: GraphQL: Name already exists on this account (createRepository)"
    );
    assert!(!host.seen.ran("push"));
}
