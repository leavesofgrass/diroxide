//! A built-in list and the plugins (alpha 7, lane LP1): no plugin hears of
//! it. A plugin's command and key are refused in words while the active
//! panel shows one, before anything is told to the plugin; `panel/get`
//! says no list and no cursor or marks of the folder beneath; and a
//! plugin's own list and the trash take each other's place, the plugin
//! told that its list closed. The trash is the test's own bin.

use std::path::Path;
use std::sync::Arc;

use diroxide_app::commands::ids;
use diroxide_core::{Command, Side};
use serde_json::json;

use crate::plugins::{Act, MANIFEST, TestLauncher, World, enable, id, session, world};
use crate::support::{Session, quiet_local};
use crate::trash::TestBin;

const FOLDER: &str = "This panel shows a list. Open a folder first.";

/// The plugin's session, its trash a test bin holding notes.txt.
fn start(acts: &[(&str, Act)]) -> (World, Session) {
    let w = world(MANIFEST);
    enable(&w.paths);
    let mut s = session(&w, TestLauncher::with(acts));
    let folder: &Path = w.paths.config_dir.parent().unwrap();
    let bin = TestBin::new(&folder.join("bin"));
    bin.trash(&w.work.join("notes.txt"), 16);
    let runtime = std::mem::replace(&mut s.runtime, quiet_local());
    s.runtime = runtime.with_trash_bin(bin as Arc<dyn diroxide_vfs::TrashBin>);
    (w, s)
}

fn changes() -> Act {
    Act::Call(
        "lister/open",
        json!({"lister": "changes", "title": "Changed files", "rows": [
            {"name": "b.txt", "kind": "item", "extra": {"id": "b.txt", "state": "Modified", "lines": "12"}}
        ]}),
    )
}

fn shows_trash(s: &Session, side: Side) -> bool {
    s.app.panel(side).built_in_list().is_some()
}

#[test]
fn a_plugins_command_and_key_are_refused_over_the_trash() {
    let (_w, mut s) = start(&[("count", Act::Rows), ("ask", Act::Rows)]);
    s.command(ids::TRASH_BROWSE_HERE);
    assert!(shows_trash(&s, Side::Left));
    for name in ["line-counter.count", "line-counter.ask"] {
        assert_eq!(s.run_command(Command::new(id(name))), [FOLDER], "{name}");
    }
    assert_eq!(s.key("ctrl+alt+l"), [FOLDER]);
    // Managing the plugins is no plugin's command.
    s.command(ids::PLUGINS);
    assert!(s.dialog().is_some());
    s.key("escape");
    assert!(shows_trash(&s, Side::Left));
}

#[test]
fn panel_get_says_no_list_and_nothing_of_the_folder_beneath() {
    let (_w, mut s) = start(&[("ask", Act::Call("panel/get", json!({"panel": "left"})))]);
    s.focus("report.pdf");
    s.command(ids::SELECT_TOGGLE);
    s.command(ids::TRASH_BROWSE_HERE);
    s.command(ids::SWITCH_PANEL);
    let said = s.run_command(Command::new(id("line-counter.ask")));
    let answer = said.iter().find(|l| l.starts_with("Host said")).unwrap();
    assert!(answer.contains("work"), "the folder is said: {answer}");
    for hidden in ["trash", "Trash", "notes.txt", "report.pdf", "lister"] {
        assert!(!answer.contains(hidden), "{hidden}: {answer}");
    }
}

#[test]
fn the_trash_takes_a_plugin_lists_place_and_the_other_way_round() {
    let (_w, mut s) = start(&[("show", changes())]);
    s.run_command(Command::new(id("line-counter.show")));
    assert!(s.app.active_panel().plugin_list().is_some());
    let said = s.command(ids::TRASH_BROWSE_HERE);
    assert_eq!(
        said,
        ["Reading the trash", "Trash, 1 item, left panel"],
        "one landing line"
    );
    assert!(shows_trash(&s, Side::Left));
    assert!(s.app.active_panel().plugin_list().is_none());
    // The folder shows after one leaving, never the old list.
    let said = s.key("backspace");
    assert_eq!(said[0], "Trash list closed");
    assert!(!s.app.active_panel().shows_list());
    // From the other panel, a plugin's list for this one replaces it.
    s.command(ids::TRASH_BROWSE_HERE);
    s.command(ids::SWITCH_PANEL);
    let said = s.run_command(Command::new(id("line-counter.show")));
    assert!(
        said.contains(&"Changed files, 1 row, right panel (Line counter)".to_owned()),
        "{said:?}"
    );
    assert!(shows_trash(&s, Side::Left), "each panel its own list");
}

#[test]
fn a_plugins_list_opened_over_the_trash_replaces_it() {
    let mut open = changes();
    if let Act::Call(_, params) = &mut open {
        params["panel"] = json!("other");
    }
    let (_w, mut s) = start(&[("show", open)]);
    s.command(ids::TRASH_BROWSE_HERE);
    s.command(ids::SWITCH_PANEL);
    s.run_command(Command::new(id("line-counter.show")));
    assert!(!shows_trash(&s, Side::Left));
    assert!(s.app.panel(Side::Left).plugin_list().is_some());
    assert_eq!(s.app.active_side(), Side::Left);
}
