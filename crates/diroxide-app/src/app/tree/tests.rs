//! The folder tree in the app, over the fake provider serving the local
//! places, so nothing a test does reaches the owner's files: Folder tree
//! on and off, Tab and Shift+Tab through panel, tree and other panel, the
//! owner's walk from the plan's check (step 0), Enter in the panel, F5
//! into a tree folder through the ordinary plan and its question, a
//! folder that cannot be read, a link, and one tree per panel. Every
//! quoted line is checked against the 40 cells.

use std::sync::Arc;

use diroxide_core::{Effect, FixedClock, Key, Place, Side, Timestamp, UtcOffset};
use diroxide_ops::{CallFault, FakeCall, FakeProvider};
use diroxide_vfs::{Registry, VfsError};

use super::*;
use crate::app::{AppEvent, AppOptions};
use crate::dialog::Dialog;
use crate::runtime::Runtime;

fn local(path: &str) -> Place {
    if cfg!(windows) {
        Place::parse(&format!("D:{}", path.replace('/', "\\"))).unwrap()
    } else {
        Place::parse(path).unwrap()
    }
}

/// The demo set's `tree\work`: `readme.txt`; `2026\q3\notes.txt`;
/// `2026\q3\drafts\a.txt`; `archive\old.txt`; and `sync\there`.
fn folders() -> FakeProvider {
    let fake = FakeProvider::new();
    fake.add_file(&local("/set/tree/work/readme.txt"), b"readme");
    fake.add_file(&local("/set/tree/work/2026/q3/notes.txt"), b"notes");
    fake.add_file(&local("/set/tree/work/2026/q3/drafts/a.txt"), b"a");
    fake.add_file(&local("/set/tree/work/archive/old.txt"), b"old");
    fake.add_folder(&local("/set/sync/there"));
    fake
}

fn started_with(fake: &FakeProvider, per_panel: bool) -> (App, Runtime) {
    let (app, runtime, _) = started_saying(fake, |options| {
        if per_panel {
            options.settings.tree.mode = TreeMode::PerPanel;
        }
    });
    (app, runtime)
}

/// Started with the options changed first; also what the start said.
fn started_saying(
    fake: &FakeProvider,
    change: impl FnOnce(&mut AppOptions),
) -> (App, Runtime, Vec<String>) {
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    let mut options = AppOptions::new(local("/set/tree/work"), local("/set/sync/there"));
    options.clock = Arc::new(FixedClock::new(
        Timestamp::from_civil(2026, 11, 28, 18, 0, 0, UtcOffset::UTC).unwrap(),
        UtcOffset::UTC,
    ));
    options.settings.dialog_settle_ms = 0;
    change(&mut options);
    let mut app = App::new(options);
    let mut runtime =
        crate::test_doors::runtime(Arc::new(registry)).with_trash_bin(Arc::new(fake.trash_list()));
    let start = app.start();
    let lines = said(runtime.run_until_idle(&mut app, start));
    (app, runtime, lines)
}

fn started(fake: &FakeProvider) -> (App, Runtime) {
    started_with(fake, false)
}

fn said(effects: Vec<Effect>) -> Vec<String> {
    effects
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Announce(message) => Some(message.text),
            _ => None,
        })
        .collect()
}

fn run(app: &mut App, runtime: &mut Runtime, id: CommandId) -> Vec<String> {
    let effects = app.dispatch(&Command::new(id));
    said(runtime.run_until_idle(app, effects))
}

fn press(app: &mut App, runtime: &mut Runtime, key: &str) -> Vec<String> {
    let effects = app.handle(AppEvent::Key(Key::parse(key).unwrap()));
    said(runtime.run_until_idle(app, effects))
}

/// The line has its meaning in its first 40 cells and `cells` in all.
fn fits(line: &str, cells: usize) {
    assert_eq!(line.chars().count(), cells, "{line}");
    assert!(cells <= 40, "{line}: over 40 cells");
}

/// The one line said, checked for its cells.
fn one(lines: &[String], expected: &str, cells: usize) {
    assert!(
        lines.iter().any(|line| line == expected),
        "{expected} not said in {lines:?}"
    );
    fits(expected, cells);
}

fn focused_row(app: &App) -> String {
    app.tree_rows()
        .and_then(|list| list.focused())
        .map(|row| row.label.clone())
        .unwrap_or_default()
}

#[test]
fn folder_tree_on_and_off_says_one_line_each() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    assert!(!app.tree_shown());
    let lines = run(&mut app, &mut runtime, ids::VIEW_TREE);
    assert_eq!(lines, [TREE_ON_SHARED]);
    fits(TREE_ON_SHARED, 37);
    assert!(app.tree_shown());
    assert!(!app.in_tree());
    // Opened down to the panel's folder, the focus on it.
    assert_eq!(focused_row(&app), "work, level 4, expanded, 2 folders");
    let lines = run(&mut app, &mut runtime, ids::VIEW_TREE);
    assert_eq!(lines, [TREE_OFF]);
    fits(TREE_OFF, 16);
    assert!(app.tree_rows().is_none());
}

/// Step 0 of the owner's check, on the fake: the same lines.
#[test]
fn the_owners_walk_in_the_tree_says_each_row_once() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    let lines = press(&mut app, &mut runtime, "tab");
    assert_eq!(lines, ["work, level 4, expanded, 2 folders"]);
    fits(&lines[0], 34);
    assert!(app.in_tree());
    assert_eq!(
        app.shown_bank().map(|bank| bank.name),
        Some("Folder tree".to_owned())
    );

    let lines = press(&mut app, &mut runtime, "down");
    assert_eq!(lines, ["2026, level 5, collapsed"]);
    fits(&lines[0], 24);
    let lines = press(&mut app, &mut runtime, "right");
    assert_eq!(lines, ["2026, level 5, expanded, 1 folder"], "said once");
    fits(&lines[0], 33);
    let lines = press(&mut app, &mut runtime, "right");
    assert_eq!(lines, ["q3, level 6, collapsed"]);
    fits(&lines[0], 22);
    let lines = press(&mut app, &mut runtime, "right");
    assert_eq!(lines, ["q3, level 6, expanded, 1 folder"]);
    let lines = press(&mut app, &mut runtime, "right");
    assert_eq!(lines, ["drafts, level 7, collapsed"]);
    let lines = press(&mut app, &mut runtime, "right");
    one(&lines, "drafts, level 7, no folders inside", 34);

    // Enter: the panel goes there, the focus stays in the tree.
    let lines = press(&mut app, &mut runtime, "enter");
    assert!(!lines.is_empty(), "the panel's arrival line");
    assert_eq!(
        app.panel(Side::Left).place(),
        &local("/set/tree/work/2026/q3/drafts")
    );
    assert!(app.in_tree());
    // Left: drafts has nothing inside, so its parent; then closed.
    let lines = press(&mut app, &mut runtime, "left");
    assert_eq!(lines, ["q3, level 6, expanded, 1 folder"]);
    let lines = press(&mut app, &mut runtime, "left");
    assert_eq!(lines, ["q3, level 6, collapsed"]);

    // Say Status: the row and its place among its siblings.
    let effects = app.tree_command(&ids::SAY_STATUS);
    let lines = said(runtime.run_until_idle(&mut app, effects));
    one(&lines, "q3, level 6, collapsed, 1 of 1 in 2026", 38);

    let lines = run(&mut app, &mut runtime, ids::VIEW_TREE);
    assert_eq!(lines, [TREE_OFF]);
    assert!(!app.in_tree());
}

#[test]
fn tab_and_shift_tab_go_through_panel_tree_and_other_panel() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    // Left panel, Tab: the tree.
    press(&mut app, &mut runtime, "tab");
    assert!(app.in_tree());
    // Tab: the right panel.
    let lines = press(&mut app, &mut runtime, "tab");
    assert!(!app.in_tree());
    assert_eq!(app.active_side(), Side::Right);
    assert!(lines[0].starts_with("Right panel: there"), "{lines:?}");
    // Tab: the left panel, as without the tree.
    press(&mut app, &mut runtime, "tab");
    assert_eq!(app.active_side(), Side::Left);
    assert!(!app.in_tree());
    // Shift+Tab: the right panel; Shift+Tab: the tree; Shift+Tab: left.
    press(&mut app, &mut runtime, "shift+tab");
    assert_eq!(app.active_side(), Side::Right);
    assert!(!app.in_tree());
    let lines = press(&mut app, &mut runtime, "shift+tab");
    assert!(app.in_tree());
    // The shared tree follows the right panel now: its row is said once,
    // when its read lands.
    assert_eq!(lines, ["there, level 4, no folders inside"]);
    fits(&lines[0], 33);
    press(&mut app, &mut runtime, "shift+tab");
    assert_eq!(app.active_side(), Side::Left);
    assert!(!app.in_tree());
}

#[test]
fn escape_goes_back_to_the_panel_and_a_panel_key_says_how() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    press(&mut app, &mut runtime, "tab");
    // A panel's own key (Insert marks in a panel) in the tree.
    let lines = press(&mut app, &mut runtime, "insert");
    if let Some(line) = lines.first() {
        assert!(line.starts_with("Leave the folder tree first."), "{line}");
    }
    let lines = press(&mut app, &mut runtime, "escape");
    assert!(!app.in_tree());
    assert_eq!(lines, ["Left panel: work, 3 items"]);
}

#[test]
fn typing_narrows_the_tree() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    press(&mut app, &mut runtime, "tab");
    let lines = press(&mut app, &mut runtime, "a");
    assert_eq!(lines.len(), 1);
    assert!(
        lines[0].ends_with("matches") || lines[0].ends_with("match"),
        "{lines:?}"
    );
    let lines = press(&mut app, &mut runtime, "escape");
    assert_eq!(lines, [TREE_NARROW_CLEARED]);
    fits(TREE_NARROW_CLEARED, 18);
    assert!(app.in_tree(), "the first Escape only clears the narrowing");
}

/// F5 in the tree: the active panel's marked entries into the focused
/// folder, through the ordinary plan, whose question names the folder.
#[test]
fn f5_in_the_tree_plans_a_copy_into_the_focused_folder() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    {
        let list = app.panel_mut(Side::Left).list_mut();
        assert!(list.focus_id("readme.txt"));
        assert_eq!(list.toggle_selected(), Some(true));
    }
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    press(&mut app, &mut runtime, "tab");
    press(&mut app, &mut runtime, "down");
    press(&mut app, &mut runtime, "right");
    press(&mut app, &mut runtime, "right");
    assert_eq!(focused_row(&app), "q3, level 6, collapsed");
    press(&mut app, &mut runtime, "f5");
    let question = match app.dialogs.last() {
        Some((_, Dialog::Confirm { question, .. })) => question.text.clone(),
        other => panic!("no copy question: {other:?}"),
    };
    // The plan names the folder, meaning first.
    assert!(question.starts_with("Copy 1 item to q3, "), "{question}");
    // No is the default: nothing is copied.
    let effects = app.dialog_escape();
    let lines = said(runtime.run_until_idle(&mut app, effects));
    assert!(!fake.exists(&local("/set/tree/work/2026/q3/readme.txt")));
    assert!(
        lines.iter().any(|line| line.starts_with("Nothing")),
        "{lines:?}"
    );
    assert!(app.in_tree(), "back in the tree after the question");
}

#[test]
fn a_folder_that_cannot_be_read_says_why_and_stays_closed() {
    let fake = folders();
    fake.switches_mut().call_faults.push(CallFault::new(
        FakeCall::List,
        local("/set/tree/work/archive"),
        VfsError::PermissionDenied,
    ));
    let (mut app, mut runtime) = started(&fake);
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    press(&mut app, &mut runtime, "tab");
    press(&mut app, &mut runtime, "end");
    assert_eq!(focused_row(&app), "archive, level 5, collapsed");
    let lines = press(&mut app, &mut runtime, "right");
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("Could not read archive: "),
        "{lines:?}"
    );
    assert_eq!(focused_row(&app), "archive, level 5, cannot be read");
    fits("archive, level 5, cannot be read", 32);
}

#[test]
fn a_link_is_shown_and_never_followed() {
    let fake = folders();
    fake.add_link(&local("/set/tree/work/shortcut"), "2026", true);
    let (mut app, mut runtime) = started(&fake);
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    press(&mut app, &mut runtime, "tab");
    press(&mut app, &mut runtime, "end");
    assert_eq!(focused_row(&app), "shortcut, level 5, link, not followed");
    let lines = press(&mut app, &mut runtime, "right");
    assert_eq!(lines, [TREE_LINK_NOT_FOLLOWED]);
    let lines = press(&mut app, &mut runtime, "enter");
    assert_eq!(lines, [TREE_LINK_NOT_FOLLOWED]);
    assert_eq!(app.panel(Side::Left).place(), &local("/set/tree/work"));
}

#[test]
fn one_tree_per_panel_follows_each_panel() {
    let fake = folders();
    let (mut app, mut runtime) = started_with(&fake, true);
    let lines = run(&mut app, &mut runtime, ids::VIEW_TREE);
    assert_eq!(lines, [TREE_ON_PER_PANEL]);
    fits(TREE_ON_PER_PANEL, 34);
    assert_eq!(app.tree_title(), "Folder tree, left panel");
    assert_eq!(focused_row(&app), "work, level 4, expanded, 2 folders");
    // To the right panel: its own tree, at its own folder.
    press(&mut app, &mut runtime, "tab");
    press(&mut app, &mut runtime, "tab");
    assert_eq!(app.active_side(), Side::Right);
    // The next key opens the right panel's tree.
    press(&mut app, &mut runtime, "shift+tab");
    assert!(app.in_tree());
    assert_eq!(app.tree_title(), "Folder tree, right panel");
    assert_eq!(focused_row(&app), "there, level 4, no folders inside");
    // The left panel's tree kept its own place.
    let left = app
        .tree
        .tree(Side::Left)
        .and_then(|tree| tree.focused_place());
    assert_eq!(left, Some(local("/set/tree/work")));
}

#[test]
fn the_tree_commands_say_the_tree_is_off_while_it_is() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    let lines = run(&mut app, &mut runtime, ids::TREE_EXPAND);
    assert_eq!(lines.len(), 1);
    assert!(lines[0].starts_with("The folder tree is off."), "{lines:?}");
    // Go to the folder tree shows it and goes in.
    let lines = run(&mut app, &mut runtime, ids::TREE_FOCUS);
    assert!(app.in_tree());
    assert_eq!(lines, ["work, level 4, expanded, 2 folders"]);
}

/// From the palette or a menu (the dispatch, not a key) with the focus in
/// the tree: Say Status says the tree's row, a move moves in the tree;
/// with the tree hidden, or a dialog open, the tree takes nothing; a panel
/// command still reaches the panel.
#[test]
fn palette_commands_act_on_the_tree_while_it_has_the_focus() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    press(&mut app, &mut runtime, "tab");
    assert!(app.in_tree());
    let lines = run(&mut app, &mut runtime, ids::LIST_DOWN);
    assert_eq!(lines, ["2026, level 5, collapsed"]);
    press(&mut app, &mut runtime, "right");
    press(&mut app, &mut runtime, "right");
    let lines = run(&mut app, &mut runtime, ids::SAY_STATUS);
    assert_eq!(lines, ["q3, level 6, collapsed, 1 of 1 in 2026"]);
    fits(&lines[0], 38);

    // A panel command is not swallowed: Select all marks the panel.
    run(&mut app, &mut runtime, ids::SELECT_ALL);
    assert!(!app.panel(Side::Left).selected_entries().is_empty());
    assert!(app.in_tree());

    // A dialog open: the tree takes nothing.
    run(&mut app, &mut runtime, ids::PALETTE);
    assert!(!app.dialogs.is_empty());
    let lines = run(&mut app, &mut runtime, ids::SAY_STATUS);
    let q3 = |lines: &[String]| lines.iter().any(|line| line.starts_with("q3"));
    assert!(!q3(&lines), "{lines:?}");
    while !app.dialogs.is_empty() {
        let effects = app.dialog_escape();
        runtime.run_until_idle(&mut app, effects);
    }

    // Hidden: Say Status is the panel's again.
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    assert!(!app.tree_shown());
    let lines = run(&mut app, &mut runtime, ids::SAY_STATUS);
    assert!(!q3(&lines), "{lines:?}");
}

/// The title line follows the tree's focused folder while the tree has
/// the focus, and the panel's place again once it leaves.
#[test]
fn the_title_line_names_the_trees_folder_while_it_has_the_focus() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    let panel_title = app.title_line();
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    assert_eq!(app.title_line(), panel_title, "the focus is in the panel");
    press(&mut app, &mut runtime, "tab");
    let title = format!("work, folder tree, in {}", local("/set/tree"));
    assert_eq!(app.title_line(), title);
    if cfg!(windows) {
        fits(&title, 33);
    }
    press(&mut app, &mut runtime, "down");
    assert!(app.title_line().starts_with("2026, folder tree, in "));
    assert_eq!(app.title_line_within(17), "2026, folder tree");
    press(&mut app, &mut runtime, "escape");
    assert!(!app.in_tree());
    assert_eq!(app.title_line(), panel_title);
}

/// A frontend focuses a tree row by its id: the focus goes into the
/// tree, the row is said once; an id not shown, a hidden tree or a dialog
/// changes nothing. Leaving goes back to the panel with its line.
#[test]
fn a_frontend_focuses_a_tree_row_and_leaves_the_tree() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    let rows = |app: &App| app.tree_rows().map(|list| list.rows().to_vec());
    // Hidden: nothing.
    assert!(app.focus_tree_row("anything").is_empty());
    assert!(app.leave_tree(true).is_empty());
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    let shown = rows(&app).unwrap();
    let row = shown
        .iter()
        .find(|row| row.label.starts_with("2026,"))
        .expect("the 2026 row")
        .clone();
    // Not in the tree yet: leaving does nothing.
    assert!(app.leave_tree(true).is_empty());
    assert!(app.leave_tree(false).is_empty());
    // An id not shown: nothing, the focus stays in the panel.
    assert!(app.focus_tree_row("no such row").is_empty());
    assert!(!app.in_tree());

    let effects = app.focus_tree_row(&row.id);
    let lines = said(runtime.run_until_idle(&mut app, effects));
    assert_eq!(lines, ["2026, level 5, collapsed"]);
    fits(&lines[0], 24);
    assert!(app.in_tree());
    assert_eq!(focused_row(&app), "2026, level 5, collapsed");

    // A dialog open: neither changes anything.
    run(&mut app, &mut runtime, ids::PALETTE);
    assert!(!app.dialogs.is_empty());
    assert!(app.focus_tree_row(&shown[0].id).is_empty());
    assert!(app.leave_tree(true).is_empty());
    assert!(app.leave_tree(false).is_empty());
    assert!(app.in_tree());
    while !app.dialogs.is_empty() {
        let effects = app.dialog_escape();
        runtime.run_until_idle(&mut app, effects);
    }

    // Leaving with words: the panel's line, as Escape says it.
    let effects = app.leave_tree(true);
    let lines = said(runtime.run_until_idle(&mut app, effects));
    assert!(!app.in_tree());
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("Left panel: work, "), "{lines:?}");

    // Leaving in silence: the focus back in the panel, nothing said.
    let effects = app.focus_tree_row(&row.id);
    runtime.run_until_idle(&mut app, effects);
    assert!(app.in_tree());
    let effects = app.leave_tree(false);
    let lines = said(runtime.run_until_idle(&mut app, effects));
    assert!(!app.in_tree());
    assert!(lines.is_empty(), "{lines:?}");
}

/// `tree.show` on: the shared start turns the tree on, quietly, and its
/// first reads are taken, so the rows are there before any key.
#[test]
fn tree_show_turns_the_tree_on_at_the_start() {
    let fake = folders();
    let (mut app, mut runtime, at_start) = started_saying(&fake, |options| {
        options.settings.tree.show = true;
    });
    assert!(app.tree_shown());
    assert!(!app.in_tree());
    assert_eq!(focused_row(&app), "work, level 4, expanded, 2 folders");
    // Nothing of the tree is said at the start: no "Folder tree on".
    assert!(
        !at_start.iter().any(|line| line.starts_with("Folder tree")),
        "{at_start:?}"
    );
    // Turning it off is one line; the start's guard does not run again.
    let lines = run(&mut app, &mut runtime, ids::VIEW_TREE);
    assert_eq!(lines, [TREE_OFF]);
}

/// The id of the row whose words start with `name` and a comma.
fn row_id(app: &App, name: &str) -> String {
    let start = format!("{name},");
    app.tree_rows()
        .and_then(|list| list.rows().iter().find(|r| r.label.starts_with(&start)))
        .map(|row| row.id.clone())
        .expect("the row")
}

/// A screen reader's Expand and Collapse: by the row's id, the focus
/// staying; the row said only when the focus is on it.
#[test]
fn a_row_expands_and_collapses_by_its_id() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    assert!(app.expand_tree_row("anything").is_empty(), "hidden");
    assert!(app.collapse_tree_row("anything").is_empty());
    assert!(app.tree_items(0..9).is_empty());
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    press(&mut app, &mut runtime, "tab");
    let (year, work) = (row_id(&app, "2026"), row_id(&app, "work"));
    let effects = app.expand_tree_row(&year);
    assert!(said(runtime.run_until_idle(&mut app, effects)).is_empty());
    assert_eq!(focused_row(&app), "work, level 4, expanded, 2 folders");
    row_id(&app, "q3");
    assert!(app.expand_tree_row(&year).is_empty(), "open already");
    // The focus inside it: it goes to the folder that closes, said once.
    press(&mut app, &mut runtime, "down");
    press(&mut app, &mut runtime, "down");
    assert_eq!(focused_row(&app), "q3, level 6, collapsed");
    let effects = app.collapse_tree_row(&work);
    let lines = said(runtime.run_until_idle(&mut app, effects));
    assert_eq!(lines, ["work, level 4, collapsed"]);
    assert!(app.in_tree());
    assert!(app.collapse_tree_row(&work).is_empty(), "closed already");
    // On the focused row, the read says it as Right does.
    let effects = app.expand_tree_row(&work);
    let lines = said(runtime.run_until_idle(&mut app, effects));
    assert_eq!(lines, ["work, level 4, expanded, 2 folders"]);
    // A dialog open: nothing.
    run(&mut app, &mut runtime, ids::PALETTE);
    assert!(app.collapse_tree_row(&work).is_empty());
    assert!(app.expand_tree_row(&year).is_empty());
}

/// An Expand that fails is said even where the focus is not; the same
/// folder failing with nobody asking stays quiet, as before.
#[test]
fn an_expand_that_fails_is_said_wherever_the_focus_is() {
    let fake = folders();
    fake.switches_mut().call_faults.push(CallFault::new(
        FakeCall::List,
        local("/set/tree/work/archive"),
        VfsError::PermissionDenied,
    ));
    let (mut app, mut runtime) = started(&fake);
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    assert!(!app.in_tree());
    let archive = row_id(&app, "archive");
    let effects = app.expand_tree_row(&archive);
    let lines = said(runtime.run_until_idle(&mut app, effects));
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].starts_with("Could not read archive"), "{lines:?}");
    let items = app.tree_items(0..99);
    let item = items.iter().find(|i| i.id == archive).unwrap();
    assert_eq!(item.state, crate::tree::TreeRowState::CannotBeRead);
    assert_eq!(item.expanded, None);
}

/// Whether the tree is narrowed is read from the tree, whatever ended it.
#[test]
fn a_frontend_reads_whether_the_tree_is_narrowed() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    assert!(!app.tree_narrowed());
    run(&mut app, &mut runtime, ids::VIEW_TREE);
    press(&mut app, &mut runtime, "tab");
    assert!(!app.tree_narrowed());
    assert_eq!(app.tree_items(0..99).len(), app.tree_rows().unwrap().len());
    press(&mut app, &mut runtime, "h");
    assert!(app.tree_narrowed());
    assert!(app.tree_items(0..99).is_empty());
    press(&mut app, &mut runtime, "escape");
    assert!(!app.tree_narrowed());
    press(&mut app, &mut runtime, "h");
    press(&mut app, &mut runtime, "left");
    assert!(!app.tree_narrowed(), "Left goes to the parent");
}
