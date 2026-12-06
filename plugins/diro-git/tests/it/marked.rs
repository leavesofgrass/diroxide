//! A new GitHub repository from marked entries: listed and scanned
//! first, then the one question, and only after its Yes copied, through
//! the host's own jobs, into a new folder in the other panel; the
//! originals never move. The fake gh and the real git push are
//! `publish.rs`'s.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde_json::json;

use super::publish::{
    creating_gh, folder_with, no_throwaway_left, nothing_acted_before_the_question, pushed_files,
    snapshot,
};
use super::support::{FakeHost, Git, host};
use diro_git::github::lines;
use diro_git::lines as git_lines;

fn cells(line: &str) -> usize {
    line.chars().count()
}

#[test]
fn marked_entries_are_copied_to_a_new_folder_only_after_the_yes() {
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
    assert_eq!(form["summary"], lines::copy_summary(2));
    assert!(
        form["summary"]
            .as_str()
            .unwrap()
            .starts_with("Asks before anything is copied, made or sent.")
    );
    assert_eq!(form["fields"][0]["default"], "work");
    // The one question, starting on No, says each act.
    let question = host.seen.asked[0].clone();
    assert_eq!(question["title"], lines::COPY_TITLE);
    assert_eq!(cells(lines::COPY_TITLE), 33);
    assert_eq!(question["destructive"], true);
    assert_eq!(question["message"][0], "Copies 2 entries into bundle");
    assert_eq!(question["message"][1], lines::THERE_NEW_REPO);
    assert_eq!(
        question["message"][2],
        "On GitHub: private, 2 files, 12 bytes"
    );
    assert_eq!(question["message"][3], lines::PRIVATE);
    // Nothing made, copied or committed before it.
    nothing_acted_before_the_question(&git, &host);
    // The host's own jobs made the folder and copied into it, after.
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
    let bare = git.path().join("remote-bundle.git");
    assert_eq!(pushed_files(&git, &bare), "a.txt\nsub/c.txt\n");
    assert!(
        host.seen
            .all_said()
            .contains("New repository pushed: 2 files")
    );
    assert_eq!(created.lock().unwrap().len(), 1);
    no_throwaway_left(&git);
}

#[test]
fn a_no_copies_nothing_and_leaves_the_other_panel_as_it_was() {
    let (git, mut host) = host();
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let work = folder_with(&git, "work", &[("a.txt", "alpha\n"), ("b.txt", "beta\n")]);
    let out = folder_with(&git, "out", &[("kept.txt", "kept\n")]);
    host.other = Some(out.clone());
    let (work_before, out_before) = (snapshot(&work), snapshot(&out));
    host.answers
        .push_back(json!({"values": {"name": "bundle"}}));
    host.answers.push_back(json!({"answer": false}));
    host.command("gh_repo_marked", &work, &["a.txt", "b.txt"])
        .unwrap();
    assert_eq!(host.seen.last_said(), lines::NOTHING_COPIED);
    assert_eq!(cells(lines::NOTHING_COPIED), 33);
    assert!(host.seen.mkdirs.is_empty());
    assert!(host.seen.copies.is_empty());
    assert_eq!(snapshot(&out), out_before);
    assert_eq!(snapshot(&work), work_before);
    assert!(!host.seen.ran("commit"));
    assert!(created.lock().unwrap().is_empty());
    nothing_acted_before_the_question(&git, &host);
    no_throwaway_left(&git);
}

#[test]
fn a_marked_repository_or_link_is_refused_before_the_form() {
    let (git, mut host) = host();
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let work = folder_with(&git, "work", &[("a.txt", "alpha\n")]);
    // A repository of its own inside a marked folder.
    let nested = work.join("lib").join("inner");
    std::fs::create_dir_all(&nested).unwrap();
    git.run(&nested, &["init", "-q", "--initial-branch=main"]);
    std::fs::write(nested.join("x.txt"), "x\n").unwrap();
    let out = git.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    host.other = Some(out.clone());
    host.command("gh_repo_marked", &work, &["lib/"]).unwrap();
    assert_eq!(host.seen.last_said(), lines::LINK_OR_REPO);
    assert_eq!(cells(lines::LINK_OR_REPO), 39);
    assert!(host.seen.forms.is_empty());
    assert!(host.seen.asked.is_empty());
    assert!(host.seen.mkdirs.is_empty());
    // A link, where this system lets the test make one.
    #[cfg(unix)]
    let link = std::os::unix::fs::symlink(work.join("a.txt"), work.join("to-a"));
    #[cfg(windows)]
    let link = std::os::windows::fs::symlink_file(work.join("a.txt"), work.join("to-a"));
    if link.is_ok() {
        host.command("gh_repo_marked", &work, &["to-a"]).unwrap();
        assert_eq!(host.seen.last_said(), lines::LINK_OR_REPO);
        assert!(host.seen.forms.is_empty());
    }
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
    assert!(created.lock().unwrap().is_empty());
    no_throwaway_left(&git);
}

#[test]
fn with_no_name_or_email_set_marked_entries_are_refused_first() {
    assert!(super::support::git_found());
    let git = Arc::new(Git::without_identity());
    let mut host = FakeHost::start(Arc::clone(&git));
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let work = folder_with(&git, "work", &[("a.txt", "alpha\n")]);
    let out = git.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    host.other = Some(out.clone());
    host.command("gh_repo_marked", &work, &["a.txt"]).unwrap();
    let said: Vec<&str> = host.seen.said.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(said, [git_lines::NO_IDENTITY, git_lines::SET_IDENTITY]);
    assert!(host.seen.forms.is_empty());
    assert!(host.seen.mkdirs.is_empty());
    assert!(!host.seen.ran("init"));
    assert_eq!(std::fs::read_dir(&out).unwrap().count(), 0);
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
    no_throwaway_left(&git);
}

#[test]
fn a_new_folder_made_at_the_question_stops_before_any_copy() {
    let (git, mut host) = host();
    let created = Arc::new(Mutex::new(Vec::new()));
    host.gh = Some(creating_gh(&git, &created));
    let work = folder_with(&git, "work", &[("a.txt", "alpha\n")]);
    let out = git.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    host.other = Some(out.clone());
    let late = out.join("bundle");
    host.while_asked = Some(Box::new(move || {
        std::fs::create_dir_all(&late).unwrap();
    }));
    host.answers
        .push_back(json!({"values": {"name": "bundle"}}));
    host.answers.push_back(json!({"answer": true}));
    host.command("gh_repo_marked", &work, &["a.txt"]).unwrap();
    assert_eq!(host.seen.last_said(), lines::FOLDER_CHANGED);
    assert!(host.seen.mkdirs.is_empty());
    assert!(host.seen.copies.is_empty());
    assert_eq!(std::fs::read_dir(out.join("bundle")).unwrap().count(), 0);
    assert!(created.lock().unwrap().is_empty());
    no_throwaway_left(&git);
}
