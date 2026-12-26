//! Trash in this panel (alpha 7, lane LP1), over the same test-only bin
//! as the trash browser's tests, so the owner's trash is never listed or
//! touched: the list opens over the active panel's folder with its landing
//! line; its rows are marked, sorted, filtered and read again; Enter and
//! the delete keys ask the browser's own questions; every way out says so
//! and brings the folder back as it was; what works on files or on the
//! folder beneath is refused in words; and the dialog still opens beside
//! it, both following one trash.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use diroxide_app::commands::ids;
use diroxide_core::format::within_cells;
use diroxide_core::{ArgValue, Command, CommandId, Side};

use crate::support::{Session, place};
use crate::trash::{TestBin, focus_row, question, rows, session};

const ROW: &str = "This row is in the trash. Restore it first.";
const FOLDER: &str = "This panel shows a list. Open a folder first.";

/// A session whose trash holds three files of the work folder:
/// notes.txt the newest, then budget.xlsx, then old.txt.
fn three() -> (tempfile::TempDir, PathBuf, Arc<TestBin>, Session) {
    let (dir, work, bin, s) = session(TestBin::new);
    fs::write(work.join("old.txt"), b"old").unwrap();
    bin.trash(&work.join("old.txt"), 13);
    bin.trash(&work.join("budget.xlsx"), 15);
    bin.trash(&work.join("notes.txt"), 16);
    (dir, work, bin, s)
}

/// The same, with the list open in the left panel.
fn opened() -> (tempfile::TempDir, PathBuf, Arc<TestBin>, Session) {
    let (dir, work, bin, mut s) = three();
    s.command(ids::TRASH_BROWSE_HERE);
    assert!(shows(&s, Side::Left));
    (dir, work, bin, s)
}

fn shows(s: &Session, side: Side) -> bool {
    s.app.panel(side).built_in_list().is_some()
}

/// The names a panel's list shows, in order.
fn names(s: &Session, side: Side) -> Vec<String> {
    s.app
        .panel(side)
        .shown_list()
        .rows()
        .iter()
        .map(|row| row.label.clone())
        .collect()
}

/// The name of the row the active panel's list is on.
fn on(s: &Session) -> String {
    s.app
        .active_panel()
        .shown_list()
        .focused()
        .map(|row| row.label.clone())
        .unwrap_or_default()
}

/// A line's meaning is in a Braille display's first 40 cells.
fn fits(line: &str, meaning: &str) {
    assert!(line.starts_with(meaning), "{line}");
    assert!(within_cells(line, meaning), "{line}");
}

#[test]
fn it_opens_over_the_active_panels_folder_and_says_its_landing_line() {
    let (_dir, work, _bin, mut s) = three();
    let folder = s.names(Side::Left);
    let said = s.command(ids::TRASH_BROWSE_HERE);
    assert_eq!(said, ["Reading the trash", "Trash, 3 items, left panel"]);
    fits(&said[1], "Trash, 3 items, left panel");
    assert!(s.dialog().is_none(), "in the panel, not a dialog");
    assert_eq!(
        names(&s, Side::Left),
        ["notes.txt", "budget.xlsx", "old.txt"]
    );
    // The dialog's words, the name first and the folder last.
    let list = s.app.active_panel().shown_list();
    let row = list.rows()[0].spoken();
    assert!(row.starts_with("notes.txt, deleted "), "{row}");
    assert!(row.ends_with(&*work.to_string_lossy()), "{row}");
    assert_eq!(list.position_text(), "1 of 3");
    // The folder is beneath, untouched, and the other panel too.
    assert_eq!(s.app.active_panel().place(), &place(&work));
    assert_eq!(s.names(Side::Left), folder);
    assert!(!shows(&s, Side::Right));
    let title = s.app.title_line();
    assert_eq!(title, "Trash, left panel, sorted by deleted time");
    fits(&title, "Trash, left panel");
}

#[test]
fn the_dialog_says_the_same_rows_and_both_follow_one_trash() {
    let (_dir, _work, bin, mut s) = opened();
    let here: Vec<String> = s
        .app
        .active_panel()
        .shown_list()
        .rows()
        .iter()
        .map(|row| row.spoken())
        .collect();
    let said = s.command(ids::TRASH_BROWSER);
    assert_eq!(said[0], "Reading the trash");
    assert_eq!(s.dialog_title().as_deref(), Some("Trash, 3 items"));
    assert_eq!(rows(&s), here);
    focus_row(&mut s, "budget.xlsx");
    s.key("enter");
    s.key("enter");
    let said = s.key("y");
    assert!(said.contains(&"Restored 1 item.".to_owned()), "{said:?}");
    assert_eq!(bin.count(), 2);
    assert_eq!(s.dialog_title().as_deref(), Some("Trash, 2 items"));
    s.key("escape");
    assert!(s.dialog().is_none());
    assert_eq!(names(&s, Side::Left), ["notes.txt", "old.txt"]);
}

#[test]
fn an_empty_trash_opens_an_empty_list_that_says_so() {
    let (_dir, _work, _bin, mut s) = session(TestBin::new);
    let said = s.command(ids::TRASH_BROWSE_HERE);
    assert_eq!(said, ["Reading the trash", "Trash is empty, left panel"]);
    assert!(shows(&s, Side::Left));
    assert_eq!(
        s.app.active_panel().shown_list().empty_text(),
        "Trash is empty"
    );
    for id in [
        ids::ENTER,
        ids::TRASH,
        ids::DELETE_PERMANENTLY,
        ids::COPY,
        ids::LIST_DOWN,
        ids::SELECT_TOGGLE,
    ] {
        assert_eq!(s.command(id.clone()), ["Trash is empty"], "{id}");
        assert!(s.dialog().is_none(), "{id}");
    }
    let said = s.command(ids::SAY_STATUS);
    fits(&said[0], "Trash is empty");
}

#[test]
fn a_trash_that_cannot_be_listed_leaves_the_panel_as_it_was() {
    let (_dir, work, _bin, mut s) = session(TestBin::unlisted);
    let said = s.command(ids::TRASH_BROWSE_HERE);
    assert_eq!(
        said,
        [
            "Reading the trash",
            "The trash cannot be listed on this system."
        ]
    );
    assert!(!shows(&s, Side::Left));
    assert_eq!(s.app.active_panel().place(), &place(&work));
}

#[test]
fn moves_marks_and_letters_work_as_in_any_list() {
    let (_dir, _work, _bin, mut s) = opened();
    let said = s.key("down");
    assert!(said[0].starts_with("budget.xlsx, deleted "), "{said:?}");
    assert!(said[0].ends_with(", 2 of 3"), "{said:?}");
    assert_eq!(s.key("space"), ["Marked"]);
    assert_eq!(on(&s), "old.txt");
    assert_eq!(s.command(ids::SELECT_ALL), ["3 items selected"]);
    let said = s.command(ids::SAY_STATUS);
    fits(&said[0], "3 selected. Trash, 3 items, on old.txt");
    assert_eq!(s.command(ids::SELECT_NONE), ["Nothing selected"]);
    s.command(ids::LIST_HOME);
    assert_eq!(on(&s), "notes.txt");
    let said = s.command(ids::INTO);
    assert_eq!(said, ["Not a folder: notes.txt, in the trash"]);
    // The folder's own marks are its own.
    assert_eq!(s.app.active_panel().list().selected_count(), 0);
}

#[test]
fn the_sort_is_newest_first_and_every_column_sorts() {
    let (_dir, _work, _bin, mut s) = opened();
    s.command(ids::SORT_LIST);
    assert_eq!(s.dialog_title().as_deref(), Some("Sort the items by"));
    assert_eq!(
        rows(&s),
        ["Name", "Deleted time, current", "Original folder"]
    );
    focus_row(&mut s, "Name");
    let said = s.key("enter");
    fits(&said[0], "Sorted by name. notes.txt");
    assert_eq!(
        names(&s, Side::Left),
        ["budget.xlsx", "notes.txt", "old.txt"]
    );
    assert_eq!(on(&s), "notes.txt", "the focus stays on its row");
    s.command(ids::SORT_LIST);
    focus_row(&mut s, "Deleted time");
    s.key("enter");
    assert_eq!(
        names(&s, Side::Left),
        ["notes.txt", "budget.xlsx", "old.txt"]
    );
    s.command(ids::SORT_LIST);
    focus_row(&mut s, "Deleted time");
    let said = s.key("enter");
    fits(&said[0], "Sorted by deleted time, reversed.");
    assert_eq!(
        names(&s, Side::Left),
        ["old.txt", "budget.xlsx", "notes.txt"]
    );
    assert_eq!(
        s.app.title_line(),
        "Trash, left panel, sorted by deleted time, reversed"
    );
}

#[test]
fn an_action_reaches_only_the_rows_the_filter_shows() {
    let (_dir, _work, bin, mut s) = opened();
    s.command(ids::SELECT_ALL);
    let said = s.command(ids::FILTER);
    assert!(said[0].starts_with("Filter the items by"), "{said:?}");
    s.type_text("notes");
    let said = s.key("enter");
    fits(&said[0], "Filter notes. notes.txt, selected");
    assert_eq!(names(&s, Side::Left), ["notes.txt"]);
    assert_eq!(
        s.app.title_line(),
        "Trash, left panel, filter notes, sorted by deleted time"
    );
    s.key("delete");
    let (text, listing) = question(&s);
    assert_eq!(text, "Delete 1 item for good? No is the default. y or n");
    assert!(!listing.iter().any(|l| l.contains("budget")), "{listing:?}");
    s.key("n");
    // Escape takes the filter off, and the hidden rows come back unmarked.
    s.key("escape");
    assert!(shows(&s, Side::Left));
    assert_eq!(names(&s, Side::Left).len(), 3);
    assert_eq!(s.app.active_panel().shown_list().selected_ids().len(), 1);
    assert_eq!(bin.count(), 3);
}

#[test]
fn enter_offers_the_browsers_actions_and_restore_keeps_the_list_open() {
    let (_dir, work, bin, mut s) = opened();
    s.command(ids::LIST_END);
    s.command(ids::SELECT_TOGGLE);
    s.command(ids::LIST_HOME);
    s.command(ids::SELECT_NONE);
    // The mark the action does not touch stays.
    s.command(ids::LIST_DOWN);
    let said = s.key("enter");
    assert_eq!(said[0], "budget.xlsx, Restore 1 item, 1 of 3");
    assert_eq!(
        rows(&s),
        [
            "Restore 1 item",
            "Delete 1 item for good",
            "Empty the trash"
        ]
    );
    s.key("enter");
    let (text, listing) = question(&s);
    assert_eq!(text, "Restore 1 item? No is the default. y or n");
    // The folder it goes back into is hidden under this list.
    assert_eq!(listing[0], format!("Under the list: {}", work.display()));
    assert_eq!(s.key("n"), ["Nothing changed."]);
    assert_eq!(bin.count(), 3);
    s.key("enter");
    s.key("enter");
    let said = s.key("y");
    let done = said.iter().filter(|l| *l == "Restored 1 item.").count();
    assert_eq!(done, 1, "said once: {said:?}");
    assert!(
        !said.iter().any(|l| l.starts_with("Trash")),
        "the list follows quietly: {said:?}"
    );
    assert!(work.join("budget.xlsx").is_file());
    assert!(shows(&s, Side::Left));
    assert_eq!(names(&s, Side::Left), ["notes.txt", "old.txt"]);
    assert_eq!(on(&s), "old.txt", "the row after the one that went");
}

#[test]
fn the_marks_stay_on_what_an_action_left() {
    let (_dir, work, _bin, mut s) = opened();
    s.key("space");
    s.key("space");
    assert_eq!(s.app.active_panel().shown_list().selected_count(), 2);
    // Its name is taken, so it stays in the trash and stays marked.
    fs::write(work.join("notes.txt"), b"a new one").unwrap();
    s.key("enter");
    assert_eq!(rows(&s)[0], "Restore 2 items");
    s.key("enter");
    let said = s.key("y");
    assert!(
        said.iter().any(|l| l.starts_with("Restored 1 item.")),
        "{said:?}"
    );
    assert_eq!(names(&s, Side::Left), ["notes.txt", "old.txt"]);
    let list = s.app.active_panel().shown_list();
    assert_eq!(list.selected_count(), 1);
    assert!(list.rows()[0].selected);
}

#[test]
fn the_folders_own_marks_outlive_a_job_on_the_trash() {
    let (_dir, _work, bin, mut s) = three();
    s.focus("report.pdf");
    s.command(ids::SELECT_TOGGLE);
    s.command(ids::TRASH_BROWSE_HERE);
    s.key("delete");
    s.key("y");
    assert_eq!(bin.count(), 2);
    s.key("backspace");
    assert_eq!(s.app.active_panel().list().selected_ids(), ["report.pdf"]);
}

#[test]
fn both_delete_keys_delete_for_good_behind_the_question() {
    let (_dir, _work, bin, mut s) = opened();
    for key in ["delete", "shift+delete"] {
        s.key(key);
        let (text, _) = question(&s);
        assert_eq!(
            text, "Delete 1 item for good? No is the default. y or n",
            "{key}"
        );
        assert_eq!(s.key("n"), ["Nothing changed."], "{key}");
        assert_eq!(bin.count(), 3, "{key}");
    }
    s.key("space");
    s.key("space");
    s.key("delete");
    let said = s.key("y");
    assert!(
        said.contains(&"Deleted 2 items from the trash for good.".to_owned()),
        "{said:?}"
    );
    assert_eq!(bin.count(), 1);
    assert_eq!(names(&s, Side::Left), ["old.txt"]);
    // The last one gone, the panel keeps the empty list.
    s.key("delete");
    s.key("y");
    assert_eq!(bin.count(), 0);
    assert!(shows(&s, Side::Left));
    assert_eq!(s.app.active_panel().shown_list().len(), 0);
    assert_eq!(s.command(ids::ENTER), ["Trash is empty"]);
}

#[test]
fn empty_the_trash_asks_from_the_panel_too() {
    let (_dir, _work, bin, mut s) = opened();
    s.key("enter");
    focus_row(&mut s, "Empty the trash");
    s.key("enter");
    let (text, _) = question(&s);
    assert_eq!(
        text,
        "Empty the trash: delete 3 items for good? No is the default. y or n"
    );
    s.key("y");
    assert_eq!(bin.count(), 0);
    assert!(shows(&s, Side::Left));
    assert!(names(&s, Side::Left).is_empty());
}

#[test]
fn reload_and_the_command_again_read_the_trash_in_place() {
    let (_dir, work, bin, mut s) = opened();
    s.command(ids::LIST_DOWN);
    s.command(ids::SELECT_TOGGLE);
    s.command(ids::LIST_UP);
    assert_eq!(on(&s), "budget.xlsx");
    bin.trash(&work.join("report.pdf"), 14);
    for id in [ids::RELOAD, ids::TRASH_BROWSE_HERE] {
        let said = s.command(id.clone());
        assert_eq!(said, ["Reading the trash", "Trash, 4 items"], "{id}");
        assert_eq!(on(&s), "budget.xlsx", "{id}: the focus is kept");
        let list = s.app.active_panel().shown_list();
        assert_eq!(list.selected_count(), 1, "{id}: the mark is kept");
    }
    assert_eq!(names(&s, Side::Left).len(), 4);
}

#[test]
fn a_move_to_the_trash_and_its_undo_bring_the_list_up_to_date() {
    // The local provider's own trash is never used: the job goes to the
    // test's provider, and the list beside it reads the test's bin.
    let dir = crate::support::temp();
    let work = crate::support::fixture(dir.path());
    let (registry, _held) = crate::support::registry_with_trash(&dir.path().join("held"));
    let mut s = Session::start(
        place(&work),
        place(&work),
        registry,
        None,
        crate::support::settings(),
    );
    let bin = TestBin::new(&dir.path().join("bin"));
    let runtime = std::mem::replace(&mut s.runtime, crate::support::quiet_local());
    s.runtime = runtime.with_trash_bin(Arc::clone(&bin) as Arc<dyn diroxide_vfs::TrashBin>);
    s.command(ids::TRASH_BROWSE_HERE);
    assert!(names(&s, Side::Left).is_empty());
    s.command(ids::SWITCH_PANEL);
    // Something reaches the bin while the job runs, as the system's
    // trash would hold the file.
    bin.trash(&work.join("budget.xlsx"), 16);
    s.focus("notes.txt");
    s.command(ids::TRASH);
    if s.dialog().is_some() {
        s.key("y");
    }
    assert!(!work.join("notes.txt").exists());
    assert_eq!(names(&s, Side::Left), ["budget.xlsx"], "read again");
    bin.trash(&work.join("report.pdf"), 14);
    s.command(ids::UNDO);
    if s.dialog().is_some() {
        s.key("y");
    }
    assert!(work.join("notes.txt").exists());
    assert_eq!(names(&s, Side::Left).len(), 2, "and after the Undo");
}

#[test]
fn every_way_out_says_so_and_the_folder_is_as_it_was() {
    let (_dir, work, _bin, mut s) = three();
    s.focus("report.pdf");
    let history = s.app.active_panel().history().to_vec();
    for key in ["backspace", "left", "alt+up", "alt+left", "escape"] {
        s.command(ids::TRASH_BROWSE_HERE);
        assert!(shows(&s, Side::Left), "{key}");
        let said = s.key(key);
        assert_eq!(said[0], "Trash list closed", "{key}: {said:?}");
        assert!(said[1].starts_with("work, "), "{key}: {said:?}");
        assert_eq!(said.len(), 2, "{key}: {said:?}");
        assert!(!shows(&s, Side::Left), "{key}");
        assert_eq!(s.app.active_panel().place(), &place(&work), "{key}");
        assert_eq!(s.focused(), "report.pdf", "{key}: the folder's cursor");
    }
    s.command(ids::TRASH_BROWSE_HERE);
    let said = s.command(ids::FORWARD);
    assert_eq!(said[0], "Trash list closed", "{said:?}");
    assert_eq!(s.app.active_panel().history(), history.as_slice());
}

#[test]
fn a_place_opened_closes_the_list_and_the_session_never_holds_it() {
    let (_dir, work, _bin, mut s) = opened();
    let saved = s.app.session();
    assert_eq!(
        saved.panel(Side::Left).place.as_ref(),
        Some(&place(&work)),
        "the folder beneath is what is saved"
    );
    let photos = work.join("Photos");
    let said = s
        .run_command(Command::new(ids::GO_PATH).with_arg("place", ArgValue::Place(place(&photos))));
    assert_eq!(said[0], "Trash list closed", "{said:?}");
    assert!(!shows(&s, Side::Left));
    assert_eq!(s.app.active_panel().place(), &place(&photos));
}

#[test]
fn file_and_folder_commands_are_refused_in_words() {
    let (_dir, work, bin, mut s) = opened();
    let refuse = |s: &mut Session, id: CommandId, line: &str| {
        assert_eq!(s.command(id.clone()), [line], "{id}");
        assert!(s.dialog().is_none(), "{id}");
        assert!(shows(s, Side::Left), "{id}");
    };
    for id in [
        ids::VIEW,
        ids::EDIT,
        ids::COPY,
        ids::MOVE,
        ids::RENAME,
        ids::DUPLICATE,
        ids::DETAILS,
        ids::CLIPBOARD_COPY,
        ids::CLIPBOARD_CUT,
        ids::PACK,
        ids::COPY_PATH,
    ] {
        refuse(&mut s, id, ROW);
    }
    for id in [
        ids::MAKE_FOLDER,
        ids::CLIPBOARD_PASTE,
        ids::SELECT_PATTERN,
        ids::COMPARE_FOLDERS,
        ids::SYNCHRONIZE,
    ] {
        refuse(&mut s, id, FOLDER);
    }
    fits(ROW, "This row is in the trash.");
    fits(FOLDER, "This panel shows a list.");
    assert_eq!(bin.count(), 3);
    assert!(work.join("report.pdf").exists());
}

#[test]
fn the_other_panel_copies_under_the_list_only_after_naming_it() {
    let (_dir, work, _bin, mut s) = opened();
    let photos = work.join("Photos");
    let said = s.command(ids::SWITCH_PANEL);
    assert!(said[0].starts_with("Right panel: "), "{said:?}");
    s.run_command(Command::new(ids::GO_PATH).with_arg("place", ArgValue::Place(place(&photos))));
    s.focus("crow.jpg");
    s.command(ids::COPY);
    let (text, listing) = question(&s);
    assert!(
        text.starts_with("Copy 1 item to work, under the list"),
        "{text}"
    );
    assert_eq!(listing[0], format!("Under the list: {}", work.display()));
    s.key("n");
    // Compare needs both folders, and one is hidden.
    let said = s.command(ids::COMPARE_FOLDERS);
    assert_eq!(said, ["Cannot compare: a panel shows a list"]);
    let said = s.command(ids::SAY_OTHER);
    fits(&said[0], "Other panel: Trash, 3 items, on notes");
    assert!(said[0].ends_with(", 1 of 3"), "{said:?}");
    let said = s.command(ids::SWITCH_PANEL);
    assert_eq!(said[0], "Left panel: Trash, 3 items");
}

#[test]
fn the_list_opens_only_where_it_was_asked_for() {
    let (_dir, work, _bin, mut s) = three();
    // Asked for, and the panel left before the answer.
    let asked = s.app.handle(diroxide_app::AppEvent::Command(Command::new(
        ids::TRASH_BROWSE_HERE,
    )));
    let left = s.app.handle(diroxide_app::AppEvent::Command(Command::new(
        ids::SWITCH_PANEL,
    )));
    let said = s.run(asked.into_iter().chain(left).collect());
    assert!(!shows(&s, Side::Left) && !shows(&s, Side::Right));
    assert_eq!(
        said.last().map(String::as_str),
        Some("Trash not opened: the panel changed"),
        "{said:?}"
    );
    // Asked for, and another folder opened before the answer.
    let asked = s.app.handle(diroxide_app::AppEvent::Command(Command::new(
        ids::TRASH_BROWSE_HERE,
    )));
    let gone = s.app.handle(diroxide_app::AppEvent::Command(
        Command::new(ids::GO_PATH).with_arg("place", ArgValue::Place(place(&work.join("Photos")))),
    ));
    let said = s.run(asked.into_iter().chain(gone).collect());
    assert!(
        !shows(&s, Side::Left) && !shows(&s, Side::Right),
        "{said:?}"
    );
    assert_eq!(s.app.active_panel().place(), &place(&work.join("Photos")));
    // A reload whose list is left before the answer says nothing of it.
    s.command(ids::TRASH_BROWSE_HERE);
    let reload = s.key_quiet("ctrl+r");
    assert_eq!(reload, ["Reading the trash"]);
    let said = s.key("backspace");
    assert_eq!(said[0], "Trash list closed", "{said:?}");
    assert!(!shows(&s, Side::Left));
    assert!(!said.iter().any(|l| l.starts_with("Trash not")), "{said:?}");
}

#[test]
fn a_locked_tab_keeps_its_list_and_reads_it_again_when_it_comes_back() {
    let (_dir, work, bin, mut s) = three();
    s.command(ids::TAB_LOCK);
    s.command(ids::TRASH_BROWSE_HERE);
    assert!(shows(&s, Side::Left));
    let photos = work.join("Photos");
    let said = s
        .run_command(Command::new(ids::GO_PATH).with_arg("place", ArgValue::Place(place(&photos))));
    assert_eq!(s.app.active_panel().place(), &place(&photos), "{said:?}");
    assert!(!shows(&s, Side::Left));
    bin.trash(&work.join("report.pdf"), 14);
    let said = s.command(ids::TAB_PREVIOUS);
    assert!(shows(&s, Side::Left), "{said:?}");
    assert_eq!(s.app.active_panel().place(), &place(&work));
    assert_eq!(names(&s, Side::Left).len(), 4, "read again on its way back");
    assert!(
        !said.iter().any(|l| l == "Reading the trash"),
        "quietly: {said:?}"
    );
}

#[test]
fn f1_says_the_lists_own_keys_first() {
    let (_dir, _work, _bin, mut s) = opened();
    s.command(ids::HELP);
    let first = rows(&s)[0].clone();
    assert!(
        first.contains("Enter offers Restore, Delete for good and Empty the trash"),
        "{first}"
    );
    assert!(first.contains("leaves the list"), "{first}");
}

#[test]
fn the_go_menu_holds_it_beside_the_dialogs_row() {
    let (_dir, _work, _bin, s) = session(TestBin::new);
    let menu = s.app.menu_list("go").unwrap();
    let ids: Vec<&str> = menu.rows().iter().map(|r| r.id.as_str()).collect();
    let at = ids.iter().position(|id| *id == "go.trash").unwrap();
    assert_eq!(ids[at + 1], "trash.browse-here");
    assert!(menu.rows()[at + 1].label.starts_with("Trash in this panel"));
}
