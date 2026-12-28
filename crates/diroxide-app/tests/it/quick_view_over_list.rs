//! The quick view while a list lies over the active panel (alpha 7, lane
//! RP6): the trash, the volumes, a plugin's list or the search results.
//! Its region holds one line and no file, nothing it does names the file
//! of the folder hidden beneath, and it cannot be gone into. Leaving the
//! list brings the folder's file back with no extra line. A list over the
//! other panel changes nothing. The trash is the test's own bin, and
//! there is no volume.

use std::fs;
use std::time::Duration;

use diroxide_app::AppEvent;
use diroxide_app::commands::{CATALOG, ids};
use diroxide_app::quickview::QuickView;
use diroxide_core::format::within_cells;
use diroxide_core::{Command, Side};
use diroxide_vfs::WatchEvent;

use crate::panel_list_undo::{LISTS, Open, start};
use crate::plugins::{World, id};
use crate::results_panel::search;
use crate::support::{Session, place};

const LINE: &str = "No quick view over a list.";
const FILE: &str = "hidden.md";
const PREVIEWED: &str = "Preview: hidden.md, 1 heading";

/// The search results too: every list there is.
fn lists() -> Vec<(&'static str, Open)> {
    let mut lists = LISTS.to_vec();
    lists.push(("the results", |s| {
        s.command(ids::SEARCH_RESULTS_HERE);
    }));
    lists
}

/// A session with hidden.md under the cursor and a search behind it.
fn opened() -> (World, Session) {
    let (w, _trash, mut s) = start();
    fs::write(w.work.join(FILE), "# Hidden\n\nwords\n").unwrap();
    s.key("ctrl+r");
    search(&mut s, "*.txt");
    s.key("escape");
    s.focus(FILE);
    (w, s)
}

/// Gives the quick view its time until it rests, in real time: it reads on
/// its own thread. What was said.
fn settle(s: &mut Session) -> Vec<String> {
    let mut said = Vec::new();
    for _ in 0..1_000 {
        if s.app.quick_view_wants_tick().is_none() {
            return said;
        }
        let effects = s.app.quick_view_tick();
        said.extend(s.run(effects));
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the quick view never came to rest");
}

/// The quick view on and hidden.md shown.
fn on(s: &mut Session) {
    let mut said = s.key("shift+f3");
    said.extend(settle(s));
    assert_eq!(said, ["Quick view on", PREVIEWED]);
    assert_eq!(shown(s).as_deref(), Some(FILE));
}

fn view(s: &Session) -> &QuickView {
    s.app.quick_view().expect("the quick view is on")
}

fn shown(s: &Session) -> Option<String> {
    view(s).shown().map(|shown| shown.name.clone())
}

fn listed(s: &Session, side: Side) -> bool {
    s.app.panel(side).shows_list()
}

/// The region has its line and nothing of any file.
fn held(s: &Session, what: &str) {
    assert_eq!(shown(s), None, "{what}");
    assert!(view(s).view().is_none(), "{what}");
    assert_eq!(view(s).region_title(), "Preview", "{what}");
    assert!(view(s).region().is_empty(), "{what}");
    assert_eq!(view(s).region().empty_text(), LINE, "{what}");
    assert_eq!(s.app.preview_placeholder(), LINE, "{what}");
    assert_eq!(s.app.quick_view_wants_tick(), None, "{what}");
    assert!(!s.app.in_preview(), "{what}");
}

fn none_names_the_file(said: &[String], what: &str) {
    assert!(
        !said.iter().any(|l| l.contains("hidden")),
        "{what}: {said:?}"
    );
}

/// The folder's watch reports this of hidden.md.
fn watched(s: &mut Session, w: &World, event: WatchEvent) -> Vec<String> {
    let place = place(&w.work);
    let side = Side::Left;
    let effects = s.app.handle(AppEvent::Watched { side, place, event });
    s.run(effects)
}

#[test]
fn over_every_list_the_region_has_one_line_and_leaving_says_nothing_more() {
    assert!(within_cells(LINE, LINE));
    for (what, open) in lists() {
        let (_w, mut s) = opened();
        on(&mut s);
        open(&mut s);
        assert!(listed(&s, Side::Left), "{what}");
        none_names_the_file(&settle(&mut s), what);
        held(&s, what);
        let said = s.command(ids::SAY_OTHER);
        assert_eq!(said, ["Other panel: Preview. No quick view over a list."]);
        assert_eq!(s.key("tab"), [LINE], "{what}");
        held(&s, what);
        assert_eq!(s.app.active_side(), Side::Left, "{what}");
        let said = s.command(ids::ENCODING);
        assert_eq!(said, ["Encoding needs the viewer or quick view."], "{what}");
        assert_eq!(s.dialog(), None, "{what}");
        let mut said = s.key("backspace");
        assert!(!listed(&s, Side::Left), "{what}");
        said.extend(settle(&mut s));
        assert!(
            !said.iter().any(|l| l.contains("review")),
            "{what}: {said:?}"
        );
        assert_eq!(shown(&s).as_deref(), Some(FILE), "{what}");
        assert_eq!(view(&s).region_title(), "Preview, hidden.md", "{what}");
        assert_eq!(s.app.preview_placeholder(), "Tab goes into the preview");
        s.key("tab");
        assert!(s.app.in_preview(), "{what}");
    }
}

/// Each command of the preview's own but Leave, whether the quick view is
/// on or off.
#[test]
fn the_previews_own_commands_are_refused_in_one_line() {
    for turned_on in [true, false] {
        let (_w, mut s) = opened();
        if turned_on {
            on(&mut s);
        }
        s.command(ids::TRASH_BROWSE_HERE);
        let others = [ids::PREVIEW_LEAVE, ids::OPEN_IN_TEXTWEAVER];
        let own = CATALOG
            .iter()
            .filter(|info| info.id.as_str().starts_with("preview.") && !others.contains(&info.id));
        let mut count = 0;
        for info in own {
            assert_eq!(s.command(info.id.clone()), [LINE], "{}", info.id);
            assert_eq!(s.dialog(), None, "{}", info.id);
            count += 1;
        }
        assert_eq!(count, 19);
        let said = s.command(ids::PREVIEW_LEAVE);
        assert_eq!(said.is_empty(), turned_on, "{said:?}");
        assert!(listed(&s, Side::Left));
    }
}

/// The list opens while the file is still being read: the late answer
/// says nothing, and the file is read when the list is left.
#[test]
fn a_read_that_ends_over_the_list_says_nothing() {
    let (_w, mut s) = opened();
    assert_eq!(s.key("shift+f3"), ["Quick view on"]);
    s.command(ids::TRASH_BROWSE_HERE);
    for _ in 0..20 {
        let effects = s.app.quick_view_tick();
        assert!(s.run(effects).is_empty());
        std::thread::sleep(Duration::from_millis(5));
    }
    held(&s, "late");
    s.key("backspace");
    assert_eq!(settle(&mut s), [PREVIEWED]);
    assert_eq!(shown(&s).as_deref(), Some(FILE));
}

/// A change of the hidden file is not said over the list; it is read
/// again, and said once, when the list is left.
#[test]
fn a_change_of_the_hidden_file_waits_until_the_list_is_left() {
    let (w, mut s) = opened();
    on(&mut s);
    s.command(ids::TRASH_BROWSE_HERE);
    let file = w.work.join(FILE);
    fs::write(&file, "# Hidden\n\n## More\n\nwords\n").unwrap();
    for _ in 0..2 {
        let mut said = watched(&mut s, &w, WatchEvent::Changed(place(&file)));
        said.extend(settle(&mut s));
        none_names_the_file(&said, "changed");
        held(&s, "changed");
    }
    s.key("backspace");
    assert_eq!(settle(&mut s), ["Preview updated: hidden.md changed"]);
    assert_eq!(view(&s).view().unwrap().outline().len(), 2);
}

#[test]
fn a_hidden_file_that_is_removed_is_not_said_and_not_shown_again() {
    let (w, mut s) = opened();
    on(&mut s);
    s.command(ids::TRASH_BROWSE_HERE);
    let file = w.work.join(FILE);
    fs::rename(&file, w.work.parent().unwrap().join("elsewhere.md")).unwrap();
    let mut said = watched(&mut s, &w, WatchEvent::Removed(place(&file)));
    said.extend(settle(&mut s));
    none_names_the_file(&said, "removed");
    held(&s, "removed");
    s.key("backspace");
    none_names_the_file(&settle(&mut s), "left");
    assert_ne!(shown(&s).as_deref(), Some(FILE));
}

#[test]
fn shift_f3_over_a_list_turns_it_off_and_not_on() {
    for (what, open) in lists() {
        let (_w, mut s) = opened();
        on(&mut s);
        open(&mut s);
        assert_eq!(s.key("shift+f3"), ["Quick view off"], "{what}");
        assert!(!s.app.quick_view_on(), "{what}");
        assert!(listed(&s, Side::Left), "{what} stays");
        let refused = s.key("shift+f3");
        assert_eq!(refused.len(), 1, "{what}: {refused:?}");
        assert!(!s.app.quick_view_on(), "{what}");
        s.key("backspace");
        assert!(settle(&mut s).is_empty(), "{what}");
        assert!(!s.app.quick_view_on(), "{what}");
    }
}

/// The Preview command speaks of the row, on or off.
#[test]
fn the_preview_command_keeps_its_own_line() {
    let (_w, mut s) = opened();
    on(&mut s);
    s.command(ids::SEARCH_RESULTS_HERE);
    let said = s.command(ids::PREVIEW_FILE);
    assert_eq!(said, ["This row is a search result."]);
    held(&s, "the Preview command");
}

/// A list that opens while the focus is in the preview takes the focus
/// out of it: the keys are the list's.
#[test]
fn a_list_that_opens_while_he_is_in_the_preview_has_the_focus() {
    let (_w, mut s) = opened();
    on(&mut s);
    // Asked for in the panel; the plugin answers once he is inside. The
    // built-in lists never open there.
    let asked = Command::new(id("line-counter.show"));
    let effects = s.app.handle(AppEvent::Command(asked));
    s.key_quiet("tab");
    assert!(s.app.in_preview());
    s.run(effects);
    assert!(listed(&s, Side::Left));
    held(&s, "from inside");
    s.key("backspace");
    assert!(!listed(&s, Side::Left));
    assert!(!s.app.in_preview());
    assert_eq!(shown(&s).as_deref(), Some(FILE));
}

/// Tab from the folder tree goes into the preview; over a list it says
/// the line, and the focus is on the list.
#[test]
fn tab_from_the_folder_tree_is_refused_with_the_line() {
    let (_w, mut s) = opened();
    on(&mut s);
    s.command(ids::VIEW_TREE);
    if !s.app.in_tree() {
        s.command(ids::TREE_FOCUS);
    }
    assert!(s.app.in_tree());
    s.command(ids::TRASH_BROWSE_HERE);
    assert!(listed(&s, Side::Left));
    if !s.app.in_tree() {
        s.key("tab");
    }
    assert!(s.app.in_tree());
    assert_eq!(s.key("tab"), [LINE]);
    assert!(!s.app.in_tree());
    held(&s, "from the tree");
}

#[test]
fn a_list_over_the_other_panel_changes_nothing() {
    for (what, open) in LISTS {
        let (_w, mut s) = opened();
        s.key("tab");
        open(&mut s);
        assert!(listed(&s, Side::Right), "{what}");
        s.key("tab");
        s.focus(FILE);
        on(&mut s);
        assert_eq!(s.app.preview_placeholder(), "Tab goes into the preview");
        s.key("tab");
        assert!(s.app.in_preview(), "{what}");
        s.run_command(Command::new(ids::PREVIEW_LEAVE));
        assert!(!s.app.in_preview(), "{what}");
    }
}
