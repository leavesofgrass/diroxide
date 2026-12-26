//! Copy, Move, Copy to, Move to and Paste into a zip (alpha 7, lane AR2):
//! the taken names asked first, the question with its rows, the job, what
//! a Move does to its sources, Undo, and what stays refused. Every archive
//! is made at test time in the test's own folder, and the trash is a test
//! folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use diroxide_app::Dialog;
use diroxide_app::commands::ids;
use diroxide_core::{EntryKind, Side};
use diroxide_vfs::{OpContext, Registry};

use crate::archives::{demo, pack_into};
use crate::search_archives::{rows, search};
use crate::support::{Session, Setup, TestTrash, place, registry_with_trash, temp};

const READ_ONLY: &str = "Archives are read only here. Use Pack to make a new one.";

/// The demo folder with its `out` folder on the left, `course.zip` open on
/// the right, and a test trash.
struct Rig {
    s: Session,
    trash: Arc<TestTrash>,
    out: PathBuf,
    zip: PathBuf,
    before: Vec<u8>,
    _dir: tempfile::TempDir,
}

/// A rig with these files in `out`, folders made as their paths name them,
/// and the right panel in `folder` of the zip.
fn rig_in(files: &[&str], folder: &str) -> Rig {
    rig_beside(files, folder, None)
}

/// The same, with another archive in `out` that holds its `one.txt`.
fn rig_beside(files: &[&str], folder: &str, archive: Option<&str>) -> Rig {
    let dir = temp();
    let demo = demo(dir.path());
    let out = demo.join("out");
    for file in files {
        let path = out.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("new {file}\n")).unwrap();
    }
    if let Some(archive) = archive {
        pack_into(&out, archive, &["one.txt"], None);
    }
    let zip = demo.join("course.zip");
    let mut right = place(&zip).into_archive();
    if !folder.is_empty() {
        right = right.join(folder).unwrap();
    }
    let (registry, trash) = registry_with_trash(&dir.path().join("bin"));
    let s = Session::open(place(&out), right, registry, Setup::default());
    Rig {
        s,
        trash,
        before: fs::read(&zip).unwrap(),
        out,
        zip,
        _dir: dir,
    }
}

fn rig(files: &[&str]) -> Rig {
    rig_in(files, "")
}

impl Rig {
    /// Nothing at all changed: the zip's bytes, the trash.
    fn untouched(&self) {
        assert_eq!(fs::read(&self.zip).unwrap(), self.before);
        assert_eq!(self.trash.count(), 0);
    }

    /// The bytes of a member, as text.
    fn member(&self, path: &str) -> Option<String> {
        read_member(&self.zip, path)
    }
}

/// The bytes of a member of an archive, as text, `None` when it has none.
fn read_member(zip: &Path, path: &str) -> Option<String> {
    let settings = diroxide_config::ArchiveSettings::default();
    let provider = diroxide_app::archives::provider(&settings, None);
    let (registry, _provider) = diroxide_app::archives::install(&Registry::with_local(), provider);
    let at = path
        .split('/')
        .fold(place(zip).into_archive(), |at, n| at.join(n).unwrap());
    let provider = registry.resolve(&at).unwrap();
    let entry = provider.stat(&at, &OpContext::new()).ok()?;
    if entry.kind == EntryKind::Folder {
        return Some("a folder".to_owned());
    }
    let mut text = String::new();
    let mut reader = provider.read(&at, &OpContext::new()).unwrap();
    std::io::Read::read_to_string(&mut reader, &mut text).unwrap();
    Some(text)
}

/// The open confirmation's question and rows.
fn asked(s: &Session) -> (String, Vec<String>) {
    match s.dialog() {
        Some(Dialog::Confirm {
            question, listing, ..
        }) => (question.text.clone(), listing.clone()),
        other => panic!("not a confirmation: {other:?}"),
    }
}

/// The clash question's lines and its choices.
fn clash(s: &Session) -> (Vec<String>, Vec<String>) {
    match s.dialog() {
        Some(Dialog::Question { lines, choices }) => (
            lines.clone(),
            choices.rows().iter().map(|r| r.label.clone()).collect(),
        ),
        other => panic!("not a clash question: {other:?}"),
    }
}

/// Answers the clash question with the choice that starts so.
fn choose(s: &mut Session, label: &str) -> Vec<String> {
    let (_, choices) = clash(s);
    let at = choices
        .iter()
        .position(|c| c.starts_with(label))
        .unwrap_or_else(|| panic!("no {label}: {choices:?}"));
    s.key("home");
    for _ in 0..at {
        s.key("down");
    }
    s.key("enter")
}

/// The line was said, and it fits a Braille line.
fn said_line(said: &[String], line: &str) {
    assert!(said.join(" | ").contains(line), "{line}: {said:?}");
    fits(line);
}

fn fits(line: &str) {
    assert!(line.chars().count() <= 40, "{line}");
}

#[test]
fn f5_adds_to_the_zip_after_its_question_and_undo_takes_it_back() {
    let mut r = rig(&["new.txt"]);
    r.s.focus("new.txt");
    let said = r.s.key("f5");
    assert_eq!(
        said.last().map(String::as_str),
        Some("Copy new.txt into course.zip? No is the default. y or n")
    );
    let (_, listing) = asked(&r.s);
    assert!(
        listing[0].starts_with("Rewrites all of course.zip: "),
        "{listing:?}"
    );
    for row in [
        "Adds 1 file, 12 bytes",
        "Old copy: to the trash, Undo restores",
    ] {
        assert!(listing.iter().any(|l| l == row), "{row}: {listing:?}");
    }
    assert!(!listing.iter().any(|l| l.starts_with("No Undo")));
    listing.iter().for_each(|row| fits(row));
    let said = r.s.key("y");
    said_line(&said, "Copy started: new.txt into course.zip");
    said_line(&said, "Copied new.txt into course.zip");
    said_line(&said, "Old copy of course.zip is in the trash");
    assert_eq!(r.member("new.txt").as_deref(), Some("new new.txt\n"));
    assert!(r.member("week1/a.txt").is_some());
    assert!(r.out.join("new.txt").exists(), "a copy keeps its source");
    assert_eq!(r.trash.count(), 1);
    // The panel in the zip stands on the new name.
    r.s.key("tab");
    assert_eq!(r.s.focused(), "new.txt");
    r.s.key("tab");
    let said = r.s.key("ctrl+z");
    said_line(&said, "Undid zip change: the old copy is back");
    assert_eq!(fs::read(&r.zip).unwrap(), r.before);
    assert!(r.out.join("new.txt").exists());
}

#[test]
fn no_changes_nothing_and_the_question_comes_whatever_the_settings_say() {
    let dir = temp();
    let demo = demo(dir.path());
    let out = demo.join("out");
    fs::write(out.join("new.txt"), "new").unwrap();
    let mut setup = Setup::default();
    setup.settings.confirm.copy = false;
    setup.settings.confirm.move_items = false;
    let (registry, trash) = registry_with_trash(&dir.path().join("bin"));
    let zip = demo.join("course.zip");
    let before = fs::read(&zip).unwrap();
    let mut s = Session::open(place(&out), place(&zip).into_archive(), registry, setup);
    s.focus("new.txt");
    for key in ["f5", "f6"] {
        s.key(key);
        asked(&s);
        let said = s.key("n");
        said_line(&said, "Nothing changed.");
    }
    assert_eq!(fs::read(&zip).unwrap(), before);
    assert_eq!(trash.count(), 0);
    assert!(out.join("new.txt").exists());
}

#[test]
fn a_taken_name_is_asked_with_what_an_add_can_do() {
    let mut r = rig(&["notes.txt"]);
    r.s.focus("notes.txt");
    r.s.key("f5");
    let (lines, choices) = clash(&r.s);
    assert!(lines[0].contains("notes.txt"), "{lines:?}");
    assert!(
        !lines.iter().any(|l| l == "Replacing cannot be undone."),
        "{lines:?}"
    );
    assert_eq!(
        choices,
        [
            "Skip this one",
            "Skip all that exist",
            "Replace this one",
            "Replace all that exist",
            "Keep both: notes (2).txt",
            "Keep both for all",
            "Cancel the job",
        ]
    );
    r.untouched();
}

#[test]
fn replace_writes_the_new_bytes_over_the_old_member() {
    let mut r = rig(&["notes.txt"]);
    r.s.focus("notes.txt");
    r.s.key("f5");
    choose(&mut r.s, "Replace this one");
    let (_, listing) = asked(&r.s);
    assert!(
        listing.iter().any(|l| l == "Replaces 1 file in the zip"),
        "{listing:?}"
    );
    r.s.key("y");
    assert_eq!(r.member("notes.txt").as_deref(), Some("new notes.txt\n"));
    r.s.key("ctrl+z");
    assert_eq!(fs::read(&r.zip).unwrap(), r.before);
}

#[test]
fn keep_both_adds_the_numbered_name_and_the_cursor_goes_there() {
    let mut r = rig(&["notes.txt"]);
    r.s.focus("notes.txt");
    r.s.key("f5");
    choose(&mut r.s, "Keep both: ");
    r.s.key("y");
    assert_eq!(
        r.member("notes (2).txt").as_deref(),
        Some("new notes.txt\n")
    );
    assert_eq!(
        r.member("notes.txt").as_deref(),
        Some("notes\nmore notes\n")
    );
    r.s.key("tab");
    assert_eq!(r.s.focused(), "notes (2).txt");
}

#[test]
fn skip_leaves_the_taken_name_and_adds_the_rest() {
    let mut r = rig(&["notes.txt", "README.md", "new.txt"]);
    r.s.key("ctrl+a");
    r.s.key("f5");
    // One answer for every taken name.
    choose(&mut r.s, "Skip all that exist");
    let (_, listing) = asked(&r.s);
    assert!(
        listing.iter().any(|l| l == "Skips 2 files: name taken"),
        "{listing:?}"
    );
    r.s.key("y");
    assert_eq!(
        r.member("notes.txt").as_deref(),
        Some("notes\nmore notes\n")
    );
    assert_eq!(r.member("new.txt").as_deref(), Some("new new.txt\n"));
}

#[test]
fn each_taken_name_is_asked_and_cancel_at_any_adds_nothing() {
    let mut r = rig(&["notes.txt", "README.md"]);
    r.s.key("ctrl+a");
    r.s.key("f5");
    let (first, _) = clash(&r.s);
    choose(&mut r.s, "Replace this one");
    let (second, _) = clash(&r.s);
    assert_ne!(first, second);
    // The last choice.
    r.s.key("end");
    let said = r.s.key("enter");
    said_line(&said, "Nothing was added to course.zip");
    assert!(r.s.dialog().is_none());
    r.untouched();
    // Escape skips the one asked, as in every copy.
    r.s.key("f5");
    r.s.key("escape");
    clash(&r.s);
    let said = r.s.key("escape");
    said_line(&said, "Nothing to add to course.zip: 2 skipped");
    assert!(r.s.dialog().is_none());
    r.untouched();
}

#[test]
fn f6_moves_the_file_and_undo_brings_the_zip_and_the_file_back() {
    let mut r = rig(&["new.txt"]);
    r.s.focus("new.txt");
    let said = r.s.key("f6");
    assert_eq!(
        said.last().map(String::as_str),
        Some("Move new.txt into course.zip? No is the default. y or n")
    );
    let (_, listing) = asked(&r.s);
    let row = "Sources removed after the zip is tested";
    assert!(listing.iter().any(|l| l == row), "{listing:?}");
    fits(row);
    assert!(!listing.iter().any(|l| l.starts_with("No Undo")));
    let said = r.s.key("y");
    said_line(&said, "Moved new.txt into course.zip");
    assert!(!r.out.join("new.txt").exists());
    assert_eq!(r.member("new.txt").as_deref(), Some("new new.txt\n"));
    assert_eq!(r.trash.count(), 2, "the old zip and the source");
    let said = r.s.key("ctrl+z");
    said_line(&said, "Undid zip change: the old copy is back");
    assert_eq!(fs::read(&r.zip).unwrap(), r.before);
    assert_eq!(
        fs::read_to_string(r.out.join("new.txt")).unwrap(),
        "new new.txt\n"
    );
}

#[test]
fn a_moved_folder_goes_whole_and_undo_brings_it_back_whole() {
    let mut r = rig(&["trip/one.txt", "trip/deep/two.txt"]);
    fs::create_dir(r.out.join("trip").join("empty")).unwrap();
    r.s.focus("trip");
    r.s.key("f6");
    r.s.key("y");
    assert!(!r.out.join("trip").exists());
    assert_eq!(
        r.member("trip/deep/two.txt").as_deref(),
        Some("new trip/deep/two.txt\n")
    );
    assert_eq!(r.member("trip/empty").as_deref(), Some("a folder"));
    r.s.key("ctrl+z");
    assert_eq!(fs::read(&r.zip).unwrap(), r.before);
    for file in ["trip/one.txt", "trip/deep/two.txt"] {
        assert_eq!(
            fs::read_to_string(r.out.join(file)).unwrap(),
            format!("new {file}\n")
        );
    }
    assert!(r.out.join("trip").join("empty").is_dir());
}

#[test]
fn a_skipped_file_stays_with_every_folder_above_it() {
    let mut r = rig(&["week1/a.txt", "week1/new.txt", "notes.txt"]);
    r.s.key("ctrl+a");
    r.s.key("f6");
    choose(&mut r.s, "Skip all that exist");
    r.s.key("y");
    let week = r.out.join("week1");
    assert_eq!(
        fs::read_to_string(week.join("a.txt")).unwrap(),
        "new week1/a.txt\n"
    );
    assert!(r.out.join("notes.txt").exists());
    assert!(!week.join("new.txt").exists());
    assert_eq!(
        r.member("week1/a.txt").as_deref(),
        Some("a line one\na line two\n")
    );
    assert!(r.member("week1/new.txt").is_some());
}

#[test]
fn a_move_out_of_another_archive_is_refused_before_any_question() {
    let mut r = rig_beside(&["one.txt"], "", Some("other.zip"));
    let other = r.out.join("other.zip");
    let other_before = fs::read(&other).unwrap();
    r.s.focus("other.zip");
    r.s.key("enter");
    r.s.focus("one.txt");
    let line = "Move from an archive is refused. Use Copy.";
    assert_eq!(r.s.key("f6"), [line]);
    assert_eq!(
        line.chars().take(40).collect::<String>(),
        "Move from an archive is refused. Use Cop"
    );
    assert!(r.s.dialog().is_none());
    r.untouched();
    assert_eq!(fs::read(&other).unwrap(), other_before);
    // Copy is allowed.
    r.s.key("f5");
    r.s.key("y");
    assert_eq!(r.member("one.txt").as_deref(), Some("new one.txt\n"));
    assert_eq!(fs::read(&other).unwrap(), other_before);
    // To a plain folder, the sentence is today's.
    r.s.key("tab");
    r.s.key("backspace");
    r.s.key("tab");
    assert_eq!(r.s.key("f6"), [READ_ONLY]);
}

#[test]
fn paste_adds_after_copy_and_moves_after_cut() {
    let mut r = rig_in(&["kept.txt", "cut.txt"], "week1");
    r.s.focus("kept.txt");
    r.s.key("ctrl+c");
    r.s.key("tab");
    r.s.key("ctrl+v");
    let (_, listing) = asked(&r.s);
    assert!(
        listing.iter().any(|l| l == "Into folder week1"),
        "{listing:?}"
    );
    r.s.key("y");
    assert!(r.member("week1/kept.txt").is_some());
    assert_eq!(r.s.focused(), "kept.txt");
    assert!(r.out.join("kept.txt").exists());
    assert!(r.s.app.clipboard().is_some(), "a copy stays");
    r.s.key("tab");
    r.s.focus("cut.txt");
    r.s.key("ctrl+x");
    r.s.key("tab");
    r.s.key("ctrl+v");
    r.s.key("n");
    assert!(r.s.app.clipboard().is_some(), "No leaves the clipboard");
    assert!(r.out.join("cut.txt").exists());
    r.s.key("ctrl+v");
    r.s.key("y");
    assert!(r.member("week1/cut.txt").is_some());
    assert!(!r.out.join("cut.txt").exists());
    assert!(r.s.app.clipboard().is_none(), "a cut is spent");
}

#[test]
fn copy_to_and_move_to_a_zip_add_to_it() {
    let mut r = rig(&["one.txt", "two.txt"]);
    let into = place(&r.zip).into_archive().join("week2").unwrap();
    for (command, name, stays) in [
        (ids::COPY_TO, "one.txt", true),
        (ids::MOVE_TO, "two.txt", false),
    ] {
        r.s.focus(name);
        r.s.command(command);
        r.s.type_text(&into.to_string());
        r.s.key("enter");
        let (question, _) = asked(&r.s);
        assert!(question.contains(" into course.zip? "), "{question}");
        r.s.key("y");
        assert!(r.member(&format!("week2/{name}")).is_some(), "{name}");
        assert_eq!(r.out.join(name).exists(), stays, "{name}");
    }
}

#[test]
fn into_a_7z_is_refused_in_the_words_of_every_change_there() {
    let mut r = rig_beside(&["one.txt", "new.txt"], "", Some("set.7z"));
    let set = r.out.join("set.7z");
    let before = fs::read(&set).unwrap();
    r.s.key("tab");
    let place = place(&set).into_archive();
    r.s.key("backspace");
    r.s.focus("out");
    r.s.key("enter");
    r.s.focus("set.7z");
    r.s.key("enter");
    assert_eq!(*r.s.app.panel(Side::Right).place(), place);
    r.s.key("tab");
    r.s.focus("new.txt");
    for key in ["f5", "f6"] {
        assert_eq!(r.s.key(key).last().map(String::as_str), Some(READ_ONLY));
        assert!(r.s.dialog().is_none());
    }
    assert_eq!(fs::read(&set).unwrap(), before);
    assert!(r.out.join("new.txt").exists());
}

#[test]
fn sources_with_no_trash_go_for_good_and_the_first_row_says_no_undo() {
    let mut r = rig(&["new.txt", "notes.txt"]);
    r.trash.none_in(&r.out);
    r.s.key("ctrl+a");
    r.s.key("f6");
    let (lines, _) = clash(&r.s);
    assert!(
        lines.iter().any(|l| l == "Replacing cannot be undone."),
        "{lines:?}"
    );
    choose(&mut r.s, "Replace this one");
    let (_, listing) = asked(&r.s);
    assert_eq!(
        listing[..2],
        [
            "No Undo: sources removed for good",
            "Sources: removed for good, no trash"
        ]
    );
    assert!(
        !listing.iter().any(|l| l.contains("Undo restores")),
        "{listing:?}"
    );
    listing.iter().for_each(|row| fits(row));
    r.s.key("y");
    assert!(!r.out.join("new.txt").exists());
    assert!(!r.out.join("notes.txt").exists());
    let after = fs::read(&r.zip).unwrap();
    assert_ne!(after, r.before);
    // The zip now holds the only copy, so no Undo may take it away.
    r.s.key("ctrl+z");
    assert_eq!(fs::read(&r.zip).unwrap(), after);
}

#[test]
fn an_old_zip_that_is_not_kept_means_no_undo_in_the_first_row() {
    let mut r = rig(&["new.txt"]);
    r.trash.none_in(&r.zip.clone());
    r.s.focus("new.txt");
    r.s.key("f6");
    let (_, listing) = asked(&r.s);
    assert_eq!(listing[0], "No Undo: old copy is not kept");
    assert!(
        listing
            .iter()
            .any(|l| l == "Old copy: not kept, no trash here"),
        "{listing:?}"
    );
    assert!(!listing.iter().any(|l| l.starts_with("Sources: ")));
    listing.iter().for_each(|row| fits(row));
    r.s.key("y");
    assert!(!r.out.join("new.txt").exists());
    assert_eq!(r.trash.count(), 1, "the source only");
    let after = fs::read(&r.zip).unwrap();
    r.s.key("ctrl+z");
    assert_eq!(fs::read(&r.zip).unwrap(), after);
}

#[test]
fn a_folder_that_holds_the_zip_keeps_it_and_itself() {
    let mut r = rig(&["new.txt"]);
    r.s.key("backspace");
    r.s.key("backspace");
    // `demo` holds course.zip and out.
    r.s.focus("demo");
    r.s.key("f6");
    r.s.key("y");
    assert!(r.zip.exists());
    assert!(!r.out.exists(), "what went in is gone");
    assert_eq!(
        r.member("demo/out/new.txt").as_deref(),
        Some("new new.txt\n")
    );
    assert!(r.member("demo/course.zip").is_none());
}

#[test]
fn the_zip_under_a_second_name_on_a_real_disk_is_not_moved() {
    let mut r = rig(&["twin.zip"]);
    let twin = r.out.join("twin.zip");
    fs::remove_file(&twin).unwrap();
    fs::hard_link(&r.zip, &twin).unwrap();
    r.s.focus("twin.zip");
    let said = r.s.key("f6");
    assert_eq!(
        said.last().map(String::as_str),
        Some("Source reaches course.zip: not moved")
    );
    assert!(r.s.dialog().is_none());
    assert!(twin.exists());
    r.untouched();
}

#[test]
fn both_panels_in_one_zip_folder_say_so() {
    let mut r = rig(&[]);
    let top = place(&r.zip).into_archive();
    r.s.key("backspace");
    r.s.focus("course.zip");
    r.s.key("enter");
    assert_eq!(*r.s.app.panel(Side::Left).place(), top);
    r.s.focus("notes.txt");
    let said = r.s.key("f5");
    assert!(
        said[0].starts_with("Copy needs another folder: both panels "),
        "{said:?}"
    );
    assert!(!said[0].contains("Duplicate"), "{said:?}");
    let said = r.s.key("f6");
    assert!(
        said[0].starts_with("Move needs another folder: both panels "),
        "{said:?}"
    );
    r.untouched();
}

/// A made-up password, never anyone's.
const CANARY: &str = "canary-ar2-not-a-password";

#[test]
fn a_locked_zip_asks_its_password_once_and_never_says_it() {
    let dir = temp();
    let demo = demo(dir.path());
    let out = demo.join("out");
    fs::write(out.join("old.txt"), "old\n").unwrap();
    pack_into(&out, "locked.zip", &["old.txt"], Some(CANARY));
    fs::write(out.join("new.txt"), "new\n").unwrap();
    let zip = out.join("locked.zip");
    let (registry, _trash) = registry_with_trash(&dir.path().join("bin"));
    let right = place(&zip).into_archive();
    let mut s = Session::open(place(&out), right, registry, Setup::default());
    s.focus("new.txt");
    s.key("f6");
    asked(&s);
    let said = s.key("y");
    assert_eq!(
        said.last().map(String::as_str),
        Some("Password for locked.zip (hidden):")
    );
    s.type_text(CANARY);
    let said = s.key("enter");
    said_line(&said, "Moved new.txt into locked.zip");
    assert!(!out.join("new.txt").exists());
    assert!(s.dialog().is_none(), "asked once: {:?}", s.dialog());
    for message in &s.said {
        assert!(!message.text.contains(CANARY));
    }
}

#[test]
fn no_password_leaves_the_zip_and_the_sources() {
    let dir = temp();
    let demo = demo(dir.path());
    let out = demo.join("out");
    fs::write(out.join("old.txt"), "old\n").unwrap();
    pack_into(&out, "locked.zip", &["old.txt"], Some(CANARY));
    fs::write(out.join("new.txt"), "new\n").unwrap();
    let zip = out.join("locked.zip");
    let before = fs::read(&zip).unwrap();
    let (registry, trash) = registry_with_trash(&dir.path().join("bin"));
    let right = place(&zip).into_archive();
    let mut s = Session::open(place(&out), right, registry, Setup::default());
    s.focus("new.txt");
    s.key("ctrl+x");
    s.key("tab");
    s.key("ctrl+v");
    s.key("y");
    let said = s.key("escape");
    said_line(&said, "locked.zip is unchanged");
    assert_eq!(fs::read(&zip).unwrap(), before);
    assert!(out.join("new.txt").exists());
    assert_eq!(trash.count(), 0);
    assert!(s.app.clipboard().is_some(), "nothing moved: the cut stays");
}

#[test]
fn a_locked_source_archive_is_asked_for_its_own_password() {
    let dir = temp();
    let demo = demo(dir.path());
    let out = demo.join("out");
    fs::write(out.join("old.txt"), "old\n").unwrap();
    pack_into(&out, "locked.7z", &["old.txt"], Some(CANARY));
    let zip = demo.join("course.zip");
    let (registry, _trash) = registry_with_trash(&dir.path().join("bin"));
    let left = place(&out.join("locked.7z")).into_archive();
    let right = place(&zip).into_archive();
    let mut s = Session::open(left, right, registry, Setup::default());
    // Whenever it asks, it is for the 7z, never for the zip.
    let mut asks = 0;
    let mut answer = |s: &mut Session| {
        while let Some(Dialog::Secret { .. }) = s.dialog() {
            let title = s.dialog_title().unwrap();
            assert!(title.contains("locked.7z"), "{title}");
            asks += 1;
            assert!(asks < 5, "asked again and again");
            s.type_text(CANARY);
            s.key("enter");
        }
    };
    answer(&mut s);
    s.focus("old.txt");
    s.key("f5");
    answer(&mut s);
    s.key("y");
    answer(&mut s);
    assert_eq!(read_member(&zip, "old.txt").as_deref(), Some("old\n"));
}

#[test]
fn results_are_copied_into_the_zip_and_never_moved() {
    let mut r = rig(&["one/new.txt", "two/other.txt"]);
    search(&mut r.s, "name new.txt or name other.txt", "", false);
    assert_eq!(rows(&r.s).len(), 2, "{:?}", rows(&r.s));
    r.s.key("ctrl+a");
    assert_eq!(r.s.key("f6").last().map(String::as_str), Some(READ_ONLY));
    r.s.key("f5");
    let (question, _) = asked(&r.s);
    assert!(
        question.starts_with("Copy 2 items into course.zip? "),
        "{question}"
    );
    r.s.key("y");
    assert!(r.member("new.txt").is_some());
    assert!(r.member("other.txt").is_some());
}

#[test]
fn a_flat_view_goes_into_one_folder_and_the_first_row_says_so() {
    let mut r = rig(&["one/new.txt", "two/other.txt"]);
    r.s.command(ids::FLAT_VIEW);
    // Its settings, with "Start the flat view" first.
    r.s.key("enter");
    r.s.key("ctrl+a");
    r.s.key("f5");
    let (_, listing) = asked(&r.s);
    assert_eq!(listing[0], "All into one folder: folders not kept");
    fits(&listing[0]);
    r.s.key("y");
    assert!(r.member("new.txt").is_some());
    assert!(r.member("other.txt").is_some());
    assert!(r.member("one").is_none());
}
