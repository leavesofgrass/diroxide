//! The volumes as a list in a panel, in the terminal (alpha 7, lane LP2):
//! drawn over the folder with its title in the title line, the hardware
//! cursor on the focused row's first cell, the state first in every row,
//! and the folder's rows again when it is left. The volumes are folders of
//! the test's own; the computer's drives are never listed.

use diroxide_app::commands::ids;
use diroxide_app::config::Layout;
use diroxide_app::{AppEvent, test_doors};
use diroxide_core::{Command, Side};

use crate::support::{
    Clock, app, cursor_at, fixture, focus, line_of, place, press, session, settings, settle, start,
    temp,
};

#[test]
fn the_volumes_are_drawn_in_the_panel_with_the_cursor_on_a_row() {
    let dir = temp();
    let work = fixture(dir.path());
    let (mut a, _) = app(place(&work), place(&work), settings(Layout::SideBySide));
    let mounts = test_doors::mounts(["Photos", "Backup"].map(|name| place(&work.join(name))));
    let mut r = test_doors::local().with_local_volumes(mounts);
    let mut s = session(&mut a, &mut r, 100, 24, true);
    let clock = Clock::at_start();
    start(&mut s, &clock);
    focus(&mut s, &clock, "notes.txt");
    let row = s.screen().cursor_line.unwrap();
    s.event(
        AppEvent::Command(Command::new(ids::VOLUMES_BROWSE_HERE)),
        clock.now(),
    );
    settle(&mut s, &clock);
    assert!(s.app().dialog().is_none(), "in the panel, not a dialog");
    let said = s.said().iter();
    let landed = said
        .filter(|m| m.text == "Volumes, 2 items, left panel")
        .count();
    assert_eq!(landed, 1, "{:?}", s.said());
    let screen = s.screen();
    assert!(
        screen.lines[0].starts_with("Volumes, left panel, sorted by name"),
        "the title line: {:#?}",
        screen.lines
    );
    // A volume is named by its label, which differs from one computer to
    // the next, so the rows are known by their state and their place.
    let first = line_of(&screen, "Mounted: ");
    cursor_at(&s, 0, first);
    assert!(screen.lines[first + 1].starts_with("Mounted: "));
    assert!(
        !screen.lines.iter().any(|l| l.starts_with("notes.txt")),
        "the folder's rows are beneath the list: {:#?}",
        screen.lines
    );
    press(&mut s, &clock, "down");
    cursor_at(&s, 0, first + 1);
    // Space marks nothing here, and the row stays as it was.
    press(&mut s, &clock, "space");
    assert!(s.said().iter().any(|m| m.text == "Volumes are not marked."));
    cursor_at(&s, 0, first + 1);
    assert!(s.screen().lines[first + 1].starts_with("Mounted: "));
    press(&mut s, &clock, "backspace");
    assert!(!s.app().panel(Side::Left).shows_list());
    cursor_at(&s, 0, row);
    assert!(s.screen().lines[row].starts_with("notes.txt"));
}
