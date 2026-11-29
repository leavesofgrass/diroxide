//! A new GitHub repository from marked entries: copied first, through
//! the host's own jobs, into a new folder in the other panel; the
//! originals never move. The fake gh and the real git push are
//! `publish.rs`'s.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::publish::{creating_gh, folder_with, pushed_files};
use super::support::host;
use diro_git::github::lines;

#[test]
fn marked_entries_are_copied_to_a_new_folder_in_the_other_panel_first() {
    let (git, mut host) = host();
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let work = folder_with(
        &git,
        "work",
        &[
            ("a.txt", "alpha\n"),
            ("b.txt", "beta\n"),
            ("sub/c.txt", "gamma\n"),
        ],
    );
    let out = git.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    host.other = Some(out.clone());
    host.answers
        .push_back(json!({"values": {"name": "bundle"}}));
    host.answers.push_back(json!({"answer": true}));
    host.command("gh_repo_marked", &work, &["a.txt", "sub/"])
        .unwrap();
    let form = host.seen.forms[0].clone();
    assert!(
        form["summary"]
            .as_str()
            .unwrap()
            .starts_with("Copies 2 entries into a new folder in the other panel")
    );
    assert_eq!(form["fields"][0]["default"], "work");
    // The host's own jobs made the folder and copied into it.
    assert_eq!(PathBuf::from(&host.seen.mkdirs[0]), out.join("bundle"));
    assert_eq!(host.seen.copies[0]["items"].as_array().unwrap().len(), 2);
    assert_eq!(
        PathBuf::from(host.seen.copies[0]["to"].as_str().unwrap()),
        out.join("bundle")
    );
    assert!(out.join("bundle").join("a.txt").exists());
    assert!(out.join("bundle").join("sub").join("c.txt").exists());
    assert!(!out.join("bundle").join("b.txt").exists());
    // The originals never move.
    assert!(work.join("a.txt").exists());
    assert!(work.join("sub").join("c.txt").exists());
    assert!(!work.join(".git").exists());
    assert_eq!(
        host.seen.asked[0]["title"],
        "New repository: private, 2 files, 12 bytes"
    );
    assert_eq!(host.seen.asked[0]["destructive"], true);
    let bare = git.path().join("remote-bundle.git");
    assert_eq!(pushed_files(&git, &bare), "a.txt\nsub/c.txt\n");
    assert!(
        host.seen
            .all_said()
            .contains("New repository pushed: 2 files")
    );
    assert_eq!(created.lock().unwrap().len(), 1);
}

#[test]
fn nothing_marked_a_taken_name_or_a_repository_there_is_refused_first() {
    let (git, mut host) = host();
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let work = folder_with(&git, "work", &[("a.txt", "alpha\n")]);
    host.command("gh_repo_marked", &work, &[]).unwrap();
    assert_eq!(host.seen.last_said(), lines::MARK_ENTRIES);
    assert_eq!(lines::MARK_ENTRIES.chars().count(), 30);
    // A folder of that name in the other panel already.
    let out = git.path().join("out");
    std::fs::create_dir_all(out.join("bundle")).unwrap();
    host.other = Some(out.clone());
    host.answers
        .push_back(json!({"values": {"name": "bundle"}}));
    host.command("gh_repo_marked", &work, &["a.txt"]).unwrap();
    assert_eq!(
        host.seen.last_said(),
        "A folder named bundle is here already"
    );
    // The other panel inside a repository: refused before the form.
    let repo = git.repo("inside");
    host.other = Some(repo);
    let forms = host.seen.forms.len();
    host.command("gh_repo_marked", &work, &["a.txt"]).unwrap();
    assert_eq!(host.seen.last_said(), lines::INSIDE_REPOSITORY);
    assert_eq!(host.seen.forms.len(), forms);
    assert!(host.seen.mkdirs.is_empty());
    assert!(created.lock().unwrap().is_empty());
}
