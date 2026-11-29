//! The commands reserved for the app lanes by each alpha's contract step,
//! and the one line their stubs say until a lane fills them.
//!
//! Alpha 5's (lane P5): each lane's dispatch (`renaming.rs`, `syncing.rs`,
//! `duplicates.rs`, `collections.rs`) routes its ids to functions in its
//! own files; every lane has filled its arms, and a test that is on holds
//! that none says the line again.
//!
//! Alpha 6's (lane P6): the dispatches of `app/tasks.rs` and
//! `app/scripts.rs` (KA), `app/tree.rs` (TA), `app/extended.rs` (XA),
//! `app/tags.rs` (GA) and two functions of `app/duplicates.rs` (FA) route
//! their ids to functions that start as [`App::not_built`], which says
//! "Not built yet: NAME." with the command's catalog name. The test that
//! none of them still says it is ignored until the close of the wave
//! (commit 108), when the orchestrator turns it on.

use diroxide_core::{CommandId, Message};

use super::{App, Effect};
use crate::commands::{self, ids};

/// The start of the line a reserved command says until its lane fills it.
pub(super) const NOT_BUILT: &str = "Not built yet: ";

/// Every reserved command, with the lane that fills it: the tests walk it.
#[cfg_attr(not(test), allow(dead_code, reason = "read by the tests"))]
pub(super) const RESERVED: [(CommandId, &str); 24] = [
    (ids::BATCH_RENAME, "RA"),
    (ids::RENAME_ONE_BY_ONE, "RA"),
    (ids::RENAME_IN_EDITOR, "RA"),
    (ids::RENAME_MAKE_UNIQUE, "RA"),
    (ids::RENAME_SKIP_PROBLEMS, "RA"),
    (ids::RENAME_NEXT_PROBLEM, "RA"),
    (ids::RENAME_PREVIOUS_PROBLEM, "RA"),
    (ids::RENAME_SAY_BOTH, "RA"),
    (ids::RENAME_NEXT_PASS, "RA"),
    (ids::RENAME_PRESETS, "RA"),
    (ids::COMPARE_FOLDERS, "SA"),
    (ids::SYNCHRONIZE, "SA"),
    (ids::SYNC_TOWARD_HERE, "SA"),
    (ids::SYNC_TOWARD_THERE, "SA"),
    (ids::COMPARE_AGAIN, "SA"),
    (ids::FIND_DUPLICATES, "DA"),
    (ids::DUPS_KEEP, "DA"),
    (ids::FLAT_VIEW, "LA"),
    (ids::COLLECTIONS, "LA"),
    (ids::RECENT_FILES, "LA"),
    (ids::SAVE_AS_COLLECTION, "LA"),
    (ids::COLLECT, "LA"),
    (ids::COLLECTION_REMOVE_MISSING, "LA"),
    (ids::RECENT_CLEAR, "LA"),
];

/// Alpha 6's reserved commands with no default key, with the lane that
/// fills each (lane P6): a second list, so turning its not-built test off
/// keeps alpha 5's guard on (should-fix finding 5).
#[cfg_attr(not(test), allow(dead_code, reason = "read by the tests"))]
pub(super) const RESERVED_ALPHA6: [(CommandId, &str); 18] = [
    (ids::TASKS_LIST, "KA"),
    (ids::TASKS_SAVE, "KA"),
    (ids::TASKS_NEW, "KA"),
    (ids::TASKS_EDIT, "KA"),
    (ids::TASKS_RUN, "KA"),
    (ids::TASKS_DRY_RUN, "KA"),
    (ids::TASKS_RUNS, "KA"),
    (ids::TASKS_SCHEDULE, "KA"),
    (ids::SCRIPT_SAVE, "KA"),
    (ids::TREE_FOCUS, "TA"),
    (ids::FILE_EXTENDED, "XA"),
    (ids::EXTENDED_ADD, "XA"),
    (ids::EXTENDED_EDIT, "XA"),
    (ids::EXTENDED_REMOVE, "XA"),
    (ids::EDIT_TAGS, "GA"),
    (ids::LABELS_AS_TEXT, "GA"),
    (ids::DUPS_LINK, "FA"),
    (ids::DUPS_DELETE_FOR_GOOD, "FA"),
];

/// Alpha 6's reserved commands that have a default key, all lane TA's:
/// view.tree and the tree's own layer. Kept out of [`RESERVED_ALPHA6`],
/// whose test holds that a reserved command has no key (ruling R4).
#[cfg_attr(not(test), allow(dead_code, reason = "read by the tests"))]
pub(super) const RESERVED_KEYED: [(CommandId, &str); 6] = [
    (ids::VIEW_TREE, "TA"),
    (ids::TREE_EXPAND, "TA"),
    (ids::TREE_COLLAPSE, "TA"),
    (ids::TREE_SHOW_IN_PANEL, "TA"),
    (ids::TREE_COPY_INTO, "TA"),
    (ids::TREE_MOVE_INTO, "TA"),
];

impl App {
    /// What a reserved command says until its lane fills it: "Not built
    /// yet: Edit tags." with the command's catalog name.
    pub(super) fn not_built(&mut self, id: &CommandId) -> Vec<Effect> {
        let name = commands::name_of(id);
        vec![self.say(Message::info(format!("{NOT_BUILT}{name}.")))]
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use diroxide_core::{Command, FixedClock, Place, Timestamp, UtcOffset};
    use diroxide_ops::FakeProvider;
    use diroxide_vfs::Registry;

    use super::*;
    use crate::app::{App, AppOptions, Effect};
    use crate::commands;
    use crate::runtime::Runtime;

    /// A made-up crate folder on the fake provider, so no test here lists
    /// a real folder: the tree commands walk up from it to the volume.
    fn here() -> Place {
        let path = "/set/reserved/crate";
        if cfg!(windows) {
            Place::parse(&format!("D:{}", path.replace('/', "\\"))).unwrap()
        } else {
            Place::parse(path).unwrap()
        }
    }

    /// The fake's files: `Cargo.toml`, `README.md` and `src` with two
    /// files, so the flat view, the compare and the duplicates lists have
    /// something to list.
    fn folders() -> FakeProvider {
        let fake = FakeProvider::new();
        let file = |name: &str, bytes: &[u8]| fake.add_file(&here().join(name).unwrap(), bytes);
        file("Cargo.toml", b"[package]\nname = \"fake\"\n");
        file("README.md", b"same\n");
        let src = here().join("src").unwrap();
        fake.add_file(&src.join("lib.rs").unwrap(), b"//! lib\n");
        fake.add_file(&src.join("copy.md").unwrap(), b"same\n");
        fake
    }

    fn started() -> (App, Runtime) {
        let fake = folders();
        let mut registry = Registry::new();
        registry.set_local(Arc::new(fake.clone()));
        let mut options = AppOptions::new(here(), here().join("src").unwrap());
        options.clock = Arc::new(FixedClock::new(
            Timestamp::from_civil(2026, 11, 12, 10, 0, 0, UtcOffset::UTC).unwrap(),
            UtcOffset::UTC,
        ));
        options.settings.dialog_settle_ms = 0;
        let mut app = App::new(options);
        let mut runtime =
            Runtime::new(Arc::new(registry)).with_trash_bin(Arc::new(fake.trash_list()));
        let start = app.start();
        runtime.run_until_idle(&mut app, start);
        (app, runtime)
    }

    /// What a command says from the panels, every dialog closed first.
    fn said(app: &mut App, runtime: &mut Runtime, id: &CommandId) -> Vec<String> {
        while !app.dialogs.is_empty() {
            let effects = app.dialog_escape();
            runtime.run_until_idle(app, effects);
        }
        let effects = app.dispatch(&Command::new(id.clone()));
        runtime
            .run_until_idle(app, effects)
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Announce(message) => Some(message.text),
                _ => None,
            })
            .collect()
    }

    fn announced(effects: Vec<Effect>) -> Vec<String> {
        effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Announce(message) => Some(message.text),
                _ => None,
            })
            .collect()
    }

    /// The general results lister: any list opens in it, says it replaces
    /// a search's results once a session, shows the list's own words after
    /// a name and "missing" for a gone item, and in a collection the trash
    /// key goes to lane LA's removal, never to the trash.
    #[test]
    fn the_general_lister_opens_any_list_in_the_results_lister() {
        use diroxide_core::{Entry, EntryKind, Key, Side};
        use diroxide_search::SearchHit;

        use crate::app::searching::{ListKind, ListOpen, REPLACES_RESULTS};

        let (mut app, mut runtime) = started();
        let file = here().join("Cargo.toml").unwrap();
        let gone = here().join("gone.txt").unwrap();
        let open = |kind: ListKind, start: &str| ListOpen {
            kind,
            side: Side::Left,
            title: "Trip photos, collection".to_owned(),
            root: Some(here()),
            hits: vec![SearchHit::new(
                file.clone(),
                Entry::new("Cargo.toml", EntryKind::File),
            )],
            gone: vec![gone.clone()],
            notes: vec![(file.clone(), "oldest".to_owned())],
            start: start.to_owned(),
            streaming: false,
        };
        let (effects, _) = app.open_list(open(ListKind::Search, "2 found"));
        assert_eq!(
            announced(runtime.run_until_idle(&mut app, effects)),
            ["2 found"]
        );
        let effects = app.dialog_escape();
        runtime.run_until_idle(&mut app, effects);

        let start = "Trip photos, collection, 2 items";
        assert_eq!(start.chars().count(), 32);
        let kind = ListKind::Collection("Trip photos".to_owned());
        let (effects, _) = app.open_list(open(kind.clone(), start));
        let said = announced(runtime.run_until_idle(&mut app, effects));
        assert_eq!(said, [start, REPLACES_RESULTS]);
        assert_eq!(REPLACES_RESULTS.chars().count(), 28);
        assert_eq!(app.list_kind(), Some(&kind));
        assert_eq!(app.list_owner().map(|(side, _)| side), Some(Side::Left));
        let rows = match app.dialogs.last() {
            Some((_, crate::dialog::Dialog::Choose { list, .. })) => list.rows().to_vec(),
            _ => panic!("the results lister is not open"),
        };
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].details.first().map(String::as_str), Some("oldest"));
        assert_eq!(rows[1].details.first().map(String::as_str), Some("missing"));
        // The trash key in a collection: lane LA's removal, not the trash.
        let effects = app.handle(crate::app::AppEvent::Key(Key::parse("delete").unwrap()));
        let said = announced(runtime.run_until_idle(&mut app, effects));
        assert_eq!(said, ["Lists need a state folder, and this run has none."]);
        let effects = app.dialog_escape();
        runtime.run_until_idle(&mut app, effects);

        // Said once a session only.
        let (effects, _) = app.open_list(open(ListKind::Search, "2 found"));
        runtime.run_until_idle(&mut app, effects);
        let effects = app.dialog_escape();
        runtime.run_until_idle(&mut app, effects);
        let (effects, _) = app.open_list(open(ListKind::Flat, "Flat view on, 2 files"));
        let said = announced(runtime.run_until_idle(&mut app, effects));
        assert_eq!(said, ["Flat view on, 2 files"]);
        let effects = app.list_remove_places(std::slice::from_ref(&file));
        runtime.run_until_idle(&mut app, effects);
        assert!(ListKind::Collection(String::new()).trash_removes_item());
        assert!(!ListKind::Flat.trash_removes_item());
        assert_eq!(kind.words(), "the collection Trip photos");
    }

    #[test]
    fn every_reserved_command_is_in_the_catalog_and_answers() {
        let (mut app, mut runtime) = started();
        for (id, lane) in &RESERVED {
            let info = commands::info(id).unwrap_or_else(|| panic!("{id} ({lane}) not in CATALOG"));
            assert!(
                info.terminal.is_empty() && info.gui.is_empty(),
                "{id} has a key"
            );
            let said = said(&mut app, &mut runtime, id);
            assert!(!said.is_empty(), "{id} ({lane}) said nothing");
            for line in &said {
                if line.starts_with(NOT_BUILT) {
                    // "Not built yet: Copy toward other panel." is the
                    // longest, 39 cells.
                    assert_eq!(*line, format!("{NOT_BUILT}{}.", info.name));
                    assert!(line.chars().count() <= 40, "{line}: over 40 cells");
                }
            }
        }
    }

    /// On since the four app lanes of alpha 5 merged: every lane has
    /// filled its arms.
    #[test]
    fn no_reserved_command_is_left_unbuilt() {
        let (mut app, mut runtime) = started();
        let left: Vec<String> = RESERVED
            .iter()
            .filter(|(id, _)| {
                said(&mut app, &mut runtime, id)
                    .iter()
                    .any(|line| line.starts_with(NOT_BUILT))
            })
            .map(|(id, lane)| format!("{id} ({lane})"))
            .collect();
        assert!(left.is_empty(), "not built yet: {left:?}");
    }

    /// Alpha 6's reserved commands (lane P6): each keyless one is in the
    /// catalog with no key, each keyed one with its key, every one
    /// answers, and a stub's line names the command within 40 cells:
    /// every name is 24 cells or fewer (should-fix finding 4).
    #[test]
    fn every_alpha_6_reserved_command_is_in_the_catalog_and_answers() {
        let (mut app, mut runtime) = started();
        let (keyless, keyed) = (RESERVED_ALPHA6, RESERVED_KEYED);
        let walked = keyless.iter().map(|entry| (entry, false));
        let walked = walked.chain(keyed.iter().map(|entry| (entry, true)));
        let mut longest = 0;
        for ((id, lane), has_key) in walked {
            let info = commands::info(id).unwrap_or_else(|| panic!("{id} ({lane}) not in CATALOG"));
            assert_eq!(
                !(info.terminal.is_empty() && info.gui.is_empty()),
                has_key,
                "{id}: a key where none was meant, or none where one was"
            );
            assert!(info.name.chars().count() <= 24, "{}", info.name);
            let said = said(&mut app, &mut runtime, id);
            assert!(!said.is_empty(), "{id} ({lane}) said nothing");
            for line in &said {
                if line.starts_with(NOT_BUILT) {
                    assert_eq!(*line, format!("{NOT_BUILT}{}.", info.name));
                    assert!(line.chars().count() <= 40, "{line}: over 40 cells");
                    longest = longest.max(line.chars().count());
                }
            }
        }
        // "Not built yet: Delete copies for good." is the longest, 38.
        assert!(longest <= 40);
    }

    /// Ignored until the close of alpha 6's wave (commit 108): every lane
    /// has filled its arms.
    #[test]
    #[ignore = "alpha 6's lanes fill the arms; turned on at the wave's close"]
    fn no_alpha_6_reserved_command_is_left_unbuilt() {
        let (mut app, mut runtime) = started();
        let (keyless, keyed) = (RESERVED_ALPHA6, RESERVED_KEYED);
        let left: Vec<String> = keyless
            .iter()
            .chain(keyed.iter())
            .filter(|(id, _)| {
                said(&mut app, &mut runtime, id)
                    .iter()
                    .any(|line| line.starts_with(NOT_BUILT))
            })
            .map(|(id, lane)| format!("{id} ({lane})"))
            .collect();
        assert!(left.is_empty(), "not built yet: {left:?}");
    }
}
