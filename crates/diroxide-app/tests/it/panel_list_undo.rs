//! Undo over a list in a panel (alpha 7, lane RP6): refused in one line
//! over the trash, the volumes and a plugin's list, as over the search
//! results, by its key, the palette and the menu, since it could change
//! the folder beneath, which the owner cannot see. It runs again once the
//! list is left, and from the other panel. The trash is the test's own
//! bin, there is no volume, and each job stays in the test's folder.

use std::fs;
use std::sync::Arc;

use diroxide_app::commands::ids;
use diroxide_core::format::within_cells;
use diroxide_core::{Command, Side};
use serde_json::json;

use crate::plugins::{Act, MANIFEST, TestLauncher, World, enable, id, world};
use crate::results_commands::{through_menu, through_palette};
use crate::support::{
    Session, Setup, TestTrash, place, quiet_local, registry_with_trash, settings,
};
use crate::trash::TestBin;

const LINE: &str = "Undo is not run over a list. Leave it first.";

pub type Open = fn(&mut Session);

/// Each list, and how it opens in the active panel.
pub const LISTS: [(&str, Open); 3] = [
    ("the trash", |s| {
        s.command(ids::TRASH_BROWSE_HERE);
    }),
    ("the volumes", |s| {
        s.command(ids::VOLUMES_BROWSE_HERE);
    }),
    ("a plugin's list", |s| {
        s.run_command(Command::new(id("line-counter.show")));
    }),
];

/// notes.txt gone to the test's own trash, for Undo to bring back.
pub fn start() -> (World, Arc<TestTrash>, Session) {
    let w = world(MANIFEST);
    enable(&w.paths);
    let rows = json!({"lister": "changes", "title": "Changed files", "rows": [
        {"name": "b.txt", "kind": "item", "extra": {"id": "b.txt", "state": "Modified", "lines": "12"}}
    ]});
    let acts = [("show", Act::Call("lister/open", rows))];
    let root = w.paths.config_dir.parent().unwrap().to_owned();
    let out = root.join("out");
    fs::create_dir_all(&out).unwrap();
    let (registry, trash) = registry_with_trash(&root.join("held"));
    let mut settings = settings();
    settings.confirm.trash = false;
    settings.quick_view.wait_ms = 0;
    let setup = Setup {
        settings,
        paths: Some(w.paths.clone()),
        plugin_launcher: Some(TestLauncher::with(&acts)),
        ..Setup::default()
    };
    let mut s = Session::open(place(&w.work), place(&out), registry, setup);
    let bin = TestBin::new(&root.join("bin"));
    let runtime = std::mem::replace(&mut s.runtime, quiet_local());
    s.runtime = runtime
        .with_trash_bin(bin as Arc<dyn diroxide_vfs::TrashBin>)
        .with_local_volumes(Vec::new());
    s.focus("notes.txt");
    s.key("delete");
    assert_eq!(trash.count(), 1);
    (w, trash, s)
}

fn undo(s: &mut Session) {
    s.command(ids::UNDO);
    if s.dialog().is_some() {
        s.key("y");
    }
}

#[test]
fn undo_is_refused_over_every_list_and_runs_once_it_is_left() {
    assert!(within_cells(LINE, "Undo is not run over a list."));
    for (what, open) in LISTS {
        let (w, trash, mut s) = start();
        open(&mut s);
        assert!(s.app.panel(Side::Left).shows_list(), "{what}");
        assert_eq!(s.key("ctrl+z"), [LINE], "{what}, the key");
        let said = through_palette(&mut s, &ids::UNDO);
        assert_eq!(said, [LINE], "{what}, the palette");
        let said = through_menu(&mut s, ids::MENU_EDIT, &ids::UNDO);
        assert_eq!(said, [LINE], "{what}, the menu");
        assert_eq!(s.dialog(), None, "{what}");
        assert!(s.app.panel(Side::Left).shows_list(), "{what} stays");
        assert_eq!(trash.count(), 1, "{what}: nothing came back");
        s.key("backspace");
        assert!(!s.app.panel(Side::Left).shows_list(), "{what}");
        undo(&mut s);
        assert_eq!(trash.count(), 0, "{what}");
        assert!(w.work.join("notes.txt").exists(), "{what}");
    }
}

/// The folder tree has the focus and the panel beside it the list: its
/// Undo is the panel's, and is refused too.
#[test]
fn undo_from_the_folder_tree_is_refused_over_the_list_too() {
    for (what, open) in LISTS {
        let (_w, trash, mut s) = start();
        s.command(ids::VIEW_TREE);
        if s.app.in_tree() {
            s.key("escape");
        }
        open(&mut s);
        s.key("tab");
        assert!(s.app.in_tree(), "{what}");
        assert!(s.app.active_panel().shows_list(), "{what}");
        assert_eq!(s.command(ids::UNDO), [LINE], "{what}");
        assert_eq!(through_palette(&mut s, &ids::UNDO), [LINE], "{what}");
        s.key("ctrl+z");
        assert_eq!(s.dialog(), None, "{what}");
        assert_eq!(trash.count(), 1, "{what}");
    }
}

/// A list over the other panel refuses nothing here: this panel's folder
/// is in plain sight.
#[test]
fn undo_runs_when_the_list_is_over_the_other_panel() {
    for (what, open) in LISTS {
        let (w, trash, mut s) = start();
        s.key("tab");
        open(&mut s);
        assert!(s.app.panel(Side::Right).shows_list(), "{what}");
        s.key("tab");
        undo(&mut s);
        assert_eq!(trash.count(), 0, "{what}");
        assert!(w.work.join("notes.txt").exists(), "{what}");
        assert!(s.app.panel(Side::Right).shows_list(), "{what} stays");
    }
}
