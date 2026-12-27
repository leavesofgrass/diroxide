//! A file changed since it was listed (alpha 7, lane RP1b): Move, Move to
//! the trash and Delete for good on the search results name it at the
//! first press and do nothing; the next press goes on, whichever way it
//! comes, and only about files he heard of. One that could not be checked
//! is the same. Every trash here is a folder of the test's own.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use diroxide_app::commands::ids;
use diroxide_app::{Answer, AppEvent, Dialog, Request};
use diroxide_config::{Paths, Settings};
use diroxide_core::format::within_cells;
use diroxide_core::{ListModel, Place};
use diroxide_search::{Collections, Freshness};

use crate::archives::demo;
use crate::results_commands::{choose, through_actions, through_menu, through_palette};
use crate::support::{
    Session, Setup, TestTrash, fixture, place, registry_with_trash, settings, temp,
};

/// The keys that ask for another press when a file changed.
const KEYS: [&str; 3] = ["f6", "delete", "shift+delete"];
/// Said at the first press, for the only target.
const LINE: &str = "Changed since listed: notes.txt. Press again to go on.";

struct Fixture {
    dir: tempfile::TempDir,
    work: PathBuf,
    trash: Arc<TestTrash>,
    s: Session,
}

fn open_with(settings: Settings) -> Fixture {
    let dir = temp();
    let work = fixture(dir.path());
    let out = dir.path().join("out");
    fs::create_dir_all(&out).unwrap();
    let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
    let (registry, trash) = registry_with_trash(&dir.path().join("bin"));
    let setup = Setup {
        settings,
        paths: Some(paths),
        ..Setup::default()
    };
    let s = Session::open(place(&work), place(&out), registry, setup);
    Fixture {
        dir,
        work,
        trash,
        s,
    }
}

/// Every job asks its question, so none of them runs in a test that does
/// not say so.
fn open() -> Fixture {
    let mut settings = settings();
    settings.confirm.move_items = true;
    settings.confirm.trash = true;
    open_with(settings)
}

impl Fixture {
    /// A search for `notes*`, its only file changed since.
    fn with_changed_notes() -> Self {
        let mut f = open();
        search(&mut f.s, "notes*");
        f.change("notes.txt");
        f
    }

    fn change(&self, name: &str) {
        let path = self.work.join(name);
        let mut bytes = fs::read(&path).unwrap();
        bytes.extend_from_slice(b", and more");
        fs::write(path, bytes).unwrap();
    }

    /// Time for the owner to hear "Press again to go on."
    fn hear(&self) {
        self.s.clock.advance(2);
    }

    /// Nothing went anywhere: no job, no question.
    fn nothing_done(&self) {
        assert!(self.s.app.results_shown());
        assert!(!asks(&self.s), "{:?}", self.s.dialog());
        self.nothing_moved();
    }

    fn nothing_moved(&self) {
        assert_eq!(self.trash.count(), 0);
        let out = fs::read_dir(self.dir.path().join("out")).unwrap();
        assert_eq!(out.count(), 0);
    }
}

fn asks(s: &Session) -> bool {
    matches!(s.dialog(), Some(Dialog::Confirm { .. }))
}

fn list(s: &Session) -> &ListModel {
    match s.dialog() {
        Some(Dialog::Choose { list, .. }) => list,
        other => panic!("not a list: {other:?}"),
    }
}

fn search(s: &mut Session, expression: &str) {
    s.key("ctrl+f");
    s.type_text(expression);
    s.key("enter");
    assert!(s.app.results_shown());
}

fn focus_row(s: &mut Session, label: &str) {
    let at = list(s).rows().iter().position(|r| r.label == label);
    assert!(s.app.focus_dialog_row(at.unwrap()));
}

/// The rows whose first word after the name is this one, sorted.
fn rows_saying(s: &Session, word: &str) -> Vec<String> {
    let rows = list(s).rows().iter();
    let mut names: Vec<String> = rows
        .filter(|r| r.details[0] == word)
        .map(|r| r.label.clone())
        .collect();
    names.sort();
    names
}

/// The first of these names in the list's order.
fn first_of(s: &Session, names: &[&str]) -> String {
    let mut rows = list(s).rows().iter().map(|r| r.label.clone());
    rows.find(|label| names.contains(&label.as_str())).unwrap()
}

/// The focus rests on its row: what the row's own check says.
fn rest(s: &mut Session) -> Vec<String> {
    s.clock.advance(1);
    let effects = s.app.app_tick();
    s.run(effects)
}

/// Presses a key and answers the check it asks for by hand: these names
/// in this state, the others as listed.
fn press_answered(s: &mut Session, key: &str, states: &[(&str, Freshness)]) -> Vec<String> {
    let said = s.key_quiet(key);
    assert!(said.is_empty(), "{key}: {said:?}");
    let check = s.app.take_requests().into_iter().find_map(|r| match r {
        Request::CheckTargets {
            search,
            token,
            hits,
        } => Some((search, token, hits)),
        _ => None,
    });
    let (search, token, hits) = check.expect("a check");
    let state = |place: &Place| {
        let name = place.name().unwrap_or_default();
        let found = states.iter().find(|(n, _)| *n == name);
        found.map_or(Freshness::Fresh, |(_, state)| *state)
    };
    let results = hits
        .iter()
        .map(|h| (h.place.clone(), state(&h.place)))
        .collect();
    let effects = s.app.handle(AppEvent::TargetsChecked {
        search,
        token,
        results,
    });
    s.run(effects)
}

#[test]
fn changed_files_are_counted_at_the_first_press_and_the_next_goes_on() {
    let changed = ["R\u{e9}sum\u{e9}.txt", "notes.txt"];
    for key in KEYS {
        let mut f = open();
        search(&mut f.s, "*.txt");
        f.s.key("ctrl+a");
        for name in changed {
            f.change(name);
        }
        let focused = list(&f.s).focused().unwrap().id.clone();
        let first = first_of(&f.s, &changed);
        let line = format!("2 of 4 changed since listed. Press again to go on. First: {first}.");
        let said = f.s.key(key);
        assert_eq!(said, [line.as_str()], "{key}");
        assert!(within_cells(
            &line,
            "2 of 4 changed since listed. Press again"
        ));
        f.nothing_done();
        // Their rows say so first; the marks and the focus stay.
        assert_eq!(rows_saying(&f.s, "changed"), changed);
        assert_eq!(list(&f.s).selected_count(), 4);
        assert_eq!(list(&f.s).focused().unwrap().id, focused);
        // Still changed, and heard: no third press.
        f.hear();
        let said = f.s.key(key);
        assert!(asks(&f.s), "{key}: {said:?}");
        assert!(!said.iter().any(|l| l.contains("Press again")), "{said:?}");
        // No leaves the files, and the line was used once.
        f.s.key("n");
        f.nothing_done();
        assert_eq!(f.s.key(key), [line.as_str()], "{key}");
        f.nothing_done();
    }
}

#[test]
fn the_only_changed_target_is_named_and_not_said_twice() {
    for key in KEYS {
        let mut f = Fixture::with_changed_notes();
        assert_eq!(f.s.key(key), [LINE], "{key}");
        assert!(within_cells(LINE, "Changed since listed: notes.txt."));
        f.nothing_done();
        assert_eq!(rows_saying(&f.s, "changed"), ["notes.txt"]);
        assert!(
            rest(&mut f.s).is_empty(),
            "the row's own check adds nothing"
        );
        f.hear();
        f.s.key(key);
        assert!(asks(&f.s), "{key}");
    }
    // The row's own check said it before the press: its word is still
    // drawn with the line.
    let mut f = Fixture::with_changed_notes();
    assert_eq!(
        rest(&mut f.s),
        ["notes.txt, changed since this list was made"]
    );
    assert_eq!(f.s.key("delete"), [LINE]);
    assert_eq!(rows_saying(&f.s, "changed"), ["notes.txt"]);
}

#[test]
fn with_the_question_turned_off_the_second_press_does_the_job() {
    for key in ["f6", "delete"] {
        let mut settings = settings();
        settings.confirm.move_items = false;
        settings.confirm.trash = false;
        let mut f = open_with(settings);
        search(&mut f.s, "notes*");
        f.change("notes.txt");
        assert_eq!(f.s.key(key), [LINE], "{key}");
        f.nothing_done();
        assert!(f.work.join("notes.txt").exists());
        f.hear();
        f.s.key(key);
        assert!(!f.work.join("notes.txt").exists(), "{key}");
        let moved = f.dir.path().join("out").join("notes.txt").exists();
        assert_eq!(
            (moved, f.trash.count()),
            (key == "f6", usize::from(key != "f6"))
        );
    }
}

/// A held key or a quick double press is not a second press: he has not
/// heard the line yet (lane RP3a).
#[test]
fn a_press_before_the_line_was_heard_does_nothing_and_the_line_stands() {
    type Way = fn(&mut Session, &str) -> Vec<String>;
    let from_the_actions: Way = |s, _| {
        let mut said = through_actions(s, &ids::TRASH);
        said.retain(|line| line.contains("Press again"));
        said
    };
    let by_key: Way = |s, key| s.key(key);
    for (key, press) in [
        ("f6", by_key),
        ("delete", by_key),
        ("delete", from_the_actions),
    ] {
        let mut settings = settings();
        settings.confirm.move_items = false;
        settings.confirm.trash = false;
        let mut f = open_with(settings);
        search(&mut f.s, "notes*");
        f.change("notes.txt");
        assert_eq!(f.s.key(key), [LINE], "{key}");
        for _ in 0..3 {
            assert!(press(&mut f.s, key).is_empty(), "{key}");
            f.nothing_done();
            assert!(f.work.join("notes.txt").exists(), "{key}");
        }
        f.s.clock.advance(1);
        assert!(press(&mut f.s, key).is_empty(), "{key}: one second");
        f.nothing_done();
        assert!(f.work.join("notes.txt").exists(), "{key}");
        // The first line still stands: no third line, the job runs.
        f.s.clock.advance(1);
        press(&mut f.s, key);
        assert!(!f.work.join("notes.txt").exists(), "{key}");
    }
}

#[test]
fn copy_view_and_edit_go_on_at_the_first_press() {
    let mut f = Fixture::with_changed_notes();
    f.s.key("f5");
    assert!(asks(&f.s));
    f.s.key("n");
    f.s.key("f3");
    assert!(f.s.app.viewer_open());
    f.s.key("escape");
    for key in ["f5", "f3", "f4"] {
        let mut f = Fixture::with_changed_notes();
        let said = press_answered(&mut f.s, key, &[("notes.txt", Freshness::Unknown)]);
        assert!(!said.iter().any(|l| l.contains("Press again")), "{said:?}");
        match key {
            "f5" => assert!(asks(&f.s)),
            "f3" => assert!(f.s.app.viewer_open()),
            _ => assert_eq!(said, ["Back in diroxide, work"], "the editor ran"),
        }
    }
}

#[test]
fn a_gone_file_still_stops_the_job_and_nothing_is_remembered() {
    for key in KEYS {
        let mut f = open();
        search(&mut f.s, "*.txt");
        f.s.key("ctrl+a");
        f.change("notes.txt");
        let line = "1 of 4 changed since listed. Press again to go on. First: notes.txt.";
        assert_eq!(f.s.key(key), [line], "{key}");
        f.hear();
        let raccoon = f.work.join("raccoon \u{1f99d}.txt");
        let away = f.dir.path().join("away.txt");
        fs::rename(&raccoon, &away).unwrap();
        let gone = "1 of 4 is gone. Nothing was done. First: raccoon \u{1f99d}.txt.";
        assert_eq!(f.s.key(key), [gone], "{key}");
        f.nothing_done();
        // Back as it was, time and all: the changed line comes again.
        fs::rename(&away, &raccoon).unwrap();
        assert_eq!(f.s.key(key), [line], "{key}");
        f.nothing_done();
    }
}

#[test]
fn a_file_that_changed_between_the_two_presses_is_said_first() {
    let mut f = open();
    search(&mut f.s, "*.txt");
    f.s.key("ctrl+a");
    f.change("notes.txt");
    let one = "1 of 4 changed since listed. Press again to go on. First: notes.txt.";
    assert_eq!(f.s.key("delete"), [one]);
    f.hear();
    f.change("raccoon \u{1f99d}.txt");
    let first = first_of(&f.s, &["notes.txt", "raccoon \u{1f99d}.txt"]);
    let two = format!("2 of 4 changed since listed. Press again to go on. First: {first}.");
    assert_eq!(f.s.key("delete"), [two]);
    f.nothing_done();
    assert_eq!(
        rows_saying(&f.s, "changed"),
        ["notes.txt", "raccoon \u{1f99d}.txt"]
    );
    f.hear();
    f.s.key("delete");
    assert!(asks(&f.s));
}

#[test]
fn files_that_could_not_be_checked_ask_for_another_press_too() {
    use Freshness::{Changed, Unknown};
    for key in KEYS {
        let mut f = open();
        search(&mut f.s, "notes*");
        let locked = [("notes.txt", Unknown)];
        let line = "Could not check: notes.txt. Press again to go on.";
        assert_eq!(press_answered(&mut f.s, key, &locked), [line], "{key}");
        f.nothing_done();
        assert_eq!(rows_saying(&f.s, "not checked"), ["notes.txt"]);
        // It could be read now, and changed: he did not hear that.
        f.hear();
        let said = press_answered(&mut f.s, key, &[("notes.txt", Changed)]);
        assert_eq!(said, [LINE], "{key}");
        assert_eq!(rows_saying(&f.s, "changed"), ["notes.txt"]);
        f.hear();
        press_answered(&mut f.s, key, &[("notes.txt", Changed)]);
        assert!(asks(&f.s), "{key}");
    }
    let mut f = open();
    search(&mut f.s, "*.txt");
    f.s.key("ctrl+a");
    let two = [("notes.txt", Unknown), ("raccoon \u{1f99d}.txt", Unknown)];
    let first = first_of(&f.s, &["notes.txt", "raccoon \u{1f99d}.txt"]);
    let line = format!("2 of 4 could not be checked. Press again to go on. First: {first}.");
    assert_eq!(press_answered(&mut f.s, "delete", &two), [line]);
    // One more changed: the changed line, with the others counted.
    f.hear();
    let three = [two[0], two[1], ("R\u{e9}sum\u{e9}.txt", Changed)];
    let line = "1 of 4 changed since listed. Press again to go on. \
                First: R\u{e9}sum\u{e9}.txt. 2 more could not be checked.";
    assert_eq!(press_answered(&mut f.s, "delete", &three), [line]);
    f.nothing_done();
    // One of them back as listed: nothing new, so it goes on, and the
    // row loses its word.
    f.hear();
    press_answered(&mut f.s, "delete", &three[1..]);
    assert!(asks(&f.s));
    f.s.key("n");
    assert_eq!(rows_saying(&f.s, "not checked"), ["raccoon \u{1f99d}.txt"]);
}

#[test]
fn the_second_press_may_come_from_the_actions_list_the_palette_or_a_menu() {
    type Way = (&'static str, fn(&mut Session) -> Vec<String>);
    let ways: [Way; 5] = [
        ("the key", |s| s.key("delete")),
        ("the Actions list", |s| through_actions(s, &ids::TRASH)),
        ("the palette", |s| through_palette(s, &ids::TRASH)),
        ("a menu", |s| through_menu(s, ids::MENU_FILE, &ids::TRASH)),
        ("a row of the Actions list, by its answer", |s| {
            s.key("shift+f10");
            let dialog = s.app.dialog().unwrap().0;
            let answer = Answer::Chosen(ids::TRASH.as_str().to_owned());
            let effects = s.app.handle(AppEvent::Answer { dialog, answer });
            s.run(effects)
        }),
    ];
    for (first, press) in ways {
        for (second, again) in ways {
            let mut f = Fixture::with_changed_notes();
            let said = press(&mut f.s);
            assert_eq!(said.last().map(String::as_str), Some(LINE), "{first}");
            f.nothing_done();
            f.hear();
            let said = again(&mut f.s);
            assert!(asks(&f.s), "{first}, then {second}: {said:?}");
        }
    }
}

/// Something done between the two presses.
type Between = (&'static str, fn(&mut Session));

#[test]
fn what_only_says_something_or_opens_a_list_does_not_forget() {
    let between: [Between; 7] = [
        ("Say status", |s| {
            s.key("ctrl+d");
        }),
        ("Help", |s| {
            s.key("shift+f1");
        }),
        ("Say status from the palette", |s| {
            through_palette(s, &ids::SAY_STATUS);
        }),
        ("the Actions list opened and closed", |s| {
            s.key("shift+f10");
            s.key("down");
            s.key("escape");
        }),
        ("the palette opened and closed", |s| {
            s.command(ids::PALETTE);
            s.key("down");
            s.key("escape");
        }),
        ("the menu bar opened and closed", |s| {
            s.key("f9");
            s.key("down");
            s.key("escape");
        }),
        ("the row's own check", |s| {
            rest(s);
        }),
    ];
    for (what, act) in between {
        let mut f = Fixture::with_changed_notes();
        assert_eq!(f.s.key("delete"), [LINE], "{what}");
        act(&mut f.s);
        assert!(f.s.app.results_shown(), "{what}");
        f.hear();
        let said = f.s.key("delete");
        assert!(asks(&f.s), "{what}: {said:?}");
    }
}

#[test]
fn anything_else_he_does_between_the_presses_forgets() {
    let between: [Between; 16] = [
        // The rows come in the walk's order: one of the two moves.
        ("Home, End and back", |s| {
            s.key("home");
            s.key("end");
            focus_row(s, "notes.txt");
        }),
        ("a letter and back", |s| {
            s.key("r");
            s.key("n");
        }),
        ("a click and back", |s| {
            focus_row(s, "raccoon \u{1f99d}.txt");
            focus_row(s, "notes.txt");
        }),
        ("marks set and cleared", |s| {
            s.key("ctrl+a");
            s.command(ids::PALETTE);
            choose(s, &ids::SELECT_NONE);
        }),
        ("closed and opened again", |s| {
            s.key("escape");
            s.command(ids::SEARCH_RESULTS);
            focus_row(s, "notes.txt");
        }),
        ("closed by its answer", |s| {
            let dialog = s.app.dialog().unwrap().0;
            let answer = Answer::Cancel;
            let effects = s.app.handle(AppEvent::Answer { dialog, answer });
            s.run(effects);
            s.command(ids::SEARCH_RESULTS);
            focus_row(s, "notes.txt");
        }),
        ("a new search", |s| {
            s.key("ctrl+f");
            s.key("home");
            s.key("enter");
            focus_row(s, "notes.txt");
        }),
        ("Copy", |s| {
            s.key("f5");
            s.key("n");
        }),
        ("Move", |s| {
            assert_eq!(s.key("f6"), [LINE]);
        }),
        ("Delete for good, from the palette", |s| {
            assert_eq!(
                through_palette(s, &ids::DELETE_PERMANENTLY).last().unwrap(),
                LINE
            );
        }),
        ("View", |s| {
            s.key("f3");
            s.key("escape");
        }),
        ("Edit", |s| {
            s.key("f4");
        }),
        ("Enter", |s| {
            s.key("enter");
        }),
        ("the filter opened and closed", |s| {
            s.key("ctrl+s");
            s.key("escape");
        }),
        ("a refused command", |s| {
            through_palette(s, &ids::RENAME);
        }),
        ("Escape while the second check runs", |s| {
            s.clock.advance(2);
            s.key_quiet("delete");
            assert_eq!(s.key("escape"), ["Check stopped. Nothing was done."]);
        }),
    ];
    for (what, act) in between {
        let mut f = open();
        search(&mut f.s, "*.txt");
        focus_row(&mut f.s, "notes.txt");
        f.change("notes.txt");
        assert_eq!(f.s.key("delete"), [LINE], "{what}");
        act(&mut f.s);
        assert_eq!(list(&f.s).focused().unwrap().label, "notes.txt", "{what}");
        // A search made again lists the file as it is now.
        if what == "a new search" {
            f.change("notes.txt");
        }
        assert_eq!(f.s.key("delete"), [LINE], "{what}");
        f.nothing_done();
    }
}

#[test]
fn in_a_collections_and_a_labels_list_the_trash_key_never_asks_twice() {
    for label in [false, true] {
        let mut f = open();
        let names = ["notes.txt", "report.pdf"];
        if label {
            for name in names {
                f.s.focus(name);
                f.s.key("ctrl+1");
            }
            f.s.command(ids::LABELS);
        } else {
            let places = names.map(|n| place(&f.work.join(n)));
            Collections::in_state_folder(&f.dir.path().join("state"))
                .add("Trip photos", places.to_vec(), f.s.clock.as_ref())
                .unwrap();
            f.s.command(ids::COLLECTIONS);
        }
        f.s.key("enter");
        assert!(f.s.app.results_shown());
        f.s.key("ctrl+a");
        f.change("notes.txt");
        let line = "1 of 2 changed since listed. Press again to go on. First: notes.txt.";
        for key in ["f6", "shift+delete"] {
            assert_eq!(f.s.key(key), [line], "{key}");
            f.nothing_done();
            assert_eq!(rows_saying(&f.s, "changed"), ["notes.txt"]);
            f.hear();
            f.s.key(key);
            assert!(asks(&f.s), "{key}");
            f.s.key("n");
        }
        let said = f.s.key("delete");
        assert!(!said[0].contains("Press again"), "{said:?}");
        assert!(list(&f.s).is_empty(), "both left the list: {said:?}");
        f.nothing_done();
        assert!(f.work.join("notes.txt").exists());
    }
}

#[test]
fn a_move_into_a_zip_is_refused_before_any_file_is_read() {
    let dir = temp();
    let demo = demo(dir.path());
    let out = demo.join("out");
    fs::write(out.join("new.txt"), "new").unwrap();
    let (registry, trash) = registry_with_trash(&dir.path().join("bin"));
    let right = place(&demo.join("course.zip")).into_archive();
    let mut s = Session::open(place(&out), right, registry, Setup::default());
    search(&mut s, "new*");
    fs::write(out.join("new.txt"), "new, and more").unwrap();
    let said = s.key_quiet("f6");
    assert_eq!(
        said,
        ["Archives are read only here. Use Pack to make a new one."]
    );
    let asked = s.app.take_requests();
    let check = asked
        .iter()
        .any(|r| matches!(r, Request::CheckTargets { .. }));
    assert!(!check, "{asked:?}");
    assert!(out.join("new.txt").exists());
    assert_eq!(trash.count(), 0);
}

/// Delete for good on every row goes to its question at the first press.
fn untouched(s: &mut Session, what: &str) {
    assert!(s.app.results_shown(), "{what}");
    assert!(!list(s).is_empty(), "{what}");
    s.key("ctrl+a");
    let said = s.key("shift+delete");
    assert!(asks(s), "{what}: {said:?}");
    s.key("n");
}

#[test]
fn untouched_rows_of_every_kind_of_list_are_as_listed() {
    let mut f = open();
    // Recent files: one opened from the panel.
    f.s.focus("notes.txt");
    f.s.key("enter");
    f.s.command(ids::RECENT_FILES);
    untouched(&mut f.s, "recent files");
    f.s.key("escape");
    f.s.command(ids::NEWEST_FILES);
    untouched(&mut f.s, "newest files");
    f.s.key("escape");
    f.s.command(ids::FLAT_VIEW);
    if !f.s.app.results_shown() {
        f.s.key("enter");
    }
    untouched(&mut f.s, "the flat view");
    f.s.key("escape");
    // A collection's items, a folder among them.
    let places = ["report.pdf", "Photos"].map(|n| place(&f.work.join(n)));
    Collections::in_state_folder(&f.dir.path().join("state"))
        .add("Trip photos", places.to_vec(), f.s.clock.as_ref())
        .unwrap();
    f.s.command(ids::COLLECTIONS);
    f.s.key("enter");
    untouched(&mut f.s, "a collection");
    f.nothing_moved();
}

#[test]
fn untouched_members_of_a_zip_are_as_listed() {
    let dir = temp();
    let demo = demo(dir.path());
    let (registry, trash) = registry_with_trash(&dir.path().join("bin"));
    let out = demo.join("out");
    let mut s = Session::open(place(&demo), place(&out), registry, Setup::default());
    crate::search_archives::search(&mut s, "name a.txt or name d.txt", "", true);
    assert_eq!(list(&s).len(), 2);
    untouched(&mut s, "members of a zip");
    assert_eq!(trash.count(), 0);
}
