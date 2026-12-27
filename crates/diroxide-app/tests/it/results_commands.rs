//! Commands over the results lister (alpha 7, lane RP0): one chosen in
//! the palette or a menu acts on the results as its key does, or is
//! refused in words; in a label's list and a collection's list the trash
//! command takes the items out, marked or focused, and no file is
//! touched. Every trash here is a folder of the test's own.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use diroxide_app::Dialog;
use diroxide_app::commands::ids;
use diroxide_config::Paths;
use diroxide_core::format::within_cells;
use diroxide_core::{CommandId, ListModel, Side};
use diroxide_search::Collections;

use crate::support::{Session, TestTrash, fixture, place, registry_with_trash, settings, temp};

/// Said for a command that is not for the results.
const REFUSED: &str = "Not over the results. Escape closes them.";

struct Fixture {
    _dir: tempfile::TempDir,
    work: PathBuf,
    state: PathBuf,
    trash: Arc<TestTrash>,
    s: Session,
}

fn open() -> Fixture {
    let dir = temp();
    let work = fixture(dir.path());
    let out = dir.path().join("out");
    fs::create_dir_all(&out).unwrap();
    let state = dir.path().join("state");
    let paths = Paths::new(dir.path().join("config"), state.clone());
    let (registry, trash) = registry_with_trash(&dir.path().join("bin"));
    let s = Session::start(
        place(&work),
        place(&out),
        registry,
        Some(&paths),
        settings(),
    );
    Fixture {
        _dir: dir,
        work,
        state,
        trash,
        s,
    }
}

/// The list of the dialog on top: its rows, or a field's candidates.
fn top_list(s: &Session) -> &ListModel {
    match s.dialog() {
        Some(
            Dialog::Choose { list, .. }
            | Dialog::Edit {
                candidates: Some(list),
                ..
            },
        ) => list,
        other => panic!("no list on top: {other:?}"),
    }
}

/// Focuses the row of a command in the dialog on top and presses Enter.
pub fn choose(s: &mut Session, id: &CommandId) -> Vec<String> {
    let at = top_list(s)
        .rows()
        .iter()
        .position(|row| row.id == id.as_str())
        .unwrap_or_else(|| panic!("no row for {id:?}"));
    assert!(s.app.focus_dialog_row(at));
    s.key("enter")
}

pub fn through_palette(s: &mut Session, id: &CommandId) -> Vec<String> {
    s.command(ids::PALETTE);
    choose(s, id)
}

pub fn through_menu(s: &mut Session, menu: CommandId, id: &CommandId) -> Vec<String> {
    s.command(menu);
    choose(s, id)
}

pub fn through_actions(s: &mut Session, id: &CommandId) -> Vec<String> {
    s.key("shift+f10");
    choose(s, id)
}

/// Yes to the question on top, when there is one.
fn yes(s: &mut Session) {
    if matches!(s.dialog(), Some(Dialog::Confirm { .. })) {
        s.key("y");
    }
}

fn search(s: &mut Session, expression: &str) {
    s.key("ctrl+f");
    s.type_text(expression);
    s.key("enter");
    assert!(s.app.results_shown());
}

/// Searches the whole folder, then marks a file in the panel and brings
/// the results back over it: Find files looks only in marked entries.
fn search_then_mark(s: &mut Session, expression: &str, name: &str) {
    search(s, expression);
    s.key("escape");
    s.focus(name);
    s.key("space");
    s.command(ids::SEARCH_RESULTS);
    assert!(s.app.results_shown());
}

fn focused_id(s: &Session) -> String {
    top_list(s).focused().unwrap().id.clone()
}

fn labels_of(s: &Session) -> Vec<String> {
    top_list(s).rows().iter().map(|r| r.label.clone()).collect()
}

fn marks(s: &Session) -> Vec<String> {
    let list = s.app.panel(Side::Left).list();
    list.selected_ids().into_iter().map(str::to_owned).collect()
}

/// Opens the items of the label Urgent, set on these names.
fn open_label(f: &mut Fixture, names: &[&str]) {
    for name in names {
        f.s.focus(name);
        f.s.key("ctrl+1");
    }
    list_label(f);
}

fn list_label(f: &mut Fixture) {
    f.s.command(ids::LABELS);
    f.s.key("enter");
    assert!(f.s.app.results_shown());
}

/// Opens a collection Trip photos of these names.
fn open_collection(f: &mut Fixture, names: &[&str]) {
    let places: Vec<_> = names.iter().map(|n| place(&f.work.join(n))).collect();
    Collections::in_state_folder(&f.state)
        .add("Trip photos", places, f.s.clock.as_ref())
        .unwrap();
    f.s.command(ids::COLLECTIONS);
    f.s.key("enter");
    assert!(f.s.app.results_shown());
}

/// How many items the collection's file holds.
fn collected(f: &Fixture) -> usize {
    let listed = Collections::in_state_folder(&f.state).find("Trip photos");
    listed.unwrap().saved.items.len()
}

#[test]
fn trash_from_the_palette_or_a_menu_takes_the_result_not_the_panels_file() {
    for menu in [false, true] {
        let mut f = open();
        search_then_mark(&mut f.s, "ext pdf", "budget.xlsx");
        let target = PathBuf::from(focused_id(&f.s));
        assert!(target.exists(), "{target:?}");
        let asked = if menu {
            through_menu(&mut f.s, ids::MENU_FILE, &ids::TRASH)
        } else {
            through_palette(&mut f.s, &ids::TRASH)
        };
        assert_eq!(marks(&f.s), ["budget.xlsx"], "{asked:?}");
        yes(&mut f.s);
        assert!(f.work.join("budget.xlsx").exists(), "the panel's marked");
        assert!(f.work.join("notes.txt").exists(), "the panel's focused");
        assert!(!target.exists(), "the result went to the trash");
        assert_eq!(f.trash.count(), 1);
        assert!(f.s.app.results_shown(), "the results stay");
    }
}

#[test]
fn a_command_that_is_not_for_the_results_is_refused_in_words() {
    let mut f = open();
    search_then_mark(&mut f.s, "*.txt", "budget.xlsx");
    let cursor = f.s.focused();
    f.s.key("down");
    let row = focused_id(&f.s);
    let names = f.s.names(Side::Left);
    let here = f.s.app.panel(Side::Left).place().clone();
    for id in [
        ids::RENAME,
        ids::COPY_PATH,
        ids::UNDO,
        ids::LIST_DOWN,
        ids::ENTER,
        ids::TOGGLE_HIDDEN,
        ids::SELECT_PATTERN,
        ids::LABEL_SET,
        ids::GO_PATH,
        ids::SWITCH_PANEL,
        ids::TAB_NEW,
        ids::FLAT_VIEW,
        ids::COLLECTIONS,
        ids::RECENT_CLEAR,
    ] {
        let said = through_palette(&mut f.s, &id);
        assert_eq!(said, [REFUSED], "{id:?}");
        assert!(f.s.app.results_shown(), "{id:?}");
        assert_eq!(focused_id(&f.s), row, "{id:?}");
        assert_eq!(f.s.focused(), cursor, "{id:?}");
        assert_eq!(marks(&f.s), ["budget.xlsx"], "{id:?}");
        assert_eq!(f.s.names(Side::Left), names, "{id:?}");
        assert_eq!(f.s.app.panel(Side::Left).place(), &here, "{id:?}");
    }
    let said = through_menu(&mut f.s, ids::MENU_VIEW, &ids::TOGGLE_HIDDEN);
    assert_eq!(said, [REFUSED]);
    assert!(f.s.app.results_shown());
    assert!(within_cells(REFUSED, "Not over the results. Escape closes"));
}

#[test]
fn say_status_and_help_keep_the_results_open_and_say_what_their_keys_say() {
    let mut f = open();
    search(&mut f.s, "*.txt");
    for (id, key) in [(ids::SAY_STATUS, "ctrl+d"), (ids::HELP, "shift+f1")] {
        let by_key = f.s.key(key);
        assert_eq!(by_key.len(), 1, "{by_key:?}");
        assert_eq!(through_palette(&mut f.s, &id), by_key);
        assert!(f.s.app.results_shown(), "{id:?}");
    }
}

#[test]
fn a_command_that_touches_no_panel_closes_the_results_and_runs_as_before() {
    let mut f = open();
    search(&mut f.s, "*.txt");
    through_palette(&mut f.s, &ids::SETTINGS);
    assert_eq!(f.s.app.dialog_purpose(), Some("Settings"));
    f.s.key("escape");
    assert_eq!(f.s.dialog(), None);
    // Search results brings the same list back, from the list itself too.
    f.s.command(ids::SEARCH_RESULTS);
    through_palette(&mut f.s, &ids::SEARCH_RESULTS);
    assert!(f.s.app.results_shown());
}

#[test]
fn the_marks_the_filter_and_remove_work_on_the_results_from_the_menus() {
    let mut f = open();
    search(&mut f.s, "*.txt");
    let said = through_palette(&mut f.s, &ids::SELECT_ALL);
    assert_eq!(said, ["4 items selected"]);
    assert!(marks(&f.s).is_empty(), "the panel's marks are its own");
    let said = through_palette(&mut f.s, &ids::SELECT_NONE);
    assert_eq!(said, ["Nothing selected"]);
    let said = through_palette(&mut f.s, &ids::FILTER);
    assert_eq!(said, ["Refine results, empty"]);
    f.s.key("escape");
    assert!(f.s.app.results_shown());
    // Remove from results, in the Search menu.
    let label = top_list(&f.s).focused().unwrap().label.clone();
    f.s.key("f9");
    f.s.key("s");
    f.s.key("enter");
    let said = choose(&mut f.s, &ids::SEARCH_REMOVE_ROW);
    // The row now focused is said after it, in the same message.
    let line = format!("Removed {label} from the results. The file stays. ");
    assert_eq!(said.len(), 1, "{said:?}");
    let row = said[0].strip_prefix(&line).unwrap();
    assert_eq!(row, top_list(&f.s).announce_focus());
    assert!(row.ends_with(", 1 of 3"), "{row}");
    assert_eq!(top_list(&f.s).len(), 3);
}

#[test]
fn flat_view_from_the_palette_still_turns_the_flat_view_off() {
    let mut f = open();
    f.s.command(ids::FLAT_VIEW);
    f.s.key("enter");
    assert!(f.s.app.results_shown());
    let said = through_palette(&mut f.s, &ids::FLAT_VIEW);
    assert_eq!(said, ["Flat view off. work."]);
    assert_eq!(f.s.dialog(), None);
}

/// The ways to the trash command that are not its key.
const WAYS: [fn(&mut Session) -> Vec<String>; 3] = [
    |s| through_actions(s, &ids::TRASH),
    |s| through_palette(s, &ids::TRASH),
    |s| through_menu(s, ids::MENU_FILE, &ids::TRASH),
];

#[test]
fn in_a_collections_list_no_way_to_the_trash_command_touches_the_file() {
    for way in WAYS {
        let mut f = open();
        open_collection(&mut f, &["report.pdf", "notes.txt"]);
        let said = way(&mut f.s);
        yes(&mut f.s);
        assert_eq!(f.trash.count(), 0, "{said:?}");
        assert!(f.work.join("report.pdf").exists());
        assert_eq!(collected(&f), 1);
        assert_eq!(labels_of(&f.s), ["notes.txt"]);
        assert!(
            said[0].starts_with("Removed 1 from Trip photos. The file was not touched."),
            "{said:?}"
        );
    }
}

#[test]
fn in_a_labels_list_no_way_to_the_trash_command_touches_the_file() {
    for way in WAYS {
        let mut f = open();
        open_label(&mut f, &["notes.txt", "report.pdf"]);
        let first = top_list(&f.s).focused().unwrap().label.clone();
        let said = way(&mut f.s);
        yes(&mut f.s);
        assert_eq!(f.trash.count(), 0, "{said:?}");
        let file = f.work.join(&first);
        assert!(file.exists());
        assert!(f.s.app.labels().labels_of(&place(&file)).is_empty());
        assert_eq!(top_list(&f.s).len(), 1);
        let start = format!("Label urgent removed from {first}");
        assert!(said[0].starts_with(&start), "{said:?}");
    }
}

#[test]
fn the_actions_list_names_what_the_trash_command_does_in_each_list() {
    let name = |s: &mut Session| {
        s.key("shift+f10");
        let rows = top_list(s).rows();
        let row = rows.iter().find(|r| r.id == ids::TRASH.as_str()).unwrap();
        assert!(row.label.chars().count() <= 40);
        row.label.clone()
    };
    let mut f = open();
    search(&mut f.s, "*.txt");
    assert_eq!(name(&mut f.s), "Move to the trash");
    let mut f = open();
    open_collection(&mut f, &["report.pdf"]);
    assert_eq!(name(&mut f.s), "Remove from collection");
    let mut f = open();
    open_label(&mut f, &["report.pdf"]);
    assert_eq!(name(&mut f.s), "Take the label off");
}

/// The delete key, or the Actions list.
const KEY_AND_ACTIONS: [fn(&mut Session) -> Vec<String>; 2] =
    [|s| s.key("delete"), |s| through_actions(s, &ids::TRASH)];

#[test]
fn in_a_collections_list_the_marked_items_go_and_the_focused_one_stays() {
    for way in KEY_AND_ACTIONS {
        let mut f = open();
        // One of the three marked is gone from the disk: it goes too.
        open_collection(
            &mut f,
            &["report.pdf", "gone.txt", "notes.txt", "budget.xlsx"],
        );
        for _ in 0..3 {
            f.s.key("space");
        }
        assert!(focused_id(&f.s).ends_with("budget.xlsx"));
        f.s.app.take_status_lines();
        let said = way(&mut f.s);
        assert_eq!(labels_of(&f.s), ["budget.xlsx"], "{said:?}");
        assert_eq!(collected(&f), 1);
        assert_eq!(f.trash.count(), 0);
        let row = f.s.dialog().unwrap().focus_line();
        let line = format!("Removed 3 from Trip photos. The files were not touched. {row}");
        assert_eq!(said, [line.as_str()]);
        assert!(within_cells(&line, "Removed 3 from Trip photos."));
        let lines = f.s.app.take_status_lines();
        assert_eq!(lines.iter().filter(|l| **l == line).count(), 1);
        // None marked: the focused one goes, and nothing is left.
        let said = way(&mut f.s);
        let line = "Removed 1 from Trip photos. The file was not touched. List is empty.";
        assert_eq!(said, [line]);
        assert_eq!(collected(&f), 0);
    }
}

#[test]
fn in_a_labels_list_the_marked_items_go_and_the_focused_one_stays() {
    for way in KEY_AND_ACTIONS {
        let mut f = open();
        let names = [
            "budget.xlsx",
            "notes.txt",
            "raccoon \u{1f99d}.txt",
            "report.pdf",
        ];
        for name in names {
            f.s.focus(name);
            f.s.key("ctrl+1");
        }
        // One of the three marked is gone from the disk: it goes too.
        fs::remove_file(f.work.join("budget.xlsx")).unwrap();
        list_label(&mut f);
        let stays = top_list(&f.s).focused().unwrap().label.clone();
        assert_ne!(stays, "budget.xlsx");
        f.s.key("down");
        for _ in 0..3 {
            f.s.key("space");
        }
        f.s.key("home");
        f.s.app.take_status_lines();
        let said = way(&mut f.s);
        assert_eq!(labels_of(&f.s), [stays.as_str()], "{said:?}");
        assert_eq!(f.trash.count(), 0);
        let row = f.s.dialog().unwrap().focus_line();
        let line = format!("Label urgent removed from 3 items. {row}");
        assert_eq!(said, [line.as_str()]);
        assert!(within_cells(&line, "Label urgent removed from 3 items."));
        // Said once: the count is not a status line of its own.
        let lines = f.s.app.take_status_lines();
        let counted = lines.iter().filter(|l| l.contains("removed from"));
        assert_eq!(counted.count(), 1, "{lines:?}");
        // None marked: the focused one goes, and nothing is left.
        let said = way(&mut f.s);
        let line = format!("Label urgent removed from {stays}. List is empty.");
        assert_eq!(said, [line]);
        // One undo a removal, and the three come back together.
        f.s.key("escape");
        f.s.key("escape");
        assert_eq!(f.s.dialog(), None);
        let said = f.s.key("ctrl+z");
        assert_eq!(said, [format!("Undid label urgent on {stays}")]);
        let said = f.s.key("ctrl+z");
        assert_eq!(said, ["Undid label urgent on 3 items"]);
    }
}
