//! Volumes in this panel (alpha 7, lane LP2), over the made-up volumes of
//! the Volumes list's tests (never the owner's drives): the list opens over
//! the active panel's folder with its landing line; its rows are the
//! dialog's, their state first, sorted, filtered and read again, and never
//! marked; Enter offers the dialog's actions, and Open leaves the list and
//! lands in the volume; every way out says so and brings the folder back as
//! it was; what works on files or on the folder beneath is refused in
//! words; and no plugin is told of the list.
//!
//! No test here lists a real drive: each session has its volumes replaced
//! before its first command. The answers that come late are tested beside
//! the code, in `app/volumes_ui.rs`.

use std::sync::Arc;

use diroxide_app::commands::ids;
use diroxide_core::format::within_cells;
use diroxide_core::{ArgValue, Command, CommandId, Side};
use diroxide_vfs::{LocalPlace, PlaceRole, VolumeKind};
use serde_json::json;

use crate::plugins::{Act, MANIFEST, TestLauncher, World, enable, id, world};
use crate::support::{Session, place, quiet_local};
use crate::volumes::{focus_row, rows, session, with_actions};

const ROW: &str = "This row is a volume. Enter for actions.";
const FOLDER: &str = "This panel shows a list. Open a folder first.";
const MARKS: &str = "Volumes are not marked.";

/// The list open in the left panel, over the four made-up volumes.
fn opened() -> (World, Session) {
    let (w, mut s) = session();
    s.command(ids::VOLUMES_BROWSE_HERE);
    assert!(shows(&s, Side::Left));
    (w, s)
}

/// A session with no volume at all.
fn empty() -> (World, Session) {
    let (w, mut s) = with_actions();
    let runtime = std::mem::replace(&mut s.runtime, quiet_local());
    s.runtime = runtime.with_local_volumes(Vec::new());
    (w, s)
}

fn shows(s: &Session, side: Side) -> bool {
    s.app.panel(side).built_in_list().is_some()
}

/// The rows a panel's list shows, in order.
fn names(s: &Session, side: Side) -> Vec<String> {
    let list = s.app.panel(side).shown_list();
    list.rows().iter().map(|row| row.label.clone()).collect()
}

/// The volumes' own names a panel's list shows, in order.
fn volumes(s: &Session, side: Side) -> Vec<String> {
    names(s, side)
        .iter()
        .map(|row| {
            let head = row.split(',').next().unwrap();
            head.split(": ").nth(1).unwrap().to_owned()
        })
        .collect()
}

/// The row the active panel's list is on.
fn on(s: &Session) -> String {
    let list = s.app.active_panel().shown_list();
    list.focused().map(|r| r.label.clone()).unwrap_or_default()
}

/// Moves the panel's list to the row that starts so.
fn go(s: &mut Session, starts: &str) {
    s.command(ids::LIST_HOME);
    for _ in 0..10 {
        if on(s).starts_with(starts) {
            return;
        }
        s.key("down");
    }
    panic!("no row starts with {starts}: {:?}", names(s, Side::Left));
}

/// A line's meaning is in a Braille display's first 40 cells.
fn fits(line: &str, meaning: &str) {
    assert!(line.starts_with(meaning), "{line}");
    assert!(within_cells(line, meaning), "{line}");
}

#[test]
fn it_opens_over_the_active_panels_folder_and_says_its_landing_line() {
    let (w, mut s) = session();
    let folder = s.names(Side::Left);
    let said = s.command(ids::VOLUMES_BROWSE_HERE);
    assert_eq!(
        said[..2],
        ["Reading the volumes", "Volumes, 4 items, left panel"]
    );
    fits(&said[1], "Volumes, 4 items, left panel");
    assert!(
        said.len() <= 3,
        "after it, the focused row once at most: {said:?}"
    );
    assert!(s.dialog().is_none(), "in the panel, not a dialog");
    // The dialog's words, the state first.
    let shown = names(&s, Side::Left);
    for start in [
        "Mounted: Backup, removable, 412 GB free",
        "Mounted: slow, removable, checking free space",
        "Connected: Memory box, memfs, ",
        "Connected: Spare shelf, memfs, ",
    ] {
        assert!(shown.iter().any(|r| r.starts_with(start)), "{shown:#?}");
    }
    for row in &shown {
        fits(row, row.split(',').next().unwrap());
    }
    // The folder is beneath, untouched, and the other panel too.
    assert_eq!(s.app.active_panel().place(), &place(&w.work));
    assert_eq!(s.names(Side::Left), folder);
    assert!(!shows(&s, Side::Right));
    let title = s.app.title_line();
    assert_eq!(title, "Volumes, left panel, sorted by name");
    fits(&title, "Volumes, left panel");
}

#[test]
fn the_dialog_says_the_same_rows() {
    let (_w, mut s) = opened();
    let list = s.app.active_panel().shown_list();
    let mut here: Vec<String> = list.rows().iter().map(|r| r.spoken()).collect();
    s.command(ids::VOLUMES);
    assert_eq!(s.dialog_title().as_deref(), Some("Volumes, 4 volumes"));
    let mut dialog = rows(&s);
    here.sort();
    dialog.sort();
    assert_eq!(dialog, here);
    s.key("escape");
    assert!(shows(&s, Side::Left), "the panel keeps its list");
}

#[test]
fn no_volumes_opens_an_empty_list_that_says_so() {
    let (_w, mut s) = empty();
    let said = s.command(ids::VOLUMES_BROWSE_HERE);
    assert_eq!(said, ["Reading the volumes", "No volumes, left panel"]);
    assert!(shows(&s, Side::Left));
    for id in [
        ids::ENTER,
        ids::TRASH,
        ids::DELETE_PERMANENTLY,
        ids::COPY,
        ids::LIST_DOWN,
    ] {
        assert_eq!(s.command(id.clone()), ["No volumes"], "{id}");
        assert!(s.dialog().is_none(), "{id}");
    }
    let said = s.command(ids::SAY_STATUS);
    fits(&said[0], "No volumes");
}

#[test]
fn no_row_is_marked_and_each_key_that_marks_says_so() {
    let (_w, mut s) = opened();
    for id in [
        ids::SELECT_TOGGLE,
        ids::SELECT_ALL,
        ids::SELECT_NONE,
        ids::SELECT_INVERT,
    ] {
        assert_eq!(s.command(id.clone()), [MARKS], "{id}");
    }
    assert_eq!(s.key("space"), [MARKS]);
    assert_eq!(s.app.active_panel().shown_list().selected_count(), 0);
    fits(MARKS, MARKS);
    let said = s.command(ids::SAY_STATUS);
    fits(&said[0], "Volumes, 4 items");
    assert!(!said[0].contains("selected"), "{said:?}");
    assert!(!said[0].contains("no selection"), "{said:?}");
}

#[test]
fn moves_and_the_way_in_say_the_volume() {
    let (_w, mut s) = opened();
    go(&mut s, "Mounted: Backup");
    let said = s.command(ids::INTO);
    assert!(
        said[0].starts_with("Not a folder: Mounted: Backup"),
        "{said:?}"
    );
    assert!(said[0].ends_with(", a volume"), "{said:?}");
    let list = s.app.active_panel().shown_list();
    assert!(list.position_text().ends_with(" of 4"));
}

#[test]
fn every_column_sorts_and_a_reload_puts_the_rows_in_order() {
    let (_w, mut s) = opened();
    s.command(ids::SORT_LIST);
    assert_eq!(s.dialog_title().as_deref(), Some("Sort the items by"));
    assert_eq!(rows(&s), ["Name, current", "State", "Free space"]);
    focus_row(&mut s, "State");
    let said = s.key("enter");
    fits(&said[0], "Sorted by state. ");
    assert_eq!(
        volumes(&s, Side::Left),
        ["Memory box", "Spare shelf", "Backup", "slow"]
    );
    s.command(ids::SORT_LIST);
    focus_row(&mut s, "Free space");
    let said = s.key("enter");
    fits(&said[0], "Sorted by free space. ");
    let by_free = volumes(&s, Side::Left);
    let place_of = |name: &str| by_free.iter().position(|v| v == name).unwrap();
    assert!(place_of("Backup") < place_of("slow"), "{by_free:?}");
    assert_eq!(
        s.app.title_line(),
        "Volumes, left panel, sorted by free space"
    );
    s.command(ids::SORT_LIST);
    focus_row(&mut s, "Name");
    s.key("enter");
    let said = s.command(ids::RELOAD);
    assert_eq!(said[..2], ["Reading the volumes again", "Volumes, 4 items"]);
    assert_eq!(
        volumes(&s, Side::Left),
        ["Backup", "Memory box", "slow", "Spare shelf"]
    );
}

#[test]
fn the_command_over_its_own_list_reads_it_again_with_the_focus_kept() {
    let (_w, mut s) = opened();
    go(&mut s, "Mounted: slow");
    let said = s.command(ids::VOLUMES_BROWSE_HERE);
    assert_eq!(said[..2], ["Reading the volumes again", "Volumes, 4 items"]);
    fits(&said[0], "Reading the volumes again");
    assert!(on(&s).starts_with("Mounted: slow"), "{}", on(&s));
}

#[test]
fn the_filter_narrows_the_rows_and_escape_takes_it_off() {
    let (_w, mut s) = opened();
    let said = s.command(ids::FILTER);
    assert!(said[0].starts_with("Filter the items by"), "{said:?}");
    s.type_text("backup");
    let said = s.key("enter");
    fits(&said[0], "Filter backup. Mounted: Backup");
    assert_eq!(volumes(&s, Side::Left), ["Backup"]);
    assert_eq!(
        s.app.title_line(),
        "Volumes, left panel, filter backup, sorted by name"
    );
    s.key("escape");
    assert!(shows(&s, Side::Left));
    assert_eq!(names(&s, Side::Left).len(), 4);
    s.command(ids::FILTER);
    s.type_text("nothing-like-it");
    let said = s.key("enter");
    assert!(said[0].contains("No item matches the filter"), "{said:?}");
}

#[test]
fn enter_offers_the_dialogs_actions_and_open_lands_in_the_volume() {
    let (w, mut s) = opened();
    go(&mut s, "Mounted: Backup");
    let said = s.key("enter");
    let actions = if cfg!(windows) { 3 } else { 4 };
    assert_eq!(said[0], format!("Backup, Open, 1 of {actions}"), "{said:?}");
    let shown = rows(&s);
    assert_eq!(shown[0], "Open");
    assert_eq!(shown.last().map(String::as_str), Some("Hide"));
    // Escape goes back to the row in the panel.
    s.key("escape");
    assert!(s.dialog().is_none());
    assert!(on(&s).starts_with("Mounted: Backup"));
    s.key("enter");
    let said = s.key("enter");
    assert!(s.dialog().is_none());
    assert!(!shows(&s, Side::Left));
    assert_eq!(
        s.app.panel(Side::Left).place(),
        &place(&w.work.join("stick"))
    );
    assert!(
        !said.iter().any(|l| l == "Volumes list closed"),
        "the folder's landing line alone: {said:?}"
    );
    assert!(said.iter().any(|l| l.starts_with("stick, ")), "{said:?}");
}

#[test]
fn an_action_without_its_plugin_says_why() {
    let (_w, mut s) = opened();
    go(&mut s, "Mounted: Backup");
    s.key("enter");
    focus_row(&mut s, "Eject");
    let said = s.key("enter");
    assert_eq!(
        said[0], "Eject needs the Volume actions plugin.",
        "{said:?}"
    );
    s.key("escape");
    assert!(s.dialog().is_none());
    assert!(shows(&s, Side::Left));
}

#[test]
fn eject_runs_the_plugins_command_and_the_list_stays_and_follows() {
    let (w, mut s) = with_actions();
    let said = s.command(ids::VOLUMES_BROWSE_HERE);
    assert!(!said.iter().any(|l| l.contains("List devices")), "{said:?}");
    s.key("enter");
    focus_row(&mut s, "Eject");
    // The volume is gone when its command ends: here the made-up list is.
    let runtime = std::mem::replace(&mut s.runtime, quiet_local());
    let shelf = LocalPlace::new(
        place(&w.work.join("Photos")),
        PlaceRole::Mount,
        VolumeKind::Removable,
    );
    s.runtime = runtime.with_local_volumes(vec![shelf]);
    let said = s.key("enter");
    assert!(
        said.iter().any(|l| l == "Rows: stick. By Volume actions."),
        "the row's identity is the selection: {said:?}"
    );
    assert!(s.dialog().is_none());
    assert_eq!(volumes(&s, Side::Left), ["Photos"], "read again");
    assert!(
        !said.iter().any(|l| l.starts_with("Volumes, ")),
        "quietly: {said:?}"
    );
}

#[test]
fn hide_leaves_the_volume_out_of_the_panel_and_the_setting_has_it() {
    let (w, mut s) = opened();
    go(&mut s, "Mounted: slow");
    s.key("enter");
    focus_row(&mut s, "Hide");
    let said = s.key("enter");
    let hidden = "Hidden: slow. Settings, Hidden volumes has it.";
    assert_eq!(said.iter().filter(|l| *l == hidden).count(), 1, "{said:?}");
    assert!(shows(&s, Side::Left));
    assert_eq!(names(&s, Side::Left).len(), 3);
    assert!(!volumes(&s, Side::Left).contains(&"slow".to_owned()));
    let key = place(&w.work.join("slow")).to_string();
    assert_eq!(s.app.settings().hidden_volumes, std::slice::from_ref(&key));
    s.command(ids::RELOAD);
    assert_eq!(names(&s, Side::Left).len(), 3, "still left out");
}

#[test]
fn nothing_is_deleted_and_file_and_folder_commands_are_refused_in_words() {
    let (w, mut s) = opened();
    let delete = "A volume is not deleted. Enter for actions.";
    let refuse = |s: &mut Session, id: CommandId, line: &str| {
        assert_eq!(s.command(id.clone()), [line], "{id}");
        assert!(s.dialog().is_none(), "{id}");
        assert!(shows(s, Side::Left), "{id}");
    };
    for id in [ids::TRASH, ids::DELETE_PERMANENTLY] {
        refuse(&mut s, id, delete);
    }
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
    fits(delete, "A volume is not deleted.");
    fits(ROW, ROW);
    assert!(w.work.join("stick").is_dir());
}

#[test]
fn every_way_out_says_so_and_the_folder_is_as_it_was() {
    let (w, mut s) = session();
    s.focus("report.pdf");
    let history = s.app.active_panel().history().to_vec();
    for key in ["backspace", "left", "alt+up", "alt+left", "escape"] {
        s.command(ids::VOLUMES_BROWSE_HERE);
        assert!(shows(&s, Side::Left), "{key}");
        let said = s.key(key);
        assert_eq!(said[0], "Volumes list closed", "{key}: {said:?}");
        assert!(said[1].starts_with("work, "), "{key}: {said:?}");
        assert_eq!(said.len(), 2, "{key}: {said:?}");
        assert!(!shows(&s, Side::Left), "{key}");
        assert_eq!(s.app.active_panel().place(), &place(&w.work), "{key}");
        assert_eq!(s.focused(), "report.pdf", "{key}: the folder's cursor");
    }
    fits("Volumes list closed", "Volumes list closed");
    s.command(ids::VOLUMES_BROWSE_HERE);
    let said = s.command(ids::FORWARD);
    assert_eq!(said[0], "Volumes list closed", "{said:?}");
    assert_eq!(s.app.active_panel().history(), history.as_slice());
    // A place opened closes it too.
    s.command(ids::VOLUMES_BROWSE_HERE);
    let photos = place(&w.work.join("Photos"));
    let said = s
        .run_command(Command::new(ids::GO_PATH).with_arg("place", ArgValue::Place(photos.clone())));
    assert_eq!(said[0], "Volumes list closed", "{said:?}");
    assert_eq!(s.app.active_panel().place(), &photos);
}

#[test]
fn the_other_panel_copies_under_the_list_only_after_naming_it() {
    let (w, mut s) = opened();
    let photos = w.work.join("Photos");
    let said = s.command(ids::SWITCH_PANEL);
    assert!(said[0].starts_with("Right panel: "), "{said:?}");
    s.run_command(Command::new(ids::GO_PATH).with_arg("place", ArgValue::Place(place(&photos))));
    s.focus("crow.jpg");
    s.command(ids::COPY);
    let (text, listing) = crate::trash::question(&s);
    assert!(
        text.starts_with("Copy 1 item to work, under the list"),
        "{text}"
    );
    assert_eq!(listing[0], format!("Under the list: {}", w.work.display()));
    s.key("n");
    let said = s.command(ids::SAY_OTHER);
    fits(&said[0], "Other panel: Volumes, 4 items, on ");
    assert!(said[0].ends_with(" of 4"), "{said:?}");
    let said = s.command(ids::SWITCH_PANEL);
    assert_eq!(said[0], "Left panel: Volumes, 4 items");
}

#[test]
fn the_list_opens_only_where_it_was_asked_for() {
    let (_w, mut s) = session();
    let command = |id: CommandId| diroxide_app::AppEvent::Command(Command::new(id));
    let asked = s.app.handle(command(ids::VOLUMES_BROWSE_HERE));
    let left = s.app.handle(command(ids::SWITCH_PANEL));
    let said = s.run(asked.into_iter().chain(left).collect());
    assert!(!shows(&s, Side::Left) && !shows(&s, Side::Right));
    let line = "Volumes not opened: the panel changed";
    assert_eq!(said.last().map(String::as_str), Some(line), "{said:?}");
    fits(line, line);
    // A reload whose list is left before the answer says nothing of it.
    s.command(ids::VOLUMES_BROWSE_HERE);
    assert_eq!(s.key_quiet("ctrl+r"), ["Reading the volumes again"]);
    let said = s.key("backspace");
    assert_eq!(said[0], "Volumes list closed", "{said:?}");
    assert!(
        !said.iter().any(|l| l.starts_with("Volumes not")),
        "{said:?}"
    );
    assert!(!shows(&s, Side::Right));
}

#[test]
fn a_locked_tab_keeps_its_list_when_a_volume_opens() {
    let (w, mut s) = session();
    s.command(ids::TAB_LOCK);
    s.command(ids::VOLUMES_BROWSE_HERE);
    go(&mut s, "Mounted: Backup");
    s.key("enter");
    let said = s.key("enter");
    let stick = place(&w.work.join("stick"));
    assert_eq!(s.app.active_panel().place(), &stick, "{said:?}");
    assert!(!shows(&s, Side::Left), "in a new tab: {said:?}");
    assert!(
        said.iter().any(|l| l.starts_with("Tab locked: ")),
        "{said:?}"
    );
    let said = s.command(ids::TAB_PREVIOUS);
    assert!(shows(&s, Side::Left), "{said:?}");
    assert_eq!(s.app.active_panel().place(), &place(&w.work));
    assert_eq!(names(&s, Side::Left).len(), 4);
    assert!(
        !said.iter().any(|l| l.starts_with("Reading the volumes")),
        "quietly: {said:?}"
    );
}

#[test]
fn a_tab_that_comes_back_reads_the_volumes_again() {
    let (w, mut s) = with_actions();
    s.command(ids::TAB_LOCK);
    s.command(ids::VOLUMES_BROWSE_HERE);
    assert_eq!(volumes(&s, Side::Left), ["Backup"]);
    let photos = place(&w.work.join("Photos"));
    s.run_command(Command::new(ids::GO_PATH).with_arg("place", ArgValue::Place(photos)));
    assert!(!shows(&s, Side::Left));
    let runtime = std::mem::replace(&mut s.runtime, quiet_local());
    let mount = |name: &str| {
        LocalPlace::new(
            place(&w.work.join(name)),
            PlaceRole::Mount,
            VolumeKind::Removable,
        )
    };
    s.runtime = runtime.with_local_volumes(vec![mount("stick"), mount("Photos")]);
    let said = s.command(ids::TAB_PREVIOUS);
    assert!(shows(&s, Side::Left), "{said:?}");
    assert!(
        !said.iter().any(|l| l.starts_with("Reading the volumes")),
        "quietly: {said:?}"
    );
    // A new row goes last: no row moves under the owner's fingers.
    assert_eq!(volumes(&s, Side::Left), ["Backup", "Photos"]);
}

/// A plugin that calls the host, over one made-up volume.
fn plugin(acts: &[(&str, Act)]) -> (World, Session) {
    let w = world(MANIFEST);
    enable(&w.paths);
    let mut s = crate::plugins::session(&w, TestLauncher::with(acts));
    let shelf = LocalPlace::new(
        place(&w.work.join("Photos")),
        PlaceRole::Mount,
        VolumeKind::Removable,
    );
    let runtime = std::mem::replace(&mut s.runtime, quiet_local());
    s.runtime = runtime.with_local_volumes(vec![shelf]);
    (w, s)
}

#[test]
fn a_plugin_is_told_no_list_and_nothing_of_the_folder_beneath() {
    let ask = Act::Call("panel/get", json!({"panel": "left"}));
    let (_w, mut s) = plugin(&[("ask", ask), ("count", Act::Rows)]);
    s.focus("report.pdf");
    s.command(ids::SELECT_TOGGLE);
    s.command(ids::VOLUMES_BROWSE_HERE);
    assert!(shows(&s, Side::Left));
    // Its commands are refused over the list.
    let said = s.run_command(Command::new(id("line-counter.count")));
    assert_eq!(said, [FOLDER]);
    s.command(ids::SWITCH_PANEL);
    let said = s.run_command(Command::new(id("line-counter.ask")));
    let answer = said.iter().find(|l| l.starts_with("Host said")).unwrap();
    assert!(answer.contains("work"), "the folder is said: {answer}");
    for hidden in ["olumes", "Mounted", "report.pdf", "lister"] {
        assert!(!answer.contains(hidden), "{hidden}: {answer}");
    }
}

#[test]
fn it_takes_the_place_of_any_other_list_and_the_other_way_round() {
    let changes = Act::Call(
        "lister/open",
        json!({"lister": "changes", "title": "Changed files", "rows": [
            {"name": "b.txt", "kind": "item", "extra": {"id": "b.txt", "state": "Modified", "lines": "12"}}
        ]}),
    );
    let (w, mut s) = plugin(&[("show", changes)]);
    let folder = w.paths.config_dir.parent().unwrap();
    let bin = crate::trash::TestBin::new(&folder.join("bin"));
    let runtime = std::mem::replace(&mut s.runtime, quiet_local());
    s.runtime = runtime.with_trash_bin(bin as Arc<dyn diroxide_vfs::TrashBin>);
    let kind = |s: &Session| {
        let over = s.app.active_panel().list_over().unwrap();
        over.key().1.to_owned()
    };
    s.run_command(Command::new(id("line-counter.show")));
    assert_eq!(kind(&s), "changes");
    let said = s.command(ids::VOLUMES_BROWSE_HERE);
    assert!(
        said.contains(&"Volumes, 1 item, left panel".to_owned()),
        "{said:?}"
    );
    assert_eq!(kind(&s), "volumes");
    s.command(ids::TRASH_BROWSE_HERE);
    assert_eq!(kind(&s), "trash");
    s.command(ids::VOLUMES_BROWSE_HERE);
    assert_eq!(kind(&s), "volumes");
}

#[test]
fn a_letter_never_reaches_the_folder_beneath() {
    let (_w, mut s) = opened();
    let folder = s.focused();
    let row = on(&s);
    let said = s.key("alt+r");
    assert_eq!(on(&s), row, "{said:?}");
    assert_eq!(s.focused(), folder, "{said:?}");
}

#[test]
fn f1_says_the_lists_own_keys_first() {
    let (_w, mut s) = opened();
    s.command(ids::HELP);
    let first = rows(&s)[0].clone();
    assert!(first.contains("Enter offers the actions"), "{first}");
    assert!(first.contains("reads the volumes again"), "{first}");
    assert!(first.contains("leaves the list"), "{first}");
}

#[test]
fn the_go_menu_holds_it_beside_the_dialogs_row() {
    let (_w, s) = session();
    let menu = s.app.menu_list("go").unwrap();
    let ids: Vec<&str> = menu.rows().iter().map(|r| r.id.as_str()).collect();
    let at = ids.iter().position(|id| *id == "go.volumes").unwrap();
    assert_eq!(ids[at + 1], "volumes.browse-here");
    assert!(
        menu.rows()[at + 1]
            .label
            .starts_with("Volumes in this panel")
    );
}
