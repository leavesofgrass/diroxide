//! The trash as a list in a panel, in the terminal (alpha 7, lane LP1):
//! drawn over the folder as a plugin's list is, its title in the title
//! line and the window's title, the hardware cursor on the focused row's
//! first cell, the marks in words, and the folder's rows again when it is
//! left. The trash is held in memory; the computer's own is never read.

use std::sync::{Arc, Mutex};

use diroxide_app::commands::ids;
use diroxide_app::config::Layout;
use diroxide_app::test_doors::{self, HeldTrash};
use diroxide_app::{App, AppEvent, Runtime};
use diroxide_core::{Command, Side, Timestamp, UtcOffset};

use crate::support::{
    Clock, app, cursor_at, fixture, focus, line_of, place, press, session, settings, settle, start,
    temp,
};

/// The app over the work folder in both panels, with report-old.pdf and
/// draft.txt in a trash held in memory.
fn over_trash(work: &std::path::Path, layout: Layout) -> (App, Runtime) {
    let (app, _) = app(place(work), place(work), settings(layout));
    let on = |day| Timestamp::from_civil(2026, 10, day, 9, 0, 0, UtcOffset::UTC).unwrap();
    let trash = HeldTrash::holding([
        (place(&work.join("draft.txt")), on(13)),
        (place(&work.join("report-old.pdf")), on(15)),
    ]);
    (app, test_doors::local().with_trash_bin(trash))
}

#[test]
fn the_trash_is_drawn_in_the_panel_with_the_cursor_on_its_row() {
    let dir = temp();
    let work = fixture(dir.path());
    let (mut a, mut r) = over_trash(&work, Layout::SideBySide);
    let titles = Arc::new(Mutex::new(Vec::<String>::new()));
    let heard = Arc::clone(&titles);
    let mut s = session(&mut a, &mut r, 100, 24, true).with_title_sink(Box::new(move |title| {
        heard.lock().unwrap().push(title.to_owned());
    }));
    let clock = Clock::at_start();
    start(&mut s, &clock);
    focus(&mut s, &clock, "notes.txt");
    let row = s.screen().cursor_line.unwrap();
    s.event(
        AppEvent::Command(Command::new(ids::TRASH_BROWSE_HERE)),
        clock.now(),
    );
    settle(&mut s, &clock);
    assert!(s.app().dialog().is_none(), "in the panel, not a dialog");
    assert!(
        s.said()
            .iter()
            .any(|m| m.text == "Trash, 2 items, left panel"),
        "{:?}",
        s.said()
    );
    let screen = s.screen();
    assert!(
        screen.lines[0].starts_with("Trash, left panel, sorted by deleted time"),
        "the title line: {:#?}",
        screen.lines
    );
    let first = line_of(&screen, "report-old.pdf, deleted ");
    cursor_at(&s, 0, first);
    assert!(screen.lines[first + 1].starts_with("draft.txt, deleted "));
    assert!(
        !screen.lines.iter().any(|l| l.starts_with("notes.txt")),
        "the folder's rows are beneath the list: {:#?}",
        screen.lines
    );
    press(&mut s, &clock, "down");
    cursor_at(&s, 0, line_of(&s.screen(), "draft.txt, deleted "));
    press(&mut s, &clock, "space");
    line_of(&s.screen(), "* draft.txt, selected, deleted ");
    press(&mut s, &clock, "backspace");
    assert!(!s.app().panel(Side::Left).shows_list());
    assert!(s.said().iter().any(|m| m.text == "Trash list closed"));
    cursor_at(&s, 0, row);
    assert!(s.screen().lines[row].starts_with("notes.txt"));
    let titles = titles.lock().unwrap();
    let named = titles.iter().position(|t| t == "Trash - diroxide");
    assert_eq!(named, Some(titles.len() - 2), "then the folder: {titles:?}");
}

#[test]
fn an_emptied_trash_leaves_its_words_and_the_cursor_on_them() {
    let dir = temp();
    let work = fixture(dir.path());
    let (mut a, mut r) = over_trash(&work, Layout::Stacked);
    let mut s = session(&mut a, &mut r, 80, 24, true);
    let clock = Clock::at_start();
    start(&mut s, &clock);
    s.event(
        AppEvent::Command(Command::new(ids::TRASH_BROWSE_HERE)),
        clock.now(),
    );
    settle(&mut s, &clock);
    // The panel's header names the list.
    line_of(&s.screen(), "Trash");
    s.event(
        AppEvent::Command(Command::new(ids::TRASH_EMPTY)),
        clock.now(),
    );
    settle(&mut s, &clock);
    press(&mut s, &clock, "y");
    settle(&mut s, &clock);
    assert!(s.app().panel(Side::Left).shows_list());
    let line = line_of(&s.screen(), "Trash is empty");
    let shown = s.app().panel(Side::Left).shown_list();
    assert!(shown.is_empty(), "{line}");
}
