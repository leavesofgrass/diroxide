//! The folder tree given to screen readers as the system's tree (alpha 7,
//! lane TR1: `tree.roles = tree`, on Windows), read through AccessKit's
//! consumer with the calls the vendored Windows adapter makes
//! (`third_party/accesskit_windows/src/node.rs`, `position_in_set` to
//! `expand_collapse_state`). The system is a value of the window's driver
//! here, so every test runs on every system. No window, no screen reader:
//! what is checked is what the adapter is given, not what is heard.

#![allow(clippy::unwrap_used)]

use std::time::Duration;

use accesskit_consumer::{NodeRef, common_filter};
use diroxide_app::AppOptions;
use diroxide_app::config::{Layout, TreeRoles};
use diroxide_app::keymap::Platform;
use diroxide_app::tree::{TreeItem, TreeRowState};
use diroxide_core::format::within_cells;
use diroxide_gui::frontend::FOLDER_TREE;
use diroxide_gui::model::{
    TREE_AGAIN, TREE_IS_A_LIST, TREE_NARROWED_TO_LIST, folders_inside, item_name, system_tree,
    system_tree_refused,
};
use diroxide_ops::fake::{CallFault, FakeCall, FakeProvider};
use masonry::accesskit::{Action, ActionRequest, NodeId, Role, TreeId};

use crate::rig::{HostOf, Rig, SIZE, made_up, name_of, over_fake_on, tree_folders};

const ON: &str = "Folder tree on, shared by both panels.";
const WORK: &str = "work, level 4, expanded, 2 folders";

/// A window over `fake` at `work`, on `platform`, with `tree.roles`.
fn window(
    fake: &FakeProvider,
    platform: Platform,
    roles: TreeRoles,
    change: impl FnOnce(&mut AppOptions),
) -> Rig {
    over_fake_on(
        fake,
        &made_up("/set/tree/work"),
        &made_up("/set/sync/there"),
        SIZE,
        platform,
        |options| {
            options.settings.tree.roles = roles;
            change(options);
        },
    )
    .unwrap()
}

/// The system's tree over `fake`, the focus in it, on `work`.
fn in_system_tree(fake: &FakeProvider) -> Rig {
    let mut rig = window(fake, Platform::Windows, TreeRoles::Tree, |_| {});
    rig.press("ctrl+shift+e");
    rig.press("tab");
    assert!(rig.f.app().in_tree());
    rig
}

/// Walks the visible nodes, depth first, giving each with how many tree
/// items it is in.
fn each(rig: &Rig, mut f: impl FnMut(&NodeRef<'_>, usize)) {
    let state = rig.h.access_tree().state();
    let mut stack = vec![(state.root(), 0)];
    while let Some((node, depth)) = stack.pop() {
        if node.is_hidden() {
            continue;
        }
        f(&node, depth);
        let next = depth + usize::from(node.role() == Role::TreeItem);
        let mut children: Vec<_> = node.children().collect();
        children.reverse();
        stack.extend(children.into_iter().map(|c| (c, next)));
    }
}

/// An item as Windows gets it: "work, level 4, 1 of 1, expanded". The
/// adapter adds one to the level and the position, reads the count from
/// what holds the item, and calls no expanded state a leaf.
fn as_windows(node: &NodeRef<'_>) -> String {
    let state = match node.data().is_expanded() {
        Some(true) => "expanded",
        Some(false) => "collapsed",
        None => "leaf",
    };
    format!(
        "{}, level {}, {} of {}, {state}",
        name_of(node),
        node.level().unwrap() + 1,
        node.position_in_set().unwrap() + 1,
        node.size_of_set_from_container(&common_filter).unwrap(),
    )
}

/// Every tree item, with how many items it is in; the volume's name,
/// which differs by system, written `<top>`.
fn items(rig: &Rig) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    each(rig, |node, depth| {
        if node.role() == Role::TreeItem {
            let mut line = as_windows(node);
            if node.level() == Some(0) {
                line = line.replacen(&name_of(node), "<top>", 1);
            }
            out.push((depth, line));
        }
    });
    out
}

/// The items' lines alone.
fn lines(rig: &Rig) -> Vec<String> {
    items(rig).into_iter().map(|(_, line)| line).collect()
}

/// The item the focus is on, as Windows gets it.
fn on(rig: &Rig) -> String {
    let state = rig.h.access_tree().state();
    let node = state.focus_in_tree().active_descendant().unwrap();
    assert_eq!(node.role(), Role::TreeItem, "{}", name_of(&node));
    as_windows(&node)
}

/// The focused node's id.
fn node(rig: &Rig) -> NodeId {
    let state = rig.h.access_tree().state();
    let focused = state.focus_in_tree();
    focused.active_descendant().unwrap_or(focused).locate().0
}

/// The folder tree's own node: its id, role and name.
fn container(rig: &Rig) -> Option<(NodeId, Role, String)> {
    let mut found = None;
    each(rig, |node, _| {
        if name_of(node) == "Folder tree" && matches!(node.role(), Role::Tree | Role::ListBox) {
            assert!(found.is_none(), "two folder trees");
            found = Some((node.locate().0, node.role(), name_of(node)));
        }
    });
    found
}

/// Every item's id and open or closed state.
fn states(rig: &Rig) -> Vec<(NodeId, Option<bool>)> {
    let mut out = Vec::new();
    each(rig, |node, _| {
        if node.role() == Role::TreeItem {
            out.push((node.locate().0, node.data().is_expanded()));
        }
    });
    out
}

/// How many items of `before` have another state now.
fn changed(rig: &Rig, before: &[(NodeId, Option<bool>)]) -> usize {
    let now = states(rig);
    before
        .iter()
        .filter(|(id, was)| now.iter().any(|(n, is)| n == id && is != was))
        .count()
}

/// Presses `key` and gives what the live region said.
fn heard(rig: &mut Rig, key: &str) -> Vec<String> {
    let before = rig.spoken().len();
    rig.press(key);
    rig.spoken()[before..].to_vec()
}

/// A screen reader's action on the item named exactly `name`, and what
/// the live region said.
fn act(rig: &mut Rig, action: Action, name: &str) -> Vec<String> {
    let mut target = None;
    each(rig, |node, _| {
        if node.role() == Role::TreeItem && name_of(node) == name {
            target = Some(node.locate().0);
        }
    });
    let before = rig.spoken().len();
    rig.h.process_access_event(ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: target.unwrap_or_else(|| panic!("no item {name}")),
        data: None,
    });
    rig.settle();
    rig.spoken()[before..].to_vec()
}

/// A key handed to the driver with no wait for the workers, then drawn.
fn press_at_once(rig: &mut Rig, key: &str) {
    let key = diroxide_core::Key::parse(key).unwrap();
    let now = rig.now;
    rig.f.key(&mut HostOf(&mut rig.h), key, now);
    rig.redraw();
}

#[test]
fn with_list_the_window_gives_a_list_box_with_the_full_words() {
    let fake = tree_folders();
    let mut rig = window(&fake, Platform::Windows, TreeRoles::List, |_| {});
    assert_eq!(heard(&mut rig, "ctrl+shift+e"), [ON]);
    rig.press("tab");
    assert_eq!(container(&rig).unwrap().1, Role::ListBox);
    assert_eq!(rig.focus_node(), (Role::ListBoxOption, WORK.to_owned()));
    assert!(items(&rig).is_empty());
    assert_eq!(heard(&mut rig, "h"), ["1 match"], "no change of role");
    rig.assert_inside(&fake);
}

#[test]
fn every_item_has_its_name_level_place_and_state() {
    let fake = tree_folders();
    let mut rig = in_system_tree(&fake);
    for key in ["down", "right", "right", "right", "right", "right"] {
        rig.press(key);
    }
    assert_eq!(container(&rig).unwrap().1, Role::Tree);
    assert_eq!(rig.focus_node(), {
        let name = "drafts, no folders inside";
        (Role::TreeItem, name.to_owned())
    });
    let expected = [
        (0, "<top>, level 1, 1 of 1, expanded"),
        (1, "set, level 2, 1 of 1, expanded"),
        (2, "sync, level 3, 1 of 2, collapsed"),
        (2, "tree, level 3, 2 of 2, expanded"),
        (3, "work, level 4, 1 of 1, expanded"),
        (4, "2026, level 5, 1 of 2, expanded"),
        (5, "q3, level 6, 1 of 1, expanded"),
        (6, "drafts, no folders inside, level 7, 1 of 1, leaf"),
        (4, "archive, level 5, 2 of 2, collapsed"),
    ]
    .map(|(depth, line)| (depth, line.to_owned()));
    assert_eq!(items(&rig), expected);
    // The groups: one in each open folder with folders, holding its count.
    let mut groups = Vec::new();
    each(&rig, |node, _| {
        if node.role() == Role::Group
            && let Some(parent) = node.parent()
            && parent.role() == Role::TreeItem
        {
            assert_eq!(node.size_of_set(), Some(node.children().count()));
            groups.push((parent.level().unwrap() + 1, node.size_of_set().unwrap()));
        }
    });
    assert_eq!(groups, [(1, 1), (2, 2), (3, 1), (4, 2), (5, 1), (6, 1)]);
    // The actions of each state, and no selected state on any item.
    each(&rig, |node, _| {
        if node.role() == Role::TreeItem {
            let data = node.data();
            for action in [Action::Focus, Action::Click, Action::ScrollIntoView] {
                assert!(data.supports_action(action), "{action:?}");
            }
            let open = data.is_expanded();
            assert_eq!(data.supports_action(Action::Expand), open == Some(false));
            assert_eq!(data.supports_action(Action::Collapse), open == Some(true));
            assert_eq!(node.is_selected(), None);
        }
    });
    rig.assert_inside(&fake);
}

#[test]
fn an_ancestor_scrolled_off_still_holds_the_focused_item() {
    let fake = tree_folders();
    for i in 0..300 {
        fake.add_folder(&made_up(&format!("/set/tree/work/zz{i:03}")));
    }
    let mut rig = in_system_tree(&fake);
    rig.press("end");
    // 2026 and archive come first.
    assert_eq!(on(&rig), "zz299, level 5, 302 of 302, collapsed");
    let list = rig.f.app().tree_rows().unwrap();
    assert_eq!(list.focus_index(), Some(list.len() - 1));
    // Its ancestors are nodes, with their own true values.
    {
        let state = rig.h.access_tree().state();
        let mut at = state.focus_in_tree().active_descendant();
        let mut chain = Vec::new();
        while let Some(node) = at {
            if node.role() == Role::TreeItem {
                chain.push(as_windows(&node));
            }
            at = node.parent();
        }
        assert_eq!(chain[1], "work, level 4, 1 of 1, expanded");
        assert_eq!(chain[2], "tree, level 3, 2 of 2, expanded");
        assert_eq!(chain[3], "set, level 2, 1 of 1, expanded");
        assert_eq!(chain.len(), 5);
    }
    // Only the rows in view, two pages each way, and those ancestors.
    let shown = items(&rig).len();
    assert!(shown < 120, "{shown} items");
    assert!(!lines(&rig).iter().any(|l| l.starts_with("sync,")));
    // In the middle of the long folder as well.
    for _ in 0..150 {
        press_at_once(&mut rig, "up");
    }
    assert_eq!(on(&rig), "zz149, level 5, 152 of 302, collapsed");
    rig.assert_inside(&fake);
}

#[test]
fn expand_and_collapse_act_on_a_row_and_leave_the_focus() {
    let fake = tree_folders();
    let mut rig = in_system_tree(&fake);
    let focus = node(&rig);
    let before = states(&rig);
    assert!(act(&mut rig, Action::Expand, "2026").is_empty());
    assert_eq!(node(&rig), focus, "the focus stays");
    assert_eq!(changed(&rig, &before), 1);
    assert!(lines(&rig).contains(&"2026, level 5, 1 of 2, expanded".to_owned()));
    assert!(lines(&rig).contains(&"q3, level 6, 1 of 1, collapsed".to_owned()));
    // Expand on an open folder changes nothing.
    let before = lines(&rig);
    assert!(act(&mut rig, Action::Expand, "2026").is_empty());
    assert_eq!(lines(&rig), before);
    // Collapse, then Collapse on the closed folder.
    let before = states(&rig);
    assert!(act(&mut rig, Action::Collapse, "2026").is_empty());
    assert_eq!(node(&rig), focus);
    assert_eq!(changed(&rig, &before), 1);
    let before = lines(&rig);
    assert!(act(&mut rig, Action::Collapse, "2026").is_empty());
    assert_eq!(lines(&rig), before);
    // On the focused row, as Right and Left.
    assert!(act(&mut rig, Action::Collapse, "work").is_empty());
    assert_eq!(on(&rig), "work, level 4, 1 of 1, collapsed");
    assert_eq!(act(&mut rig, Action::Expand, "work"), ["2 folders inside"]);
    assert_eq!(node(&rig), focus);
    rig.assert_inside(&fake);
}

#[test]
fn a_collapse_of_an_ancestor_moves_the_focus_to_it() {
    let fake = tree_folders();
    let mut rig = in_system_tree(&fake);
    for key in ["down", "right", "right"] {
        rig.press(key);
    }
    assert_eq!(on(&rig), "q3, level 6, 1 of 1, collapsed");
    assert!(
        act(&mut rig, Action::Collapse, "work").is_empty(),
        "said by the focus alone"
    );
    assert_eq!(on(&rig), "work, level 4, 1 of 1, collapsed");
    assert!(rig.f.app().in_tree());
}

#[test]
fn an_expand_with_the_focus_in_a_panel_leaves_it_there() {
    let fake = tree_folders();
    let mut rig = window(&fake, Platform::Windows, TreeRoles::Tree, |_| {});
    rig.press("ctrl+shift+e");
    let focus = node(&rig);
    assert!(act(&mut rig, Action::Expand, "archive").is_empty());
    assert_eq!(node(&rig), focus);
    assert!(!rig.f.app().in_tree());
    // archive holds a file and no folders.
    assert!(lines(&rig).contains(&"archive, no folders inside, level 5, 2 of 2, leaf".to_owned()));
}

/// A tree over the demo folders where `archive` cannot be listed.
fn unreadable() -> FakeProvider {
    let fake = tree_folders();
    fake.switches_mut().call_faults.push(CallFault::new(
        FakeCall::List,
        made_up("/set/tree/work/archive"),
        diroxide_vfs::VfsError::PermissionDenied,
    ));
    fake
}

#[test]
fn an_expand_that_fails_is_said_wherever_the_focus_is() {
    let fake = unreadable();
    let mut rig = in_system_tree(&fake);
    let focus = node(&rig);
    let said = act(&mut rig, Action::Expand, "archive");
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("Could not read archive"), "{said:?}");
    assert_eq!(node(&rig), focus);
    assert!(lines(&rig).contains(&"archive, cannot be read, level 5, 2 of 2, leaf".to_owned()));
}

#[test]
fn each_change_is_said_by_the_role_or_the_live_region_and_not_both() {
    let fake = tree_folders();
    let mut rig = in_system_tree(&fake);
    // A move: the focus alone.
    let was = node(&rig);
    assert!(heard(&mut rig, "down").is_empty());
    assert_ne!(node(&rig), was);
    assert_eq!(on(&rig), "2026, level 5, 1 of 2, collapsed");
    // An expand: the state says it opened, a short line how many.
    let (was, before) = (node(&rig), states(&rig));
    assert_eq!(heard(&mut rig, "right"), ["1 folder inside"]);
    assert_eq!(node(&rig), was);
    assert_eq!(changed(&rig, &before), 1);
    assert_eq!(on(&rig), "2026, level 5, 1 of 2, expanded");
    // Into it, back, and a collapse: no line.
    assert!(heard(&mut rig, "right").is_empty());
    assert_eq!(on(&rig), "q3, level 6, 1 of 1, collapsed");
    assert!(heard(&mut rig, "left").is_empty());
    let before = states(&rig);
    assert!(heard(&mut rig, "left").is_empty());
    assert_eq!(changed(&rig, &before), 1);
    assert_eq!(on(&rig), "2026, level 5, 1 of 2, collapsed");
    // Opened again, its folders known from before: the count once more.
    assert_eq!(heard(&mut rig, "right"), ["1 folder inside"]);
    // Say Status, and the row asked for again: whole.
    assert_eq!(
        heard(&mut rig, "ctrl+d"),
        ["2026, level 5, expanded, 1 folder, 1 of 2 in work"]
    );
    let before = rig.spoken().len();
    rig.run("tree.focus");
    assert_eq!(
        rig.spoken()[before..],
        ["2026, level 5, expanded, 1 folder"],
        "nothing changed, so nothing else says it"
    );
    // No folders inside: the state is in the name, and the line is said.
    for key in ["right", "right", "right"] {
        rig.press(key);
    }
    assert_eq!(on(&rig), "drafts, level 7, 1 of 1, collapsed");
    assert_eq!(
        heard(&mut rig, "right"),
        ["drafts, level 7, no folders inside"]
    );
    assert_eq!(rig.focus_node().1, "drafts, no folders inside");
    assert_eq!(heard(&mut rig, "right"), ["No folders inside drafts."]);
    // Off, and the panel's line.
    assert_eq!(heard(&mut rig, "escape"), ["Left panel: work, 3 items"]);
    rig.assert_inside(&fake);
}

#[test]
fn an_unreadable_folder_and_a_link_say_so_in_their_names() {
    let fake = unreadable();
    fake.add_link(&made_up("/set/tree/work/shortcut"), "2026", true);
    let mut rig = in_system_tree(&fake);
    rig.press("down");
    rig.press("down");
    let said = heard(&mut rig, "right");
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].starts_with("Could not read archive"), "{said:?}");
    assert_eq!(on(&rig), "archive, cannot be read, level 5, 2 of 3, leaf");
    assert!(heard(&mut rig, "down").is_empty());
    assert_eq!(
        on(&rig),
        "shortcut, link, not followed, level 5, 3 of 3, leaf"
    );
    assert_eq!(
        heard(&mut rig, "right"),
        ["Links are not followed in the tree."]
    );
}

#[test]
fn a_folder_being_read_says_reading_then_its_count() {
    let fake = tree_folders();
    let mut rig = in_system_tree(&fake);
    rig.press("down");
    fake.switches_mut().latency.per_call = Duration::from_millis(1500);
    let before = rig.spoken().len();
    press_at_once(&mut rig, "right");
    assert_eq!(on(&rig), "2026, reading, level 5, 1 of 2, expanded");
    assert_eq!(rig.spoken().len(), before);
    fake.switches_mut().latency.per_call = Duration::ZERO;
    rig.settle_until(|rig| rig.focus_node().1 == "2026");
    assert_eq!(on(&rig), "2026, level 5, 1 of 2, expanded");
    assert_eq!(rig.spoken()[before..], ["1 folder inside"]);
}

#[test]
fn the_empty_line_is_said_by_the_focus_in_a_tree() {
    let fake = tree_folders();
    let mut rig = window(&fake, Platform::Windows, TreeRoles::Tree, |_| {});
    fake.switches_mut().latency.per_call = Duration::from_millis(1500);
    let before = rig.spoken().len();
    let now = rig.now;
    let id = diroxide_core::CommandId::new("tree.focus".to_owned()).unwrap();
    rig.f.command(
        &mut HostOf(&mut rig.h),
        diroxide_core::Command::new(id),
        now,
    );
    rig.redraw();
    if rig.f.app().tree_rows().is_some_and(|l| l.is_empty()) {
        assert_eq!(
            rig.focus_node(),
            (Role::Label, "Reading folders".to_owned())
        );
        assert_eq!(container(&rig).unwrap().1, Role::Tree);
        let live = rig.spoken()[before..].to_vec();
        assert!(!live.iter().any(|l| l.contains("Reading")), "{live:?}");
    }
    fake.switches_mut().latency.per_call = Duration::ZERO;
    rig.settle_until(|rig| rig.focus_node().1 == "work");
    assert_eq!(on(&rig), "work, level 4, 1 of 1, expanded");
}

#[test]
fn narrowing_gives_the_list_with_a_line_and_the_tree_again_with_one() {
    for layout in [Layout::SideBySide, Layout::Single] {
        let fake = tree_folders();
        let mut rig = window(&fake, Platform::Windows, TreeRoles::Tree, |options| {
            options.settings.layout = layout;
        });
        rig.press("ctrl+shift+e");
        rig.press("tab");
        let tree = container(&rig).unwrap().0;
        let row = node(&rig);
        // The role's line, then the count; the row by the focus alone.
        assert_eq!(heard(&mut rig, "h"), ["Narrowed: read as a list. 1 match"]);
        let (list, role, _) = container(&rig).unwrap();
        assert_eq!(role, Role::ListBox);
        assert_ne!(list, tree, "no node changes its role in place");
        assert_eq!(rig.focus_node(), {
            let name = "archive, level 5, collapsed";
            (Role::ListBoxOption, name.to_owned())
        });
        assert!(items(&rig).is_empty());
        // More typing says no role again: the list's own words, whole on
        // the same row, as with `list`.
        assert_eq!(
            heard(&mut rig, "i"),
            ["archive, level 5, collapsed. 1 match"]
        );
        // Escape: the tree again.
        assert_eq!(
            heard(&mut rig, "escape"),
            ["Folder tree again. All folders shown."]
        );
        let (again, role, _) = container(&rig).unwrap();
        assert_eq!(role, Role::Tree);
        assert!(again != tree && again != list);
        assert_eq!(on(&rig), "archive, level 5, 2 of 2, collapsed");
        assert!(node(&rig) != row);
        assert_eq!(
            rig.h.focused_widget_id(),
            Some(rig.h.get_widget(FOLDER_TREE).id())
        );
        // No match: the empty line by the focus, the role by the line.
        assert_eq!(heard(&mut rig, "z"), [TREE_NARROWED_TO_LIST]);
        assert_eq!(rig.focus_node().0, Role::Label);
        rig.press("escape");
        assert_eq!(container(&rig).unwrap().1, Role::Tree);
        // Left ends the narrowing too, by going to the parent.
        rig.press("h");
        assert_eq!(heard(&mut rig, "left"), [TREE_AGAIN]);
        assert_eq!(on(&rig), "work, level 4, 1 of 1, expanded");
        rig.assert_inside(&fake);
    }
}

/// Changes `tree.roles` to `value` in the Settings list, by its keys.
fn set_roles(rig: &mut Rig, value: &str) {
    rig.run("app.settings");
    rig.focus_dialog_row("tree.roles");
    rig.press("enter");
    rig.focus_dialog_row(value);
    rig.press("enter");
    while rig.dialog_name().is_some() {
        rig.press("escape");
    }
}

#[test]
fn a_change_in_the_settings_list_takes_effect_at_once() {
    let fake = tree_folders();
    let mut rig = window(&fake, Platform::Windows, TreeRoles::List, |_| {});
    rig.press("ctrl+shift+e");
    rig.press("tab");
    let (list, role, _) = container(&rig).unwrap();
    assert_eq!(role, Role::ListBox);
    let row = node(&rig);
    let before = rig.spoken().len();
    set_roles(&mut rig, "tree");
    let (tree, role, _) = container(&rig).unwrap();
    assert_eq!(role, Role::Tree);
    assert_ne!(tree, list);
    assert_ne!(node(&rig), row, "new nodes");
    assert!(rig.f.app().in_tree(), "the focus is back in the tree");
    assert_eq!(on(&rig), "work, level 4, 1 of 1, expanded");
    let said = rig.spoken()[before..].join(" ");
    for line in [WORK, TREE_AGAIN, TREE_IS_A_LIST] {
        assert!(!said.contains(line), "{line}: {said}");
    }
    let row = node(&rig);
    set_roles(&mut rig, "list");
    assert_eq!(container(&rig).unwrap().1, Role::ListBox);
    assert_eq!(rig.focus_node(), (Role::ListBoxOption, WORK.to_owned()));
    assert_ne!(node(&rig), row);
    rig.assert_inside(&fake);
}

#[test]
fn only_windows_gets_the_systems_tree() {
    for platform in [Platform::Windows, Platform::MacOs, Platform::Other] {
        let windows = platform == Platform::Windows;
        assert_eq!(system_tree(TreeRoles::Tree, platform), windows);
        assert_eq!(system_tree_refused(TreeRoles::Tree, platform), !windows);
        assert!(!system_tree(TreeRoles::List, platform));
        assert!(!system_tree_refused(TreeRoles::List, platform));
    }
}

#[test]
fn elsewhere_the_list_stays_and_one_line_says_so_once() {
    for platform in [Platform::MacOs, Platform::Other] {
        let fake = tree_folders();
        let mut rig = window(&fake, platform, TreeRoles::Tree, |_| {});
        assert!(!rig.spoken().iter().any(|l| l.contains(TREE_IS_A_LIST)));
        assert_eq!(
            heard(&mut rig, "ctrl+shift+e"),
            ["Folder tree on, shared by both panels. Folder tree: a list on this system."],
            "after the app's own line"
        );
        rig.press("tab");
        assert_eq!(container(&rig).unwrap().1, Role::ListBox);
        assert_eq!(rig.focus_node(), (Role::ListBoxOption, WORK.to_owned()));
        assert_eq!(heard(&mut rig, "h"), ["1 match"]);
        rig.press("escape");
        assert_eq!(heard(&mut rig, "ctrl+shift+e"), ["Folder tree off."]);
        assert_eq!(heard(&mut rig, "ctrl+shift+e"), [ON], "once a run");
    }
    // Asked for in the Settings list with the tree on: said then.
    let fake = tree_folders();
    let mut rig = window(&fake, Platform::Other, TreeRoles::List, |_| {});
    assert_eq!(heard(&mut rig, "ctrl+shift+e"), [ON]);
    set_roles(&mut rig, "tree");
    let said = rig.spoken().join(" ");
    assert_eq!(said.matches(TREE_IS_A_LIST).count(), 1, "{said}");
    // On from the start: said then, once.
    let fake = tree_folders();
    let rig = window(&fake, Platform::Other, TreeRoles::Tree, |options| {
        options.settings.tree.show = true;
    });
    let said = rig.spoken().join(" ");
    assert_eq!(said.matches(TREE_IS_A_LIST).count(), 1, "{said}");
}

#[test]
fn a_click_on_an_item_goes_into_the_tree() {
    let fake = tree_folders();
    let mut rig = window(&fake, Platform::Windows, TreeRoles::Tree, |_| {});
    rig.press("ctrl+shift+e");
    let before = rig.spoken().len();
    rig.click(Role::TreeItem, "2026", 1);
    assert!(rig.f.app().in_tree());
    assert_eq!(on(&rig), "2026, level 5, 1 of 2, collapsed");
    assert!(act(&mut rig, Action::Focus, "archive").is_empty());
    assert_eq!(on(&rig), "archive, level 5, 2 of 2, collapsed");
    assert!(act(&mut rig, Action::Click, "work").is_empty());
    assert_eq!(on(&rig), "work, level 4, 1 of 1, expanded");
    assert_eq!(rig.spoken().len(), before);
}

#[test]
fn every_name_and_line_has_its_meaning_in_the_first_forty_cells() {
    for (line, cells) in [
        (TREE_IS_A_LIST.to_owned(), 35),
        (TREE_NARROWED_TO_LIST.to_owned(), 25),
        (TREE_AGAIN.to_owned(), 18),
        (folders_inside(1), 15),
        (folders_inside(12_345), 20),
    ] {
        assert_eq!(line.chars().count(), cells, "{line}");
        assert!(within_cells(&line, &line), "{line}");
    }
    for (state, name) in [
        (TreeRowState::Plain, "work"),
        (TreeRowState::CannotBeRead, "work, cannot be read"),
        (TreeRowState::Link, "work, link, not followed"),
        (TreeRowState::Reading, "work, reading"),
        (TreeRowState::NoFolders, "work, no folders inside"),
    ] {
        let item = TreeItem {
            id: "x".to_owned(),
            index: 0,
            name: "work".to_owned(),
            level: 4,
            parent: None,
            position: 0,
            siblings: 1,
            expanded: None,
            folders: 0,
            state,
            reading: false,
        };
        assert_eq!(item_name(&item), name);
        assert!(within_cells(name, name), "{name}");
    }
}
