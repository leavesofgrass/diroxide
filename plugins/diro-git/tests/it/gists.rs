//! Gists through the fake host and a fake GitHub CLI that answers with
//! recorded text: posting starts on No and says what it changes, a binary
//! file is refused before any question, and the list, the viewer and the
//! delete question say the description first. No gh runs and nothing
//! reaches a network.

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use super::support::{host, ran, signed_in_gh};
use diro_git::github::lines;

fn cells(line: &str) -> usize {
    line.chars().count()
}

/// Every gh call's arguments, for the checks below.
fn gh_calls(host: &super::support::FakeHost) -> Vec<Vec<String>> {
    host.seen
        .gh_calls
        .iter()
        .map(|p| {
            p["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap().to_owned())
                .collect()
        })
        .collect()
}

#[test]
fn posting_asks_first_starting_on_no_and_says_the_address_after() {
    let (git, mut host) = host();
    let folder = git.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("notes.txt"), "one\ntwo\n").unwrap();
    std::fs::write(folder.join("run.sh"), "echo hello\n").unwrap();
    let posted = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
    let kept = Arc::clone(&posted);
    host.gh = Some(signed_in_gh(move |args: &[String], _: &Value| {
        if args.starts_with(&["gist".to_owned(), "create".to_owned()]) {
            kept.lock().unwrap().push(args.to_vec());
            return ran(
                0,
                "https://gist.example.invalid/aa11\n",
                "- Creating gist with multiple files\n\u{2713} Created secret gist notes.txt\n",
            );
        }
        ran(1, "", "unexpected")
    }));
    // The form's answer: a description, the secret default kept; then the
    // question answered No.
    host.answers.push_back(
        json!({"values": {"description": "notes for the net", "visibility": lines::SECRET_GIST}}),
    );
    host.answers.push_back(json!({"answer": false}));
    let cancelled = host.command("gh_gist", &folder, &["notes.txt", "run.sh"]);
    assert!(cancelled.is_err());
    let form = host.seen.forms[0].clone();
    assert_eq!(form["focus"], "description");
    assert_eq!(form["fields"][1]["default"], lines::SECRET_GIST);
    assert_eq!(form["summary"], "notes.txt, 8 bytes; run.sh, 11 bytes");
    let question = host.seen.asked[0].clone();
    assert_eq!(question["title"], "Post 2 files as a secret gist?");
    assert_eq!(cells(question["title"].as_str().unwrap()), 30);
    assert_eq!(question["destructive"], true);
    assert_eq!(question["message"][0], lines::SECRET_GIST);
    assert_eq!(question["message"][1], "notes.txt, 8 bytes");
    // A no sends nothing.
    assert!(posted.lock().unwrap().is_empty());

    // The same, answered yes.
    host.answers.push_back(
        json!({"values": {"description": "notes for the net", "visibility": lines::SECRET_GIST}}),
    );
    host.answers.push_back(json!({"answer": true}));
    host.command("gh_gist", &folder, &["notes.txt", "run.sh"])
        .unwrap();
    let said: Vec<&str> = host.seen.said.iter().map(|(t, _)| t.as_str()).collect();
    let at = said.len() - 2;
    assert_eq!(said[at], "Gist posted: secret, 2 files");
    assert_eq!(cells(said[at]), 28);
    assert_eq!(said[at + 1], "Address: https://gist.example.invalid/aa11");
    let args = posted.lock().unwrap()[0].clone();
    assert_eq!(
        &args[..4],
        ["gist", "create", "--desc", "notes for the net"]
    );
    assert_eq!(args[4], "--");
    assert!(args[5].ends_with("notes.txt"));
    assert!(!args.iter().any(|a| a == "--public"));
    assert!(!args.iter().any(|a| a.contains("one\ntwo")));
}

#[test]
fn public_is_said_and_passed_only_when_chosen() {
    let (git, mut host) = host();
    let folder = git.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("notes.txt"), "one\n").unwrap();
    host.gh = Some(signed_in_gh(|args: &[String], _: &Value| {
        if args.iter().any(|a| a == "create") {
            ran(0, "https://gist.example.invalid/bb22\n", "")
        } else {
            ran(1, "", "unexpected")
        }
    }));
    host.answers
        .push_back(json!({"values": {"description": "", "visibility": lines::PUBLIC_GIST}}));
    host.answers.push_back(json!({"answer": true}));
    host.command("gh_gist", &folder, &["notes.txt"]).unwrap();
    assert_eq!(host.seen.asked[0]["title"], "Post 1 file as a public gist?");
    assert_eq!(host.seen.asked[0]["message"][0], lines::PUBLIC_GIST);
    let calls = gh_calls(&host);
    let create = calls
        .iter()
        .find(|c| c.iter().any(|a| a == "create"))
        .unwrap();
    assert_eq!(&create[..3], ["gist", "create", "--public"]);
    assert!(host.seen.all_said().contains("Gist posted: public, 1 file"));
}

#[test]
fn a_binary_file_or_a_folder_is_refused_before_any_question() {
    let (git, mut host) = host();
    let folder = git.path().join("work");
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::write(folder.join("logo.png"), b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR").unwrap();
    std::fs::write(folder.join("notes.txt"), "one\n").unwrap();
    host.gh = Some(signed_in_gh(|_: &[String], _: &Value| {
        ran(1, "", "unexpected")
    }));
    host.command("gh_gist", &folder, &["notes.txt", "logo.png"])
        .unwrap();
    assert_eq!(host.seen.said[0].0, "Binary file refused: logo.png");
    assert_eq!(cells(&host.seen.said[0].0), 29);
    assert_eq!(host.seen.said[1].0, lines::TEXT_ONLY);
    host.command("gh_gist", &folder, &["src/"]).unwrap();
    assert_eq!(host.seen.last_said(), "A folder cannot go in a gist: src");
    assert!(host.seen.forms.is_empty());
    assert!(host.seen.asked.is_empty());
    // gh was never asked anything for a refused post.
    assert!(host.seen.gh_calls.is_empty());
}

#[test]
fn gh_s_refusal_is_said_in_its_own_words_after_the_house_s() {
    let (git, mut host) = host();
    let folder = git.path().join("work");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("notes.txt"), "one\n").unwrap();
    host.gh = Some(signed_in_gh(|_: &[String], _: &Value| {
        ran(
            1,
            "",
            "- Creating gist notes.txt\nX Failed to create gist: HTTP 422: Validation Failed\n",
        )
    }));
    host.answers.push_back(json!({"values": {}}));
    host.answers.push_back(json!({"answer": true}));
    host.command("gh_gist", &folder, &["notes.txt"]).unwrap();
    assert_eq!(
        host.seen.last_said(),
        "Gist not posted: Failed to create gist: HTTP 422: Validation Failed"
    );
    assert_eq!(host.seen.said.last().unwrap().1, "warning");
}

const GISTS: &str = r#"[
  {"id":"aa11","description":"notes for the net","public":false,
   "files":{"a.txt":{},"b.txt":{}},"updated_at":"2026-11-20T10:00:00Z"},
  {"id":"bb22","description":"","public":true,"files":{"c.txt":{}},
   "updated_at":"2026-11-19T09:00:00Z"}
]"#;

#[test]
fn my_gists_list_shows_view_and_delete_starting_on_no() {
    let (git, mut host) = host();
    let deleted = Arc::new(Mutex::new(0));
    let count = Arc::clone(&deleted);
    host.gh = Some(signed_in_gh(move |args: &[String], _: &Value| {
        let line = args.join(" ");
        match line.as_str() {
            "api gists?per_page=100" => ran(0, GISTS, ""),
            "api gists/aa11" => ran(
                0,
                r#"{"description":"notes for the net","files":{"a.txt":{"content":"alpha\n","size":6,"truncated":false}}}"#,
                "",
            ),
            "api --method DELETE gists/aa11" => {
                *count.lock().unwrap() += 1;
                ran(0, "", "")
            }
            _ => ran(1, "", "unexpected"),
        }
    }));
    host.command("gh_gists", git.path(), &[]).unwrap();
    assert_eq!(host.seen.listers[0]["title"], "My gists: 2");
    assert_eq!(
        host.rows("gists"),
        [
            "notes for the net: secret, 2 files",
            "No description: public, 1 file"
        ]
    );
    for row in host.rows("gists") {
        assert!(cells(&row) <= 40, "{row}");
    }
    // Enter shows the gist in the viewer, each file under its heading.
    host.on_rows("gh_gist_view", "gists", git.path(), &[0])
        .unwrap();
    let shown = host.seen.texts[0].clone();
    assert_eq!(shown["title"], "Gist: notes for the net");
    assert_eq!(shown["text"], "File a.txt, 6 bytes\n\nalpha\n\n");
    // Delete asks first, starting on No; a no deletes nothing.
    host.answers.push_back(json!({"answer": false}));
    assert!(
        host.on_rows("gh_gist_delete", "gists", git.path(), &[0])
            .is_err()
    );
    let question = host.seen.asked[0].clone();
    assert_eq!(question["title"], lines::DELETE_GIST);
    assert_eq!(cells(lines::DELETE_GIST), 29);
    assert_eq!(question["destructive"], true);
    assert_eq!(question["message"][0], "notes for the net: secret, 2 files");
    assert_eq!(*deleted.lock().unwrap(), 0);
    host.answers.push_back(json!({"answer": true}));
    host.on_rows("gh_gist_delete", "gists", git.path(), &[0])
        .unwrap();
    assert_eq!(*deleted.lock().unwrap(), 1);
    assert_eq!(host.seen.last_said(), "Gist deleted: notes for the net");
    // Outside the list, the row commands say where to go.
    host.command("gh_gist_delete", git.path(), &[]).unwrap();
    assert_eq!(host.seen.last_said(), lines::PICK_A_GIST);
}

#[test]
fn no_gists_is_said_and_no_list_opens() {
    let (git, mut host) = host();
    host.gh = Some(signed_in_gh(|_: &[String], _: &Value| ran(0, "[]", "")));
    host.command("gh_gists", git.path(), &[]).unwrap();
    assert_eq!(host.seen.last_said(), lines::NO_GISTS);
    assert!(host.seen.listers.is_empty());
}
