//! Search results as a list in a panel (alpha 7, lane RP3a): Results in
//! this panel opens them, rows join them as they are found, every way out
//! stops a running search, a new search closes them, and nothing over
//! them reaches a file or the folder hidden beneath. Every trash here is a
//! folder of the test's own.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use diroxide_app::commands::{CATALOG, ids};
use diroxide_app::{AppEvent, Request};
use diroxide_config::{Layout, Paths, Settings};
use diroxide_core::format::within_cells;
use diroxide_core::{Command, CommandId, Effect, Entry, EntryKind, ListModel, Side};
use diroxide_search::{Collections, SearchHit, SearchProgress, SearchSummary};

use crate::results_commands::{choose, through_actions, through_menu, through_palette};
use crate::support::{
    Session, Setup, TestTrash, fixture, place, registry_with_trash, settings, temp,
};

pub const FOLDER: &str = "This panel shows a list. Open a folder first.";
pub const ROW: &str = "This row is a search result.";
const NOT_HERE: &str = "Not in a panel yet. Search results opens the dialog.";
const NOT_THIS: &str = "Not for this list yet.";

pub struct Fixture {
    pub dir: tempfile::TempDir,
    pub work: PathBuf,
    trash: Arc<TestTrash>,
    pub s: Session,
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

pub fn open() -> Fixture {
    open_with(settings())
}

/// What the folder under the list holds: its place, its cursor, its marks
/// and its names.
pub type Beneath = (String, String, Vec<String>, Vec<String>);

impl Fixture {
    /// A finished search for text files, its results in the left panel,
    /// the folder beneath with a mark and a cursor of its own.
    pub fn in_panel() -> Self {
        let mut f = open();
        search(&mut f.s, "*.txt");
        f.s.key("escape");
        f.s.focus("budget.xlsx");
        f.s.key("space");
        f.s.command(ids::SEARCH_RESULTS_HERE);
        assert!(shows(&f.s, Side::Left));
        f
    }

    /// A search whose walk the test plays: nothing is read. Its number.
    fn asked(&mut self) -> u64 {
        self.s.key("ctrl+f");
        self.s.type_text("*.txt");
        self.s.key_quiet("enter");
        let asked = self.s.app.take_requests();
        let number = asked.into_iter().find_map(|r| match r {
            Request::Search { search, .. } => Some(search),
            _ => None,
        });
        number.expect("a search")
    }

    /// The same, its results in the left panel before any row came.
    pub fn running() -> (Self, u64) {
        let mut f = open();
        let search = f.asked();
        let said = f.s.command(ids::SEARCH_RESULTS_HERE);
        assert_eq!(said, ["Results, searching, left panel"]);
        (f, search)
    }

    pub fn found(&mut self, search: u64, names: &[&str]) -> Vec<String> {
        let hits = names
            .iter()
            .map(|name| {
                let entry = Entry::new(*name, EntryKind::File);
                SearchHit::new(place(&self.work.join(name)), entry)
            })
            .collect();
        let effects = self.s.app.handle(AppEvent::SearchFound { search, hits });
        self.s.run_quiet(effects)
    }

    fn progress(&mut self, search: u64) -> Vec<String> {
        self.s.clock.advance(60);
        let progress = SearchProgress::default();
        let event = AppEvent::SearchProgress { search, progress };
        let effects = self.s.app.handle(event);
        self.s.run_quiet(effects)
    }

    pub fn done(&mut self, search: u64, hits: u64, cancelled: bool) -> Vec<String> {
        let mut summary = SearchSummary::default();
        summary.hits = hits;
        summary.shown = hits;
        summary.folders = 1;
        summary.cancelled = cancelled;
        let result = Ok(summary);
        let effects = self.s.app.handle(AppEvent::SearchDone { search, result });
        self.s.run_quiet(effects)
    }

    pub fn beneath(&self) -> Beneath {
        let panel = self.s.app.panel(Side::Left);
        let marks = panel.list().selected_ids();
        (
            panel.place().to_string(),
            panel.list().focused().map(|r| r.id.clone()).unwrap(),
            marks.into_iter().map(str::to_owned).collect(),
            self.s.names(Side::Left),
        )
    }

    pub fn no_file_touched(&self) {
        assert_eq!(self.trash.count(), 0);
        let out = fs::read_dir(self.dir.path().join("out")).unwrap();
        assert_eq!(out.count(), 0);
        assert_eq!(fs::read_dir(&self.work).unwrap().count(), 8);
    }
}

pub fn search(s: &mut Session, expression: &str) {
    s.key("ctrl+f");
    s.type_text(expression);
    s.key("enter");
    assert!(s.app.results_shown());
}

pub fn shows(s: &Session, side: Side) -> bool {
    let over = s.app.panel(side).list_over();
    over.is_some_and(|over| over.key() == ("", "results"))
}

pub fn list(s: &Session) -> &ListModel {
    s.app.active_panel().shown_list()
}

pub fn stops(s: &mut Session) -> bool {
    let asked = s.app.take_requests();
    asked.iter().any(|r| matches!(r, Request::StopSearch))
}

// ---- Opening ----

#[test]
fn it_opens_from_the_actions_the_palette_and_the_menu_with_one_line() {
    type Way = fn(&mut Session) -> Vec<String>;
    let ways: [(&str, Way); 4] = [
        ("Actions", |s| {
            s.key("shift+f10");
            choose(s, &ids::SEARCH_RESULTS_HERE)
        }),
        ("palette", |s| through_palette(s, &ids::SEARCH_RESULTS_HERE)),
        ("menu", |s| {
            s.key("f9");
            s.key("s");
            s.key("enter");
            choose(s, &ids::SEARCH_RESULTS_HERE)
        }),
        ("closed first", |s| {
            s.key("escape");
            s.command(ids::SEARCH_RESULTS_HERE)
        }),
    ];
    for (what, way) in ways {
        let mut f = open();
        search(&mut f.s, "*.txt");
        let said = way(&mut f.s);
        assert_eq!(said.len(), 1, "{what}: {said:?}");
        assert!(
            said[0].starts_with("Results, 4 found, left panel, "),
            "{said:?}"
        );
        assert!(said[0].contains("*.txt"), "{said:?}");
        assert!(within_cells(&said[0], "Results, 4 found, left panel"));
        assert!(shows(&f.s, Side::Left), "{what}");
        assert_eq!(f.s.dialog(), None, "{what}");
        assert!(!f.s.app.results_shown(), "{what}");
    }
}

#[test]
fn the_search_menu_and_the_actions_list_hold_it() {
    let mut f = open();
    let menu = f.s.app.menu_list("search").unwrap();
    let ids: Vec<&str> = menu.rows().iter().map(|r| r.id.as_str()).collect();
    let at = ids.iter().position(|id| *id == "search.results").unwrap();
    assert_eq!(ids[at + 1], "search.results-here");
    let label = &menu.rows()[at + 1].label;
    assert!(label.starts_with("Results in this panel"), "{label}");
    search(&mut f.s, "*.txt");
    f.s.key("shift+f10");
    let diroxide_app::Dialog::Choose { list, .. } = f.s.dialog().unwrap() else {
        panic!("no actions");
    };
    let row = list.rows().iter().find(|r| r.id == "search.results-here");
    assert_eq!(row.unwrap().label, "Results in this panel");
}

#[test]
fn marks_and_focus_come_along_and_go_back_to_the_dialog() {
    let mut f = open();
    search(&mut f.s, "*.txt");
    f.s.key("space");
    f.s.key("down");
    f.s.key("space");
    let (marked, focused, names) = {
        let Some(diroxide_app::Dialog::Choose { list, .. }) = f.s.dialog() else {
            panic!("no results");
        };
        let ids = |ids: Vec<&str>| ids.into_iter().map(str::to_owned).collect::<Vec<_>>();
        let names: Vec<String> = list.rows().iter().map(|r| r.id.clone()).collect();
        (
            ids(list.selected_ids()),
            list.focused().unwrap().id.clone(),
            names,
        )
    };
    assert_eq!(marked.len(), 2);
    through_actions(&mut f.s, &ids::SEARCH_RESULTS_HERE);
    let here = list(&f.s);
    assert_eq!(here.selected_ids(), marked);
    assert_eq!(here.focused().unwrap().id, focused);
    let ids: Vec<&String> = here.rows().iter().map(|r| &r.id).collect();
    assert_eq!(ids, names.iter().collect::<Vec<_>>(), "in the order found");
    // Search results: the dialog again, and never both.
    f.s.command(ids::SEARCH_RESULTS);
    assert!(f.s.app.results_shown());
    assert!(!shows(&f.s, Side::Left));
    let Some(diroxide_app::Dialog::Choose { list, .. }) = f.s.dialog() else {
        panic!("no results");
    };
    assert_eq!(list.selected_ids(), marked);
    assert_eq!(list.focused().unwrap().id, focused);
}

#[test]
fn with_no_search_yet_it_says_so() {
    let mut f = open();
    let said = f.s.command(ids::SEARCH_RESULTS_HERE);
    assert_eq!(said, ["No search yet. Find files starts one."]);
    assert!(!f.s.app.active_panel().shows_list());
}

#[test]
fn a_list_that_is_not_a_searchs_is_refused_and_its_dialog_stays() {
    let mut f = open();
    let places = ["report.pdf", "notes.txt"].map(|n| place(&f.work.join(n)));
    Collections::in_state_folder(&f.dir.path().join("state"))
        .add("Trip photos", places.to_vec(), f.s.clock.as_ref())
        .unwrap();
    f.s.focus("notes.txt");
    f.s.key("ctrl+1");
    for open in [ids::COLLECTIONS, ids::LABELS] {
        f.s.command(open);
        f.s.key("enter");
        assert!(f.s.app.results_shown());
        f.s.key("shift+f10");
        let said = choose(&mut f.s, &ids::SEARCH_RESULTS_HERE);
        assert_eq!(said, [NOT_THIS]);
        assert!(f.s.app.results_shown(), "the dialog stays");
        while f.s.dialog().is_some() {
            f.s.key("escape");
        }
        assert_eq!(f.s.command(ids::SEARCH_RESULTS_HERE), [NOT_THIS]);
        assert!(!f.s.app.active_panel().shows_list());
    }
}

#[test]
fn newest_files_and_the_largest_items_open_here_before_and_after_their_end() {
    for (open_it, words) in [
        (ids::NEWEST_FILES, "Newest files: "),
        (ids::LARGEST_BELOW, "Largest "),
    ] {
        let mut f = open();
        f.s.command(open_it.clone());
        let said = through_actions(&mut f.s, &ids::SEARCH_RESULTS_HERE);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains(&format!(" found, left panel, {words}")));
        // Moved while the walk runs: its end fills the list, and the
        // first row is said after it.
        let mut f = open();
        let effects = f.s.app.handle(AppEvent::Command(Command::new(open_it)));
        f.s.run_quiet(effects);
        let here = Command::new(ids::SEARCH_RESULTS_HERE);
        let effects = f.s.app.handle(AppEvent::Command(here));
        f.s.run_quiet(effects);
        let said = f.s.run(vec![Effect::AppRequests]);
        assert!(shows(&f.s, Side::Left), "{words}");
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[0].starts_with("Done"), "{said:?}");
        assert!(said[1].contains(", 1 of "), "{said:?}");
        f.s.key("tab");
        let landing = f.s.key("tab");
        assert!(!landing.is_empty());
        let over = f.s.app.active_panel().list_over().unwrap();
        assert!(over.landing_line(Side::Left).contains(words));
    }
}

#[test]
fn asked_again_it_says_the_count_and_in_the_other_panel_it_moves() {
    let mut f = Fixture::in_panel();
    f.s.key("down");
    f.s.key("space");
    let focused = list(&f.s).focused().unwrap().id.clone();
    let marked: Vec<String> = list(&f.s)
        .selected_ids()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let said = f.s.command(ids::SEARCH_RESULTS_HERE);
    assert_eq!(said, ["Results, 4 found"]);
    let before = f.beneath();
    f.s.key("tab");
    let said = f.s.command(ids::SEARCH_RESULTS_HERE);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(
        said[0].starts_with("Results, 4 found, right panel, "),
        "{said:?}"
    );
    assert!(shows(&f.s, Side::Right) && !shows(&f.s, Side::Left));
    assert_eq!(list(&f.s).focused().unwrap().id, focused);
    assert_eq!(list(&f.s).selected_ids(), marked);
    assert_eq!(f.beneath(), before);
}

#[test]
fn the_landing_line_is_the_count_the_panel_and_what_was_searched() {
    let mut f = open();
    search(&mut f.s, "*.txt");
    let said = through_actions(&mut f.s, &ids::SEARCH_RESULTS_HERE);
    assert_eq!(said, ["Results, 4 found, left panel, name matches *.txt"]);
    // A letter goes to a name, as in the other lists.
    let said = f.s.key("n");
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("notes.txt, in work, "), "{said:?}");
}

// ---- Rows that arrive ----

#[test]
fn rows_join_silently_and_only_the_first_is_said() {
    let (mut f, search) = Fixture::running();
    assert_eq!(f.found(search, &["a.txt"]).len(), 1);
    let said = f.s.said.last().unwrap().text.clone();
    assert!(said.starts_with("a.txt, "), "{said}");
    assert!(said.ends_with("1 of 1"), "{said}");
    f.s.key("ctrl+a");
    assert!(f.found(search, &["b.txt", "c.txt"]).is_empty());
    let here = list(&f.s);
    assert_eq!(here.len(), 3);
    assert_eq!(here.focused().unwrap().label, "a.txt");
    assert_eq!(here.selected_count(), 1, "the new ones are not marked");
    let title = f.s.app.active_panel().list_over().unwrap();
    assert_eq!(title.title_and_count(), "Results, 3 found");
    assert_eq!(f.done(search, 3, false), ["Done: 3 found in 1 folder."]);
    assert_eq!(list(&f.s).len(), 3);
}

#[test]
fn the_first_row_is_not_said_from_the_other_panel_or_under_a_dialog() {
    let (mut f, search) = Fixture::running();
    f.s.key("tab");
    assert!(f.found(search, &["a.txt"]).is_empty());
    let (mut f, search) = Fixture::running();
    f.s.command(ids::PALETTE);
    assert!(f.found(search, &["a.txt"]).is_empty());
}

#[test]
fn a_search_that_finds_nothing_says_so_once_and_the_list_says_it_too() {
    let (mut f, search) = Fixture::running();
    assert_eq!(f.s.key("down"), ["Searching, nothing found yet"]);
    assert_eq!(f.done(search, 0, false), ["Done: 0 found in 1 folder."]);
    assert_eq!(f.s.key("down"), ["Nothing found"]);
}

#[test]
fn progress_and_the_end_are_said_only_while_the_list_shows() {
    // Beside it, side by side: still on the screen.
    let (mut f, search) = Fixture::running();
    f.s.key("tab");
    assert_eq!(f.progress(search).len(), 1);
    assert_eq!(f.done(search, 0, false).len(), 1);
    // One panel at a time: not while the other one shows.
    let mut single = settings();
    single.layout = Layout::Single;
    let mut f = open_with(single);
    let search = f.asked();
    f.s.command(ids::SEARCH_RESULTS_HERE);
    assert_eq!(f.progress(search).len(), 1);
    f.s.key("tab");
    assert!(f.progress(search).is_empty());
    assert!(f.done(search, 0, false).is_empty());
    f.s.key("tab");
    assert_eq!(f.s.key("down"), ["Nothing found"], "it ended all the same");
}

#[test]
fn a_locked_tab_left_for_another_place_keeps_no_results_list() {
    let mut f = open();
    f.s.command(ids::TAB_LOCK);
    let search = f.asked();
    f.s.command(ids::SEARCH_RESULTS_HERE);
    f.found(search, &["a.txt"]);
    f.s.app.take_requests();
    let there = f.s.app.panel(Side::Right).place().clone();
    let effects = f.s.app.open_place(Side::Left, there);
    let said = f.s.run_quiet(effects);
    assert!(said.contains(&"Stopped at 1 found.".to_owned()), "{said:?}");
    assert!(stops(&mut f.s));
    assert!(!shows(&f.s, Side::Left));
    f.s.run(vec![Effect::AppRequests]);
    f.s.command(ids::TAB_PREVIOUS);
    assert_eq!(f.s.app.tab_index(Side::Left), 0);
    assert!(!shows(&f.s, Side::Left), "nor in the tab that stayed");
}

// ---- Leaving ----

#[test]
fn every_way_out_leaves_the_folder_as_it_was() {
    for key in [
        "backspace",
        "left",
        "alt+up",
        "alt+left",
        "alt+right",
        "escape",
    ] {
        let mut f = Fixture::in_panel();
        let before = f.beneath();
        assert_eq!(before.2, ["budget.xlsx"]);
        f.s.key("down");
        f.s.key("space");
        let said = f.s.key(key);
        assert_eq!(said.len(), 2, "{key}: {said:?}");
        assert_eq!(said[0], "Results list closed", "{key}");
        assert!(said[1].starts_with("work, "), "{key}: {said:?}");
        assert!(!shows(&f.s, Side::Left), "{key}");
        assert_eq!(f.beneath(), before, "{key}");
        f.no_file_touched();
    }
}

#[test]
fn leaving_a_running_search_stops_it_and_says_so_once() {
    type Leave = fn(&mut Session);
    let ways: [(&str, Leave); 5] = [
        ("Backspace", |s| {
            s.key_quiet("backspace");
        }),
        ("Up", |s| {
            let effects = s.app.handle(AppEvent::Command(Command::new(ids::UP)));
            s.run_quiet(effects);
        }),
        ("Home", |s| {
            let effects = s.app.handle(AppEvent::Command(Command::new(ids::HOME)));
            s.run_quiet(effects);
        }),
        ("a place opened", |s| {
            let there = s.app.panel(Side::Right).place().clone();
            let effects = s.app.open_place(Side::Left, there);
            s.run_quiet(effects);
        }),
        ("the trash here", |s| {
            let command = Command::new(ids::TRASH_BROWSE_HERE);
            let effects = s.app.handle(AppEvent::Command(command));
            s.run_quiet(effects);
        }),
    ];
    for (what, leave) in ways {
        let (mut f, search) = Fixture::running();
        f.found(search, &["a.txt", "b.txt"]);
        f.s.app.take_requests();
        f.s.said.clear();
        leave(&mut f.s);
        if shows(&f.s, Side::Left) {
            // The trash is read first; its list takes the place then.
            f.s.runtime
                .run_until_idle(&mut f.s.app, vec![Effect::AppRequests]);
            assert_eq!(what, "the trash here");
            continue;
        }
        let texts: Vec<&str> = f.s.said.iter().map(|m| m.text.as_str()).collect();
        assert_eq!(texts[0], "Stopped at 2 found.", "{what}: {texts:?}");
        assert_eq!(
            texts.iter().filter(|t| t.contains("Stopped")).count(),
            1,
            "{what}"
        );
        assert!(stops(&mut f.s), "{what}");
        // What the search still says is not said.
        assert!(f.found(search, &["c.txt"]).is_empty(), "{what}");
        assert!(f.progress(search).is_empty(), "{what}");
        assert!(f.done(search, 3, true).is_empty(), "{what}");
    }
}

#[test]
fn escape_stops_the_search_first_and_then_leaves() {
    let (mut f, search) = Fixture::running();
    f.found(search, &["a.txt"]);
    assert!(f.s.key_quiet("escape").is_empty());
    assert!(stops(&mut f.s));
    assert!(shows(&f.s, Side::Left), "the list stays");
    assert_eq!(f.done(search, 1, true), ["Stopped at 1 found."]);
    let said = f.s.key("escape");
    assert_eq!(said[0], "Results list closed");
    assert!(!shows(&f.s, Side::Left));
}

#[test]
fn f2_pauses_the_search_and_never_renames() {
    let (mut f, search) = Fixture::running();
    f.found(search, &["a.txt"]);
    assert_eq!(f.s.key("f2"), ["Paused at 1 found."]);
    assert!(f.progress(search).is_empty());
    assert_eq!(f.s.key("f2"), ["Searching again, 1 found so far."]);
    f.done(search, 1, false);
    assert_eq!(f.s.key("f2"), ["No search is running."]);
    assert_eq!(f.s.dialog(), None);
    // Rename from the palette or a menu is refused.
    assert_eq!(through_palette(&mut f.s, &ids::RENAME), [ROW]);
    assert_eq!(through_menu(&mut f.s, ids::MENU_FILE, &ids::RENAME), [ROW]);
}

#[test]
fn a_walk_that_cannot_stop_is_left_with_its_own_words() {
    let mut f = open();
    let effects =
        f.s.app
            .handle(AppEvent::Command(Command::new(ids::LARGEST_BELOW)));
    f.s.run_quiet(effects);
    let effects =
        f.s.app
            .handle(AppEvent::Command(Command::new(ids::SEARCH_RESULTS_HERE)));
    f.s.run_quiet(effects);
    assert!(shows(&f.s, Side::Left));
    assert_eq!(f.s.key_quiet("f2"), ["This search cannot be paused."]);
    let said = f.s.key_quiet("backspace");
    assert_eq!(said[0], "Still looking. Search results opens it.");
    assert!(within_cells(
        &said[0],
        "Still looking. Search results opens it."
    ));
    assert!(!stops(&mut f.s));
}

// ---- A new search ----

#[test]
fn a_new_search_closes_the_old_results_wherever_they_are() {
    // In the other panel.
    let mut f = Fixture::in_panel();
    f.s.key("tab");
    f.s.key("ctrl+f");
    f.s.type_text("*.zzz");
    let said = f.s.key("enter");
    assert!(!shows(&f.s, Side::Left) && !shows(&f.s, Side::Right));
    assert!(said.iter().all(|l| !l.contains("closed")), "{said:?}");
    assert!(said.iter().all(|l| !l.contains("Stopped")), "{said:?}");
    // Every other opener of a list.
    for open in [ids::NEWEST_FILES, ids::LARGEST_BELOW, ids::LABELS] {
        let mut f = open_labeled();
        f.s.key("tab");
        f.s.command(open.clone());
        if !f.s.app.results_shown() {
            f.s.key("enter");
        }
        assert!(f.s.app.results_shown(), "{open:?}");
        assert!(!shows(&f.s, Side::Left), "{open:?}");
    }
}

fn open_labeled() -> Fixture {
    let mut f = open();
    f.s.focus("notes.txt");
    f.s.key("ctrl+1");
    search(&mut f.s, "*.txt");
    through_actions(&mut f.s, &ids::SEARCH_RESULTS_HERE);
    assert!(shows(&f.s, Side::Left));
    f
}

// ---- Say status and help ----

#[test]
fn say_status_says_the_state_and_the_count_first() {
    let (mut f, search) = Fixture::running();
    assert_eq!(f.s.key("ctrl+d"), ["Searching, nothing found yet."]);
    f.found(search, &["a.txt", "b.txt", "c.txt", "d.txt"]);
    assert_eq!(
        f.s.key("ctrl+d"),
        ["Searching, 4 found so far. On a.txt, 1 of 4"]
    );
    f.s.key("space");
    f.s.key("space");
    f.s.key("home");
    let line = "Searching, 4 found so far. 2 selected, on a.txt, 1 of 4";
    assert_eq!(f.s.key("ctrl+d"), [line]);
    assert!(within_cells(line, "Searching, 4 found so far. 2 selected"));
    f.s.key("f2");
    assert_eq!(
        f.s.key("ctrl+d"),
        ["Paused at 4 found. 2 selected, on a.txt, 1 of 4"]
    );
    f.s.key("f2");
    f.done(search, 4, false);
    assert_eq!(f.s.key("ctrl+d"), ["4 found. 2 selected, on a.txt, 1 of 4"]);
    let (mut f, search) = Fixture::running();
    f.done(search, 0, false);
    assert_eq!(f.s.key("ctrl+d"), ["Nothing found."]);
    let (mut f, search) = Fixture::running();
    f.found(search, &["a.txt"]);
    f.done(search, 1, true);
    assert_eq!(f.s.key("ctrl+d"), ["Stopped at 1 found. On a.txt, 1 of 1"]);
}

#[test]
fn f1_says_what_works_here_first() {
    let mut f = Fixture::in_panel();
    f.s.command(ids::HELP);
    let Some(diroxide_app::Dialog::Choose { list, .. }) = f.s.dialog() else {
        panic!("no help");
    };
    let first = list.rows()[0].spoken();
    for words in [
        "Space marks",
        "F2 pauses the search",
        "leaves the list",
        "Enter opens, F3 views, Shift+F10 lists actions. ",
        "Files are not copied or changed here yet",
        "Search results opens the dialog",
    ] {
        assert!(first.contains(words), "{words}: {first}");
    }
    assert!(!first.contains(".,"), "{first}");
}

// ---- What is refused ----

/// Routed: these act on the list itself.
const ROUTED: &[&str] = &[
    "app.help",
    "app.say-status",
    "app.cancel",
    "panel.switch",
    "panel.swap",
    "panel.into",
    "panel.up",
    "go.back",
    "go.forward",
    "go.home",
    "list.up",
    "list.down",
    "list.page-up",
    "list.page-down",
    "list.home",
    "list.end",
    "select.toggle",
    "select.all",
    "select.none",
    "select.invert",
    "select.next",
    "select.previous",
    "search.results",
    "search.results-here",
    "search.pause",
    "file.view",
    "file.context-menu",
    "view.filter",
    "view.filter-clear",
    "search.remove-row",
];
/// Routed, and the list goes: the folder it opens is in the panel then.
const LEAVES: &[&str] = &["panel.enter", "search.show-in-folder"];
/// Refused in words, nothing done.
const REFUSED: &[&str] = &[
    "panel.show-in-other",
    "panel.this-in-other",
    "archive.open-as",
    "file.link",
    "file.relink",
    "file.permissions",
    "file.change-time",
    "file.change-owner",
    "file.copy-path",
    "file.copy-name",
    "file.split",
    "file.join",
    "archive.pack",
    "archive.unpack",
    "archive.test",
    "panel.reload",
    "select.pattern",
    "select.unpattern",
    "select.by-kind",
    "select.screenshots",
    "select.bursts",
    "select.no-date-taken",
    "select.by-size",
    "select.by-date",
    "select.same-extension",
    "select.range",
    "select.next-rows",
    "select.restore",
    "file.edit",
    "file.copy",
    "file.move",
    "file.copy-to",
    "file.move-to",
    "folder.make",
    "file.trash",
    "file.delete-permanently",
    "file.rename",
    "file.duplicate",
    "file.details",
    "file.say-details",
    "file.copy-details",
    "file.copy-all-details",
    "file.checksum",
    "file.verify-checksum",
    "file.strip-metadata",
    "file.check-before-sharing",
    "file.remove-internet-mark",
    "file.encrypt-passphrase",
    "file.encrypt-recipient",
    "file.decrypt",
    "file.gpg-encrypt",
    "file.gpg-encrypt-text",
    "file.gpg-decrypt",
    "file.sign",
    "file.sign-text",
    "file.verify-signature",
    "file.read-text-in-picture",
    "photo.next-day",
    "photo.previous-day",
    "photo.review",
    "photo.month-folders",
    "file.open-with",
    "select.groups",
    "file.convert",
    "file.convert-reports",
    "file.actions",
    "type.user0",
    "type.user1",
    "type.user2",
    "type.user3",
    "type.user4",
    "type.user5",
    "type.user6",
    "type.user7",
    "type.user8",
    "type.user9",
    "file.run-command",
    "file.shell-here",
    "clipboard.copy",
    "clipboard.cut",
    "clipboard.paste",
    "view.hidden",
    "compare.files",
    "compare.properties",
    "select.differences",
    "compare.next",
    "compare.previous",
    "view.say-filter",
    "view.filter-stash",
    "view.filter-restore",
    "view.only-folders",
    "view.only-files",
    "view.sort-name",
    "view.sort-extension",
    "view.sort-modified",
    "view.sort-size",
    "view.sort-unsorted",
    "view.sort-created",
    "view.sort-accessed",
    "view.sort-kind",
    "view.sort-attributes",
    "view.sort-owner",
    "view.sort-label",
    "view.sort-list",
    "view.fill-columns",
    "sort.date-taken",
    "search.find",
    "search.locked-archives",
    "search.save",
    "search.space",
    "search.space-by-kind",
    "search.space-by-age",
    "search.largest",
    "dir.sizes",
    "dir.size-every-folder",
    "search.newest",
    "search.earlier-day",
    "label.set",
    "label.toggle",
    "label.clear",
    "label.note",
    "label.field",
    "label.favorite-1",
    "label.favorite-2",
    "label.favorite-3",
    "label.favorite-4",
    "label.favorite-5",
    "label.favorite-6",
    "label.favorite-7",
    "bookmark.add",
    "bookmark.add-item",
    "go.forget-place",
    "view.save-view",
    "view.forget-view",
    "view.watch-folder",
    "view.picture",
    "viewer.hex",
    "view.quick-view",
    "file.preview",
    "preview.textweaver",
    "view.tree",
    "tree.expand",
    "tree.collapse",
    "tree.show-in-panel",
    "tree.copy-into",
    "tree.move-into",
    "tab.new",
    "tab.new-for-focused",
    "tab.close",
    "tab.close-others",
    "tab.undo-close",
    "tab.next",
    "tab.previous",
    "tab.list",
    "tab.move-left",
    "tab.move-right",
    "tab.go-1",
    "tab.go-2",
    "tab.go-3",
    "tab.go-4",
    "tab.go-5",
    "tab.go-6",
    "tab.go-7",
    "tab.go-8",
    "tab.go-9",
    "tab.to-other-panel",
    "tab.copy-to-other-panel",
    "tab.lock",
    "tab.pin",
    "tab.base",
    "tab.save-set",
    "tab.load-set",
    "rename.batch",
    "rename.one-by-one",
    "rename.in-editor",
    "rename.make-unique",
    "rename.skip-problems",
    "rename.next-problem",
    "rename.previous-problem",
    "rename.say-both",
    "rename.next-pass",
    "rename.presets",
    "compare.folders",
    "sync.plan",
    "sync.toward-here",
    "sync.toward-there",
    "compare.again",
    "dups.find",
    "dups.keep",
    "view.flat",
    "go.collections",
    "go.recent-files",
    "file.save-as-collection",
    "file.collect",
    "collection.remove-missing",
    "recent.clear",
    "tree.focus",
    "tasks.save",
    "tasks.new",
    "tasks.edit",
    "tasks.run",
    "tasks.dry-run",
    "tasks.runs",
    "tasks.schedule",
    "script.save",
    "file.extended",
    "extended.add",
    "extended.edit",
    "extended.remove",
    "file.edit-tags",
    "label.edit-as-text",
    "dups.link",
    "dups.delete-for-good",
];
/// Passed on purpose: they run as from anywhere, over the other lists in a
/// panel too, and use neither the results' files nor the folder beneath.
const PASSED: &[&str] = &[
    "app.quit",
    "app.quit-to-folder",
    "app.quit-keep-folder",
    "app.say-other",
    "app.say-key-bar",
    "app.switch-bank",
    "app.palette",
    "app.menu",
    "app.settings",
    "app.key-test",
    "app.layout",
    "app.next-theme",
    "view.focus-mode",
    "view.full-screen",
    "app.problems",
    "edit.undo",
    "jobs.history",
    "go.volumes",
    "volumes.browse-here",
    "go.trash",
    "trash.browse-here",
    "trash.empty",
    "jobs.list",
    "jobs.pause-queue",
    "jobs.resume-queue",
    "jobs.pause-all",
    "jobs.resume-all",
    "jobs.speed-limit",
    "jobs.retry-failed",
    "menu.file",
    "menu.edit",
    "menu.view",
    "menu.go",
    "menu.select",
    "menu.tools",
    "menu.plugins",
    "menu.help",
    "go.path",
    "go.places",
    "go.history",
    "viewer.encoding",
    "search.saved",
    "label.list",
    "go.bookmarks",
    "go.history-list",
    "viewer.close",
    "viewer.left",
    "viewer.right",
    "viewer.wrap",
    "viewer.line-numbers",
    "viewer.jump",
    "viewer.search",
    "viewer.search-back",
    "viewer.next-match",
    "viewer.previous-match",
    "viewer.byte",
    "viewer.read-more",
    "viewer.reload",
    "viewer.follow",
    "viewer.next-file",
    "viewer.previous-file",
    "viewer.show-in-folder",
    "viewer.copy-path",
    "viewer.copy-name",
    "viewer.token-kind",
    "viewer.line-kinds",
    "viewer.outline",
    "viewer.next-symbol",
    "viewer.previous-symbol",
    "viewer.bracket",
    "viewer.skip-comment",
    "viewer.indent",
    "viewer.indent-next",
    "viewer.indent-previous",
    "viewer.indent-parent",
    "viewer.indent-child",
    "viewer.context",
    "preview.leave",
    "preview.next-heading",
    "preview.previous-heading",
    "preview.next-paragraph",
    "preview.previous-paragraph",
    "preview.next-table",
    "preview.previous-table",
    "preview.cell-left",
    "preview.cell-right",
    "preview.cell-up",
    "preview.cell-down",
    "preview.links",
    "preview.next-link",
    "preview.previous-link",
    "preview.open-link",
    "preview.find",
    "preview.next-match",
    "preview.previous-match",
    "preview.next-file",
    "preview.previous-file",
    "keys.list",
    "keys.preset",
    "keys.reset-all",
    "keys.single-letters",
    "keys.change",
    "plugins.list",
    "plugins.get-examples",
    "components.manage",
    "app.tools",
    "app.hot-folders",
    "components.first-run",
    "dialog.yes",
    "dialog.no",
    "dialog.accept",
    "app.tasks",
];

const LINES: [&str; 5] = [
    FOLDER,
    ROW,
    NOT_HERE,
    "Results are not sorted.",
    "Results are not read again here.",
];

#[test]
fn every_command_of_the_catalog_is_routed_refused_or_passed_on_purpose() {
    let lists = [ROUTED, LEAVES, REFUSED, PASSED];
    assert_eq!(lists.map(<[&str]>::len), [30, 2, 213, 112]);
    let mut unlisted = Vec::new();
    for info in CATALOG.iter() {
        let id = info.id.as_str();
        match lists.iter().filter(|l| l.contains(&id)).count() {
            1 => {}
            n => unlisted.push(format!("{id} is on {n} lists")),
        }
    }
    let listed: usize = lists.iter().map(|l| l.len()).sum();
    assert!(unlisted.is_empty(), "{unlisted:#?}");
    assert_eq!(listed, CATALOG.len());
    let mut f = Fixture::in_panel();
    let before = f.beneath();
    let rows = list(&f.s).clone();
    for id in REFUSED {
        let command = Command::new(CommandId::new(*id).unwrap());
        let effects = f.s.app.handle(AppEvent::Command(command));
        let said = f.s.run_quiet(effects);
        assert_eq!(said.len(), 1, "{id}: {said:?}");
        assert!(LINES.contains(&said[0].as_str()), "{id}: {said:?}");
        assert_eq!(f.s.dialog(), None, "{id}");
        let asked = f.s.app.take_requests();
        assert!(asked.is_empty(), "{id}: {asked:?}");
        assert_eq!(f.beneath(), before, "{id}");
        assert_eq!(list(&f.s), &rows, "{id}");
        assert!(shows(&f.s, Side::Left), "{id}");
    }
    f.no_file_touched();
    // The others may ask for things: none is a job on files, and the
    // folder beneath keeps its cursor and its marks.
    for id in ROUTED.iter().chain(PASSED) {
        let mut f = Fixture::in_panel();
        let before = f.beneath();
        let command = Command::new(CommandId::new(*id).unwrap());
        let effects = f.s.app.handle(AppEvent::Command(command));
        f.s.run_quiet(effects);
        let jobs = f.s.effects.iter();
        let jobs = jobs.filter(|e| matches!(e, Effect::StartJob(_))).count();
        assert_eq!(jobs, 0, "{id}");
        if *id != "panel.swap" {
            assert_eq!(f.beneath(), before, "{id}");
        }
        f.no_file_touched();
    }
}

/// The refusals with the runtime at work: nothing reaches a file, the
/// trash or the folder beneath, whatever way they are asked for.
#[test]
fn file_commands_do_nothing_by_key_palette_or_menu() {
    let mut f = Fixture::in_panel();
    f.s.key("ctrl+a");
    let before = f.beneath();
    for key in ["f4", "f5", "f6", "delete", "shift+delete"] {
        assert_eq!(f.s.key(key), [ROW], "{key}");
    }
    assert_eq!(f.s.key("f7"), [FOLDER]);
    assert_eq!(f.s.key("ctrl+f"), [FOLDER]);
    for id in [
        ids::EDIT,
        ids::COPY,
        ids::MOVE,
        ids::TRASH,
        ids::DELETE_PERMANENTLY,
        ids::VIEW_PICTURE,
        ids::VIEWER_HEX,
    ] {
        assert_eq!(through_palette(&mut f.s, &id), [ROW], "{id:?}");
    }
    for id in [ids::FIND, ids::CLIPBOARD_PASTE, ids::MAKE_FOLDER] {
        assert_eq!(through_palette(&mut f.s, &id), [FOLDER], "{id:?}");
    }
    assert_eq!(through_palette(&mut f.s, &ids::SEARCH_LOCKED), [NOT_HERE]);
    assert_eq!(f.beneath(), before);
    assert_eq!(list(&f.s).selected_count(), 4);
    assert!(shows(&f.s, Side::Left));
    f.no_file_touched();
}
