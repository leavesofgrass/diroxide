//! Search results as a list in a panel, in the terminal (alpha 7, lanes
//! RP3a and RP5): drawn over the folder with the hardware cursor on the
//! focused row, the name first; rows that arrive, a refine, a removal and
//! a changed or gone file on the next frame; the other panel's folder as
//! it was; and in screen-reader mode, where the panel that is not active
//! stays as last drawn, the next search's results drawn and not the old
//! ones. Every search walks a folder the test made, and no command here
//! copies, moves or deletes a file.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use diroxide_app::commands::ids;
use diroxide_app::config::Layout;
use diroxide_app::{App, AppEvent, AppOptions, Request, Runtime, test_doors};
use diroxide_core::format::within_cells;
use diroxide_core::{Command, CommandId, FixedClock, Key, Side, Timestamp, UtcOffset};
use diroxide_tui::Session;
use ratatui::backend::TestBackend;

use crate::support::{
    Clock, app, cursor_at, fixture, focus, line_of, place, press, session, settings, settle, start,
    temp, type_text,
};

type S<'a> = Session<'a, TestBackend>;

/// The app with the fixture on the left and its empty folder on the right.
fn over(work: &Path) -> (App, Runtime) {
    app(
        place(work),
        place(&work.join("Empty")),
        settings(Layout::SideBySide),
    )
}

/// A search from the active panel, its results in that panel.
fn results_here(s: &mut S<'_>, clock: &Clock, expression: &str) {
    press(s, clock, "ctrl+f");
    type_text(s, clock, expression);
    press(s, clock, "enter");
    run(s, clock, ids::SEARCH_RESULTS_HERE);
    assert!(s.app().dialog().is_none(), "in the panel, not a dialog");
}

/// A search whose walk the test plays, nothing read, its results in the
/// active panel before any row came. Its number.
fn running(s: &mut S<'_>, clock: &Clock) -> u64 {
    press(s, clock, "ctrl+f");
    type_text(s, clock, "*.txt");
    let enter = Key::parse("enter").unwrap();
    let _ = s.app_mut().handle(AppEvent::Key(enter));
    let asked = s.app_mut().take_requests();
    let search = asked.into_iter().find_map(|r| match r {
        Request::Search { search, .. } => Some(search),
        _ => None,
    });
    run(s, clock, ids::SEARCH_RESULTS_HERE);
    assert!(s.app().panel(Side::Left).shows_list());
    search.expect("a search")
}

/// The walk found these files of the folder; drawn.
fn found(s: &mut S<'_>, clock: &Clock, search: u64, work: &Path, names: &[&str]) {
    let places = names.iter().map(|name| place(&work.join(name)));
    s.event(test_doors::search_found(search, places), clock.now());
    settle(s, clock);
}

fn run(s: &mut S<'_>, clock: &Clock, id: CommandId) {
    s.event(AppEvent::Command(Command::new(id)), clock.now());
    settle(s, clock);
}

fn draws(s: &S<'_>, words: &str) -> bool {
    s.screen().lines.iter().any(|line| line.contains(words))
}

/// The names of the rows the left panel draws, in order, the mark's
/// asterisk left out: each line that says where its file is. A message
/// that names a row has its own sentence first, and is no row.
fn rows(s: &S<'_>) -> Vec<String> {
    let lines = s.screen().lines;
    let rows = lines
        .iter()
        .filter(|line| line.contains(", in work") && !line.contains(". "));
    let names = rows.filter_map(|line| line.trim_start_matches("* ").split(", ").next());
    names.map(str::to_owned).collect()
}

/// The names the app's own list holds, in order.
fn listed(s: &S<'_>) -> Vec<String> {
    let list = s.app().panel(Side::Left).shown_list();
    list.rows().iter().map(|row| row.label.clone()).collect()
}

/// The line the hardware cursor is on, which the terminal gives a screen
/// reader and a Braille display.
fn cursor_line(s: &S<'_>) -> String {
    let screen = s.screen();
    screen.lines[screen.cursor_line.unwrap()].clone()
}

fn last_said(s: &S<'_>) -> String {
    s.said().last().unwrap().text.clone()
}

/// Puts the list's cursor on the row with this name, by keys.
fn go(s: &mut S<'_>, clock: &Clock, name: &str) {
    press(s, clock, "home");
    let at = listed(s).iter().position(|n| n == name).unwrap();
    for _ in 0..at {
        press(s, clock, "down");
    }
    assert!(cursor_line(s).starts_with(name), "{}", cursor_line(s));
}

/// The fixture and a clock.
fn made() -> (tempfile::TempDir, PathBuf, Clock) {
    let dir = temp();
    let work = fixture(dir.path());
    (dir, work, Clock::at_start())
}

#[test]
fn the_next_searchs_results_are_drawn_and_not_the_old_ones() {
    let (_dir, work, clock) = made();
    let (mut a, mut r) = over(&work);
    let mut s = session(&mut a, &mut r, 120, 24, true);
    start(&mut s, &clock);
    results_here(&mut s, &clock, "notes.txt");
    let row = line_of(&s.screen(), "notes.txt, in work");
    cursor_at(&s, 0, row);
    // Not active: kept as it is drawn now.
    press(&mut s, &clock, "tab");
    assert!(draws(&s, "notes.txt, in work"));
    assert!(!draws(&s, "budget.xlsx, in work"));
    // Quick keys, with no frame between them: back to the list, out of
    // it, the next search's results in its place, and away again.
    for id in [
        ids::SWITCH_PANEL,
        ids::UP,
        ids::NEWEST_FILES,
        ids::SEARCH_RESULTS_HERE,
        ids::SWITCH_PANEL,
    ] {
        s.event(AppEvent::Command(Command::new(id)), clock.now());
    }
    settle(&mut s, &clock);
    assert_eq!(s.app().active_side(), Side::Right);
    assert!(s.app().panel(Side::Left).shows_list());
    assert!(draws(&s, "budget.xlsx, in work"), "{:#?}", s.screen().lines);
}

#[test]
fn the_results_are_drawn_name_first_with_marks_in_words() {
    let (_dir, work, clock) = made();
    let (mut a, mut r) = over(&work);
    let mut s = session(&mut a, &mut r, 120, 24, true);
    start(&mut s, &clock);
    results_here(&mut s, &clock, "*.txt");
    let screen = s.screen();
    assert!(
        screen.lines[0].starts_with("Results, left panel"),
        "the title line: {:#?}",
        screen.lines
    );
    // The landing line is what the status line shows.
    let landing = "Results, 4 found, left panel, name matches *.txt";
    assert_eq!(last_said(&s), landing);
    assert!(draws(&s, landing), "{:#?}", screen.lines);
    assert_eq!(rows(&s).len(), 4, "{:#?}", screen.lines);
    assert_eq!(rows(&s), listed(&s));
    let first = listed(&s)[0].clone();
    cursor_at(&s, 0, line_of(&screen, &format!("{first}, in work, ")));
    assert!(!draws(&s, "budget.xlsx"), "the folder's rows are beneath");
    // The mark in words, right after the name, and the cursor on its row.
    go(&mut s, &clock, "notes.txt");
    press(&mut s, &clock, "space");
    line_of(&s.screen(), "* notes.txt, selected, in work, ");
    // The other panel draws its folder, as before the list opened.
    assert!(draws(&s, "Empty folder"), "{:#?}", s.screen().lines);
    // The key bar is the folder's: it names Edit and Folder, which are
    // refused here, and not Stop or Pause (recorded by lane RP5).
    let screen = s.screen();
    let bar = screen.lines.last().unwrap();
    assert!(bar.starts_with("F2 Rename  F3 View  F4 Edit  F5 Copy"));
    assert!(bar.contains("F7 Folder"), "{bar}");
    assert!(!bar.contains("Stop") && !bar.contains("Pause"), "{bar}");
    // Leaving draws the folder's rows again.
    press(&mut s, &clock, "backspace");
    assert!(s.said().iter().any(|m| m.text == "Results list closed"));
    assert!(draws(&s, "budget.xlsx"), "{:#?}", s.screen().lines);
    assert!(rows(&s).is_empty(), "{:#?}", s.screen().lines);
}

#[test]
fn rows_that_arrive_are_drawn_and_the_cursor_and_the_title_stay() {
    let (_dir, work, clock) = made();
    let (mut a, mut r) = over(&work);
    let titles = Arc::new(Mutex::new(Vec::<String>::new()));
    let heard = Arc::clone(&titles);
    let mut s = session(&mut a, &mut r, 120, 24, true).with_title_sink(Box::new(move |title| {
        heard.lock().unwrap().push(title.to_owned());
    }));
    start(&mut s, &clock);
    let search = running(&mut s, &clock);
    // Nothing yet: the list's own words, not the folder's rows.
    let empty = line_of(&s.screen(), "Searching, nothing found yet");
    cursor_at(&s, 0, empty);
    assert!(!draws(&s, "budget.xlsx"), "{:#?}", s.screen().lines);
    let given = titles.lock().unwrap().len();
    found(&mut s, &clock, search, &work, &["notes.txt", "a.txt"]);
    assert_eq!(rows(&s), ["notes.txt", "a.txt"]);
    press(&mut s, &clock, "down");
    let row = line_of(&s.screen(), "a.txt, in work");
    cursor_at(&s, 0, row);
    let said = s.said().len();
    found(&mut s, &clock, search, &work, &["b.txt", "c.txt"]);
    assert_eq!(rows(&s), ["notes.txt", "a.txt", "b.txt", "c.txt"]);
    cursor_at(&s, 0, row);
    assert_eq!(s.said().len(), said, "a row that arrives says nothing");
    // The count is there when he asks for it.
    press(&mut s, &clock, "ctrl+d");
    let status = "Searching, 4 found so far. ";
    assert!(last_said(&s).starts_with(status), "{}", last_said(&s));
    assert!(draws(&s, status), "{:#?}", s.screen().lines);
    let titles = titles.lock().unwrap();
    assert_eq!(titles.last().unwrap(), "Results - diroxide");
    assert_eq!(titles.len(), given, "one title for them all: {titles:?}");
}

/// In screen-reader mode a panel that is not active stays as last drawn,
/// so rows that arrive there are not read out over the other panel.
#[test]
fn rows_that_arrive_in_the_other_panel_wait_until_it_is_active() {
    let (_dir, work, clock) = made();
    let (mut a, mut r) = over(&work);
    let mut s = session(&mut a, &mut r, 120, 24, true);
    start(&mut s, &clock);
    let search = running(&mut s, &clock);
    found(&mut s, &clock, search, &work, &["notes.txt"]);
    press(&mut s, &clock, "tab");
    found(&mut s, &clock, search, &work, &["a.txt"]);
    assert_eq!(listed(&s), ["notes.txt", "a.txt"]);
    assert_eq!(rows(&s), ["notes.txt"], "as last drawn");
    run(&mut s, &clock, ids::SAY_OTHER);
    let other = "Other panel: Results, 2 found, on notes.txt, in work";
    assert!(last_said(&s).starts_with(other), "{}", last_said(&s));
    press(&mut s, &clock, "tab");
    assert_eq!(rows(&s), ["notes.txt", "a.txt"]);
}

#[test]
fn a_refine_draws_only_its_rows_and_clearing_it_all_of_them() {
    let (_dir, work, clock) = made();
    let (mut a, mut r) = over(&work);
    let mut s = session(&mut a, &mut r, 120, 24, true);
    start(&mut s, &clock);
    results_here(&mut s, &clock, "*.txt");
    let all = rows(&s);
    press(&mut s, &clock, "ctrl+s");
    type_text(&mut s, &clock, "notes*");
    press(&mut s, &clock, "enter");
    assert_eq!(rows(&s), ["notes.txt"]);
    assert!(draws(&s, "Refined: 1 of 4 shown. notes.txt"));
    assert!(cursor_line(&s).starts_with("notes.txt, in work"));
    run(&mut s, &clock, ids::FILTER_CLEAR);
    assert_eq!(rows(&s), all);
    // A refine puts the cursor on the first row, wherever it was.
    press(&mut s, &clock, "end");
    assert!(cursor_line(&s).starts_with(&all[3]));
    press(&mut s, &clock, "ctrl+s");
    type_text(&mut s, &clock, "*.txt");
    press(&mut s, &clock, "enter");
    assert!(cursor_line(&s).starts_with(&all[0]), "{}", cursor_line(&s));
    run(&mut s, &clock, ids::FILTER_CLEAR);
    // None fits: the words, not the hidden folder's rows.
    press(&mut s, &clock, "ctrl+s");
    type_text(&mut s, &clock, "zzz");
    press(&mut s, &clock, "enter");
    assert!(rows(&s).is_empty(), "{:#?}", s.screen().lines);
    cursor_at(&s, 0, line_of(&s.screen(), "No item matches the filter"));
    assert!(!draws(&s, "budget.xlsx"));
}

#[test]
fn removed_rows_leave_the_screen_and_the_cursor_is_on_the_row_said() {
    let (_dir, work, clock) = made();
    let (mut a, mut r) = over(&work);
    let mut s = session(&mut a, &mut r, 120, 24, true);
    start(&mut s, &clock);
    results_here(&mut s, &clock, "*.txt");
    let names = rows(&s);
    // The first two marked, the cursor on the third.
    press(&mut s, &clock, "home");
    press(&mut s, &clock, "space");
    press(&mut s, &clock, "space");
    run(&mut s, &clock, ids::SEARCH_REMOVE_ROW);
    assert_eq!(rows(&s), names[2..]);
    let said = last_said(&s);
    let row = said.strip_prefix("Removed 2 from the results. The files stay. ");
    let row = row.unwrap_or_else(|| panic!("{said}"));
    let line = cursor_line(&s);
    assert!(line.starts_with(&format!("{}, in work", names[2])));
    assert!(row.starts_with(&names[2]), "{said}");
    // The last ones: the list's words, never the folder's rows.
    run(&mut s, &clock, ids::SEARCH_REMOVE_ROW);
    run(&mut s, &clock, ids::SEARCH_REMOVE_ROW);
    assert!(rows(&s).is_empty(), "{:#?}", s.screen().lines);
    assert!(last_said(&s).ends_with("List is empty."));
    assert!(!draws(&s, "budget.xlsx"), "{:#?}", s.screen().lines);
    let empty = s.app().panel(Side::Left).shown_list().empty_text();
    cursor_at(&s, 0, line_of(&s.screen(), empty));
    assert_eq!(fs::read_dir(&work).unwrap().count(), 9, "the files stay");
}

#[test]
fn a_search_that_found_nothing_draws_its_words() {
    let (_dir, work, clock) = made();
    let (mut a, mut r) = over(&work);
    let mut s = session(&mut a, &mut r, 120, 24, true);
    start(&mut s, &clock);
    results_here(&mut s, &clock, "*.zzz");
    cursor_at(&s, 0, line_of(&s.screen(), "Nothing found"));
    assert!(!draws(&s, "budget.xlsx"), "{:#?}", s.screen().lines);
}

/// A changed file is said once the cursor has rested on its row, in the
/// status line, and its row has the word on the same frame, the cursor
/// still on it (lane RP6). A gone one is found by View here. Each word is
/// right after the name.
#[test]
fn a_changed_and_a_gone_file_say_so_after_the_name() {
    let (dir, work, clock) = made();
    let nine = Timestamp::from_civil(2026, 10, 16, 9, 0, 0, UtcOffset::UTC).unwrap();
    let time = Arc::new(FixedClock::new(nine, UtcOffset::UTC));
    let mut options = AppOptions::new(place(&work), place(&work.join("Empty")));
    options.settings = settings(Layout::SideBySide);
    options.clock = time.clone();
    let (mut a, mut r) = (App::new(options), test_doors::local());
    let mut s = session(&mut a, &mut r, 120, 24, true);
    start(&mut s, &clock);
    results_here(&mut s, &clock, "*.txt");
    fs::write(work.join("notes.txt"), b"notes, and more of them").unwrap();
    let resume = "R\u{e9}sum\u{e9}.txt";
    fs::rename(work.join(resume), dir.path().join("elsewhere.txt")).unwrap();
    go(&mut s, &clock, "notes.txt");
    time.advance(1);
    settle(&mut s, &clock);
    settle(&mut s, &clock);
    let words = "notes.txt, changed since this list was made";
    assert_eq!(last_said(&s), words);
    assert!(draws(&s, words), "{:#?}", s.screen().lines);
    let line = cursor_line(&s);
    assert!(line.starts_with("notes.txt, changed, in work"), "{line}");
    let times = s.said().iter().filter(|m| m.text == words).count();
    assert_eq!(times, 1, "said once");
    go(&mut s, &clock, resume);
    press(&mut s, &clock, "f3");
    assert!(!s.app().viewer_open());
    let line = cursor_line(&s);
    assert!(line.starts_with(&format!("{resume}, gone, in work")));
    let words = format!("{resume}, gone since this list was made. Nothing was done.");
    assert_eq!(last_said(&s), words);
    assert!(draws(&s, &words), "{:#?}", s.screen().lines);
    let line = &s.screen().lines[line_of(&s.screen(), "notes.txt, changed, in work")];
    assert!(within_cells(line, "notes.txt, changed"));
}

/// Waits for the quick view's render, in real time, at most ten seconds.
fn quiet_view(s: &mut S<'_>, clock: &mut Clock) {
    for _ in 0..1_000 {
        settle(s, clock);
        if s.app().quick_view_wants_tick().is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
        clock.advance(Duration::from_millis(50));
    }
    panic!("the quick view never came to rest");
}

/// A quick view that was on before the list opened shows no file while the
/// list is there, and Tab does not go into it; the folder's file is back
/// when the list is left (lane RP6). In screen-reader mode, and in the
/// other, which draws the preview's own rows.
#[test]
fn a_quick_view_already_on_shows_no_file_over_the_list() {
    let line = "No quick view over a list.";
    for screen_reader in [true, false] {
        let (_dir, work, mut clock) = made();
        let (mut a, mut r) = over(&work);
        let mut s = session(&mut a, &mut r, 120, 24, screen_reader);
        start(&mut s, &clock);
        results_here(&mut s, &clock, "raccoon*");
        press(&mut s, &clock, "backspace");
        focus(&mut s, &clock, "notes.txt");
        press(&mut s, &clock, "shift+f3");
        quiet_view(&mut s, &mut clock);
        assert!(!draws(&s, line));
        run(&mut s, &clock, ids::SEARCH_RESULTS_HERE);
        quiet_view(&mut s, &mut clock);
        assert!(s.app().quick_view_on());
        assert!(draws(&s, line), "{:#?}", s.screen().lines);
        assert!(!draws(&s, "Preview, notes.txt"));
        assert!(cursor_line(&s).contains("raccoon"), "{}", cursor_line(&s));
        press(&mut s, &clock, "tab");
        quiet_view(&mut s, &mut clock);
        assert!(!s.app().in_preview());
        assert_eq!(last_said(&s), line);
        assert!(cursor_line(&s).contains("raccoon"), "{}", cursor_line(&s));
        press(&mut s, &clock, "backspace");
        quiet_view(&mut s, &mut clock);
        assert!(cursor_line(&s).contains("notes.txt"));
        press(&mut s, &clock, "tab");
        assert!(s.app().in_preview());
        let said = last_said(&s);
        assert!(said.starts_with("Preview, notes.txt"), "{said}");
        assert!(draws(&s, "Preview, notes.txt"), "{:#?}", s.screen().lines);
        assert!(!draws(&s, line), "{:#?}", s.screen().lines);
    }
}
