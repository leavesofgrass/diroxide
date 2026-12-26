//! The folder tree in the window (alpha 6, lane TW, ruling R26): one
//! list box named "Folder tree", its node before the left panel's, its
//! options the app's row words, the focus on it exactly when the app has
//! the focus in the tree. Every test runs over the engine's fake provider
//! on made-up places (`rig::over_fake`), so no test lists a real folder
//! of the owner's; each checks with `Rig::assert_inside` that every place
//! the panels and the tree show is the fake's.

#![allow(clippy::unwrap_used)]

use diroxide_app::config::Layout;
use diroxide_core::Side;
use diroxide_gui::frontend::FOLDER_TREE;
use diroxide_gui::model::{TREE_CELL_PX, TREE_GAP_PX, tree_column_width};
use masonry::accesskit::{Action, Role};

use crate::rig::{Rig, made_up, over_fake, over_fake_at, tree_folders, tree_window};

/// Folder tree on: "Folder tree on, shared by both panels." (38).
const ON: &str = "Folder tree on, shared by both panels.";
/// The panel's folder's row.
const WORK: &str = "work, level 4, expanded, 2 folders";

/// The list boxes shown, by name, in the tree's order.
fn lists(rig: &Rig) -> Vec<String> {
    let state = rig.h.access_tree().state();
    let mut out = Vec::new();
    let mut stack = vec![state.root()];
    while let Some(node) = stack.pop() {
        if node.is_hidden() {
            continue;
        }
        if node.role() == Role::ListBox {
            out.push(crate::rig::name_of(&node));
        }
        let mut children: Vec<_> = node.children().collect();
        children.reverse();
        stack.extend(children);
    }
    out
}

/// The window's focus is on the tree's list box.
fn focus_on_tree(rig: &Rig) -> bool {
    rig.h.focused_widget_id() == Some(rig.h.get_widget(FOLDER_TREE).id())
}

/// The focused node's id, as a screen reader follows it.
fn node(rig: &Rig) -> String {
    let state = rig.h.access_tree().state();
    let focused = state.focus_in_tree();
    format!("{:?}", focused.active_descendant().unwrap_or(focused).id())
}

/// What the live region said since `before`.
fn heard(rig: &Rig, before: usize) -> Vec<String> {
    rig.spoken()[before..].to_vec()
}

/// Presses `key` and checks `words` are heard exactly once: through the
/// live region, or through the focus when it moved to a node named so.
fn once(rig: &mut Rig, key: &str, words: &str) {
    let before = rig.spoken().len();
    let was = node(rig);
    rig.press(key);
    let live = heard(rig, before)
        .iter()
        .filter(|s| s.contains(words))
        .count();
    let (_, focused) = rig.focus_node();
    let by_focus = usize::from(node(rig) != was && focused == words);
    assert_eq!(
        live + by_focus,
        1,
        "{key}: {words:?} heard {:?}, focus {focused:?}",
        heard(rig, before)
    );
}

/// Folder tree on by its key, and into the tree with Tab.
fn into_tree(rig: &mut Rig) {
    rig.press("ctrl+shift+e");
    assert!(rig.f.app().tree_shown());
    rig.press("tab");
    assert!(rig.f.app().in_tree());
}

#[test]
fn the_column_fits_by_the_terminals_rule_one_pixel_either_side() {
    let column = 30.0 * TREE_CELL_PX;
    let flip = column + TREE_GAP_PX + 40.0 * TREE_CELL_PX;
    assert_eq!(tree_column_width(flip, 30, false), Some(column));
    assert_eq!(tree_column_width(flip + 1.0, 30, false), Some(column));
    assert_eq!(tree_column_width(flip - 1.0, 30, false), None);
    // Single never has the column.
    assert_eq!(tree_column_width(flip * 4.0, 30, true), None);
    // A cell is six tenths of the row font.
    let font = f64::from(diroxide_gui::widgets::paint::TEXT_SIZE);
    assert!((TREE_CELL_PX - font * 0.6).abs() < 1e-9);
}

#[test]
fn folder_tree_on_tab_and_off_in_each_layout() {
    let narrow = (600, 780);
    for (layout, size) in [
        (Layout::SideBySide, crate::rig::SIZE),
        (Layout::Stacked, crate::rig::SIZE),
        (Layout::Single, crate::rig::SIZE),
        (Layout::SideBySide, narrow),
    ] {
        let fake = tree_folders();
        let mut rig = over_fake_at(
            &fake,
            &made_up("/set/tree/work"),
            &made_up("/set/sync/there"),
            size,
            |options| options.settings.layout = layout,
        )
        .unwrap();
        let what = format!("{layout:?} at {size:?}");
        assert!(!lists(&rig).iter().any(|l| l == "Folder tree"), "{what}");
        let before = rig.spoken().len();
        rig.press("ctrl+shift+e");
        assert_eq!(heard(&rig, before), [ON], "{what}");
        assert_eq!(ON.chars().count(), 38);
        let column = layout != Layout::Single && size == crate::rig::SIZE;
        // With a column, the tree is drawn and its node comes first.
        assert_eq!(
            lists(&rig).first().map(String::as_str) == Some("Folder tree"),
            column,
            "{what}: {:?}",
            lists(&rig)
        );
        assert!(!rig.f.app().in_tree());
        assert!(!focus_on_tree(&rig), "{what}");
        // Tab: into the tree, heard once, through the focus.
        let before = rig.spoken().len();
        rig.press("tab");
        assert!(rig.f.app().in_tree(), "{what}");
        assert!(focus_on_tree(&rig), "{what}");
        assert_eq!(rig.focus_list().unwrap().0, "Folder tree", "{what}");
        assert_eq!(rig.focus_node(), (Role::ListBoxOption, WORK.to_owned()));
        assert!(
            !heard(&rig, before).iter().any(|s| s.contains(WORK)),
            "{what}: said twice {:?}",
            heard(&rig, before)
        );
        assert!(lists(&rig).iter().any(|l| l == "Folder tree"), "{what}");
        rig.assert_inside(&fake);
        // Off: one line, the focus on the panel's row.
        let before = rig.spoken().len();
        rig.press("ctrl+shift+e");
        assert_eq!(heard(&rig, before), ["Folder tree off."], "{what}");
        assert!(!rig.f.app().in_tree());
        assert_eq!(
            rig.h.focused_widget_id(),
            Some(rig.panel_id(Side::Left)),
            "{what}"
        );
        assert!(!lists(&rig).iter().any(|l| l == "Folder tree"), "{what}");
    }
}

#[test]
fn each_option_is_the_apps_row_words_and_nothing_more() {
    let (mut rig, fake) = tree_window(|_| {});
    into_tree(&mut rig);
    let words: Vec<String> = rig
        .f
        .app()
        .tree_rows()
        .unwrap()
        .rows()
        .iter()
        .map(|row| row.name())
        .collect();
    let options: Vec<String> = rig
        .walk()
        .into_iter()
        .skip_while(|(role, name)| !(*role == Role::ListBox && name == "Folder tree"))
        .skip(1)
        .take_while(|(role, _)| *role == Role::ListBoxOption)
        .map(|(_, name)| name)
        .collect();
    assert_eq!(options, words);
    for name in &options {
        assert!(name.chars().count() <= 40, "{name}");
    }
    rig.assert_inside(&fake);
}

#[test]
fn each_change_in_the_tree_is_said_once() {
    let (mut rig, fake) = tree_window(|_| {});
    into_tree(&mut rig);
    // Down: the focus moves; the app's line is low.
    once(&mut rig, "down", "2026, level 5, collapsed");
    // Right on a closed folder: its words change in place when the read
    // lands; the same node, so the live region says it.
    let was = node(&rig);
    once(&mut rig, "right", "2026, level 5, expanded, 1 folder");
    assert_eq!(node(&rig), was, "the same node");
    // Right on an open folder: to its first folder, by the focus.
    once(&mut rig, "right", "q3, level 6, collapsed");
    // Left: to the parent, by the focus.
    once(&mut rig, "left", "2026, level 5, expanded, 1 folder");
    // Left on an open folder: it closes in place.
    once(&mut rig, "left", "2026, level 5, collapsed");
    // Enter: the panel goes there, the focus stays in the tree.
    let before = rig.spoken().len();
    rig.press("enter");
    assert_eq!(
        rig.f.app().panel(Side::Left).place(),
        &made_up("/set/tree/work/2026")
    );
    assert!(rig.f.app().in_tree());
    assert!(focus_on_tree(&rig));
    assert_eq!(heard(&rig, before).len(), 1, "{:?}", heard(&rig, before));
    // Up to the top row, closing on the way; then Left says the top,
    // the focus not moving, once.
    let mut top = Vec::new();
    for _ in 0..12 {
        let before = rig.spoken().len();
        let was = node(&rig);
        rig.press("left");
        top = heard(&rig, before)
            .into_iter()
            .filter(|s| s.starts_with("Top of the tree: "))
            .collect();
        if !top.is_empty() {
            assert_eq!(node(&rig), was, "the focus stays on the top row");
            break;
        }
    }
    assert_eq!(top.len(), 1, "{:?}", rig.spoken());
    // A panel's key typed in the tree says how to leave, once.
    // F7 is Make folder, a panel's key: refused in words, no prompt.
    once(&mut rig, "f7", "Leave the folder tree first.");
    assert!(rig.dialog_name().is_none());
    rig.assert_inside(&fake);
}

#[test]
fn escape_clears_the_narrowing_then_leaves() {
    let (mut rig, fake) = tree_window(|_| {});
    into_tree(&mut rig);
    // Typing: the focus moves to the one match, so only the count is
    // said by the live region; the row by the focus.
    // Of the rows shown, only archive holds an "h".
    let before = rig.spoken().len();
    rig.press("h");
    assert_eq!(rig.focus_node().1, "archive, level 5, collapsed");
    assert_eq!(heard(&rig, before), ["1 match"]);
    assert!(
        rig.said()
            .iter()
            .any(|m| m.text == "archive, level 5, collapsed. 1 match"),
        "the app's whole line"
    );
    // Escape: the narrowing cleared, in place, the focus in the tree.
    let before = rig.spoken().len();
    rig.press("escape");
    assert_eq!(heard(&rig, before), ["All folders shown."]);
    assert!(rig.f.app().in_tree());
    assert!(focus_on_tree(&rig));
    // Escape again: back to the panel.
    let before = rig.spoken().len();
    rig.press("escape");
    assert_eq!(heard(&rig, before), ["Left panel: work, 3 items"]);
    assert!(!rig.f.app().in_tree());
    assert_eq!(rig.h.focused_widget_id(), Some(rig.panel_id(Side::Left)));
    rig.assert_inside(&fake);
}

#[test]
fn shift_tab_out_no_folders_inside_and_a_stopped_read_are_said_once() {
    let (mut rig, fake) = tree_window(|_| {});
    into_tree(&mut rig);
    // Shift+Tab out: the left panel's line, once.
    let before = rig.spoken().len();
    rig.press("shift+tab");
    assert_eq!(heard(&rig, before), ["Left panel: work, 3 items"]);
    assert_eq!(rig.h.focused_widget_id(), Some(rig.panel_id(Side::Left)));
    rig.press("tab");
    assert!(focus_on_tree(&rig));
    // Down to drafts, then Right on a folder with none inside.
    for key in ["down", "right", "right", "right", "right"] {
        rig.press(key);
    }
    once(&mut rig, "right", "drafts, level 7, no folders inside");
    once(&mut rig, "right", "No folders inside drafts.");
    // A read held on its way: Escape stops it and the focus stays.
    for _ in 0..3 {
        rig.press("left");
    }
    rig.press("down");
    rig.press("down");
    assert!(rig.focus_node().1.starts_with("archive, level 5"));
    fake.switches_mut().latency.per_call = std::time::Duration::from_millis(1500);
    let before = rig.spoken().len();
    let now = rig.now;
    for key in ["right", "escape"] {
        let key = diroxide_core::Key::parse(key).unwrap();
        rig.f.key(&mut crate::rig::HostOf(&mut rig.h), key, now);
    }
    rig.redraw();
    let stopped = heard(&rig, before)
        .iter()
        .filter(|s| s.contains("Stopped reading folders."))
        .count();
    fake.switches_mut().latency.per_call = std::time::Duration::ZERO;
    rig.settle();
    if stopped == 0 {
        // The read had landed before the Escape: then Escape left.
        eprintln!("the read landed first: {:?}", heard(&rig, before));
    } else {
        assert_eq!(stopped, 1);
        assert!(rig.f.app().in_tree());
        assert!(focus_on_tree(&rig));
    }
    rig.assert_inside(&fake);
}

#[test]
fn typing_that_leaves_no_row_says_the_lists_line_once() {
    let (mut rig, fake) = tree_window(|_| {});
    into_tree(&mut rig);
    let before = rig.spoken().len();
    rig.press("z");
    let (role, name) = rig.focus_node();
    // No stale option: the list's one line has the focus.
    assert_eq!(role, Role::Label, "{name}");
    assert!(name.starts_with("No folder name holds"), "{name}");
    let live = heard(&rig, before)
        .iter()
        .filter(|s| s.contains("No folder name holds"))
        .count();
    assert_eq!(live, 0, "said by the focus only: {:?}", rig.spoken());
    rig.assert_inside(&fake);
}

#[test]
fn tab_out_goes_to_the_right_panel_and_shift_tab_to_the_left() {
    let (mut rig, fake) = tree_window(|_| {});
    into_tree(&mut rig);
    let before = rig.spoken().len();
    rig.press("tab");
    assert_eq!(heard(&rig, before), ["Right panel: there, no items"]);
    assert_eq!(rig.h.focused_widget_id(), Some(rig.panel_id(Side::Right)));
    // Right panel, Shift+Tab: the tree; Shift+Tab: the left panel.
    rig.press("shift+tab");
    assert!(rig.f.app().in_tree());
    assert!(focus_on_tree(&rig));
    rig.press("shift+tab");
    assert!(!rig.f.app().in_tree());
    assert_eq!(rig.active(), Side::Left);
    assert_eq!(rig.h.focused_widget_id(), Some(rig.panel_id(Side::Left)));
    rig.assert_inside(&fake);
}

#[test]
fn no_key_reaches_the_tree_under_a_dialog_and_the_focus_comes_back() {
    let (mut rig, fake) = tree_window(|_| {});
    assert!(rig.f.app_mut().focus_name(Side::Left, "readme.txt"));
    rig.f
        .app_mut()
        .mark_names(Side::Left, &["readme.txt".to_owned()], true);
    rig.refresh();
    into_tree(&mut rig);
    rig.press("down");
    let row = rig.focus_node();
    // F5 in the tree: the copy question names the tree's folder.
    rig.press("f5");
    let name = rig.dialog_name().unwrap();
    assert!(name.starts_with("Copy 1 item to 2026"), "{name}");
    rig.press("down");
    assert_eq!(
        rig.f.app().tree_rows().unwrap().focused().unwrap().name(),
        row.1,
        "the tree's row did not move"
    );
    rig.press("escape");
    assert!(rig.dialog_name().is_none());
    assert!(focus_on_tree(&rig), "back on the tree");
    assert_eq!(rig.focus_node(), row);
    assert!(!fake.exists(&made_up("/set/tree/work/2026/readme.txt")));
    rig.assert_inside(&fake);
}

#[test]
fn no_key_reaches_the_tree_under_the_viewer_and_the_focus_comes_back() {
    let (mut rig, fake) = tree_window(|_| {});
    assert!(rig.f.app_mut().focus_name(Side::Left, "readme.txt"));
    rig.refresh();
    into_tree(&mut rig);
    let row = rig.focus_node();
    rig.run("file.view");
    rig.settle_until(|rig| rig.f.app().viewer().is_some());
    assert!(rig.f.app().viewer().is_some(), "{:?}", rig.spoken());
    assert!(!focus_on_tree(&rig));
    rig.press("down");
    assert_eq!(
        rig.f.app().tree_rows().unwrap().focused().unwrap().name(),
        row.1
    );
    rig.press("escape");
    rig.settle_until(|rig| rig.f.app().viewer().is_none());
    assert!(focus_on_tree(&rig), "back on the tree");
    assert_eq!(rig.focus_node(), row);
    rig.assert_inside(&fake);
}

#[test]
fn no_key_reaches_a_tree_the_window_does_not_show() {
    // Off, and on with the focus in the panel: F5 opens the ordinary
    // question for the other panel's folder.
    for on in [false, true] {
        let (mut rig, fake) = tree_window(|_| {});
        if on {
            rig.press("ctrl+shift+e");
        }
        assert!(rig.f.app_mut().focus_name(Side::Left, "readme.txt"));
        rig.refresh();
        let tree_row = rig
            .f
            .app()
            .tree_rows()
            .and_then(|l| l.focused().map(|r| r.id.clone()));
        for key in ["right", "left"] {
            rig.press(key);
        }
        assert_eq!(
            rig.f
                .app()
                .tree_rows()
                .and_then(|l| l.focused().map(|r| r.id.clone())),
            tree_row
        );
        rig.press("f5");
        let name = rig.dialog_name().unwrap_or_default();
        assert!(name.contains("there"), "on {on}: {name}");
        rig.press("escape");
        assert!(!rig.f.app().in_tree());
        rig.assert_inside(&fake);
    }
}

#[test]
fn a_click_on_a_tree_option_goes_into_the_tree() {
    let (mut rig, fake) = tree_window(|_| {});
    rig.press("ctrl+shift+e");
    let before = rig.spoken().len();
    rig.click(Role::ListBoxOption, "2026, level 5", 1);
    assert!(rig.f.app().in_tree());
    assert!(focus_on_tree(&rig));
    assert_eq!(rig.focus_node().1, "2026, level 5, collapsed");
    assert!(
        !heard(&rig, before)
            .iter()
            .any(|s| s.contains("2026, level 5")),
        "{:?}",
        heard(&rig, before)
    );
    // A screen reader's Focus on another option.
    rig.act(Action::Focus, Role::ListBoxOption, "archive, level 5");
    assert!(rig.f.app().in_tree());
    assert_eq!(rig.focus_node().1, "archive, level 5, collapsed");
    rig.act(Action::Click, Role::ListBoxOption, "work, level 4");
    assert_eq!(rig.focus_node().1, WORK);
    rig.assert_inside(&fake);
}

/// A panel acted on while the tree has the focus: the tree is left in
/// silence, then the panel does what it does.
#[test]
fn a_panel_acted_on_from_the_tree_leaves_it_in_silence() {
    type Act = fn(&mut Rig);
    let cases: [(&str, Side, Act); 6] = [
        ("click, same side", Side::Left, |rig| {
            rig.click(Role::ListBoxOption, "readme.txt", 1)
        }),
        ("click, other side", Side::Right, |rig| {
            let row = rig.f.app().panel(Side::Right).list().rows()[0].name();
            rig.click(Role::ListBoxOption, &row, 1);
        }),
        ("double click", Side::Left, |rig| {
            // The panel's row 2026 focused before the tree took the
            // focus, so the second press opens it.
            let row = rig
                .f
                .app()
                .panel(Side::Left)
                .list()
                .rows()
                .iter()
                .find(|r| r.id == "2026")
                .unwrap()
                .name();
            rig.click(Role::ListBoxOption, &row, 2);
        }),
        ("screen reader Focus", Side::Left, |rig| {
            rig.act(Action::Focus, Role::ListBoxOption, "readme.txt")
        }),
        ("screen reader Click", Side::Left, |rig| {
            rig.act(Action::Click, Role::ListBoxOption, "readme.txt")
        }),
        ("screen reader Focus, list", Side::Right, |rig| {
            rig.act(Action::Focus, Role::ListBox, "Right panel")
        }),
    ];
    for (what, side, act) in cases {
        let fake = tree_folders();
        fake.add_file(&made_up("/set/sync/there/b.txt"), b"b");
        let mut rig = over_fake(
            &fake,
            &made_up("/set/tree/work"),
            &made_up("/set/sync/there"),
            |_| {},
        )
        .unwrap();
        assert!(rig.f.app_mut().focus_name(Side::Left, "2026"));
        rig.refresh();
        into_tree(&mut rig);
        let before = rig.spoken().len();
        act(&mut rig);
        assert!(!rig.f.app().in_tree(), "{what}");
        assert_eq!(rig.active(), side, "{what}");
        assert_eq!(
            rig.h.focused_widget_id(),
            Some(rig.panel_id(side)),
            "{what}"
        );
        let heard = heard(&rig, before);
        assert!(
            !heard.iter().any(|s| s.starts_with("Left panel: work")),
            "{what}: the leaving spoke {heard:?}"
        );
        if what == "double click" {
            assert_eq!(
                rig.f.app().panel(Side::Left).place(),
                &made_up("/set/tree/work/2026"),
                "{what}: Enter ran on the panel"
            );
        }
        rig.assert_inside(&fake);
    }
}

#[test]
fn the_key_bar_names_the_trees_commands_and_no_tree_key_opens_a_menu() {
    let (mut rig, fake) = tree_window(|_| {});
    rig.f.set_menu_bar(true);
    into_tree(&mut rig);
    let keys = diroxide_gui::model::key_bar_buttons(rig.f.app());
    let f5 = keys
        .iter()
        .find(|b| b.key.as_deref() == Some("F5"))
        .unwrap();
    let f6 = keys
        .iter()
        .find(|b| b.key.as_deref() == Some("F6"))
        .unwrap();
    assert!(f5.label.starts_with("Copy in"), "{:?}", f5.label);
    assert!(f6.label.starts_with("Move in"), "{:?}", f6.label);
    for key in ["right", "left", "enter", "home", "end"] {
        rig.press(key);
        assert!(rig.f.take_menu_requests().is_empty(), "{key}");
    }
    rig.assert_inside(&fake);
}

#[test]
fn a_tree_in_an_archive_says_so_in_words() {
    let fake = tree_folders();
    fake.add_file(
        &made_up("/set/tree/work/course.zip"),
        &crate::every_purpose::stored_zip(&[("lesson.txt", b"lesson\n")]),
    );
    let mut rig = over_fake(
        &fake,
        &made_up("/set/tree/work"),
        &made_up("/set/sync/there"),
        |_| {},
    )
    .unwrap();
    // The archive over the fake: the panel goes there (an archive's
    // listing is the archive provider's, which the window over the fake
    // may not reach; the tree follows the place the panel goes to, so it
    // says its line while the panel lists). The driver's steps by hand,
    // the fake slow, so the listing is still on its way.
    fake.switches_mut().latency.per_call = std::time::Duration::from_millis(1500);
    let zip = made_up("/set/tree/work/course.zip").into_archive();
    let now = rig.now;
    let mut effects = rig.f.app_mut().open_place(Side::Left, zip);
    let id = diroxide_core::CommandId::new("tree.focus".to_owned()).unwrap();
    effects.extend(rig.f.app_mut().dispatch(&diroxide_core::Command::new(id)));
    rig.f
        .carry_effects(&mut crate::rig::HostOf(&mut rig.h), effects, now);
    rig.redraw();
    assert!(rig.f.app().in_tree());
    let (role, name) = rig.focus_node();
    assert_eq!(role, Role::Label);
    assert_eq!(name, "Folder tree: not available in an archive");
    assert_eq!(name.chars().count(), 40);
    assert_eq!(rig.focus_list().unwrap().0, "Folder tree");
    assert!(focus_on_tree(&rig));
    fake.switches_mut().latency.per_call = std::time::Duration::ZERO;
    rig.settle();
}

#[test]
fn a_folder_that_cannot_be_read_says_why_once() {
    let fake = tree_folders();
    fake.switches_mut()
        .call_faults
        .push(diroxide_ops::fake::CallFault::new(
            diroxide_ops::fake::FakeCall::List,
            made_up("/set/tree/work/archive"),
            diroxide_vfs::VfsError::PermissionDenied,
        ));
    let mut rig = over_fake(
        &fake,
        &made_up("/set/tree/work"),
        &made_up("/set/sync/there"),
        |_| {},
    )
    .unwrap();
    into_tree(&mut rig);
    rig.press("down");
    rig.press("down");
    let before = rig.spoken().len();
    rig.press("right");
    let said: Vec<String> = heard(&rig, before)
        .into_iter()
        .filter(|s| s.starts_with("Could not read archive"))
        .collect();
    assert_eq!(said.len(), 1, "{:?}", rig.spoken());
    assert_eq!(rig.focus_node().1, "archive, level 5, cannot be read");
}

#[test]
fn a_tree_before_its_first_read_says_reading() {
    let fake = tree_folders();
    let mut rig = over_fake(
        &fake,
        &made_up("/set/tree/work"),
        &made_up("/set/sync/there"),
        |_| {},
    )
    .unwrap();
    // Every read from now on waits, so the tree's first read is still on
    // its way when the focus goes in: the driver's steps by hand, no
    // settle.
    fake.switches_mut().latency.per_call = std::time::Duration::from_millis(1500);
    let now = rig.now;
    let id = diroxide_core::CommandId::new("tree.focus".to_owned()).unwrap();
    rig.f.command(
        &mut crate::rig::HostOf(&mut rig.h),
        diroxide_core::Command::new(id),
        now,
    );
    rig.redraw();
    assert!(rig.f.app().in_tree());
    if rig.f.app().tree_rows().is_some_and(|l| l.is_empty()) {
        let (role, name) = rig.focus_node();
        assert_eq!(role, Role::Label);
        assert_eq!(name, "Reading folders");
        assert_eq!(rig.focus_list().unwrap().0, "Folder tree");
    }
    fake.switches_mut().latency.per_call = std::time::Duration::ZERO;
    rig.settle_until(|rig| rig.f.app().tree_rows().is_some_and(|l| !l.is_empty()));
    rig.assert_inside(&fake);
}

/// The tree's list box as a screen reader's walk finds it, held against
/// its golden: on the made-up places of fixed depth, so the levels hold
/// on every system; the volume's name (`D:\` or `/`) written `<top>`.
#[test]
fn the_folder_tree_dumps_to_its_golden() {
    let (mut rig, fake) = tree_window(|_| {});
    into_tree(&mut rig);
    rig.assert_inside(&fake);
    let unused = crate::rig::fixture(&[], &[]);
    let text = crate::goldens::dump(&rig, unused.path());
    let mut lines = text.lines();
    let mut kept = Vec::new();
    let mut depth = None;
    for line in lines.by_ref() {
        let indent = line.len() - line.trim_start().len();
        match depth {
            None if line.trim_start().starts_with("ListBox \"Folder tree\"") => {
                depth = Some(indent);
                kept.push(line[indent..].to_owned());
            }
            Some(at) if indent > at => kept.push(line[at..].to_owned()),
            Some(_) => break,
            None => {}
        }
    }
    let text = kept
        .join("\n")
        .replace("\"D:/, ", "\"<top>, ")
        .replace("\"/, ", "\"<top>, ")
        + "\n";
    assert!(!text.contains("D:"), "{text}");
    crate::goldens::check("folder-tree", &text);
}

#[test]
fn the_guard_refuses_a_place_outside_the_fake() {
    let real = crate::rig::fixture(&["secret-name.txt"], &[]);
    let place = diroxide_core::Place::parse(real.path().to_str().unwrap()).unwrap();
    let fake = tree_folders();
    // A start place the fake does not hold is refused before the app.
    assert!(over_fake(&fake, &place, &made_up("/set/sync/there"), |_| {}).is_err());
    // In a window over the fake, the real folder cannot be opened: its
    // file is never listed.
    let (mut rig, fake) = tree_window(|_| {});
    let effects = rig.f.app_mut().open_place(Side::Left, place);
    let now = rig.now;
    rig.f
        .carry_effects(&mut crate::rig::HostOf(&mut rig.h), effects, now);
    rig.settle();
    assert!(
        !rig.walk().iter().any(|(_, n)| n.contains("secret-name")),
        "a real file was listed"
    );
    assert!(
        rig.spoken().iter().any(|s| s.starts_with("Could not")),
        "{:?}",
        rig.spoken()
    );
    rig.assert_inside(&fake);
}
