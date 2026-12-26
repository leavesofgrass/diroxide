//! The folder tree's model, without a runtime: the rows' words with their
//! cell counts, the way down to the panel's folder, Right and Left, a
//! folder that cannot be read, a link, narrowing, a cancelled read, and
//! two folders of one name kept apart by their place.

use diroxide_core::format::within_cells;
use diroxide_core::{Move, Place, Side};

use super::*;

fn local(path: &str) -> Place {
    if cfg!(windows) {
        Place::parse(&format!("D:{}", path.replace('/', "\\"))).unwrap()
    } else {
        Place::parse(path).unwrap()
    }
}

fn kids(names: &[&str]) -> Result<Vec<TreeChild>, String> {
    Ok(names
        .iter()
        .map(|name| TreeChild {
            name: (*name).to_owned(),
            link: false,
        })
        .collect())
}

/// The line has its meaning in its first 40 cells and `cells` in all.
fn fits(line: &str, cells: usize) {
    assert_eq!(line.chars().count(), cells, "{line}");
    assert!(cells <= 40, "{line}: over 40 cells");
    assert!(within_cells(line, line), "{line}");
}

/// Answers every folder of the tree's newest read the way `answer` says.
fn answer_all(
    tree: &mut FolderTree,
    read: u64,
    places: &[Place],
    answer: impl Fn(&Place) -> Result<Vec<TreeChild>, String>,
) {
    for place in places {
        let _ = tree.arrived(read, place, answer(place));
    }
}

fn labels(tree: &FolderTree) -> Vec<String> {
    tree.list()
        .rows()
        .iter()
        .map(|row| row.label.clone())
        .collect()
}

/// `/docs` with `2026/q3` inside, and `/music`, on one volume.
fn opened_at_docs() -> (FolderTree, Vec<Place>) {
    let mut tree = FolderTree::new(Side::Left);
    let places = tree.open_down_to(&local("/docs"));
    tree.reading(1, &places, TreeCancel::new());
    answer_all(&mut tree, 1, &places, |place| {
        if place.is_root() {
            kids(&["docs", "music"])
        } else {
            kids(&["2026", "notes"])
        }
    });
    (tree, places)
}

#[test]
fn the_rows_say_name_then_level_then_state_within_forty_cells() {
    let (tree, places) = opened_at_docs();
    assert_eq!(places.len(), 2, "the top and the panel's folder");
    let rows = labels(&tree);
    let top = local("/").to_string();
    assert_eq!(rows[0], format!("{top}, level 1, expanded, 2 folders"));
    assert_eq!(rows[1], "docs, level 2, expanded, 2 folders");
    fits(&rows[1], 34);
    assert_eq!(rows[2], "2026, level 3, collapsed");
    fits(&rows[2], 24);
    assert_eq!(rows[4], "music, level 2, collapsed");
    // The focus is on the panel's folder.
    assert_eq!(tree.focused_place(), Some(local("/docs")));

    // The plan's own examples.
    fits("Documents, level 2, collapsed", 29);
    fits("Documents, level 2, expanded, 4 folders", 39);
    fits("q3, level 4, no folders inside", 30);
    fits("private, level 3, cannot be read", 32);
    fits(TREE_IN_ARCHIVE, 40);
    fits(TREE_LINK_NOT_FOLLOWED, 35);
}

#[test]
fn right_opens_then_goes_to_the_first_folder_and_left_closes_then_goes_up() {
    let (mut tree, _) = opened_at_docs();
    assert!(tree.move_focus(Move::Down));
    assert_eq!(tree.focused_words().unwrap(), "2026, level 3, collapsed");
    // Right on a closed folder: read it.
    let at = local("/docs/2026");
    assert_eq!(tree.expand(), Expand::Read(at.clone()));
    tree.reading(2, std::slice::from_ref(&at), TreeCancel::new());
    assert_eq!(
        tree.focused_words().unwrap(),
        "2026, level 3, expanded, reading"
    );
    assert_eq!(
        tree.arrived(2, &at, kids(&["q3"])),
        Arrived::Read { focused: true }
    );
    let words = tree.focused_words().unwrap();
    assert_eq!(words, "2026, level 3, expanded, 1 folder");
    fits(&words, 33);
    // Right again: its first folder.
    assert_eq!(tree.expand(), Expand::Moved);
    assert_eq!(tree.focused_words().unwrap(), "q3, level 4, collapsed");
    let q3 = local("/docs/2026/q3");
    assert_eq!(tree.expand(), Expand::Read(q3.clone()));
    tree.reading(3, std::slice::from_ref(&q3), TreeCancel::new());
    let _ = tree.arrived(3, &q3, kids(&[]));
    assert_eq!(
        tree.focused_words().unwrap(),
        "q3, level 4, no folders inside"
    );
    assert_eq!(tree.expand(), Expand::NoFolders);
    // Left on a folder with nothing inside: its parent.
    assert_eq!(tree.collapse(), Collapse::Moved);
    assert_eq!(tree.focused_place(), Some(at.clone()));
    // Left on an open folder: closed, and its folders leave the rows.
    assert_eq!(tree.collapse(), Collapse::Closed);
    assert_eq!(tree.focused_words().unwrap(), "2026, level 3, collapsed");
    assert!(!labels(&tree).iter().any(|row| row.starts_with("q3,")));
    // Up to the top, and no further.
    assert_eq!(tree.collapse(), Collapse::Moved);
    assert_eq!(tree.collapse(), Collapse::Closed);
    assert_eq!(tree.collapse(), Collapse::Moved);
    assert_eq!(tree.collapse(), Collapse::Closed);
    assert_eq!(tree.collapse(), Collapse::Top);
}

#[test]
fn a_folder_that_cannot_be_read_says_so_and_stays_closed() {
    let (mut tree, _) = opened_at_docs();
    assert!(tree.move_focus(Move::Down));
    let at = local("/docs/2026");
    assert_eq!(tree.expand(), Expand::Read(at.clone()));
    tree.reading(2, std::slice::from_ref(&at), TreeCancel::new());
    let arrived = tree.arrived(2, &at, Err("access denied".to_owned()));
    assert_eq!(
        arrived,
        Arrived::Failed {
            focused: true,
            name: "2026".to_owned(),
            why: "access denied".to_owned()
        }
    );
    let words = tree.focused_words().unwrap();
    assert_eq!(words, "2026, level 3, cannot be read");
    fits(&words, 29);
    assert_eq!(
        tree.facts(&tree_key(&at)),
        Some(TreeRowFacts {
            level: 3,
            expanded: None
        })
    );
    // Left from it goes to the parent: it is not open.
    assert_eq!(tree.collapse(), Collapse::Moved);
}

#[test]
fn a_link_is_shown_and_never_opened() {
    let mut tree = FolderTree::new(Side::Left);
    let places = tree.open_down_to(&local("/"));
    tree.reading(1, &places, TreeCancel::new());
    let children = vec![TreeChild {
        name: "photos-link".to_owned(),
        link: true,
    }];
    let _ = tree.arrived(1, &places[0], Ok(children));
    assert!(tree.move_focus(Move::Down));
    let words = tree.focused_words().unwrap();
    assert_eq!(words, "photos-link, level 2, link, not followed");
    fits(&words, 40);
    assert!(tree.focused_is_link());
    assert_eq!(tree.expand(), Expand::Link);
}

#[test]
fn typing_narrows_and_escape_clears_it() {
    let (mut tree, _) = opened_at_docs();
    assert_eq!(tree.narrow_by('u'), 1, "music only");
    assert_eq!(tree.focused_words().unwrap(), "music, level 2, collapsed");
    assert_eq!(tree.narrow_by('z'), 0);
    assert_eq!(tree.list().empty_text(), "No folder name holds uz");
    assert_eq!(tree.narrow_back(), 1);
    assert!(tree.narrow_clear());
    assert_eq!(tree.list().len(), 5);
    assert!(!tree.narrow_clear());
}

#[test]
fn a_cancelled_read_is_forgotten_and_its_answer_ignored() {
    let mut tree = FolderTree::new(Side::Left);
    let places = tree.open_down_to(&local("/docs"));
    let cancel = TreeCancel::new();
    tree.reading(1, &places, cancel.clone());
    assert!(tree.is_reading());
    assert!(tree.cancel_reads());
    assert!(cancel.0.is_cancelled());
    assert!(!tree.is_reading());
    assert_eq!(
        tree.arrived(1, &places[0], kids(&["docs"])),
        Arrived::Nothing
    );
}

#[test]
fn two_folders_of_one_name_are_two_rows() {
    let mut tree = FolderTree::new(Side::Left);
    let places = tree.open_down_to(&local("/a"));
    tree.reading(1, &places, TreeCancel::new());
    answer_all(&mut tree, 1, &places, |place| {
        if place.is_root() {
            kids(&["a", "b"])
        } else {
            kids(&["same"])
        }
    });
    // Open b too, which also holds "same".
    assert!(tree.move_focus(Move::End));
    let b = local("/b");
    assert_eq!(tree.expand(), Expand::Read(b.clone()));
    tree.reading(2, std::slice::from_ref(&b), TreeCancel::new());
    let _ = tree.arrived(2, &b, kids(&["same"]));
    let ids: Vec<&str> = tree.list().rows().iter().map(|r| r.id.as_str()).collect();
    assert!(ids.contains(&tree_key(&local("/a/same")).as_str()));
    assert!(ids.contains(&tree_key(&local("/b/same")).as_str()));
}

#[test]
fn an_archive_says_the_tree_is_not_available() {
    let mut tree = FolderTree::new(Side::Left);
    let zip = local("/docs/course.zip").into_archive();
    assert!(tree.open_down_to(&zip).is_empty());
    assert!(tree.list().is_empty());
    assert_eq!(tree.list().empty_text(), TREE_IN_ARCHIVE);
}

#[test]
fn say_status_gives_the_place_among_the_siblings() {
    let (mut tree, _) = opened_at_docs();
    assert!(tree.move_focus(Move::Down));
    let line = tree.status().unwrap();
    assert_eq!(line, "2026, level 3, collapsed, 1 of 2 in docs");
    fits(&line, 40);
    assert!(tree.move_focus(Move::Home));
    assert!(tree.status().unwrap().ends_with(", top of the tree"));
}

/// "name, level, position of siblings, state" of each item.
fn item_lines(items: &[TreeItem]) -> Vec<String> {
    items
        .iter()
        .map(|i| {
            let state = i.state.words().unwrap_or("plain");
            format!(
                "{} {} {}/{} {:?} {state}",
                i.name, i.level, i.position, i.siblings, i.expanded
            )
        })
        .collect()
}

#[test]
fn the_items_say_name_parent_place_and_state_apart() {
    let (mut tree, _) = opened_at_docs();
    let items = tree.items(0..5);
    let top = local("/").to_string();
    assert_eq!(
        item_lines(&items),
        [
            format!("{top} 1 0/1 Some(true) plain"),
            "docs 2 0/2 Some(true) plain".to_owned(),
            "2026 3 0/2 Some(false) plain".to_owned(),
            "notes 3 1/2 Some(false) plain".to_owned(),
            "music 2 1/2 Some(false) plain".to_owned(),
        ]
    );
    assert_eq!(items[0].parent, None);
    assert_eq!(items[1].parent.as_ref(), Some(&items[0].id));
    assert_eq!(items[2].parent.as_ref(), Some(&items[1].id));
    assert_eq!(items[4].parent.as_ref(), Some(&items[0].id));
    assert_eq!(items[1].folders, 2);
    // A range past the end, or empty, is no trouble.
    assert_eq!(tree.items(0..99).len(), 5);
    assert!(tree.items(7..9).is_empty());
    // The ancestors above the range come first, outermost first, with
    // their own index; a sibling above the range does not.
    let items = tree.items(3..4);
    let names: Vec<(usize, &str)> = items.iter().map(|i| (i.index, i.name.as_str())).collect();
    assert_eq!(names, [(0, top.as_str()), (1, "docs"), (3, "notes")]);
    assert_eq!((items[2].position, items[2].siblings), (1, 2));
    // Narrowed rows are no tree.
    assert_eq!(tree.narrow_by('u'), 1);
    assert!(tree.items(0..5).is_empty());
}

#[test]
fn an_item_has_a_word_for_each_state_the_system_has_none_for() {
    let mut tree = FolderTree::new(Side::Left);
    let places = tree.open_down_to(&local("/"));
    tree.reading(1, &places, TreeCancel::new());
    let child = |name: &str, link| TreeChild {
        name: name.to_owned(),
        link,
    };
    let children = vec![
        child("empty", false),
        child("link", true),
        child("private", false),
        child("slow", false),
    ];
    let _ = tree.arrived(1, &places[0], Ok(children));
    for (read, name) in [(2, "empty"), (3, "private"), (4, "slow")] {
        let at = local(&format!("/{name}"));
        assert_eq!(tree.open_row(&tree_key(&at)), Some(at.clone()));
        tree.reading(read, std::slice::from_ref(&at), TreeCancel::new());
    }
    let _ = tree.arrived(2, &local("/empty"), kids(&[]));
    let _ = tree.arrived(3, &local("/private"), Err("access denied".to_owned()));
    let items = tree.items(1..5);
    assert_eq!(
        item_lines(&items)[1..],
        [
            "empty 2 0/4 None no folders inside",
            "link 2 1/4 None link, not followed",
            "private 2 2/4 None cannot be read",
            "slow 2 3/4 Some(true) reading",
        ]
    );
    assert!(items[4].reading);
    assert!(!items[1].reading);
}

#[test]
fn a_row_opens_and_closes_by_its_id_and_the_focus_stays() {
    let (mut tree, _) = opened_at_docs();
    let (at, music) = (local("/docs/2026"), local("/music"));
    let (key, docs) = (tree_key(&at), tree_key(&local("/docs")));
    assert_eq!(tree.open_row(&key), Some(at.clone()));
    assert_eq!(tree.open_row(&key), None, "open already");
    tree.reading(2, std::slice::from_ref(&at), TreeCancel::new());
    let arrived = tree.arrived(2, &at, kids(&["q3"]));
    assert_eq!(arrived, Arrived::Read { focused: false });
    assert_eq!(tree.focused_place(), Some(local("/docs")));
    assert!(tree.close_row(&key));
    assert!(!tree.close_row(&key), "closed already");
    assert_eq!(tree.focused_place(), Some(local("/docs")));
    // A folder the focus is inside takes the focus as it closes.
    assert!(tree.move_focus(Move::Down));
    assert_eq!(tree.focused_place(), Some(at));
    assert!(tree.close_row(&docs));
    assert_eq!(tree.focused_place(), Some(local("/docs")));
    assert_eq!(tree.focused_words().unwrap(), "docs, level 2, collapsed");
    // Nothing for an id the tree does not hold.
    assert_eq!(tree.open_row("nowhere"), None);
    assert!(!tree.close_row("nowhere"));
    assert!(!tree.close_row(&tree_key(&music)));
}

#[test]
fn a_folder_closed_while_it_is_read_can_be_opened_again() {
    let (mut tree, _) = opened_at_docs();
    let at = local("/docs/2026");
    let key = tree_key(&at);
    assert_eq!(tree.open_row(&key), Some(at.clone()));
    let cancel = TreeCancel::new();
    tree.reading(2, std::slice::from_ref(&at), cancel.clone());
    assert!(tree.close_row(&key));
    assert!(cancel.0.is_cancelled());
    assert_eq!(tree.arrived(2, &at, kids(&["q3"])), Arrived::Nothing);
    assert_eq!(tree.open_row(&key), Some(at.clone()));
    tree.reading(3, std::slice::from_ref(&at), TreeCancel::new());
    let _ = tree.arrived(3, &at, kids(&["q3"]));
    assert_eq!(tree.items(2..3).last().map(|i| i.folders), Some(1));
}

#[test]
fn a_read_asked_for_by_a_row_is_known_once() {
    let (mut tree, _) = opened_at_docs();
    let at = local("/docs/2026");
    tree.reading(2, std::slice::from_ref(&at), TreeCancel::new());
    tree.say_if_it_fails(2);
    assert!(!tree.take_asked(1));
    assert!(tree.take_asked(2));
    assert!(!tree.take_asked(2));
}
