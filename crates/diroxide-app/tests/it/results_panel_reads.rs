//! Reading from search results in a panel (alpha 7, lane RP3b): Enter,
//! View, Show in its folder, Refine, Remove from results and the Actions
//! list act on the rows; the file under the cursor is checked after a rest
//! however the cursor came there; an action that waits is let go in words
//! when the list is left; and the folder hidden beneath keeps its cursor,
//! its marks and its place while the list stays. Every trash here is a
//! folder of the test's own, and no file is opened through the system.

use std::fs;

use diroxide_app::commands::ids;
use diroxide_app::{AppEvent, Dialog, Request};
use diroxide_core::format::within_cells;
use diroxide_core::{Command, CommandId, Effect, ListModel, Side};
use diroxide_search::{Freshness, SearchHit};
use serde_json::json;

use crate::archives::demo;
use crate::plugins::{Act, MANIFEST, TestLauncher, enable, id, session as plugin_session, world};
use crate::results_commands::{choose, through_palette};
use crate::results_panel::{Fixture, ROW, list, open, search, shows, stops};
use crate::support::{Session, Setup, place, registry_with_trash, temp};
use crate::trash::{TestBin, session as trash_session};
use crate::volumes::session as volumes_session;

const STOPPED: &str = "Check stopped. Nothing was done.";

/// Puts the list's cursor on the first row with this name; the last line
/// said.
fn go(s: &mut Session, name: &str) -> String {
    let mut said = s.key("home");
    for _ in 0..list(s).len() {
        if list(s).focused().unwrap().label == name {
            return said.pop().unwrap_or_default();
        }
        said = s.key("down");
    }
    panic!("no row {name}: {:?}", list(s).rows());
}

fn labels(list: &ListModel) -> Vec<String> {
    list.rows().iter().map(|r| r.label.clone()).collect()
}

fn on(s: &Session) -> String {
    list(s).focused().unwrap().label.clone()
}

/// Rests on the row: its check runs, and what it says.
fn rest(s: &mut Session) -> Vec<String> {
    s.clock.advance(1);
    let effects = s.app.app_tick();
    s.run(effects)
}

/// Rests on the row without the check's answer: the name of the file
/// asked about.
fn rest_asks(s: &mut Session) -> Option<String> {
    s.clock.advance(1);
    let effects = s.app.app_tick();
    s.run_quiet(effects);
    s.app.take_requests().into_iter().find_map(|r| match r {
        Request::CheckStale { hit, .. } => Some(hit.entry.name.clone()),
        _ => None,
    })
}

/// View pressed, its check asked for and not answered.
fn waiting(s: &mut Session) -> (u64, u64, Vec<SearchHit>) {
    s.app.take_requests();
    assert!(s.key_quiet("f3").is_empty());
    let asked = s.app.take_requests();
    let check = asked.into_iter().find_map(|r| match r {
        Request::CheckTargets {
            search,
            token,
            hits,
        } => Some((search, token, hits)),
        _ => None,
    });
    check.expect("a check")
}

/// The check's answer, late: every file as listed.
fn answered(s: &mut Session, check: &(u64, u64, Vec<SearchHit>)) -> Vec<String> {
    let (search, token, hits) = check;
    let results = hits
        .iter()
        .map(|h| (h.place.clone(), Freshness::Fresh))
        .collect();
    let effects = s.app.handle(AppEvent::TargetsChecked {
        search: *search,
        token: *token,
        results,
    });
    s.run(effects)
}

/// Results of `expression` in the left panel; the folder beneath has
/// budget.xlsx marked and its cursor there.
fn results_of(f: &mut Fixture, expression: &str) {
    search(&mut f.s, expression);
    f.s.key("escape");
    f.s.focus("budget.xlsx");
    f.s.key("space");
    f.s.focus("budget.xlsx");
    f.s.command(ids::SEARCH_RESULTS_HERE);
    assert!(shows(&f.s, Side::Left));
}

/// The whole meaning is within the first 40 cells.
fn fits(line: &str, meaning: &str) {
    assert!(line.starts_with(meaning), "{line}");
    assert!(within_cells(line, meaning), "{line}");
}

// ---- Enter ----

#[test]
fn enter_on_a_folder_opens_it_here_and_the_list_goes() {
    let mut f = open();
    results_of(&mut f, "Photos");
    let said = f.s.key("enter");
    assert_eq!(said[0], "Results list closed", "{said:?}");
    assert!(said[1].starts_with("Photos, "), "{said:?}");
    assert!(!shows(&f.s, Side::Left));
    let here = f.s.app.panel(Side::Left).place();
    assert_eq!(*here, place(&f.work.join("Photos")));
    // Back is the folder that was beneath, as he left it.
    f.s.key("alt+left");
    assert_eq!(*f.s.app.panel(Side::Left).place(), place(&f.work));
    // The results are kept.
    f.s.command(ids::SEARCH_RESULTS);
    assert!(f.s.app.results_shown());
}

#[test]
fn enter_on_a_file_gives_the_open_effect_and_the_list_stays() {
    let mut f = Fixture::in_panel();
    go(&mut f.s, "notes.txt");
    let before = f.beneath();
    f.s.effects.clear();
    let effects = f.s.app.handle(AppEvent::Command(Command::new(ids::ENTER)));
    let opens: Vec<&Effect> = effects
        .iter()
        .filter(|e| matches!(e, Effect::OpenExternally(_)))
        .collect();
    assert_eq!(
        opens,
        [&Effect::OpenExternally(place(&f.work.join("notes.txt")))]
    );
    // The effect is looked at and never carried out.
    let said: Vec<&str> = effects
        .iter()
        .filter_map(|e| match e {
            Effect::Announce(message) => Some(message.text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(said, ["Opening notes.txt"]);
    assert!(shows(&f.s, Side::Left));
    assert_eq!(f.beneath(), before);
}

#[test]
fn enter_stops_a_running_search_and_says_so_once() {
    let (mut f, search) = Fixture::running();
    f.found(search, &["course.zip"]);
    // An archive opens as a place, whatever the walk still does.
    let folder = f.work.join("Photos");
    let entry = diroxide_core::Entry::new("Photos", diroxide_core::EntryKind::Folder);
    let hits = vec![SearchHit::new(place(&folder), entry)];
    let effects = f.s.app.handle(AppEvent::SearchFound { search, hits });
    f.s.run_quiet(effects);
    f.s.key_quiet("end");
    f.s.app.take_requests();
    f.s.said.clear();
    f.s.key_quiet("enter");
    assert!(stops(&mut f.s));
    let texts: Vec<&str> = f.s.said.iter().map(|m| m.text.as_str()).collect();
    let stopped = texts.iter().filter(|t| t.contains("Stopped at 2 found."));
    assert_eq!(stopped.count(), 1, "{texts:?}");
    assert!(!shows(&f.s, Side::Left));
    assert!(f.done(search, 2, true).is_empty());
}

#[test]
fn enter_on_an_archive_and_on_a_member_of_one() {
    let dir = temp();
    let demo = demo(dir.path());
    fs::write(demo.join("plain.txt"), "plain\n").unwrap();
    let (registry, _trash) = registry_with_trash(&dir.path().join("bin"));
    let right = place(&demo.join("out"));
    let mut s = Session::open(place(&demo), right, registry, Setup::default());
    crate::search_archives::search(&mut s, "a.txt", "", true);
    s.key("shift+f10");
    choose(&mut s, &ids::SEARCH_RESULTS_HERE);
    assert!(shows(&s, Side::Left));
    let row = list(&s).announce_focus();
    s.effects.clear();
    // A member opens in the viewer, never through the system.
    let said = s.key("enter");
    assert!(s.app.viewer_open(), "{said:?}");
    let opened = s.effects.iter();
    let opened = opened.filter(|e| matches!(e, Effect::OpenExternally(_)));
    assert_eq!(opened.count(), 0);
    assert_eq!(s.key("escape"), [row]);
    assert!(shows(&s, Side::Left));
    // Its folder is inside the archive.
    let said = s.command(ids::SEARCH_SHOW_IN_FOLDER);
    assert_eq!(said[0], "Results list closed", "{said:?}");
    let inside = place(&demo.join("course.zip")).into_archive();
    let inside = inside.join("week1").unwrap();
    assert_eq!(*s.app.panel(Side::Left).place(), inside);
    assert_eq!(s.focused(), "a.txt");
    s.command(ids::UP);
    s.command(ids::UP);
    // The archive itself opens as a place.
    crate::search_archives::search(&mut s, "course.zip", "", false);
    s.key("shift+f10");
    choose(&mut s, &ids::SEARCH_RESULTS_HERE);
    let said = s.key("enter");
    assert_eq!(said[0], "Results list closed", "{said:?}");
    let archive = place(&demo.join("course.zip")).into_archive();
    assert_eq!(*s.app.panel(Side::Left).place(), archive);
}

#[test]
fn over_an_empty_list_the_row_commands_say_so() {
    let mut f = open();
    results_of(&mut f, "*.zzz");
    let before = f.beneath();
    for id in [
        ids::ENTER,
        ids::VIEW,
        ids::SEARCH_SHOW_IN_FOLDER,
        ids::SEARCH_REMOVE_ROW,
    ] {
        assert_eq!(f.s.command(id.clone()), ["Nothing found"], "{id}");
        assert_eq!(f.s.dialog(), None, "{id}");
        assert!(shows(&f.s, Side::Left), "{id}");
        assert_eq!(f.beneath(), before, "{id}");
    }
}

// ---- View ----

#[test]
fn view_goes_back_to_its_row_and_not_to_a_file_of_that_name_beneath() {
    let mut f = open();
    fs::write(f.work.join("Backup").join("notes.txt"), b"older notes").unwrap();
    results_of(&mut f, "notes.txt");
    assert_eq!(list(&f.s).len(), 2);
    let other = place(&f.work.join("Backup").join("notes.txt")).to_string();
    f.s.key("home");
    if !list(&f.s).focused().unwrap().id.starts_with(&other) {
        f.s.key("down");
    }
    let row = list(&f.s).announce_focus();
    let id = list(&f.s).focused().unwrap().id.clone();
    assert!(id.starts_with(&other), "{id}");
    let before = f.beneath();
    assert_eq!(before.1, "budget.xlsx", "the folder's own cursor");
    for close in ["escape", "command"] {
        f.s.key("f3");
        assert!(f.s.app.viewer_open());
        let said = if close == "escape" {
            f.s.key("escape")
        } else {
            f.s.command(ids::CLOSE_VIEWER)
        };
        assert_eq!(said, [row.as_str()], "{close}: the row, once");
        assert!(!f.s.app.viewer_open());
        assert!(shows(&f.s, Side::Left));
        assert_eq!(f.s.app.active_side(), Side::Left);
        assert_eq!(list(&f.s).focused().unwrap().id, id);
        assert_eq!(f.beneath(), before, "{close}");
    }
    f.no_file_touched();
}

#[test]
fn next_file_in_the_viewer_leaves_the_lists_cursor() {
    let mut f = Fixture::in_panel();
    f.s.key("home");
    let row = list(&f.s).announce_focus();
    let before = f.beneath();
    f.s.key("f3");
    f.s.command(ids::VIEWER_NEXT_FILE);
    assert_eq!(f.s.key("escape"), [row]);
    assert_eq!(f.beneath(), before);
}

#[test]
fn view_of_a_file_that_is_gone_says_so_and_its_row_too() {
    let mut f = Fixture::in_panel();
    go(&mut f.s, "notes.txt");
    let before = f.beneath();
    fs::remove_file(f.work.join("notes.txt")).unwrap();
    let said = f.s.key("f3");
    let line = "notes.txt, gone since this list was made. Nothing was done.";
    assert_eq!(said, [line]);
    fits(line, "notes.txt, gone since this list was made");
    assert!(!f.s.app.viewer_open());
    // The row's words are drawn on the panel's list, name first.
    let row = list(&f.s).focused().unwrap();
    assert_eq!(row.label, "notes.txt");
    assert_eq!(row.details[0], "gone");
    // Said by View: resting on the row adds nothing.
    assert!(rest(&mut f.s).is_empty());
    assert_eq!(f.beneath(), before);
    // The next file viewed from elsewhere is not taken for a result.
    f.s.key("backspace");
    f.s.focus("budget.xlsx");
    f.s.key("f3");
    assert!(f.s.app.viewer_open());
    f.s.key("escape");
    assert_eq!(f.s.focused(), "budget.xlsx");
}

#[test]
fn a_second_press_of_view_while_its_check_runs_does_nothing() {
    let mut f = Fixture::in_panel();
    go(&mut f.s, "notes.txt");
    let check = waiting(&mut f.s);
    assert_eq!(check.2.len(), 1);
    assert!(f.s.key_quiet("f3").is_empty());
    assert!(f.s.app.take_requests().is_empty(), "asked once");
    answered(&mut f.s, &check);
    assert!(f.s.app.viewer_open());
    // The answer counts once.
    f.s.key("escape");
    assert!(answered(&mut f.s, &check).is_empty());
    assert!(!f.s.app.viewer_open());
}

// ---- A waiting check ----

#[test]
fn escape_stops_the_check_first_and_the_list_stays() {
    let mut f = Fixture::in_panel();
    let check = waiting(&mut f.s);
    assert_eq!(f.s.key_quiet("escape"), [STOPPED]);
    assert!(shows(&f.s, Side::Left));
    assert!(answered(&mut f.s, &check).is_empty());
    assert!(!f.s.app.viewer_open());
    assert_eq!(f.s.key("escape")[0], "Results list closed");
}

#[test]
fn every_way_off_the_list_lets_a_waiting_check_go_and_says_so_once() {
    for way in [
        ids::SWITCH_PANEL,
        ids::SWAP_PANELS,
        ids::UP,
        ids::HOME,
        ids::BACK,
        ids::SEARCH_RESULTS,
        ids::SEARCH_SHOW_IN_FOLDER,
    ] {
        let mut f = Fixture::in_panel();
        go(&mut f.s, "notes.txt");
        let check = waiting(&mut f.s);
        let said = f.s.command(way.clone());
        let stopped = said.iter().filter(|line| *line == STOPPED).count();
        assert_eq!(stopped, 1, "{way}: {said:?}");
        assert!(answered(&mut f.s, &check).is_empty(), "{way}");
        assert!(!f.s.app.viewer_open(), "{way}");
        // Nothing of it is left to say.
        let said = f.s.command(ids::SAY_STATUS);
        assert!(!said.contains(&STOPPED.to_owned()), "{way}: {said:?}");
    }
    fits(STOPPED, STOPPED);
}

#[test]
fn a_move_on_the_list_lets_a_waiting_check_go_quietly() {
    let mut f = Fixture::in_panel();
    f.s.key("home");
    let check = waiting(&mut f.s);
    let said = f.s.key_quiet("down");
    assert_eq!(said.len(), 1, "the row alone: {said:?}");
    assert!(answered(&mut f.s, &check).is_empty());
    assert!(!f.s.app.viewer_open());
}

// ---- Show in its folder ----

#[test]
fn show_in_its_folder_closes_the_list_first_at_every_door() {
    type Door = fn(&mut Session) -> Vec<String>;
    let doors: [(&str, Door); 3] = [
        ("Actions", |s| {
            s.key("shift+f10");
            choose(s, &ids::SEARCH_SHOW_IN_FOLDER)
        }),
        ("palette", |s| {
            through_palette(s, &ids::SEARCH_SHOW_IN_FOLDER)
        }),
        ("viewer", |s| {
            s.key("f3");
            assert!(s.app.viewer_open());
            s.command(ids::VIEWER_SHOW_IN_FOLDER)
        }),
    ];
    for (what, door) in doors {
        // The folder beneath is the file's own.
        let mut f = open();
        results_of(&mut f, "*.txt");
        go(&mut f.s, "notes.txt");
        assert_eq!(f.beneath().1, "budget.xlsx", "{what}");
        let said = door(&mut f.s);
        assert_eq!(said[0], "Results list closed", "{what}: {said:?}");
        assert!(said[1].starts_with("work, "), "{what}: {said:?}");
        let last = said.last().unwrap();
        assert!(last.starts_with("notes.txt"), "{what}: {said:?}");
        assert!(!shows(&f.s, Side::Left), "{what}");
        assert!(!f.s.app.viewer_open(), "{what}");
        assert_eq!(f.s.focused(), "notes.txt", "{what}");
        assert_eq!(f.beneath().2, ["budget.xlsx"], "{what}: the marks stay");
        f.no_file_touched();
        // Another folder.
        let mut f = open();
        fs::write(f.work.join("Backup").join("old.txt"), b"old").unwrap();
        results_of(&mut f, "old.txt");
        let said = door(&mut f.s);
        assert_eq!(said[0], "Results list closed", "{what}: {said:?}");
        let backup = place(&f.work.join("Backup"));
        assert_eq!(*f.s.app.panel(Side::Left).place(), backup, "{what}");
        assert_eq!(f.s.focused(), "old.txt", "{what}");
        assert!(!shows(&f.s, Side::Left), "{what}");
        // The way back is the folder beneath, its cursor not moved.
        f.s.key("alt+left");
        assert_eq!(*f.s.app.panel(Side::Left).place(), place(&f.work));
        assert_eq!(f.s.focused(), "budget.xlsx", "{what}");
    }
}

#[test]
fn show_in_its_folder_stops_a_running_search_once() {
    let (mut f, search) = Fixture::running();
    f.found(search, &["notes.txt"]);
    f.s.app.take_requests();
    let show = Command::new(ids::SEARCH_SHOW_IN_FOLDER);
    let effects = f.s.app.handle(AppEvent::Command(show));
    let said = f.s.run_quiet(effects);
    let stopped = said.iter().filter(|t| t.contains("Stopped at 1 found."));
    assert_eq!(stopped.count(), 1, "{said:?}");
    assert!(stops(&mut f.s));
}

// ---- Remove from results ----

#[test]
fn remove_takes_the_focused_row_or_the_marked_ones_and_no_file() {
    let mut f = Fixture::in_panel();
    let before = f.beneath();
    let names = labels(list(&f.s));
    f.s.key("home");
    let said = f.s.command(ids::SEARCH_REMOVE_ROW);
    assert_eq!(said.len(), 1, "one message: {said:?}");
    let gone = format!("Removed {} from the results. The file stays. ", names[0]);
    let row = said[0].strip_prefix(&gone).unwrap();
    assert_eq!(row, list(&f.s).announce_focus());
    assert!(row.starts_with(&names[1]), "{said:?}");
    assert!(row.ends_with(", 1 of 3"), "{said:?}");
    // Two marked, the cursor on the second: the row left is said.
    f.s.key("space");
    f.s.key("space");
    let said = f.s.command(ids::SEARCH_REMOVE_ROW);
    fits(&said[0], "Removed 2 from the results. ");
    let gone = "Removed 2 from the results. The files stay. ";
    let row = said[0].strip_prefix(gone).unwrap();
    assert_eq!(row, list(&f.s).announce_focus());
    assert_eq!(labels(list(&f.s)), [names[3].clone()]);
    // The last one.
    let said = f.s.command(ids::SEARCH_REMOVE_ROW);
    let line = format!(
        "Removed {} from the results. The file stays. List is empty.",
        names[3]
    );
    assert_eq!(said, [line]);
    assert!(shows(&f.s, Side::Left));
    assert_eq!(f.beneath(), before);
    f.no_file_touched();
    // They stay out in the dialog too.
    f.s.command(ids::SEARCH_RESULTS);
    let Some(Dialog::Choose { list, .. }) = f.s.dialog() else {
        panic!("no results");
    };
    assert!(list.is_empty());
}

#[test]
fn remove_in_the_dialog_takes_the_marked_rows_and_says_the_row_too() {
    let mut f = open();
    search(&mut f.s, "*.txt");
    f.s.key("space");
    f.s.key("down");
    f.s.key("space");
    let said = through_palette(&mut f.s, &ids::SEARCH_REMOVE_ROW);
    assert_eq!(said.len(), 1, "{said:?}");
    let Some(Dialog::Choose { list, .. }) = f.s.dialog() else {
        panic!("no results");
    };
    assert_eq!(list.len(), 2);
    let line = format!(
        "Removed 2 from the results. The files stay. {}",
        list.announce_focus()
    );
    assert_eq!(said, [line]);
    f.no_file_touched();
}

#[test]
fn a_removed_row_with_a_refine_on_says_when_the_filter_hides_the_rest() {
    let mut f = Fixture::in_panel();
    f.s.key("ctrl+s");
    f.s.type_text("notes*");
    f.s.key("enter");
    let said = f.s.command(ids::SEARCH_REMOVE_ROW);
    assert_eq!(
        said,
        ["Removed notes.txt from the results. The file stays. No item matches the filter."]
    );
    // The removed row is not among those the filter hides.
    let said = f.s.command(ids::FILTER_CLEAR);
    assert!(said[0].starts_with("Refine off. 3 shown. "), "{said:?}");
}

// ---- Refine ----

#[test]
fn refine_says_the_count_then_the_row_and_comes_off_in_words() {
    let mut f = Fixture::in_panel();
    let before = f.beneath();
    let said = f.s.command(ids::FILTER_CLEAR);
    assert_eq!(said, ["No refine to clear."]);
    let said = f.s.key("ctrl+s");
    assert_eq!(said, ["Refine results, empty"]);
    f.s.type_text("notes* or raccoon*");
    let said = f.s.key("enter");
    let row = list(&f.s).announce_focus();
    assert_eq!(said, [format!("Refined: 2 of 4 shown. {row}")]);
    assert!(row.ends_with(", 1 of 2"), "{row}");
    fits(&said[0], "Refined: 2 of 4 shown. ");
    assert_eq!(list(&f.s).len(), 2);
    // Say status: the count, the refine, the marks, the row.
    f.s.key("space");
    f.s.key("home");
    let line = format!(
        "4 found, refine shows 2. 1 selected, on {}, 1 of 2",
        on(&f.s)
    );
    assert_eq!(f.s.key("ctrl+d"), [line.as_str()]);
    fits(&line, "4 found, refine shows 2. 1 selected");
    let said = f.s.command(ids::FILTER_CLEAR);
    let row = list(&f.s).announce_focus();
    assert_eq!(said, [format!("Refine off. 4 shown. {row}")]);
    assert_eq!(f.beneath(), before);
    assert!(shows(&f.s, Side::Left));
}

#[test]
fn a_refine_that_hides_every_row_says_so_and_new_rows_are_refined() {
    let (mut f, search) = Fixture::running();
    f.found(search, &["a.txt", "b.txt"]);
    f.s.key_quiet("ctrl+s");
    f.s.type_text("zzz");
    let said = f.s.key_quiet("enter");
    assert_eq!(said, ["Refined: 0 of 2 shown. No item matches the filter."]);
    assert_eq!(
        f.s.key_quiet("ctrl+d"),
        ["Searching, 2 found so far, refine shows 0. No item matches the filter."]
    );
    f.found(search, &["c.txt"]);
    assert!(list(&f.s).is_empty());
    assert!(f.found(search, &["zzz.txt"]).len() <= 1);
    assert_eq!(labels(list(&f.s)), ["zzz.txt"]);
    // Escape stops the search, then leaves; the refine is the search's.
    assert!(f.s.key_quiet("escape").is_empty());
    assert!(stops(&mut f.s));
    f.done(search, 4, true);
    assert_eq!(f.s.key("escape")[0], "Results list closed");
    f.s.command(ids::SEARCH_RESULTS_HERE);
    assert_eq!(labels(list(&f.s)), ["zzz.txt"], "kept, as in the dialog");
}

// ---- The Actions list ----

fn actions(s: &mut Session) -> Vec<(String, String)> {
    let said = s.key_quiet("shift+f10");
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("Actions on the results"), "{said:?}");
    assert_eq!(s.app.dialog_purpose(), Some("ResultsHereMenu"));
    let Some(Dialog::Choose { list, .. }) = s.dialog() else {
        panic!("no actions");
    };
    list.rows()
        .iter()
        .map(|r| (r.id.clone(), r.label.clone()))
        .collect()
}

fn names_of(rows: &[(String, String)]) -> Vec<&str> {
    rows.iter().map(|(_, name)| name.as_str()).collect()
}

#[test]
fn the_actions_list_holds_only_what_works_here_now() {
    let mut f = Fixture::in_panel();
    let rows = actions(&mut f.s);
    let plain = [
        "View",
        "Show in its folder",
        "Copy to other panel",
        "Move to other panel",
        "Move to the trash",
        "Refine",
        "Remove from results",
        "Search results",
    ];
    assert_eq!(names_of(&rows), plain);
    let Some(Dialog::Choose { list: menu, .. }) = f.s.dialog() else {
        panic!("no actions");
    };
    let help = "Actions for the results list. Enter runs one.";
    assert_eq!(menu.help(), help);
    fits(help, "Actions for the results list. ");
    f.s.key("escape");
    assert_eq!(f.s.dialog(), None);
    assert!(shows(&f.s, Side::Left), "back on the list");
    // With a refine on, and while the search runs.
    let (mut f, search) = Fixture::running();
    assert_eq!(
        names_of(&actions(&mut f.s)),
        ["Refine", "Pause", "Search results"],
        "no row yet"
    );
    f.s.key_quiet("escape");
    f.found(search, &["a.txt", "b.txt"]);
    f.s.key_quiet("ctrl+s");
    f.s.type_text("a*");
    f.s.key_quiet("enter");
    let running = [
        "View",
        "Show in its folder",
        "Copy to other panel",
        "Move to other panel",
        "Move to the trash",
        "Refine",
        "Clear refine",
        "Remove from results",
        "Pause",
        "Search results",
    ];
    assert_eq!(names_of(&actions(&mut f.s)), running);
    f.s.app
        .focus_dialog_row(running.iter().position(|r| *r == "Pause").unwrap());
    let said = f.s.key_quiet("enter");
    assert!(said.contains(&"Paused at 2 found.".to_owned()), "{said:?}");
    let rows = actions(&mut f.s);
    assert!(names_of(&rows).contains(&"Go on"), "{rows:?}");
    f.s.key_quiet("escape");
    f.done(search, 2, false);
    let rows = actions(&mut f.s);
    assert!(!names_of(&rows).contains(&"Pause"), "{rows:?}");
    assert!(!names_of(&rows).contains(&"Go on"), "{rows:?}");
}

/// A walk with no count can be paused too, and its Pause row does it.
#[test]
fn the_actions_list_pauses_a_walk_with_no_count() {
    let mut f = open();
    for id in [ids::LARGEST_BELOW, ids::SEARCH_RESULTS_HERE] {
        let effects = f.s.app.handle(AppEvent::Command(Command::new(id)));
        f.s.run_quiet(effects);
    }
    let rows = actions(&mut f.s);
    assert_eq!(names_of(&rows), ["Refine", "Pause", "Search results"]);
    f.s.app.focus_dialog_row(1);
    let said = f.s.key_quiet("enter");
    assert!(said.contains(&"Paused.".to_owned()), "{said:?}");
    let rows = actions(&mut f.s);
    assert_eq!(names_of(&rows), ["Refine", "Go on", "Search results"]);
}

#[test]
fn every_row_of_the_actions_list_does_what_its_command_does() {
    for command in [
        ids::VIEW,
        ids::SEARCH_SHOW_IN_FOLDER,
        ids::FILTER,
        ids::FILTER_CLEAR,
        ids::SEARCH_REMOVE_ROW,
        ids::SEARCH_RESULTS,
    ] {
        let refined = || {
            let mut f = Fixture::in_panel();
            f.s.key("ctrl+s");
            f.s.type_text("notes*");
            f.s.key("enter");
            f
        };
        // Each session has a folder of its own, whose path View says, and
        // finds the files in an order of its own, so the row that is the
        // first with the refine off is not compared.
        let plain = |f: &Fixture, said: Vec<String>| -> Vec<String> {
            let top = f.dir.path().to_string_lossy().into_owned();
            let off = "Refine off. 4 shown. ";
            said.iter()
                .map(|line| match line.strip_prefix(off) {
                    Some(_) => off.to_owned(),
                    None => line.replace(&top, "TOP"),
                })
                .collect()
        };
        let mut by_command = refined();
        let wanted = by_command.s.command(command.clone());
        let wanted = plain(&by_command, wanted);
        let mut f = refined();
        f.s.key("shift+f10");
        let said = choose(&mut f.s, &command);
        assert_eq!(plain(&f, said), wanted, "{command}");
        assert_eq!(f.beneath().1, by_command.beneath().1, "{command}");
        assert_eq!(
            shows(&f.s, Side::Left),
            shows(&by_command.s, Side::Left),
            "{command}"
        );
        f.no_file_touched();
    }
}

#[test]
fn the_other_lists_still_refuse_the_actions_list() {
    let (_dir, work, bin, mut s) = trash_session(TestBin::new);
    bin.trash(&work.join("notes.txt"), 16);
    s.command(ids::TRASH_BROWSE_HERE);
    s.key("shift+f10");
    assert_eq!(s.dialog(), None);
    let (_w, mut s) = volumes_session();
    s.command(ids::VOLUMES_BROWSE_HERE);
    s.key("shift+f10");
    assert_eq!(s.dialog(), None);
}

// ---- The check of the row under the cursor ----

#[test]
fn the_rows_file_is_checked_however_the_cursor_came_there() {
    type Cause = fn(&mut Fixture);
    let causes: [(&str, Cause); 13] = [
        ("landing", |_| {}),
        ("down", |f| {
            f.s.key("down");
        }),
        ("a letter", |f| {
            f.s.key("n");
        }),
        ("a mark that moves down", |f| {
            f.s.key("space");
        }),
        ("the next marked", |f| {
            f.s.key("end");
            f.s.key("space");
            f.s.key("home");
            rest_asks(&mut f.s);
            f.s.command(ids::SELECT_NEXT);
        }),
        ("a removal", |f| {
            f.s.command(ids::SEARCH_REMOVE_ROW);
        }),
        ("a refine", |f| {
            f.s.key("ctrl+s");
            f.s.type_text("notes*");
            f.s.key("enter");
        }),
        ("a click or a screen reader", |f| {
            let id = list(&f.s).rows()[2].id.clone();
            assert!(f.s.app.focus_shown_row(Side::Left, &id));
        }),
        ("switching back", |f| {
            f.s.key("tab");
            assert_eq!(rest_asks(&mut f.s), None, "not from the other panel");
            f.s.key("tab");
        }),
        ("swapping", |f| {
            f.s.command(ids::SWAP_PANELS);
            f.s.key("tab");
        }),
        ("a dialog that closed", |f| {
            f.s.command(ids::PALETTE);
            assert_eq!(rest_asks(&mut f.s), None, "not under a dialog");
            f.s.key("escape");
        }),
        ("the viewer that closed", |f| {
            go(&mut f.s, "notes.txt");
            f.s.key("f3");
            assert_eq!(rest_asks(&mut f.s), None, "not under the viewer");
            f.s.key("escape");
        }),
        ("page down", |f| {
            f.s.command(ids::LIST_PAGE_DOWN);
        }),
    ];
    for (what, cause) in causes {
        let mut f = Fixture::in_panel();
        let first = on(&f.s);
        cause(&mut f);
        let asked = rest_asks(&mut f.s);
        if what == "the viewer that closed" {
            // View's own check answered for this file a moment ago.
            assert!(asked.is_none() || asked == Some(on(&f.s)), "{what}");
            continue;
        }
        assert_eq!(asked, Some(on(&f.s)), "{what}, first row {first}");
        // Once: resting on asks no more.
        assert_eq!(rest_asks(&mut f.s), None, "{what}");
    }
}

#[test]
fn the_first_row_that_arrives_is_checked_too() {
    let (mut f, search) = Fixture::running();
    assert_eq!(rest_asks(&mut f.s), None);
    f.found(search, &["a.txt"]);
    assert_eq!(rest_asks(&mut f.s), Some("a.txt".to_owned()));
}

#[test]
fn a_file_gone_or_changed_since_is_said_once() {
    let mut f = Fixture::in_panel();
    fs::remove_file(f.work.join("notes.txt")).unwrap();
    fs::write(f.work.join("raccoon \u{1f99d}.txt"), b"other words").unwrap();
    go(&mut f.s, "notes.txt");
    let line = "notes.txt, gone since this list was made";
    assert_eq!(rest(&mut f.s), [line]);
    fits(line, line);
    assert!(rest(&mut f.s).is_empty());
    f.s.key("home");
    f.s.key("end");
    go(&mut f.s, "notes.txt");
    assert!(rest(&mut f.s).is_empty(), "said before");
    go(&mut f.s, "raccoon \u{1f99d}.txt");
    let said = rest(&mut f.s);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].ends_with(", changed since this list was made"),
        "{said:?}"
    );
}

/// The list of the results in the dialog on top, or in the left panel.
fn rows_of(s: &Session) -> ListModel {
    match s.dialog() {
        Some(Dialog::Choose { list, .. }) => list.clone(),
        _ => list(s).clone(),
    }
}

/// The row's own check puts its word on that row at once (lane RP6), in
/// the panel and in the dialog: the line is said once, and the other rows,
/// the marks and the focus stay.
#[test]
fn a_row_found_changed_or_gone_has_its_word_at_once_and_is_said_once() {
    for in_panel in [true, false] {
        let mut f = open();
        search(&mut f.s, "*.txt");
        if in_panel {
            f.s.command(ids::SEARCH_RESULTS_HERE);
        }
        f.s.key("ctrl+a");
        fs::write(f.work.join("notes.txt"), b"other words").unwrap();
        fs::remove_file(f.work.join("raccoon \u{1f99d}.txt")).unwrap();
        for (name, word) in [("notes.txt", "changed"), ("raccoon \u{1f99d}.txt", "gone")] {
            f.s.key("home");
            while rows_of(&f.s).focused().unwrap().label != name {
                f.s.key("down");
            }
            let before = rows_of(&f.s);
            let said = rest(&mut f.s);
            let line = format!("{name}, {word} since this list was made");
            assert_eq!(said, [line], "in a panel: {in_panel}");
            let after = rows_of(&f.s);
            assert_eq!(after.focus_index(), before.focus_index());
            assert_eq!(after.selected_count(), 4, "in a panel: {in_panel}");
            for (old, new) in before.rows().iter().zip(after.rows()) {
                if old.label == name {
                    assert_eq!(new.details[0], word, "in a panel: {in_panel}");
                    assert_eq!(new.details[1..], old.details[..]);
                } else {
                    assert_eq!(new, old, "in a panel: {in_panel}");
                }
            }
            assert!(rest(&mut f.s).is_empty(), "once");
        }
    }
}

/// A file as listed changes nothing: no line, no row, no drawing.
#[test]
fn a_row_found_as_listed_draws_nothing() {
    let mut f = Fixture::in_panel();
    go(&mut f.s, "notes.txt");
    let before = rows_of(&f.s);
    f.s.effects.clear();
    assert!(rest(&mut f.s).is_empty());
    assert!(f.s.effects.is_empty(), "{:?}", f.s.effects);
    assert_eq!(rows_of(&f.s).rows(), before.rows());
}

// ---- What stays refused ----

#[test]
fn edit_and_delete_for_good_from_the_new_doors_touch_nothing() {
    let mut f = Fixture::in_panel();
    f.s.key("ctrl+a");
    let before = f.beneath();
    for key in ["f4", "shift+delete"] {
        assert_eq!(f.s.key(key), [ROW], "{key}");
        assert_eq!(f.s.dialog(), None, "{key}");
        // Nor when a check of View waits.
        let mut g = Fixture::in_panel();
        waiting(&mut g.s);
        assert_eq!(g.s.key(key), [ROW], "{key}");
        assert_eq!(g.s.dialog(), None, "{key}");
        g.no_file_touched();
    }
    for id in [
        ids::SAVE_AS_COLLECTION,
        ids::COLLECT,
        ids::CLIPBOARD_CUT,
        ids::RENAME,
    ] {
        f.s.command(id.clone());
        assert_eq!(f.s.dialog(), None, "{id}");
    }
    assert_eq!(f.beneath(), before);
    f.no_file_touched();
}

/// Neither Hex mode nor Show picture reaches the file under the cursor of
/// the folder a list hides.
fn refused_over_a_list(s: &mut Session, line: &str) {
    for id in [ids::VIEWER_HEX, ids::VIEW_PICTURE] {
        let command: CommandId = id.clone();
        s.app.take_requests();
        let effects = s.app.handle(AppEvent::Command(Command::new(command)));
        let said = s.run_quiet(effects);
        assert_eq!(said, [line], "{id}");
        assert!(s.app.take_requests().is_empty(), "{id}");
        assert!(!s.app.viewer_open(), "{id}");
        assert!(s.app.active_panel().shows_list(), "{id}");
        assert_eq!(s.dialog(), None, "{id}");
    }
}

#[test]
fn hex_and_show_picture_are_refused_over_the_trash() {
    let (_dir, work, bin, mut s) = trash_session(TestBin::new);
    bin.trash(&work.join("notes.txt"), 16);
    s.command(ids::TRASH_BROWSE_HERE);
    refused_over_a_list(&mut s, "This row is in the trash. Restore it first.");
}

#[test]
fn hex_and_show_picture_are_refused_over_the_volumes() {
    let (_w, mut s) = volumes_session();
    s.command(ids::VOLUMES_BROWSE_HERE);
    refused_over_a_list(&mut s, "This row is a volume. Enter for actions.");
}

#[test]
fn hex_and_show_picture_are_refused_over_a_plugins_list() {
    let w = world(MANIFEST);
    enable(&w.paths);
    let rows = json!({"lister": "changes", "title": "Changed files", "rows": [
        {"name": "b.txt", "kind": "item", "extra": {"id": "b.txt", "state": "Modified", "lines": "12"}}
    ]});
    let acts = [("show", Act::Call("lister/open", rows))];
    let mut s = plugin_session(&w, TestLauncher::with(&acts));
    s.run_command(Command::new(id("line-counter.show")));
    assert!(s.app.active_panel().plugin_list().is_some());
    refused_over_a_list(&mut s, "This row is not a file.");
}

#[test]
fn hex_and_show_picture_are_refused_over_the_results() {
    let mut f = Fixture::in_panel();
    refused_over_a_list(&mut f.s, ROW);
}
