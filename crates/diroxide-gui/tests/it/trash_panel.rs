//! The trash as a list in a panel, in the window (alpha 7, lane LP1): the
//! panel's list box is named "Left panel, Trash", says its columns as its
//! description and can hold several selected options; its rows are options
//! with their places in the set; a click moves the focus and a double
//! click is Enter; and the list is another list than the folder's, both
//! ways. Over the engine's fake folders and their fake trash: no disk and
//! no trash of the computer's.

#![allow(clippy::unwrap_used)]

use diroxide_core::Side;
use diroxide_gui::model;
use diroxide_ops::fake::FakeProvider;
use masonry::accesskit::Role;

use crate::rig::{Rig, made_up, name_of, over_fake};

/// A window on `work`, with b.txt and a.txt moved to the fake trash by
/// the app's own command, b.txt first.
fn window() -> (Rig, FakeProvider) {
    let fake = FakeProvider::new();
    for name in ["a.txt", "b.txt", "keep.txt"] {
        fake.add_file(&made_up(&format!("/set/trash/work/{name}")), b"words");
    }
    fake.add_folder(&made_up("/set/trash/there"));
    let mut rig = over_fake(
        &fake,
        &made_up("/set/trash/work"),
        &made_up("/set/trash/there"),
        |_| {},
    )
    .unwrap();
    for name in ["b.txt", "a.txt"] {
        assert!(rig.f.app_mut().focus_name(Side::Left, name));
        rig.refresh();
        rig.run("file.trash");
        if rig.f.app().dialog().is_some() {
            rig.press("y");
        }
        rig.settle();
    }
    rig.settle_until(|rig| rig.f.app().panel(Side::Left).list().len() == 1);
    assert_eq!(fake.trashed(), 2);
    (rig, fake)
}

/// The left list box's name, description and set size, and whether it
/// holds several selected options.
fn list_box(rig: &Rig) -> (String, String, usize, bool) {
    let list = rig.h.access_node(rig.panel_id(Side::Left)).unwrap();
    assert_eq!(list.role(), Role::ListBox);
    (
        name_of(&list),
        list.data().description().unwrap_or_default().to_owned(),
        list.size_of_set().unwrap(),
        list.is_multiselectable(),
    )
}

#[test]
fn the_trash_is_the_panels_list_box_with_its_name_columns_and_places() {
    let (mut rig, fake) = window();
    let folder = model::generation(rig.f.app(), Side::Left);
    rig.run("trash.browse-here");
    rig.settle_until(|rig| rig.f.app().panel(Side::Left).shows_list());
    assert!(rig.dialog_name().is_none(), "in the panel, not a dialog");
    let (name, description, size, several) = list_box(&rig);
    assert_eq!(name, "Left panel, Trash");
    assert_eq!(description, "Columns: Name, Deleted, From");
    assert_eq!(size, 2);
    assert!(several);
    assert_ne!(
        model::generation(rig.f.app(), Side::Left),
        folder,
        "another list than the folder's"
    );
    assert!(diroxide_gui::window_title(rig.f.app(), "diroxide").starts_with("Trash"));
    assert!(model::panel_header(rig.f.app(), Side::Left).starts_with("Trash, left panel"));
    // The rows: the name first, the places apart, the focus on the first.
    let (role, first) = rig.focus_node();
    assert_eq!(role, Role::ListBoxOption);
    assert!(first.contains(".txt, deleted "), "{first}");
    let list = rig.h.access_node(rig.panel_id(Side::Left)).unwrap();
    let places: Vec<_> = list
        .children()
        .filter(|o| o.role() == Role::ListBoxOption)
        .map(|o| o.position_in_set())
        .collect();
    assert_eq!(places, [Some(0), Some(1)]);
    // From the other panel its header counts items, not rows.
    rig.press("tab");
    assert_eq!(
        model::inactive_title(rig.f.app(), Side::Left),
        "Trash, left panel, 2 items"
    );
    rig.press("tab");
    // Backspace leaves it: the folder's list again, as it was.
    rig.press("backspace");
    assert_eq!(model::generation(rig.f.app(), Side::Left), folder);
    assert_eq!(list_box(&rig).0, "Left panel, work");
    rig.assert_inside(&fake);
}

#[test]
fn a_click_moves_the_focus_and_a_double_click_offers_the_actions() {
    let (mut rig, fake) = window();
    rig.run("trash.browse-here");
    rig.settle_until(|rig| rig.f.app().panel(Side::Left).shows_list());
    let second = rig.f.app().panel(Side::Left).shown_list().rows()[1]
        .label
        .clone();
    rig.click(Role::ListBoxOption, &second, 1);
    let (_, focused) = rig.focus_node();
    assert!(focused.starts_with(&second), "{focused}");
    assert!(rig.dialog_name().is_none());
    rig.click(Role::ListBoxOption, &second, 2);
    let (_, action) = rig.focus_node();
    assert!(action.starts_with("Restore 1 item"), "{action}");
    // Escape goes back to the row in the panel.
    rig.press("escape");
    let (_, focused) = rig.focus_node();
    assert!(focused.starts_with(&second), "{focused}");
    // The delete key asks, starting on No, and No changes nothing.
    rig.press("delete");
    assert!(rig.f.app().dialog().is_some());
    rig.press("n");
    assert_eq!(fake.trashed(), 2);
    assert!(rig.f.app().panel(Side::Left).shows_list());
}
