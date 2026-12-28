//! Stop and Pause on the walks whose results come all at their end (alpha
//! 7, lane RP3c): the largest items, the newest files, a label's items.
//! The app ends a stopped one itself and says so once; what the walk
//! still answers adds no row and is not said.

use diroxide_app::commands::ids;
use diroxide_app::{AppEvent, Dialog, Request};
use diroxide_core::format::within_cells;
use diroxide_core::{Command, CommandId, ListModel, Side};

use crate::results_panel::{Fixture, list, open, shows};
use crate::support::Session;

const STOPPED: &str = "Stopped. Nothing was listed.";
const WALKS: [CommandId; 2] = [ids::LARGEST_BELOW, ids::NEWEST_FILES];

/// Runs a command and leaves what it asked for unread: a walk it starts
/// goes on for as long as the test likes.
fn quietly(s: &mut Session, id: CommandId) -> Vec<String> {
    let effects = s.app.handle(AppEvent::Command(Command::new(id)));
    s.run_quiet(effects)
}

/// A walk that runs, its results in the dialog.
fn in_dialog(walk: &CommandId) -> Fixture {
    let mut f = open();
    quietly(&mut f.s, walk.clone());
    assert!(f.s.app.results_shown());
    f
}

/// The same, its results in the left panel.
fn in_panel(walk: &CommandId) -> Fixture {
    let mut f = in_dialog(walk);
    let said = quietly(&mut f.s, ids::SEARCH_RESULTS_HERE);
    assert!(
        said[0].starts_with("Results, searching, left panel"),
        "{said:?}"
    );
    assert!(shows(&f.s, Side::Left));
    f
}

fn dialog_list(s: &Session) -> &ListModel {
    match s.dialog() {
        Some(Dialog::Choose { list, .. }) => list,
        other => panic!("no list: {other:?}"),
    }
}

/// What the app asked for: how often it stopped the walk, and what it
/// asked of pausing.
fn asked(s: &mut Session) -> (usize, Vec<bool>) {
    let mut stops = 0;
    let mut pauses = Vec::new();
    for request in s.app.take_requests() {
        match request {
            Request::StopSearch => stops += 1,
            Request::PauseSearch(pause) => pauses.push(pause),
            _ => {}
        }
    }
    (stops, pauses)
}

/// Lets the walk run to its very end, as if the stop came too late, and
/// hands the app its whole answer. What was said.
fn late_answer(s: &mut Session) -> Vec<String> {
    let mut walks = 0;
    for request in s.app.take_requests() {
        match request {
            Request::Largest { .. } | Request::Newest { .. } | Request::StatPlaces { .. } => {
                walks += 1;
                s.runtime.request(request);
            }
            _ => {}
        }
    }
    assert_eq!(walks, 1, "the walk itself");
    s.run(Vec::new())
}

fn never_none_found(lines: &[String]) {
    for line in lines {
        assert!(!line.contains("0 found"), "{line}");
        assert!(!line.contains("Nothing found"), "{line}");
        assert!(!line.contains("none found"), "{line}");
    }
}

#[test]
fn the_lines_fit_a_braille_line() {
    for line in [
        STOPPED,
        "Paused.",
        "Searching again.",
        "Searching, nothing listed yet.",
        "Paused, nothing listed yet.",
    ] {
        assert!(within_cells(line, line), "{line}");
    }
}

#[test]
fn escape_in_the_dialog_stops_the_walk_and_the_next_one_closes() {
    for walk in WALKS {
        let mut f = in_dialog(&walk);
        assert_eq!(f.s.key_quiet("escape"), [STOPPED], "{walk:?}");
        assert!(f.s.app.results_shown(), "the list stays");
        assert_eq!(
            dialog_list(&f.s).empty_text(),
            "Stopped. Nothing was listed"
        );
        assert_eq!(f.s.key_quiet("ctrl+d"), [STOPPED]);
        assert_eq!(f.s.key_quiet("f2"), ["No search is running."]);
        assert!(late_answer(&mut f.s).is_empty(), "{walk:?}");
        assert!(dialog_list(&f.s).is_empty(), "{walk:?}");
        let said = f.s.key_quiet("escape");
        assert!(said[0].starts_with("Results closed."), "{said:?}");
        assert!(!f.s.app.results_shown());
        // Opened again, it still says that it was stopped.
        let said = f.s.command(ids::SEARCH_RESULTS);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].ends_with(", Stopped. Nothing was listed"),
            "{said:?}"
        );
        never_none_found(&said);
    }
}

#[test]
fn escape_in_the_panel_stops_the_walk_and_the_next_one_leaves() {
    for walk in WALKS {
        let mut f = in_panel(&walk);
        assert_eq!(f.s.key_quiet("escape"), [STOPPED], "{walk:?}");
        assert!(shows(&f.s, Side::Left), "the list stays");
        assert_eq!(f.s.key_quiet("ctrl+d"), [STOPPED]);
        assert_eq!(f.s.key_quiet("down"), ["Stopped. Nothing was listed"]);
        let title = f.s.app.active_panel().list_over().unwrap();
        assert_eq!(title.title_and_count(), "Results, none shown");
        assert!(late_answer(&mut f.s).is_empty(), "{walk:?}");
        assert!(list(&f.s).is_empty(), "{walk:?}");
        let said = f.s.key("escape");
        assert_eq!(said[0], "Results list closed");
        assert!(said.iter().all(|l| !l.contains("Stopped")), "{said:?}");
        // Here again: neither a count nor "none found".
        let said = f.s.command(ids::SEARCH_RESULTS_HERE);
        assert!(
            said[0].starts_with("Results, none shown, left panel"),
            "{said:?}"
        );
        assert_eq!(f.s.key("down"), ["Stopped. Nothing was listed"]);
        never_none_found(&said);
    }
}

#[test]
fn one_stop_is_asked_for_and_escape_stops_a_paused_walk_too() {
    for walk in WALKS {
        for fixture in [in_dialog, in_panel] {
            let mut f = fixture(&walk);
            f.s.key_quiet("f2");
            assert_eq!(f.s.key_quiet("escape"), [STOPPED]);
            assert_eq!(asked(&mut f.s), (1, vec![true]));
            assert_eq!(f.s.key_quiet("ctrl+d"), [STOPPED], "not paused");
        }
    }
}

#[test]
fn leaving_stops_the_walk_and_says_it_once() {
    for walk in WALKS {
        for key in ["backspace", "left", "alt+up"] {
            let mut f = in_panel(&walk);
            let said = f.s.key_quiet(key);
            assert_eq!(said[0], STOPPED, "{key}: {said:?}");
            let again = said.iter().filter(|l| l.contains("Stopped")).count();
            assert_eq!(again, 1, "{key}: {said:?}");
            assert!(!shows(&f.s, Side::Left), "{key}");
            let requests = f.s.app.take_requests();
            let stops = |r: &&Request| matches!(r, Request::StopSearch);
            assert_eq!(requests.iter().filter(stops).count(), 1, "{key}");
            // The late answer: nothing is said, and Search results shows
            // no row of it.
            for request in requests {
                if !matches!(request, Request::StopSearch) {
                    f.s.runtime.request(request);
                }
            }
            assert!(f.s.run(Vec::new()).is_empty(), "{key}");
            f.s.command(ids::SEARCH_RESULTS);
            assert!(dialog_list(&f.s).is_empty(), "{key}");
            assert_eq!(f.s.key("ctrl+d"), [STOPPED], "{key}");
        }
    }
}

#[test]
fn f2_pauses_the_walk_and_goes_on_without_a_count() {
    for walk in WALKS {
        for fixture in [in_dialog, in_panel] {
            let mut f = fixture(&walk);
            let status = ["Searching, nothing listed yet."];
            assert_eq!(f.s.key_quiet("ctrl+d"), status);
            assert_eq!(f.s.key_quiet("f2"), ["Paused."]);
            assert_eq!(f.s.key_quiet("ctrl+d"), ["Paused, nothing listed yet."]);
            assert_eq!(f.s.key_quiet("f2"), ["Searching again."]);
            assert_eq!(f.s.key_quiet("ctrl+d"), status);
        }
        let mut f = in_panel(&walk);
        assert_eq!(f.s.key_quiet("down"), ["Searching, nothing listed yet"]);
        f.s.key_quiet("f2");
        assert_eq!(f.s.key_quiet("down"), ["Paused, nothing listed yet"]);
        assert_eq!(asked(&mut f.s), (0, vec![true]));
        // Back in the dialog, still paused.
        let said = quietly(&mut f.s, ids::SEARCH_RESULTS);
        assert!(
            said[0].ends_with(", paused, nothing listed yet"),
            "{said:?}"
        );
        f.s.key_quiet("f2");
        f.s.key_quiet("escape");
        never_none_found(&said);
    }
}

#[test]
fn a_walk_that_ends_while_paused_is_paused_no_more() {
    for walk in WALKS {
        let mut f = in_panel(&walk);
        f.s.key_quiet("f2");
        // Its end was on the way when F2 was pressed.
        let said = late_answer(&mut f.s);
        assert!(said[0].starts_with("Done"), "{said:?}");
        assert!(!list(&f.s).is_empty());
        let status = f.s.key("ctrl+d");
        assert!(!status[0].contains("Paused"), "{status:?}");
        assert_eq!(f.s.key("f2"), ["No search is running."]);
    }
}

#[test]
fn a_stopped_labels_check_adds_no_row() {
    let mut f = open();
    f.s.focus("notes.txt");
    f.s.key("ctrl+1");
    f.s.command(ids::LABELS);
    let said = f.s.key_quiet("enter");
    assert!(said[0].starts_with("Looking for 1 item"), "{said:?}");
    assert_eq!(f.s.key_quiet("f2"), ["Paused."]);
    assert_eq!(f.s.key_quiet("escape"), [STOPPED]);
    assert!(late_answer(&mut f.s).is_empty());
    assert!(dialog_list(&f.s).is_empty());
    assert_eq!(f.s.key("ctrl+d"), [STOPPED]);
}

#[test]
fn the_flat_view_command_elsewhere_does_not_stop_the_walk() {
    // It sends its stop only while the current list is a flat view, and a
    // walk's results have taken that one's place.
    for walk in WALKS {
        let mut f = open();
        f.s.command(ids::FLAT_VIEW);
        f.s.key("enter");
        assert!(f.s.app.results_shown(), "the flat view's list");
        while f.s.dialog().is_some() {
            f.s.key("escape");
        }
        quietly(&mut f.s, walk.clone());
        // Over the walk's own dialog, and from the panel beside its list.
        quietly(&mut f.s, ids::FLAT_VIEW);
        assert_eq!(asked(&mut f.s).0, 0, "{walk:?}");
        let mut f = in_panel(&walk);
        f.s.key_quiet("tab");
        quietly(&mut f.s, ids::FLAT_VIEW);
        let title = f.s.dialog_title().unwrap();
        assert!(title.starts_with("Flat view of "), "{title}");
        assert_eq!(asked(&mut f.s).0, 0, "{walk:?}");
        assert!(shows(&f.s, Side::Left), "{walk:?}");
    }
}

/// Lets the kept files be read, until their list is open.
fn recent_files_open(f: &mut Fixture) {
    for request in f.s.app.take_requests() {
        f.s.runtime.request(request);
    }
    while !f.s.app.results_shown() {
        let busy = f.s.runtime.is_busy();
        for event in f.s.runtime.poll() {
            f.s.app.handle(event);
        }
        assert!(busy || f.s.app.results_shown(), "no recent files");
        std::thread::yield_now();
    }
}

#[test]
fn a_list_that_needs_no_walk_stops_the_one_it_replaces() {
    // Recent files starts no walk, so nothing else would end a paused one.
    for walk in WALKS {
        let mut f = open();
        f.s.focus("notes.txt");
        f.s.key("enter");
        quietly(&mut f.s, walk.clone());
        quietly(&mut f.s, ids::SEARCH_RESULTS_HERE);
        f.s.key_quiet("f2");
        f.s.key_quiet("tab");
        assert_eq!(asked(&mut f.s), (0, vec![true]), "{walk:?}");
        // The kept files are read first, then their list opens.
        quietly(&mut f.s, ids::RECENT_FILES);
        recent_files_open(&mut f);
        assert!(!shows(&f.s, Side::Left));
        assert_eq!(asked(&mut f.s), (1, Vec::new()), "{walk:?}");
    }
}

/// A Find files search that is held, its walk played by the test and one
/// row found, its results in the dialog; notes.txt is a recent file.
fn paused_search() -> Fixture {
    let mut f = open();
    f.s.focus("notes.txt");
    f.s.key("enter");
    f.s.key("ctrl+f");
    f.s.type_text("*.txt");
    f.s.key_quiet("enter");
    let asked_for = f.s.app.take_requests();
    let search = asked_for.into_iter().find_map(|r| match r {
        Request::Search { search, .. } => Some(search),
        _ => None,
    });
    f.found(search.unwrap(), &["notes.txt"]);
    assert_eq!(f.s.key_quiet("f2"), ["Paused at 1 found."]);
    assert_eq!(asked(&mut f.s), (0, vec![true]));
    f
}

/// A held Find files search would wait for ever, its thread with it, once a
/// list that starts no walk has taken its place (lane RP6).
#[test]
fn a_list_that_needs_no_walk_stops_a_paused_search() {
    let mut f = paused_search();
    quietly(&mut f.s, ids::SEARCH_RESULTS_HERE);
    f.s.key_quiet("tab");
    assert_eq!(asked(&mut f.s), (0, Vec::new()));
    quietly(&mut f.s, ids::RECENT_FILES);
    recent_files_open(&mut f);
    assert_eq!(asked(&mut f.s), (1, Vec::new()));
}

/// Closed and not replaced, it is still held: Search results opens it
/// again, and F2 goes on with it.
#[test]
fn a_paused_search_whose_results_close_is_not_stopped() {
    let mut f = paused_search();
    quietly(&mut f.s, ids::SEARCH_SHOW_IN_FOLDER);
    assert!(!f.s.app.results_shown());
    assert_eq!(asked(&mut f.s), (0, Vec::new()));
    quietly(&mut f.s, ids::SEARCH_RESULTS);
    assert!(f.s.app.results_shown());
    let said = f.s.key_quiet("f2");
    assert_eq!(said, ["Searching again, 1 found so far."]);
    assert_eq!(asked(&mut f.s), (0, vec![false]));
}
