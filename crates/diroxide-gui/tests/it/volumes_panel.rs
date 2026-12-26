//! The volumes as a list in a panel, in the window (alpha 7, lane LP2): the
//! panel's list box is named "Left panel, Volumes", says the parts of its
//! rows in the order they are said, and does not claim that several rows
//! can be selected, since none is marked. The volumes are folders of the
//! test's own; the computer's drives are never listed.

#![allow(clippy::unwrap_used)]

use diroxide_core::Side;
use diroxide_gui::model;
use diroxide_ops::fake::FakeProvider;
use masonry::accesskit::Role;

use crate::rig::{Rig, made_up, name_of, over_fake_volumes};

/// The left list box's name, description and set size, and whether it
/// says that several options can be selected.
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
fn the_volumes_are_the_panels_list_box_and_no_row_can_be_selected() {
    let fake = FakeProvider::new();
    fake.add_file(&made_up("/set/vol/work/keep.txt"), b"words");
    fake.add_folder(&made_up("/set/vol/stick"));
    fake.add_folder(&made_up("/set/vol/shelf"));
    let work = made_up("/set/vol/work");
    let volumes = ["/set/vol/stick", "/set/vol/shelf"].map(made_up);
    let mut rig = over_fake_volumes(&fake, &work, &work, volumes.to_vec()).unwrap();
    assert!(list_box(&rig).3, "a folder's rows are marked");
    rig.run("volumes.browse-here");
    rig.settle_until(|rig| rig.f.app().panel(Side::Left).shows_list());
    assert!(rig.dialog_name().is_none(), "in the panel, not a dialog");
    let (name, description, size, several) = list_box(&rig);
    assert_eq!(name, "Left panel, Volumes");
    assert_eq!(description, "Columns: State, Name, Kind, Free");
    assert_eq!(size, 2);
    assert!(!several, "no row here can be selected");
    assert!(model::panel_header(rig.f.app(), Side::Left).starts_with("Volumes, left panel"));
    let (role, first) = rig.focus_node();
    assert_eq!(role, Role::ListBoxOption);
    assert!(first.starts_with("Mounted: shelf, "), "{first}");
    rig.press("backspace");
    assert_eq!(list_box(&rig).0, "Left panel, work");
    assert!(list_box(&rig).3);
    rig.assert_inside(&fake);
}
