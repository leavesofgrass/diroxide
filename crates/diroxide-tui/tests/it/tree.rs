//! The folder tree's region in the terminal (alpha 6, lane TA), as a
//! person meets it: each row's words inside the first 40 cells with the
//! name first, the hardware cursor on the focused row's first cell, the
//! side-by-side, single and stacked layouts, and opening and closing a
//! folder said once.
//!
//! No folder is read: the panels' places are never listed, and the
//! tree's level reads are answered here with made-up folders, as the
//! runtime would answer them, so nothing reaches a real folder.

use diroxide_app::commands::ids;
use diroxide_app::config::Layout;
use diroxide_app::tree::{TreeChild, TreeNote};
use diroxide_app::{App, AppEvent, AppOptions};
use diroxide_core::{Command, Effect, Key, Place, Side};
use diroxide_tui::{Screen, TuiOptions, render};

use crate::support::settings;

fn local(path: &str) -> Place {
    if cfg!(windows) {
        Place::parse(&format!("D:{}", path.replace('/', "\\"))).unwrap()
    } else {
        Place::parse(path).unwrap()
    }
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

/// The app at `/set/tree/work` and `/set/sync/there`, never listed.
fn app_in(layout: Layout) -> App {
    let options = {
        let mut options = AppOptions::new(local("/set/tree/work"), local("/set/sync/there"));
        options.settings = settings(layout);
        options
    };
    let mut app = App::new(options);
    // The start's listings are never carried out.
    let _ = app.start();
    app
}

fn folders(names: &[&str]) -> Result<Vec<TreeChild>, String> {
    Ok(names
        .iter()
        .map(|name| TreeChild {
            name: (*name).to_owned(),
            link: false,
        })
        .collect())
}

/// Answers one folder of a read, as the runtime would; what it said.
fn answer(app: &mut App, read: u64, path: &str, names: &[&str]) -> Vec<String> {
    let note = TreeNote::Read {
        side: Side::Left,
        read,
        place: local(path),
        result: folders(names),
    };
    said(app.handle(AppEvent::Tree(Box::new(note))))
}

/// Folder tree on, its first read answered down to `work`.
fn tree_on(app: &mut App) {
    let lines = said(app.dispatch(&Command::new(ids::VIEW_TREE)));
    assert_eq!(lines, ["Folder tree on, shared by both panels."]);
    answer(app, 1, "/", &["set"]);
    answer(app, 1, "/set", &["sync", "tree"]);
    answer(app, 1, "/set/tree", &["work"]);
    answer(app, 1, "/set/tree/work", &["2026", "archive"]);
}

fn press(app: &mut App, key: &str) -> Vec<String> {
    said(app.handle(AppEvent::Key(Key::parse(key).unwrap())))
}

fn screen(app: &App, screen_reader: bool) -> Screen {
    render(
        app,
        &TuiOptions {
            screen_reader,
            width: 100,
            height: 24,
            ..TuiOptions::default()
        },
    )
}

/// The screen line that holds `words`, and where they start.
fn found(screen: &Screen, words: &str) -> (usize, usize) {
    screen
        .lines
        .iter()
        .enumerate()
        .find_map(|(i, line)| line.find(words).map(|at| (i, line[..at].chars().count())))
        .unwrap_or_else(|| panic!("{words} not on screen: {:#?}", screen.lines))
}

/// A row's words sit inside its first 40 cells, the name first.
fn row_reads(line: &str, column: usize, name: &str) {
    let row: String = line.chars().skip(column).take(40).collect();
    assert!(row.starts_with(name), "{row}");
    assert!(row.contains(", level "), "{row}");
}

#[test]
fn the_tree_is_a_column_of_words_with_the_cursor_on_the_focused_row() {
    let mut app = app_in(Layout::SideBySide);
    tree_on(&mut app);
    let lines = press(&mut app, "tab");
    assert_eq!(lines, ["work, level 4, expanded, 2 folders"]);
    let shown = screen(&app, true);
    // The header, then the rows; in screen-reader mode no indentation,
    // so every row starts at the region's first cell.
    let (header, at) = found(&shown, "Folder tree");
    assert_eq!(at, 0);
    let (line, column) = found(&shown, "work, level 4, expanded, 2 folders");
    assert!(line > header);
    assert_eq!(column, 0);
    row_reads(&shown.lines[line], column, "work");
    assert_eq!(shown.cursor_line, Some(line));
    assert_eq!(shown.cursor_column, 0);
    let (next, column) = found(&shown, "2026, level 5, collapsed");
    assert_eq!((next, column), (line + 1, 0));
    // A move: the cursor follows the row.
    press(&mut app, "down");
    let shown = screen(&app, true);
    assert_eq!(shown.cursor_line, Some(next));
    assert_eq!(shown.cursor_column, 0);
}

#[test]
fn sighted_rows_are_indented_and_the_cursor_is_on_the_first_word() {
    let mut app = app_in(Layout::SideBySide);
    tree_on(&mut app);
    press(&mut app, "tab");
    let shown = screen(&app, false);
    // Level 4: six cells of indentation, for the eye only. The sighted
    // column keeps tree.width (30), so the row's end is cut there.
    let (line, column) = found(&shown, "work, level 4");
    assert_eq!(column, 6);
    assert_eq!(shown.cursor_line, Some(line));
    assert_eq!(shown.cursor_column, 6);
    row_reads(&shown.lines[line], column, "work");
}

#[test]
fn opening_and_closing_a_folder_is_said_once() {
    let mut app = app_in(Layout::SideBySide);
    tree_on(&mut app);
    press(&mut app, "tab");
    press(&mut app, "down");
    // Right: nothing yet; the row is said once, when its read lands.
    assert!(press(&mut app, "right").is_empty());
    let lines = answer(&mut app, 2, "/set/tree/work/2026", &["q3"]);
    assert_eq!(lines, ["2026, level 5, expanded, 1 folder"]);
    let shown = screen(&app, true);
    let (line, _) = found(&shown, "2026, level 5, expanded, 1 folder");
    assert_eq!(shown.cursor_line, Some(line));
    found(&shown, "q3, level 6, collapsed");
    // Left: closed, said once, and q3 leaves the screen.
    let lines = press(&mut app, "left");
    assert_eq!(lines, ["2026, level 5, collapsed"]);
    let shown = screen(&app, true);
    assert!(!shown.lines.iter().any(|l| l.contains("q3, level 6")));
}

#[test]
fn the_single_layout_gives_the_tree_the_panels_place_while_it_has_the_focus() {
    let mut app = app_in(Layout::Single);
    tree_on(&mut app);
    // The focus in the panel: no tree on screen.
    let shown = screen(&app, true);
    assert!(!shown.lines.iter().any(|l| l.contains(", level ")));
    press(&mut app, "tab");
    let shown = screen(&app, true);
    let (line, column) = found(&shown, "work, level 4, expanded, 2 folders");
    assert_eq!(column, 0);
    assert_eq!(shown.cursor_line, Some(line));
    assert_eq!(shown.cursor_column, 0);
    // Escape: the panel again.
    press(&mut app, "escape");
    let shown = screen(&app, true);
    assert!(!shown.lines.iter().any(|l| l.contains(", level ")));
}

#[test]
fn the_stacked_layout_keeps_the_tree_column_beside_both_panels() {
    let mut app = app_in(Layout::Stacked);
    tree_on(&mut app);
    press(&mut app, "tab");
    let shown = screen(&app, true);
    let (line, column) = found(&shown, "work, level 4, expanded, 2 folders");
    assert_eq!(column, 0);
    assert_eq!(shown.cursor_line, Some(line));
    // Both panels' titles sit to the right of the tree's column, at least
    // 40 cells wide in screen-reader mode.
    let width = usize::from(app.tree_width().max(40));
    for title in ["work", "there"] {
        let at = shown
            .lines
            .iter()
            .filter_map(|l| {
                let cells: String = l.chars().skip(width + 1).collect();
                cells.contains(title).then_some(())
            })
            .count();
        assert!(at > 0, "{title} not beside the tree: {:#?}", shown.lines);
    }
}

#[test]
fn with_the_focus_in_the_panel_the_cursor_stays_in_the_panel() {
    let mut app = app_in(Layout::SideBySide);
    tree_on(&mut app);
    let shown = screen(&app, true);
    // The tree is drawn beside the panels, but the cursor is the panel's.
    found(&shown, "work, level 4, expanded, 2 folders");
    let width = usize::from(app.tree_width().max(40));
    assert!(shown.cursor_column > width, "{}", shown.cursor_column);
    // What the session draws in its place in screen-reader mode.
    let words = app.tree_placeholder();
    assert_eq!(words, "Tab goes into the folder tree");
    assert_eq!(words.chars().count(), 29);
}
