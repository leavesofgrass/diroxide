//! New GitHub repositories through the fake host, real git under the
//! placeholder identity, and a fake GitHub CLI whose `repo create` makes
//! a bare repository of the test's own and adds it as a `file://`
//! remote, as gh adds its remote. The push is real git to that folder;
//! nothing reaches a network and no real gh runs.
//!
//! Lane GH2's safety rules, each held here: nothing in the folder changes
//! and nothing is sent before the one Yes; the scan comes first in the
//! question; a No, an Escape or a refusal leaves the folder exactly as it
//! was; what is sent is what was listed and scanned, by name and content;
//! the only folder the plugin removes is its own throwaway one; and no
//! identity is ever guessed.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::support::{FakeHost, Git, host, ran, signed_in_gh, slashed};
use diro_git::github::lines;
use diro_git::lines as git_lines;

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

/// Every name under a folder and every file's bytes: a folder is a name
/// with no bytes.
pub fn snapshot(folder: &Path) -> BTreeMap<PathBuf, Option<Vec<u8>>> {
    let mut out = BTreeMap::new();
    let mut stack = vec![folder.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(folder).unwrap().to_path_buf();
            if path.is_dir() {
                out.insert(relative, None);
                stack.push(path);
            } else {
                out.insert(relative, Some(std::fs::read(&path).unwrap()));
            }
        }
    }
    out
}

/// Rule 8: the test's state folder holds no throwaway folder of a flow.
pub fn no_throwaway_left(git: &Git) {
    let state = git.path().join("state");
    if let Ok(entries) = std::fs::read_dir(&state) {
        for entry in entries {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            assert!(
                !name.starts_with("github-list-"),
                "the throwaway {name} was left"
            );
        }
    }
}

/// Rule 4, the order: before the first question, no `init`, `add` or
/// `commit` but the one `init` in the state folder, no write, no folder
/// made and no copy; gh only read.
pub fn nothing_acted_before_the_question(git: &Git, host: &FakeHost) {
    let state = slashed(&git.path().join("state"));
    let (before, _) = host.seen.around_question();
    for event in &before {
        match event.kind {
            "git" => {
                let in_state = slashed(Path::new(&event.place)).starts_with(&state);
                for word in ["init", "add", "commit", "push", "remote"] {
                    assert!(
                        !event.git(word) || (word == "init" && in_state),
                        "git {word} ran before the question: {event:?}"
                    );
                }
            }
            "gh" => {
                let line = event.args.join(" ");
                assert!(
                    line == "--version"
                        || line == "auth status"
                        || line.starts_with("api user/orgs"),
                    "gh {line} ran before the question"
                );
            }
            "write" | "mkdir" | "copy" => panic!("{} before the question", event.kind),
            _ => {}
        }
    }
}

#[test]
fn the_listing_changes_nothing_and_honors_the_folder_s_ignore_file() {
    let (git, mut host) = host();
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let folder = folder_with(
        &git,
        "notes",
        &[
            (".gitignore", ".env\n"),
            (".env", "KEY=1\n"),
            ("README.md", "# Notes\n"),
            ("src/lib.rs", "pub fn a() {}\n"),
        ],
    );
    let before = snapshot(&folder);
    host.answers.push_back(json!({"values": {"name": "notes"}}));
    host.answers.push_back(json!({"answer": false}));
    host.command("gh_repo_new", &folder, &[]).unwrap();
    // Name for name and byte for byte the same: no .git, nothing new.
    assert_eq!(snapshot(&folder), before);
    // The list held the two files and .gitignore, not the ignored .env,
    // which is neither named nor counted.
    let question = host.seen.asked[0].clone();
    assert_eq!(question["title"], lines::MAKE_HERE_TITLE);
    assert_eq!(cells(lines::MAKE_HERE_TITLE), 37);
    assert_eq!(question["destructive"], true);
    let message: Vec<&str> = question["message"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap())
        .collect();
    assert_eq!(message[0], lines::HERE_NEW_REPO);
    assert_eq!(message[1], "On GitHub: private, 3 files, 27 bytes");
    assert_eq!(cells(message[1]), 37);
    assert!(!message.iter().any(|l| l.contains(".env")));
    // The only init before the question was the throwaway's; it is gone.
    nothing_acted_before_the_question(&git, &host);
    assert!(host.seen.events.iter().any(|e| e.git("init")));
    no_throwaway_left(&git);
    assert!(created.lock().unwrap().is_empty());
    assert_eq!(host.seen.last_said(), lines::NOTHING_MADE);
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
    // The question names both acts, starting on No.
    let question = host.seen.asked[0].clone();
    assert_eq!(question["title"], lines::MAKE_HERE_TITLE);
    assert_eq!(question["destructive"], true);
    assert_eq!(question["message"][0], lines::HERE_NEW_REPO);
    assert_eq!(
        question["message"][1],
        "On GitHub: private, 2 files, 22 bytes"
    );
    assert_eq!(question["message"][2], lines::PRIVATE);
    assert_eq!(question["message"][3], "Owner: Your account");
    assert_eq!(question["message"][4], "Name: notes");
    assert_eq!(question["message"][5], "Sends the branch main");
    // The order: every act after the question.
    nothing_acted_before_the_question(&git, &host);
    let (_, after) = host.seen.around_question();
    let folder_text = folder.display().to_string();
    for word in ["init", "add", "commit"] {
        assert!(
            after.iter().any(|e| e.git(word) && e.place == folder_text),
            "git {word} in the folder after the question"
        );
    }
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
    // The pushed files are the listed files.
    let bare = git.path().join("remote-notes.git");
    assert_eq!(pushed_files(&git, &bare), "README.md\nsrc/lib.rs\n");
    assert_eq!(
        git.run(&folder, &["rev-parse", "--abbrev-ref", "main@{upstream}"])
            .trim(),
        "origin/main"
    );
    // The push said its progress in words at the host's interval.
    assert!(host.seen.progress.iter().any(|p| p["kind"] == "begin"));
    no_throwaway_left(&git);
}

#[test]
fn a_template_s_gitignore_is_said_listed_and_sent_as_shown() {
    let (git, mut host) = host();
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let folder = folder_with(
        &git,
        "crate",
        &[("main.rs", "fn main() {}\n"), ("target/out.bin", "built\n")],
    );
    host.answers
        .push_back(json!({"values": {"name": "crate", "template": "Rust"}}));
    host.answers.push_back(json!({"answer": true}));
    host.command("gh_repo_new", &folder, &[]).unwrap();
    let question = host.seen.asked[0].clone();
    assert_eq!(question["message"][0], lines::HERE_NEW_REPO);
    assert_eq!(question["message"][1], lines::ADDS_IGNORE_HERE);
    assert_eq!(cells(lines::ADDS_IGNORE_HERE), 27);
    // The template's patterns kept target out of the list: main.rs and
    // the .gitignore still to be written.
    assert!(
        question["message"][2]
            .as_str()
            .unwrap()
            .starts_with("On GitHub: private, 2 files")
    );
    let bare = git.path().join("remote-crate.git");
    assert_eq!(pushed_files(&git, &bare), ".gitignore\nmain.rs\n");
    assert!(
        host.seen
            .all_said()
            .contains("New repository pushed: 2 files")
    );
    no_throwaway_left(&git);
}

#[test]
fn a_public_one_names_what_looks_like_a_secret_and_a_no_changes_nothing() {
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
    let before = snapshot(&folder);
    host.answers
        .push_back(json!({"values": {"name": "tools", "visibility": lines::PUBLIC}}));
    host.answers.push_back(json!({"answer": false}));
    host.command("gh_repo_new", &folder, &[]).unwrap();
    let question = host.seen.asked[0].clone();
    // What the scan found comes first; a .env that is not ignored is
    // named first.
    assert_eq!(
        question["message"][0],
        "Found 2 files that look like secrets"
    );
    assert_eq!(cells(question["message"][0].as_str().unwrap()), 36);
    assert_eq!(question["message"][1], ".env: an environment file");
    assert_eq!(question["message"][2], "conf/settings.txt: a GitHub token");
    assert_eq!(question["message"][3], lines::HERE_NEW_REPO);
    assert!(
        question["message"][4]
            .as_str()
            .unwrap()
            .starts_with("On GitHub: public, 3 files")
    );
    assert_eq!(
        question["message"][5],
        "Public: anyone online can read these"
    );
    assert_eq!(question["destructive"], true);
    // No: nothing made, nothing sent, the folder exactly as it was.
    assert!(created.lock().unwrap().is_empty());
    assert_eq!(host.seen.last_said(), lines::NOTHING_MADE);
    assert_eq!(cells(lines::NOTHING_MADE), 38);
    assert_eq!(snapshot(&folder), before);
    assert!(!folder.join(".git").exists());
    nothing_acted_before_the_question(&git, &host);
    assert!(!host.seen.events.iter().any(|e| e.git("commit")));
    no_throwaway_left(&git);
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
fn an_escape_at_the_question_changes_nothing() {
    let (git, mut host) = host();
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let folder = folder_with(&git, "notes", &[("README.md", "# Notes\n")]);
    let before = snapshot(&folder);
    host.answers.push_back(json!({"values": {"name": "notes"}}));
    // No answer queued: the question gets an Escape.
    host.command("gh_repo_new", &folder, &[]).unwrap();
    assert_eq!(host.seen.asked.len(), 1);
    assert_eq!(host.seen.last_said(), lines::NOTHING_MADE);
    assert_eq!(snapshot(&folder), before);
    assert!(created.lock().unwrap().is_empty());
    nothing_acted_before_the_question(&git, &host);
    no_throwaway_left(&git);
}

#[test]
fn with_no_name_or_email_set_nothing_is_made_and_nothing_asked() {
    assert!(super::support::git_found());
    let git = Arc::new(Git::without_identity());
    let mut host = FakeHost::start(Arc::clone(&git));
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let folder = folder_with(&git, "notes", &[("README.md", "# Notes\n")]);
    let before = snapshot(&folder);
    host.answers.push_back(json!({"values": {"name": "notes"}}));
    host.answers.push_back(json!({"answer": true}));
    host.command("gh_repo_new", &folder, &[]).unwrap();
    let said: Vec<&str> = host.seen.said.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(said, [git_lines::NO_IDENTITY, git_lines::SET_IDENTITY]);
    assert!(host.seen.forms.is_empty());
    assert!(host.seen.asked.is_empty());
    assert!(!host.seen.ran("init"));
    assert!(!host.seen.ran("commit"));
    assert_eq!(snapshot(&folder), before);
    assert!(created.lock().unwrap().is_empty());
    // An empty name is refused like an unset one.
    std::fs::write(
        git.path().join("home").join("gitconfig"),
        "[user]\n\tname = \n\temail = ada@example.invalid\n",
    )
    .unwrap();
    host.command("gh_repo_new", &folder, &[]).unwrap();
    assert_eq!(host.seen.last_said(), git_lines::SET_IDENTITY);
    assert!(host.seen.asked.is_empty());
    no_throwaway_left(&git);
}

#[test]
fn with_no_state_folder_nothing_is_listed_or_made() {
    assert!(super::support::git_found());
    let git = Arc::new(Git::new());
    let mut host = FakeHost::start_with_state(Arc::clone(&git), "");
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let folder = folder_with(&git, "notes", &[("README.md", "# Notes\n")]);
    let before = snapshot(&folder);
    host.answers.push_back(json!({"values": {"name": "notes"}}));
    host.answers.push_back(json!({"answer": true}));
    host.command("gh_repo_new", &folder, &[]).unwrap();
    assert_eq!(host.seen.last_said(), lines::NO_STATE_FOLDER);
    assert_eq!(cells(lines::NO_STATE_FOLDER), 35);
    assert!(host.seen.asked.is_empty());
    assert!(!host.seen.ran("init"));
    assert_eq!(snapshot(&folder), before);
}

#[test]
fn a_folder_changed_at_the_question_stops_before_any_act() {
    let (git, mut host) = host();
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let folder = folder_with(&git, "notes", &[("README.md", "# Notes\n")]);
    let late = folder.join(".git");
    host.while_asked = Some(Box::new(move || {
        std::fs::create_dir_all(&late).unwrap();
    }));
    host.answers.push_back(json!({"values": {"name": "notes"}}));
    host.answers.push_back(json!({"answer": true}));
    host.command("gh_repo_new", &folder, &[]).unwrap();
    assert_eq!(host.seen.last_said(), lines::FOLDER_CHANGED);
    assert_eq!(cells(lines::FOLDER_CHANGED), 37);
    let (_, after) = host.seen.around_question();
    assert!(!after.iter().any(|e| e.git("init") || e.git("add")));
    assert!(!after.iter().any(|e| e.kind == "write" || e.kind == "copy"));
    assert!(created.lock().unwrap().is_empty());
    assert_eq!(std::fs::read_dir(folder.join(".git")).unwrap().count(), 0);
    no_throwaway_left(&git);
}

#[test]
fn a_file_changed_or_added_at_the_question_is_never_sent() {
    for change in ["overwrite", "add"] {
        let (git, mut host) = host();
        let created = Arc::new(Mutex::new(Vec::new()));
        host.gh = Some(creating_gh(&git, &created));
        let folder = folder_with(
            &git,
            "notes",
            &[("README.md", "# Notes\n"), ("plain.txt", "clean\n")],
        );
        let token = format!("TOKEN=gh{}_{}\n", "p", "C".repeat(36));
        let inside = folder.clone();
        host.while_asked = Some(Box::new(move || {
            if change == "overwrite" {
                std::fs::write(inside.join("plain.txt"), &token).unwrap();
            } else {
                std::fs::write(inside.join("late.txt"), "late\n").unwrap();
            }
        }));
        host.answers.push_back(json!({"values": {"name": "notes"}}));
        host.answers.push_back(json!({"answer": true}));
        host.command("gh_repo_new", &folder, &[]).unwrap();
        // The question showed no secret; the commit differs from what
        // was shown, so gh create is never called.
        assert_eq!(host.seen.asked[0]["message"][0], lines::HERE_NEW_REPO);
        assert!(created.lock().unwrap().is_empty(), "{change}");
        assert!(
            !host
                .seen
                .events
                .iter()
                .any(|e| e.kind == "gh" && e.args.iter().any(|a| a == "create"))
        );
        let said: Vec<&str> = host.seen.said.iter().map(|(t, _)| t.as_str()).collect();
        let at = said.len() - 2;
        assert_eq!(said[at], lines::FILES_CHANGED, "{change}");
        assert_eq!(cells(lines::FILES_CHANGED), 40);
        assert_eq!(said[at + 1], lines::LOCAL_STAYS);
        assert_eq!(cells(lines::LOCAL_STAYS), 32);
        assert!(!host.seen.ran("push"));
        no_throwaway_left(&git);
    }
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

/// A fake gh that refuses every `repo create`.
fn refusing_gh() -> super::support::FakeGh {
    signed_in_gh(|args: &[String], _: &Value| {
        if args.iter().any(|a| a == "create") {
            ran(
                1,
                "",
                "GraphQL: Name already exists on this account (createRepository)\n",
            )
        } else {
            ran(0, "", "")
        }
    })
}

#[test]
fn gh_s_refusal_is_said_in_its_own_words_and_nothing_is_pushed() {
    let (git, mut host) = host();
    host.gh = Some(refusing_gh());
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

#[test]
fn after_a_yes_gh_s_refusal_says_the_local_repository_stays() {
    let (git, mut host) = host();
    host.gh = Some(refusing_gh());
    let folder = folder_with(&git, "notes", &[("README.md", "# Notes\n")]);
    host.answers.push_back(json!({"values": {"name": "notes"}}));
    host.answers.push_back(json!({"answer": true}));
    host.command("gh_repo_new", &folder, &[]).unwrap();
    let said: Vec<&str> = host.seen.said.iter().map(|(t, _)| t.as_str()).collect();
    let at = said.len() - 2;
    assert_eq!(
        said[at],
        "Repository not made: GraphQL: Name already exists on this account (createRepository)"
    );
    assert_eq!(said[at + 1], lines::LOCAL_STAYS);
    // The local repository is there, with its commit; nothing pushed.
    assert!(folder.join(".git").is_dir());
    git.run(&folder, &["rev-parse", "--verify", "HEAD"]);
    assert!(!host.seen.ran("push"));
    no_throwaway_left(&git);
}
