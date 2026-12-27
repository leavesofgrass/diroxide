//! Search results as a list in a panel, in the terminal (alpha 7, lane
//! RP3a): drawn over the folder with the hardware cursor on the focused
//! row, and in screen-reader mode, where the panel that is not active
//! stays as last drawn, the next search's results are drawn and not the
//! old ones.

use diroxide_app::AppEvent;
use diroxide_app::commands::ids;
use diroxide_app::config::Layout;
use diroxide_core::{Command, Side};
use diroxide_tui::Session;
use ratatui::backend::TestBackend;

use crate::support::{
    Clock, app, cursor_at, fixture, line_of, place, press, session, settings, settle, start, temp,
    type_text,
};

/// A search from the active panel, its results in that panel.
fn results_here(s: &mut Session<'_, TestBackend>, clock: &Clock, expression: &str) {
    press(s, clock, "ctrl+f");
    type_text(s, clock, expression);
    press(s, clock, "enter");
    s.event(
        AppEvent::Command(Command::new(ids::SEARCH_RESULTS_HERE)),
        clock.now(),
    );
    settle(s, clock);
    assert!(s.app().dialog().is_none(), "in the panel, not a dialog");
}

fn draws(s: &Session<'_, TestBackend>, words: &str) -> bool {
    s.screen().lines.iter().any(|line| line.contains(words))
}

#[test]
fn the_next_searchs_results_are_drawn_and_not_the_old_ones() {
    let dir = temp();
    let work = fixture(dir.path());
    let there = work.join("Empty");
    let (mut a, mut r) = app(place(&work), place(&there), settings(Layout::SideBySide));
    let mut s = session(&mut a, &mut r, 120, 24, true);
    let clock = Clock::at_start();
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
