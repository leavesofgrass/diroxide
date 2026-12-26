//! Acting on results that are members of archives (alpha 7, lane SA1):
//! View, Show in folder and Enter; Copy, which unpacks the members of one
//! archive flat into the other panel; Move, which is refused; and Delete,
//! which rewrites one zip after its question. Members of two archives, and
//! members beside plain files, are refused in words, with nothing done.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use diroxide_app::Dialog;
use diroxide_core::Side;

use crate::archives::{demo, pack_into};
use crate::search_archives::{rows, search};
use crate::support::{Recorder, Session, Setup, TestTrash, place, registry_with_trash, temp};

/// A session on the demo folder with `out` on the right, a test trash and
/// a recorder of what would be opened.
fn session(root: &Path, demo: &Path) -> (Session, Arc<TestTrash>, Arc<Recorder>) {
    let (registry, trash) = registry_with_trash(&root.join("bin"));
    let setup = Setup::default();
    let recorder = Arc::clone(&setup.recorder);
    let s = Session::open(place(demo), place(&demo.join("out")), registry, setup);
    (s, trash, recorder)
}

/// The question of the open confirmation, and its listing.
fn question(s: &Session) -> (String, Vec<String>) {
    match s.dialog() {
        Some(Dialog::Confirm {
            question, listing, ..
        }) => (question.text.clone(), listing.clone()),
        other => panic!("not a question: {other:?}"),
    }
}

/// The files directly in a folder, in name order.
fn files(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

/// A refusal: said, whole within the first 40 characters or with its
/// meaning there, and no question open.
fn refused(s: &Session, said: &[String], line: &str, head: &str) {
    assert_eq!(said.last().map(String::as_str), Some(line), "{said:?}");
    let first: String = line.chars().take(40).collect();
    assert_eq!(first, head);
    assert!(
        matches!(s.dialog(), Some(Dialog::Choose { .. })),
        "{:?}",
        s.dialog()
    );
}

#[test]
fn view_opens_a_member_and_show_in_folder_opens_the_archive_there() {
    let dir = temp();
    let demo = demo(dir.path());
    let (mut s, _, _) = session(dir.path(), &demo);
    search(&mut s, "a.txt", "", true);
    assert_eq!(rows(&s).len(), 1, "{:?}", rows(&s));
    assert!(
        rows(&s)[0].starts_with("a.txt, in zip course.zip, week1, in demo, "),
        "{:?}",
        rows(&s)
    );
    let said = s.key("f3");
    assert!(said.iter().any(|l| l.contains("a.txt")), "{said:?}");
    assert!(!said.iter().any(|l| l.starts_with("Could not")), "{said:?}");
    let said = s.key("escape");
    assert!(
        said.iter().any(|l| l.starts_with("Back in the results")),
        "{said:?}"
    );
    s.key("backspace");
    assert!(s.dialog().is_none());
    assert_eq!(
        *s.app.panel(Side::Left).place(),
        place(&demo.join("course.zip"))
            .into_archive()
            .join("week1")
            .unwrap()
    );
    assert_eq!(s.focused(), "a.txt");
}

#[test]
fn enter_on_a_member_file_opens_the_viewer_and_starts_nothing() {
    let dir = temp();
    let demo = demo(dir.path());
    fs::write(demo.join("plain.txt"), "plain\n").unwrap();
    let (mut s, _, recorder) = session(dir.path(), &demo);
    search(&mut s, "a.txt", "", true);
    let viewed = s.key("f3");
    s.key("escape");
    let said = s.key("enter");
    assert_eq!(said, viewed, "Enter says what View says");
    assert!(said.iter().any(|l| l.contains("a.txt")), "{said:?}");
    assert!(!said.iter().any(|l| l.starts_with("Opening ")), "{said:?}");
    assert!(!said.iter().any(|l| l.starts_with("Could not")), "{said:?}");
    assert!(recorder.opened.lock().unwrap().is_empty());
    let said = s.key("escape");
    assert!(
        said.iter().any(|l| l.starts_with("Back in the results")),
        "{said:?}"
    );
    s.key("escape");
    // A plain file still opens with its program: the recorder's.
    search(&mut s, "plain.txt", "", true);
    let said = s.key("enter");
    assert!(said.iter().any(|l| l == "Opening plain.txt"), "{said:?}");
    assert_eq!(recorder.opened.lock().unwrap().len(), 1);
}

#[test]
fn copy_puts_members_of_one_archive_flat_into_the_other_panel() {
    let dir = temp();
    let demo = demo(dir.path());
    let (mut s, _, _) = session(dir.path(), &demo);
    search(&mut s, "name a.txt or name d.txt", "", true);
    assert_eq!(rows(&s).len(), 2, "{:?}", rows(&s));
    s.key("ctrl+a");
    let said = s.key("f5");
    let (asked, _) = question(&s);
    assert!(
        asked.starts_with("Unpack 2 members into out? "),
        "{asked}: {said:?}"
    );
    assert!(files(&demo.join("out")).is_empty());
    let said = s.key("y");
    assert!(
        said.iter()
            .any(|l| l.starts_with("Unpack finished: 2 done")),
        "{said:?}"
    );
    // Two folders of the archive, one folder here.
    assert_eq!(files(&demo.join("out")), ["a.txt", "d.txt"]);
    assert_eq!(
        fs::read_to_string(demo.join("out").join("d.txt")).unwrap(),
        "d line one\nd line two\n"
    );
}

#[test]
fn a_copied_member_whose_name_is_taken_is_asked_about() {
    let dir = temp();
    let demo = demo(dir.path());
    let taken = demo.join("out").join("a.txt");
    fs::write(&taken, "mine\n").unwrap();
    let (mut s, _, _) = session(dir.path(), &demo);
    search(&mut s, "a.txt and size over 10 bytes", "", true);
    assert_eq!(rows(&s).len(), 1, "{:?}", rows(&s));
    s.key("f5");
    let said = s.key("y");
    assert!(said.iter().any(|l| l == "Name taken: a.txt"), "{said:?}");
    assert!(
        !said.iter().any(|l| l.starts_with("Unpack finished")),
        "{said:?}"
    );
    assert_eq!(fs::read_to_string(&taken).unwrap(), "mine\n");
}

#[test]
fn copy_from_two_archives_or_beside_plain_files_is_refused() {
    let dir = temp();
    let demo = demo(dir.path());
    pack_into(
        &dir.path().join("build"),
        "second.zip",
        &["notes.txt"],
        None,
    );
    fs::rename(
        dir.path().join("build").join("second.zip"),
        demo.join("second.zip"),
    )
    .unwrap();
    fs::write(demo.join("plain.txt"), "plain\n").unwrap();
    let line = "Copy members of one archive at a time.";
    let (mut s, _, _) = session(dir.path(), &demo);
    search(&mut s, "notes.txt", "", true);
    assert_eq!(rows(&s).len(), 2, "{:?}", rows(&s));
    s.key("ctrl+a");
    let said = s.key("f5");
    refused(&s, &said, line, line);
    s.key("escape");
    search(&mut s, "name a.txt or name plain.txt", "", true);
    assert_eq!(rows(&s).len(), 2, "{:?}", rows(&s));
    s.key("ctrl+a");
    let said = s.key("f5");
    refused(&s, &said, line, line);
    assert!(files(&demo.join("out")).is_empty());
    // A plain file alone is copied as it always was.
    s.key("ctrl+a");
    s.key("escape");
    search(&mut s, "plain.txt", "", true);
    s.key("f5");
    let (asked, _) = question(&s);
    assert!(
        asked.starts_with("Copy 1 item to out, 6 bytes? "),
        "{asked}"
    );
}

#[test]
fn move_of_a_member_is_refused_alone_or_beside_plain_files() {
    let dir = temp();
    let demo = demo(dir.path());
    fs::write(demo.join("plain.txt"), "plain\n").unwrap();
    let before = fs::read(demo.join("course.zip")).unwrap();
    let line = "Archives are read only here. Use Pack to make a new one.";
    let head = "Archives are read only here. Use Pack to";
    let (mut s, _, _) = session(dir.path(), &demo);
    search(&mut s, "a.txt", "", true);
    let said = s.key("f6");
    refused(&s, &said, line, head);
    s.key("escape");
    search(&mut s, "name a.txt or name plain.txt", "", true);
    s.key("ctrl+a");
    let said = s.key("f6");
    refused(&s, &said, line, head);
    assert!(files(&demo.join("out")).is_empty());
    assert!(demo.join("plain.txt").exists());
    assert_eq!(fs::read(demo.join("course.zip")).unwrap(), before);
}

#[test]
fn delete_of_members_of_one_zip_asks_then_rewrites_it() {
    let dir = temp();
    let demo = demo(dir.path());
    let zip = demo.join("course.zip");
    let before = fs::read(&zip).unwrap();
    let (mut s, trash, _) = session(dir.path(), &demo);
    search(&mut s, "a.txt", "", true);
    s.key("delete");
    let (asked, listing) = question(&s);
    assert_eq!(
        asked,
        "Remove a.txt from course.zip? No is the default. y or n"
    );
    assert!(
        listing
            .iter()
            .any(|r| r.starts_with("Rewrites all of course.zip: ")),
        "{listing:?}"
    );
    // No changes nothing.
    s.key("n");
    assert_eq!(fs::read(&zip).unwrap(), before);
    s.key("delete");
    let said = s.key("y");
    assert!(
        said.iter()
            .any(|l| l.contains("Removed a.txt from course.zip")),
        "{said:?}"
    );
    assert_ne!(fs::read(&zip).unwrap(), before);
    assert_eq!(trash.count(), 1, "the old copy");
}

#[test]
fn delete_from_two_archives_or_beside_plain_files_is_refused() {
    let dir = temp();
    let demo = demo(dir.path());
    pack_into(
        &dir.path().join("build"),
        "second.zip",
        &["notes.txt"],
        None,
    );
    let second = demo.join("second.zip");
    fs::rename(dir.path().join("build").join("second.zip"), &second).unwrap();
    fs::write(demo.join("plain.txt"), "plain\n").unwrap();
    let before = (
        fs::read(demo.join("course.zip")).unwrap(),
        fs::read(&second).unwrap(),
    );
    let (mut s, trash, _) = session(dir.path(), &demo);
    for key in ["delete", "shift+delete"] {
        search(&mut s, "notes.txt", "", true);
        s.key("ctrl+a");
        let line = "Delete members of one archive at a time.";
        let said = s.key(key);
        refused(&s, &said, line, line);
        s.key("escape");
        search(&mut s, "name a.txt or name plain.txt", "", true);
        s.key("ctrl+a");
        let said = s.key(key);
        refused(
            &s,
            &said,
            "Cannot delete members and files together.",
            "Cannot delete members and files together",
        );
        s.key("escape");
    }
    assert_eq!(trash.count(), 0);
    assert!(demo.join("plain.txt").exists());
    assert_eq!(fs::read(demo.join("course.zip")).unwrap(), before.0);
    assert_eq!(fs::read(&second).unwrap(), before.1);
}
