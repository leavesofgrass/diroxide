//! The keys the guides give for the Search menu in a terminal (alpha 7,
//! lane R1): F9 for the menu bar, S for the Search title, Enter to open
//! it. In a folder panel and over a results list, since the menu is used
//! from both. Nothing inside the menu is run.

use diroxide_app::config::Layout;
use diroxide_tui::Session;
use ratatui::backend::TestBackend;

use crate::support::{
    Clock, app, cursor_at, fixture, line_of, place, press, session, settings, start, temp,
    type_text,
};

/// F9, then S, then Enter: the Search menu is open, its title drawn and
/// the hardware cursor on its first row.
fn opens_the_search_menu(s: &mut Session<'_, TestBackend>, clock: &Clock) {
    let title = |s: &Session<'_, TestBackend>| s.app().dialog().map(|(_, dialog)| dialog.title());
    press(s, clock, "f9");
    assert_eq!(title(s).as_deref(), Some("Menu bar"));
    press(s, clock, "s");
    assert_eq!(title(s).as_deref(), Some("Menu bar"), "S only moves");
    let screen = s.screen();
    cursor_at(s, 0, line_of(&screen, "Search"));
    press(s, clock, "enter");
    assert_eq!(title(s).as_deref(), Some("Search menu"));
    let screen = s.screen();
    let drawn = line_of(&screen, "Search menu");
    cursor_at(s, 0, drawn + 1);
}

#[test]
fn f9_s_and_enter_open_the_search_menu_in_a_folder_panel() {
    let dir = temp();
    let work = fixture(dir.path());
    let (mut a, mut r) = app(place(&work), place(&work), settings(Layout::SideBySide));
    let mut s = session(&mut a, &mut r, 80, 24, true);
    let clock = Clock::at_start();
    start(&mut s, &clock);
    opens_the_search_menu(&mut s, &clock);
    press(&mut s, &clock, "escape");
}

#[test]
fn f9_s_and_enter_open_the_search_menu_over_a_results_list() {
    let dir = temp();
    let work = fixture(dir.path());
    let (mut a, mut r) = app(place(&work), place(&work), settings(Layout::SideBySide));
    let mut s = session(&mut a, &mut r, 80, 24, true);
    let clock = Clock::at_start();
    start(&mut s, &clock);
    press(&mut s, &clock, "ctrl+f");
    type_text(&mut s, &clock, "*.txt");
    press(&mut s, &clock, "enter");
    line_of(&s.screen(), "Results: name matches *.txt");
    opens_the_search_menu(&mut s, &clock);
    press(&mut s, &clock, "escape");
}
