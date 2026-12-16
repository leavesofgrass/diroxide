//! Compare folders and synchronize in the app, over the fake provider
//! serving the local places, so nothing a test does reaches the owner's
//! files or the real trash: the criteria, the compare as a job, the
//! result's count line and rows, a Different row's file compare, the
//! modes, the plan rows in the short form, a row's changes, the question
//! that starts on No, the run as one job, and the options check. Every
//! quoted line is checked against the 40 cells.

use std::sync::Arc;

use diroxide_core::format::within_cells;
use diroxide_core::{Command, CommandId, Effect, FixedClock, Place, Timestamp, UtcOffset};
use diroxide_ops::FakeProvider;
use diroxide_vfs::Registry;

use super::*;
use crate::app::{AppEvent, AppOptions};
use crate::runtime::Runtime;

fn local(path: &str) -> Place {
    if cfg!(windows) {
        Place::parse(&format!("D:{}", path.replace('/', "\\"))).unwrap()
    } else {
        Place::parse(path).unwrap()
    }
}

fn time(seconds: i64) -> Timestamp {
    Timestamp::from_unix(1_700_000_000 + seconds, 0)
}

fn file(fake: &FakeProvider, path: &str, data: &[u8], seconds: i64) {
    fake.add_file(&local(path), data);
    fake.set_modified(&local(path), time(seconds));
}

/// Here, photos: plan.md (only here), notes.txt (newer here), same.txt.
/// There, backup: notes.txt, same.txt, old.txt (only there).
fn folders() -> FakeProvider {
    let fake = FakeProvider::new();
    fake.add_folder(&local("/photos"));
    fake.add_folder(&local("/backup"));
    file(&fake, "/photos/plan.md", b"plan", 0);
    file(&fake, "/photos/notes.txt", b"new notes", 100);
    file(&fake, "/backup/notes.txt", b"old notes", 0);
    file(&fake, "/photos/same.txt", b"same", 0);
    file(&fake, "/backup/same.txt", b"same", 0);
    file(&fake, "/backup/old.txt", b"old", 0);
    fake
}

fn started(fake: &FakeProvider) -> (App, Runtime) {
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    let mut options = AppOptions::new(local("/photos"), local("/backup"));
    options.clock = Arc::new(FixedClock::new(
        Timestamp::from_civil(2026, 11, 12, 16, 0, 0, UtcOffset::UTC).unwrap(),
        UtcOffset::UTC,
    ));
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    let mut runtime =
        crate::test_doors::runtime(Arc::new(registry)).with_trash_bin(Arc::new(fake.trash_list()));
    let start = app.start();
    runtime.run_until_idle(&mut app, start);
    (app, runtime)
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

/// Focuses the top list's row with this id and presses Enter.
fn enter(app: &mut App, runtime: &mut Runtime, row: &str) -> Vec<String> {
    match app.dialogs.last_mut() {
        Some((_, Dialog::Choose { list, .. })) => {
            assert!(list.focus_id(row), "no row {row} in {:?}", labels(app));
        }
        _ => panic!("no list on top"),
    }
    run(app, runtime, ids::ACCEPT)
}

fn labels(app: &App) -> Vec<String> {
    match app.dialogs.last() {
        Some((_, Dialog::Choose { list, .. })) => {
            list.rows().iter().map(|row| row.label.clone()).collect()
        }
        _ => Vec::new(),
    }
}

fn top(app: &App) -> Option<&'static str> {
    app.top_sync().map(|wants| wants.purpose())
}

/// The id of the top list's row whose label starts with `start`.
fn row_starting(app: &App, start: &str) -> String {
    match app.dialogs.last() {
        Some((_, Dialog::Choose { list, .. })) => list
            .rows()
            .iter()
            .find(|row| row.label.starts_with(start))
            .map(|row| row.id.clone())
            .unwrap_or_else(|| panic!("no row starting {start} in {:?}", labels(app))),
        _ => panic!("no list on top"),
    }
}

/// The line has its meaning in its first 40 cells and `cells` in all.
fn cells(line: &str, meaning: &str, cells: usize) {
    assert!(within_cells(line, meaning), "{line}");
    assert_eq!(line.chars().count(), cells, "{line}");
}

/// Compares the panels by size and time; the result list is on top.
fn compared(app: &mut App, runtime: &mut Runtime) -> Vec<String> {
    let opened = run(app, runtime, ids::COMPARE_FOLDERS);
    assert_eq!(
        opened,
        ["Compare folders: By size and time, within 2 seconds, chosen, 1 of 6"]
    );
    assert_eq!(top(app), Some("SyncCriteria"));
    enter(app, runtime, BY_TIME)
}

#[test]
fn compare_folders_says_the_count_line_and_lists_the_differences_status_first() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    let said = compared(&mut app, &mut runtime);
    assert_eq!(said[0], "Comparing photos here with backup there.");
    let count = "3 differences in 4 items: 1 different, 1 only here, 1 only there. 1 same.";
    assert!(said.iter().any(|line| line == count), "{said:?}");
    cells(count, "3 differences in 4 items", 73);
    assert_eq!(top(&app), Some("SyncResult"));
    let rows = labels(&app);
    // The differences in the walk's order, then the actions, then how.
    assert!(rows.contains(&"Only here, plan.md".to_owned()), "{rows:?}");
    assert!(rows.contains(&"Only there, old.txt".to_owned()), "{rows:?}");
    let different = "Different, notes.txt, newer here";
    cells(different, "Different, notes.txt", 32);
    assert!(rows.contains(&different.to_owned()), "{rows:?}");
    assert!(!rows.iter().any(|row| row.starts_with("Same,")), "{rows:?}");
    for action in [
        "Synchronize: plan the changes",
        "Show 1 same row",
        "Showing: all differences",
        "Open the differences as a list",
        "Compare again",
        "Compared by size and time; times within 2 seconds count as the same.",
    ] {
        assert!(rows.contains(&action.to_owned()), "{action}: {rows:?}");
    }
    cells("Synchronize: plan the changes", "Synchronize", 29);
    cells("Open the differences as a list", "Open the differences", 30);
    // The compare was a job, and it is over.
    assert!(app.jobs.ids().is_empty());

    // Show the same rows, then one status at a time.
    let said = enter(&mut app, &mut runtime, SAME);
    assert_eq!(said, ["Showing all 4 rows"]);
    assert!(labels(&app).contains(&"Same, same.txt".to_owned()));
    let said = enter(&mut app, &mut runtime, ONLY);
    assert_eq!(said, ["Showing only only here: 1 row"]);
    let said = enter(&mut app, &mut runtime, ONLY);
    assert_eq!(said, ["Showing only only there: 1 row"]);
    let said = enter(&mut app, &mut runtime, ONLY);
    assert_eq!(said, ["Showing only different: 1 row"]);
    let said = enter(&mut app, &mut runtime, ONLY);
    assert_eq!(said, ["Showing all differences: 3 rows"]);

    // Escape closes the result; nothing was written.
    let effects = app.dialog_escape();
    runtime.run_until_idle(&mut app, effects);
    assert!(app.dialogs.is_empty());
    assert!(!fake.exists(&local("/backup/plan.md")));
}

#[test]
fn the_criteria_turn_settings_and_escape_compares_nothing() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    run(&mut app, &mut runtime, ids::COMPARE_FOLDERS);
    // Hidden items start as the panel shows them (lane AS): hidden
    // files are not shown here, so the row starts off.
    let hidden_row = |app: &App| {
        labels(app)
            .into_iter()
            .find(|l| l.starts_with("Hidden items"))
    };
    assert_eq!(hidden_row(&app).as_deref(), Some("Hidden items: off"));
    let said = enter(&mut app, &mut runtime, HIDDEN);
    assert_eq!(said, ["Hidden items: on"]);
    let said = enter(&mut app, &mut runtime, HIDDEN);
    assert_eq!(said, ["Hidden items: off"]);
    let said = enter(&mut app, &mut runtime, HOUR);
    assert_eq!(said, ["Ignore a 1 hour shift: on"]);
    cells("Ignore a 1 hour shift: on", "Ignore a 1 hour shift", 25);
    match app.top_sync() {
        Some(SyncWants::Criteria(setup)) => {
            assert!(!setup.options.hidden && setup.options.ignore_one_hour);
        }
        other => panic!("{other:?}"),
    }
    let effects = app.dialog_escape();
    assert_eq!(said_of(&mut app, &mut runtime, effects), [NOTHING_COMPARED]);
    assert!(app.jobs.ids().is_empty());
    cells(NOTHING_COMPARED, NOTHING_COMPARED, 21);

    // With hidden files shown in the panel, the row starts on.
    run(&mut app, &mut runtime, ids::TOGGLE_HIDDEN);
    run(&mut app, &mut runtime, ids::COMPARE_FOLDERS);
    assert_eq!(hidden_row(&app).as_deref(), Some("Hidden items: on"));
    let effects = app.dialog_escape();
    said_of(&mut app, &mut runtime, effects);
}

fn said_of(app: &mut App, runtime: &mut Runtime, effects: Vec<Effect>) -> Vec<String> {
    said(runtime.run_until_idle(app, effects))
}

#[test]
fn the_same_folder_in_both_panels_is_refused_in_words() {
    let fake = folders();
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    let mut options = AppOptions::new(local("/photos"), local("/photos"));
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    let mut runtime = crate::test_doors::runtime(Arc::new(registry));
    let start = app.start();
    runtime.run_until_idle(&mut app, start);
    let said = run(&mut app, &mut runtime, ids::COMPARE_FOLDERS);
    assert_eq!(said, ["Cannot compare: both panels show photos"]);
    assert!(app.dialogs.is_empty());
}

#[test]
fn enter_on_a_different_row_compares_the_two_files() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    compared(&mut app, &mut runtime);
    let row = row_starting(&app, "Different, notes.txt");
    let said = enter(&mut app, &mut runtime, &row);
    assert_eq!(said[0], "Comparing notes.txt here with notes.txt there");
    assert!(
        matches!(
            app.opens.last().map(|o| &o.purpose),
            Some(Purpose::Compare(_))
        ),
        "the file compare is not open: {said:?}"
    );
    // Escape goes back to the result.
    let effects = app.dialog_escape();
    runtime.run_until_idle(&mut app, effects);
    assert_eq!(top(&app), Some("SyncResult"));
    // A row that is not a Different file says itself.
    let row = row_starting(&app, "Only here");
    assert_eq!(enter(&mut app, &mut runtime, &row), ["Only here, plan.md"]);
}

#[test]
fn the_plan_rows_start_with_their_action_and_a_row_can_change() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    compared(&mut app, &mut runtime);
    let said = enter(&mut app, &mut runtime, SYNC);
    assert_eq!(said, ["Synchronize how: Update the other panel, 1 of 6"]);
    assert_eq!(top(&app), Some("SyncModes"));
    let modes = labels(&app);
    assert_eq!(
        modes,
        [
            "Update the other panel",
            "Mirror to the other panel",
            "Both ways, newer wins",
            "Update this panel",
            "Mirror to this panel",
            "Compare only",
        ]
    );
    cells("Mirror to the other panel", "Mirror", 25);

    let said = enter(&mut app, &mut runtime, &mode_id(SyncMode::UpdateThere));
    let summary = "Update the other panel: 2 to copy there, 1 skipped, 1 same; 13 bytes to copy";
    assert_eq!(said, [summary]);
    assert!(within_cells(summary, "Update the other panel: 2 to copy"));
    assert_eq!(top(&app), Some("SyncPlan"));
    // The plan's title: the mode and the count first (lane AS).
    let title = app
        .dialogs
        .last()
        .map(|(_, d)| d.title())
        .unwrap_or_default();
    cells(&title, "Update the other panel: 2 changes", 33);
    let rows = labels(&app);
    let copy = "Copy there: plan.md, only here";
    cells(copy, copy, 30);
    let replace = "Replace there: notes.txt, newer here";
    cells(replace, replace, 36);
    assert!(rows.contains(&copy.to_owned()), "{rows:?}");
    assert!(rows.contains(&replace.to_owned()), "{rows:?}");
    assert!(rows.contains(&"Skip: old.txt, only there, kept".to_owned()));
    assert!(rows.contains(&"Synchronize now: 2 items".to_owned()));
    assert!(rows.contains(&"Mode: Update the other panel".to_owned()));

    // Enter on a row lists what can change; Leave out says the new line.
    let row = row_starting(&app, "Copy there: plan.md");
    let said = enter(&mut app, &mut runtime, &row);
    assert_eq!(said, ["plan.md: Leave out, 1 of 1"]);
    assert_eq!(top(&app), Some("SyncRowActions"));
    let said = enter(&mut app, &mut runtime, TOGGLE);
    assert_eq!(said, ["Left out: plan.md, would copy there"]);
    assert_eq!(top(&app), Some("SyncPlan"));
    assert!(labels(&app).contains(&"Synchronize now: 1 item".to_owned()));
    // Take it back, then put back the suggestion.
    let said = enter(&mut app, &mut runtime, &row);
    assert_eq!(said, ["plan.md: Take back in, 1 of 2"]);
    let said = enter(&mut app, &mut runtime, TOGGLE);
    assert_eq!(said, [copy]);
    // Space does the same from the plan itself, the new line said once
    // (lane AS).
    let space = |app: &mut App, runtime: &mut Runtime| {
        let effects = app.handle(AppEvent::Key(Key::parse("space").unwrap()));
        self::said(runtime.run_until_idle(app, effects))
    };
    let said = space(&mut app, &mut runtime);
    assert_eq!(said, ["Left out: plan.md, would copy there"]);
    assert_eq!(top(&app), Some("SyncPlan"));
    let said = space(&mut app, &mut runtime);
    assert_eq!(said, [copy]);

    // The skipped row there can be copied toward this panel.
    let row = row_starting(&app, "Skip: old.txt");
    enter(&mut app, &mut runtime, &row);
    let said = enter(&mut app, &mut runtime, TOWARD_HERE);
    assert_eq!(said, ["Copy here: old.txt, only there"]);
    // The command does the same on the focused row of the plan.
    let row = row_starting(&app, "Copy here: old.txt");
    match app.dialogs.last_mut() {
        Some((_, Dialog::Choose { list, .. })) => assert!(list.focus_id(&row)),
        _ => panic!("no plan"),
    }
    let said = run(&mut app, &mut runtime, ids::SYNC_TOWARD_THERE);
    assert_eq!(said, ["Cannot copy old.txt there: it is not here"]);

    // Escape on the plan goes back to the result.
    let effects = app.dialog_escape();
    runtime.run_until_idle(&mut app, effects);
    assert_eq!(top(&app), Some("SyncResult"));
}

#[test]
fn a_mirror_lists_the_trash_first_asks_on_no_and_runs_as_one_job() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    compared(&mut app, &mut runtime);
    enter(&mut app, &mut runtime, SYNC);
    enter(&mut app, &mut runtime, &mode_id(SyncMode::MirrorThere));
    let rows = labels(&app);
    let trash = "Trash there: old.txt, only there";
    cells(trash, trash, 32);
    assert_eq!(rows[0], trash, "removals first: {rows:?}");

    let said = enter(&mut app, &mut runtime, RUN);
    let question = "Synchronize 3 items? No is the default. y or n";
    assert_eq!(said, [question]);
    assert!(within_cells(
        question,
        "Synchronize 3 items? No is the default"
    ));
    assert_eq!(top(&app), Some("SyncConfirm"));
    match app.dialogs.last() {
        Some((_, Dialog::Confirm { listing, .. })) => {
            assert_eq!(listing[0], trash, "{listing:?}");
            assert_eq!(listing.len(), 3, "{listing:?}");
        }
        _ => panic!("no question"),
    }
    // No: nothing changes, the plan stays.
    let said = run(&mut app, &mut runtime, ids::NO);
    assert_eq!(said, [NOTHING_DONE]);
    cells(NOTHING_DONE, NOTHING_DONE, 25);
    assert_eq!(top(&app), Some("SyncPlan"));
    assert!(fake.exists(&local("/backup/old.txt")));

    // Yes: one job; the views close.
    enter(&mut app, &mut runtime, RUN);
    let said = run(&mut app, &mut runtime, ids::YES);
    assert_eq!(said[0], "Synchronize started: 3 items");
    assert!(app.dialogs.is_empty(), "{:?}", top(&app));
    assert_eq!(fake.contents(&local("/backup/plan.md")).unwrap(), b"plan");
    assert_eq!(
        fake.contents(&local("/backup/notes.txt")).unwrap(),
        b"new notes"
    );
    assert!(!fake.exists(&local("/backup/old.txt")));
    assert!(fake.in_trash(&local("/backup/old.txt")));
    assert!(app.jobs.ids().is_empty(), "the job is still running");
    let record = app.undo.last().expect("no undo record");
    assert_eq!(record.kind, Some(JobKind::Synchronize), "{said:?}");
    assert_eq!(app.undo.len(), 1, "one undo record for the whole run");
}

#[test]
fn a_changed_option_blocks_the_run_until_compare_again() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    compared(&mut app, &mut runtime);
    enter(&mut app, &mut runtime, SYNC);
    enter(&mut app, &mut runtime, &mode_id(SyncMode::UpdateThere));
    app.settings.compare.folder_tolerance_seconds = 3;
    let said = enter(&mut app, &mut runtime, RUN);
    assert_eq!(said, [OPTIONS_CHANGED]);
    cells(OPTIONS_CHANGED, OPTIONS_CHANGED, 34);
    assert_eq!(top(&app), Some("SyncPlan"));
    // Compare again closes the views and compares with the new options.
    let said = enter(&mut app, &mut runtime, AGAIN);
    assert_eq!(said[0], "Comparing photos here with backup there.");
    assert_eq!(top(&app), Some("SyncResult"));
    let rows = labels(&app);
    assert!(
        rows.contains(&"By size and time, within 3 seconds".to_owned())
            || rows.iter().any(|row| row.contains("within 3 seconds")),
        "{rows:?}"
    );
}

/// The folder watcher's change under a compared folder makes the result
/// and the plan old; Synchronize now refuses until Compare again (lane
/// AS).
#[test]
fn a_changed_folder_makes_the_result_old_until_compare_again() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    compared(&mut app, &mut runtime);
    enter(&mut app, &mut runtime, SYNC);
    enter(&mut app, &mut runtime, &mode_id(SyncMode::UpdateThere));
    assert_eq!(top(&app), Some("SyncPlan"));
    // A change somewhere else says nothing.
    let effects = app.handle(AppEvent::Watched {
        side: Side::Left,
        place: local("/elsewhere"),
        event: diroxide_vfs::WatchEvent::Changed(local("/elsewhere/x.txt")),
    });
    assert!(!said(runtime.run_until_idle(&mut app, effects)).contains(&STALE.to_owned()));
    let effects = app.handle(AppEvent::Watched {
        side: Side::Right,
        place: local("/backup"),
        event: diroxide_vfs::WatchEvent::Changed(local("/backup/old.txt")),
    });
    let heard = said(runtime.run_until_idle(&mut app, effects));
    assert_eq!(heard.iter().filter(|s| *s == STALE).count(), 1, "{heard:?}");
    cells(STALE, STALE, 30);
    assert_eq!(labels(&app)[0], STALE);
    let heard = enter(&mut app, &mut runtime, RUN);
    assert_eq!(heard, [format!("{STALE}. Compare again first.")]);
    assert_eq!(top(&app), Some("SyncPlan"));
    // Compare again gives a fresh result.
    enter(&mut app, &mut runtime, AGAIN);
    assert_eq!(top(&app), Some("SyncResult"));
    assert_ne!(labels(&app)[0], STALE);
}

#[test]
fn synchronize_from_the_panel_compares_then_offers_the_modes() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    let said = run(&mut app, &mut runtime, ids::SYNCHRONIZE);
    assert_eq!(said[0], "Comparing photos here with backup there.");
    assert_eq!(top(&app), Some("SyncModes"));
    // Compare only goes back to the result.
    enter(&mut app, &mut runtime, NO_MODE);
    assert_eq!(top(&app), Some("SyncResult"));
    // The commands of a plan say where they work.
    let effects = app.dialog_escape();
    runtime.run_until_idle(&mut app, effects);
    let said = run(&mut app, &mut runtime, ids::SYNC_TOWARD_HERE);
    assert_eq!(said, ["Open a synchronize plan first."]);
    let said = run(&mut app, &mut runtime, ids::COMPARE_AGAIN);
    assert_eq!(said, ["Compare folders first."]);
}

#[test]
fn the_same_folders_have_nothing_to_synchronize() {
    let fake = FakeProvider::new();
    fake.add_folder(&local("/photos"));
    fake.add_folder(&local("/backup"));
    file(&fake, "/photos/a.txt", b"a", 0);
    file(&fake, "/backup/a.txt", b"a", 0);
    let (mut app, mut runtime) = started(&fake);
    let said = compared(&mut app, &mut runtime);
    assert!(
        said.iter().any(|line| line == "No differences in 1 item."),
        "{said:?}"
    );
    assert!(
        !labels(&app)
            .iter()
            .any(|row| row.starts_with("Synchronize"))
    );
    let said = run(&mut app, &mut runtime, ids::SYNCHRONIZE);
    assert_eq!(said, [NOTHING_TO_DO]);
    cells(NOTHING_TO_DO, NOTHING_TO_DO, 23);
}

/// The app over the fake, with config and state folders of the test's
/// own, so a finished Save as task writes only there.
fn started_with_paths(fake: &FakeProvider) -> (App, Runtime, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let paths = diroxide_config::Paths::new(dir.path().join("config"), dir.path().join("state"));
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    let mut options = AppOptions::new(local("/photos"), local("/backup"));
    options.clock = Arc::new(FixedClock::new(
        Timestamp::from_civil(2026, 11, 12, 16, 0, 0, UtcOffset::UTC).unwrap(),
        UtcOffset::UTC,
    ));
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    let mut runtime = crate::test_doors::runtime(Arc::new(registry))
        .with_trash_bin(Arc::new(fake.trash_list()))
        .with_paths(paths);
    let start = app.start();
    runtime.run_until_idle(&mut app, start);
    (app, runtime, dir)
}

/// A place of a made-up host, served by the fake registered as `sftp`;
/// nothing reaches a network.
fn remote(path: &str) -> Place {
    Place::parse(&format!("sftp://build{path}")).unwrap()
}

/// The same folders as `folders`, on the made-up host.
fn remote_folders(switches: diroxide_ops::FakeSwitches) -> FakeProvider {
    let fake = FakeProvider::with_switches(switches);
    fake.add_folder(&remote("/photos"));
    fake.add_folder(&remote("/backup"));
    for (path, data, seconds) in [
        ("/photos/plan.md", &b"plan"[..], 0),
        ("/photos/notes.txt", b"new notes", 100),
        ("/backup/notes.txt", b"old notes", 0),
        ("/photos/same.txt", b"same", 0),
        ("/backup/same.txt", b"same", 0),
        ("/backup/old.txt", b"old", 0),
    ] {
        fake.add_file(&remote(path), data);
        fake.set_modified(&remote(path), time(seconds));
    }
    fake
}

/// The app with both panels on the made-up host.
fn started_remote(fake: &FakeProvider) -> (App, Runtime) {
    let mut registry = Registry::new();
    registry.set_local(Arc::new(FakeProvider::new()));
    registry.register("sftp", Arc::new(fake.clone()));
    let mut options = AppOptions::new(remote("/photos"), remote("/backup"));
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    let mut runtime =
        crate::test_doors::runtime(Arc::new(registry)).with_trash_bin(Arc::new(fake.trash_list()));
    let start = app.start();
    runtime.run_until_idle(&mut app, start);
    (app, runtime)
}

/// Compares, then opens the plan of update the other panel.
fn planned(app: &mut App, runtime: &mut Runtime) {
    compared(app, runtime);
    enter(app, runtime, SYNC);
    enter(app, runtime, &mode_id(SyncMode::UpdateThere));
    assert_eq!(top(app), Some("SyncPlan"));
}

/// The purpose of lane KA's dialog on top, when one is.
fn top_task(app: &App) -> Option<&'static str> {
    app.top_tasks().map(crate::app::tasks::TasksWants::purpose)
}

fn escape(app: &mut App, runtime: &mut Runtime) -> Vec<String> {
    let effects = app.dialog_escape();
    said_of(app, runtime, effects)
}

/// The focused row's id of the list on top.
fn focused(app: &App) -> Option<String> {
    match app.dialogs.last() {
        Some((_, Dialog::Choose { list, .. })) => list.focused().map(|row| row.id.clone()),
        _ => None,
    }
}

#[test]
fn the_plan_view_has_save_as_task_and_save_as_script_after_compare_again() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    planned(&mut app, &mut runtime);
    let rows = labels(&app);
    let again = rows.iter().position(|r| r == "Compare again").unwrap();
    assert_eq!(rows[again + 1], "Save as task");
    assert_eq!(rows[again + 2], "Save as script");
    cells("Save as task", "Save as task", 12);
    cells("Save as script", "Save as script", 14);
    // Synchronize now stays the first action row.
    let run_at = rows
        .iter()
        .position(|r| r.starts_with("Synchronize now"))
        .unwrap();
    assert!(run_at < again);
    // The result list has no such rows.
    let effects = app.dialog_escape();
    runtime.run_until_idle(&mut app, effects);
    assert_eq!(top(&app), Some("SyncResult"));
    assert!(!labels(&app).iter().any(|r| r.starts_with("Save as")));
}

#[test]
fn save_as_task_from_the_plan_view_opens_the_name_field_over_the_plan() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    planned(&mut app, &mut runtime);
    let before = app.open_sync_plan().cloned().unwrap();
    let files = fake.snapshot();
    let said = enter(&mut app, &mut runtime, SAVE_TASK);
    assert_eq!(said, ["Task name for this plan, empty"]);
    cells("Task name for this plan", "Task name for this plan", 23);
    assert_eq!(top_task(&app), Some("TaskName"));
    // The plan view is still under it, unchanged.
    let under = app.opens.len() - 2;
    assert!(matches!(
        &app.opens[under].purpose,
        Purpose::Organize(w) if matches!(w.as_ref(), Wants::Sync(SyncWants::Plan(_)))
    ));
    assert_eq!(app.open_sync_plan(), Some(&before));
    assert_eq!(fake.snapshot(), files);
    // Escape comes back to the plan, the focus on the row chosen.
    let said = escape(&mut app, &mut runtime);
    assert!(said.contains(&"No task was saved.".to_owned()), "{said:?}");
    assert_eq!(top(&app), Some("SyncPlan"));
    assert_eq!(focused(&app).as_deref(), Some(SAVE_TASK));
    assert_eq!(app.open_sync_plan(), Some(&before));
    assert_eq!(fake.snapshot(), files);
}

#[test]
fn save_as_script_from_the_plan_view_opens_the_forms_over_the_plan() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    planned(&mut app, &mut runtime);
    let before = app.open_sync_plan().cloned().unwrap();
    let files = fake.snapshot();
    let said = enter(&mut app, &mut runtime, SAVE_SCRIPT);
    assert!(
        said[0].starts_with("Save as script: choose a form, "),
        "{said:?}"
    );
    cells(
        "Save as script: choose a form",
        "Save as script: choose a form",
        29,
    );
    assert_eq!(top_task(&app), Some("ScriptForms"));
    assert_eq!(app.open_sync_plan(), Some(&before));
    // Escape from the form list, and from the name field, comes back.
    let said = escape(&mut app, &mut runtime);
    assert!(
        said.contains(&"No script was saved.".to_owned()),
        "{said:?}"
    );
    assert_eq!(top(&app), Some("SyncPlan"));
    assert_eq!(focused(&app).as_deref(), Some(SAVE_SCRIPT));
    enter(&mut app, &mut runtime, SAVE_SCRIPT);
    enter(&mut app, &mut runtime, "diro");
    assert_eq!(top_task(&app), Some("ScriptName"));
    let said = escape(&mut app, &mut runtime);
    assert!(
        said.contains(&"No script was saved.".to_owned()),
        "{said:?}"
    );
    assert_eq!(top(&app), Some("SyncPlan"));
    assert_eq!(app.open_sync_plan(), Some(&before));
    assert_eq!(fake.snapshot(), files);
}

#[test]
fn a_finished_save_leaves_the_plan_open_and_runs_nothing() {
    let fake = folders();
    let (mut app, mut runtime, dir) = started_with_paths(&fake);
    planned(&mut app, &mut runtime);
    let before = app.open_sync_plan().cloned().unwrap();
    // A task: the name, then the places.
    enter(&mut app, &mut runtime, SAVE_TASK);
    match app.dialogs.last_mut() {
        Some((_, Dialog::Edit { field, .. })) => field.set_text("photos-to-backup"),
        _ => panic!("no name field"),
    }
    run(&mut app, &mut runtime, ids::ACCEPT);
    assert_eq!(top_task(&app), Some("TaskPlaces"));
    let said = enter(&mut app, &mut runtime, "these");
    assert!(said.iter().any(|s| s.starts_with("Saved task")), "{said:?}");
    assert_eq!(top(&app), Some("SyncPlan"));
    assert_eq!(app.open_sync_plan(), Some(&before));
    let task = dir.path().join("config");
    assert!(task.is_dir(), "the task went to the test's own folder");
    // Nothing ran: the other panel is as it was.
    assert!(!fake.exists(&local("/backup/plan.md")));
    // A script: the form, then the name; it goes into this panel's
    // folder of the fake, and the plan stays.
    enter(&mut app, &mut runtime, SAVE_SCRIPT);
    enter(&mut app, &mut runtime, "diro");
    match app.dialogs.last_mut() {
        Some((_, Dialog::Edit { field, .. })) => field.set_text("photos.txt"),
        _ => panic!("no name field"),
    }
    let said = run(&mut app, &mut runtime, ids::ACCEPT);
    assert!(
        said.iter()
            .any(|s| s.starts_with("Script saved: photos.txt")),
        "{said:?}"
    );
    assert!(fake.exists(&local("/photos/photos.txt")));
    assert_eq!(top(&app), Some("SyncPlan"));
    assert_eq!(app.open_sync_plan(), Some(&before));
    assert!(!fake.exists(&local("/backup/plan.md")));
}

#[test]
fn an_old_result_refuses_a_script_and_still_saves_a_task() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    planned(&mut app, &mut runtime);
    let effects = app.handle(AppEvent::Watched {
        side: Side::Right,
        place: local("/backup"),
        event: diroxide_vfs::WatchEvent::Changed(local("/backup/old.txt")),
    });
    runtime.run_until_idle(&mut app, effects);
    let said = enter(&mut app, &mut runtime, SAVE_SCRIPT);
    assert_eq!(said, [format!("{STALE}. Compare again first.")]);
    assert_eq!(top(&app), Some("SyncPlan"));
    let said = enter(&mut app, &mut runtime, SAVE_TASK);
    assert_eq!(said, ["Task name for this plan, empty"]);
    assert_eq!(top_task(&app), Some("TaskName"));
}

#[test]
fn a_stale_mark_under_the_name_field_shows_when_escape_comes_back() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    planned(&mut app, &mut runtime);
    enter(&mut app, &mut runtime, SAVE_TASK);
    assert_eq!(top_task(&app), Some("TaskName"));
    let effects = app.handle(AppEvent::Watched {
        side: Side::Right,
        place: local("/backup"),
        event: diroxide_vfs::WatchEvent::Changed(local("/backup/old.txt")),
    });
    let heard = said(runtime.run_until_idle(&mut app, effects));
    assert!(heard.contains(&STALE.to_owned()), "{heard:?}");
    escape(&mut app, &mut runtime);
    assert_eq!(top(&app), Some("SyncPlan"));
    assert_eq!(labels(&app)[0], STALE);
}

#[test]
fn a_script_from_a_panel_that_is_not_of_this_computer_is_refused() {
    let fake = remote_folders(diroxide_ops::FakeSwitches::default());
    let (mut app, mut runtime) = started_remote(&fake);
    planned(&mut app, &mut runtime);
    let before = app.open_sync_plan().cloned().unwrap();
    let said = enter(&mut app, &mut runtime, SAVE_SCRIPT);
    assert_eq!(said, [crate::tasks_ui::words::SCRIPT_NOT_HERE]);
    cells(
        crate::tasks_ui::words::SCRIPT_NOT_HERE,
        "No script: not a folder of this computer",
        40,
    );
    assert_eq!(top(&app), Some("SyncPlan"));
    assert_eq!(app.open_sync_plan(), Some(&before));
}

// ----- The Jobs line (lane SF, commit 61) -----

/// Enter on a row of the top list with the runtime not run: the asks it
/// sends stay with the app, held back by the caller.
fn enter_unsettled(app: &mut App, row: &str) -> Vec<Effect> {
    match app.dialogs.last_mut() {
        Some((_, Dialog::Choose { list, .. })) => assert!(list.focus_id(row)),
        _ => panic!("no list on top"),
    }
    app.dispatch(&Command::new(ids::ACCEPT))
}

#[test]
fn compare_progress_updates_the_jobs_line_and_its_row_names_both_folders() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    run(&mut app, &mut runtime, ids::COMPARE_FOLDERS);
    enter_unsettled(&mut app, BY_TIME);
    let held = std::mem::take(&mut app.requests);
    let job = app.jobs.ids()[0];
    assert_eq!(app.jobs.line(), "Comparing photos here with backup there");
    let line = "Comparing: 1,200 entries, in photos";
    cells(line, line, 35);
    let effects = app.sync_note(SyncNote::Progress {
        job,
        line: line.to_owned(),
    });
    assert!(effects.contains(&Effect::Redraw(Redraw::JobsLine)));
    assert_eq!(said(effects), [line]);
    assert_eq!(app.jobs.line(), line);
    let row = app.jobs.row_of(job).unwrap();
    assert!(row.contains("photos to backup"), "{row}");
    assert_eq!(row, "Compare started: photos to backup");
    cells(&row, &row, 33);
    // The compare ends: off the Jobs line.
    app.requests.extend(held);
    runtime.run_until_idle(&mut app, Vec::new());
    assert!(app.jobs.ids().is_empty());
}

#[test]
fn a_cancelled_compare_writes_nothing_and_its_plan_says_it_is_partial() {
    let fake = folders();
    for sub in ["/photos/sub", "/backup/sub"] {
        fake.add_folder(&local(sub));
    }
    file(&fake, "/photos/sub/late.txt", b"late", 0);
    let (mut app, mut runtime) = started(&fake);
    let files = fake.snapshot();
    let effects = app.dispatch(&Command::new(ids::SYNCHRONIZE));
    assert!(said(effects).contains(&"Comparing photos here with backup there.".to_owned()));
    let held = std::mem::take(&mut app.requests);
    let job = app.jobs.ids()[0];
    // The worker's answer when Cancel tripped its control at once: the
    // engine's own compare over a cancelled control.
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    // The fake's compare ends before a cancel can reach it, so the
    // worker's answer is made here: the engine's compare, marked as a
    // cancelled one is, its rows as far as it got.
    let control = diroxide_ops::JobControl::new();
    let options = CompareOptions::from_settings(&app.settings);
    let sink = |_: &diroxide_ops::sync::CompareProgress| {};
    let result = diroxide_ops::sync::compare_dirs(
        &registry,
        &local("/photos"),
        &local("/backup"),
        &options.criteria(),
        &control,
        &sink,
    );
    drop(held);
    let mut result = result.unwrap();
    result.cancelled = true;
    let effects = app.sync_note(SyncNote::Compared {
        job,
        here: local("/photos"),
        there: local("/backup"),
        options,
        then_plan: true,
        result: Ok(Box::new(result)),
    });
    runtime.run_until_idle(&mut app, effects);
    assert!(app.jobs.ids().is_empty(), "off the Jobs line");
    assert_eq!(fake.snapshot(), files, "a cancelled compare writes nothing");
    // Kept as it is: the result, and the modes over a partial result,
    // whose plan says so in its notes.
    assert_eq!(top(&app), Some("SyncModes"));
    enter(&mut app, &mut runtime, &mode_id(SyncMode::UpdateThere));
    let partial = "The compare was cancelled: this plan is partial.";
    cells(partial, "The compare was cancelled", 48);
    assert!(
        labels(&app).contains(&partial.to_owned()),
        "{:?}",
        labels(&app)
    );
    assert_eq!(fake.snapshot(), files);
}

#[test]
fn a_cancelled_run_leaves_the_jobs_line_and_changes_nothing() {
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    planned(&mut app, &mut runtime);
    let files = fake.snapshot();
    enter(&mut app, &mut runtime, RUN);
    let effects = app.dispatch(&Command::new(ids::YES));
    assert!(said(effects).contains(&"Synchronize started: 2 items".to_owned()));
    let held = std::mem::take(&mut app.requests);
    let job = app.jobs.ids()[0];
    let row = app.jobs.row_of(job).unwrap();
    assert!(row.contains("photos to backup"), "{row}");
    // Cancel reached the run before its first step: the report says so.
    drop(held);
    let mut report = diroxide_ops::JobReport::new(job, JobKind::Synchronize);
    report.cancelled = true;
    let effects = app.handle(AppEvent::JobFinished(Box::new(report)));
    let heard = said(runtime.run_until_idle(&mut app, effects));
    assert_eq!(row, "Synchronize started: photos to backup");
    assert!(app.jobs.ids().is_empty(), "off the Jobs line: {heard:?}");
    assert_eq!(heard, ["Synchronize cancelled: 0 done."]);
    assert_eq!(fake.snapshot(), files);
}

// ----- Synchronize where it never ran (lane SF, commit 64) -----

/// The app over a registry the test makes, the panels on two places.
fn started_on(
    registry: Registry,
    here: Place,
    there: Place,
    fake: &FakeProvider,
) -> (App, Runtime) {
    let mut options = AppOptions::new(here, there);
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    let mut runtime =
        crate::test_doors::runtime(Arc::new(registry)).with_trash_bin(Arc::new(fake.trash_list()));
    let start = app.start();
    runtime.run_until_idle(&mut app, start);
    (app, runtime)
}

/// Synchronize now, then Yes: what the question's listing held, and
/// what was heard after the Yes.
fn run_plan(app: &mut App, runtime: &mut Runtime) -> (Vec<String>, Vec<String>) {
    enter(app, runtime, RUN);
    let listing = match app.dialogs.last() {
        Some((_, Dialog::Confirm { listing, .. })) => listing.clone(),
        _ => panic!("no question: {:?}", labels(app)),
    };
    let heard = run(app, runtime, ids::YES);
    (listing, heard)
}

#[test]
fn an_sftp_place_with_no_trash_updates_and_mirrors_every_row() {
    let switches = diroxide_ops::FakeSwitches {
        no_trash: true,
        ..Default::default()
    };
    // Update the other panel.
    let fake = remote_folders(switches.clone());
    let (mut app, mut runtime) = started_remote(&fake);
    planned(&mut app, &mut runtime);
    let (listing, heard) = run_plan(&mut app, &mut runtime);
    assert_eq!(heard[0], "Synchronize started: 2 items");
    // What cannot be undone comes before the rows.
    let note = "1 change cannot be undone: no trash there.";
    cells(note, "1 change cannot be undone", 42);
    assert_eq!(listing[0], note);
    assert_eq!(
        listing[1],
        "Replace for good there: notes.txt, newer here, no trash there"
    );
    assert_eq!(fake.contents(&remote("/backup/plan.md")).unwrap(), b"plan");
    assert_eq!(
        fake.contents(&remote("/backup/notes.txt")).unwrap(),
        b"new notes"
    );
    assert_eq!(app.undo.len(), 1);
    // Mirror to the other panel: what cannot be undone is said before the
    // rows, and the removal is for good.
    let fake = remote_folders(switches);
    let (mut app, mut runtime) = started_remote(&fake);
    compared(&mut app, &mut runtime);
    enter(&mut app, &mut runtime, SYNC);
    enter(&mut app, &mut runtime, &mode_id(SyncMode::MirrorThere));
    let (listing, heard) = run_plan(&mut app, &mut runtime);
    let first_row = listing
        .iter()
        .position(|l| l.starts_with("Delete for good there: old.txt"))
        .expect("the removal is listed");
    assert!(first_row > 0, "a note before the rows: {listing:?}");
    assert_eq!(heard[0], "Synchronize started: 3 items");
    assert!(!fake.exists(&remote("/backup/old.txt")));
    assert_eq!(fake.contents(&remote("/backup/plan.md")).unwrap(), b"plan");
}

/// The engine's reread meets a stat that fails with an error other than
/// not found: the engine's own handling, not this lane's, is recorded.
#[test]
fn a_stat_that_fails_at_the_run_stops_for_an_answer_and_writes_nothing_over() {
    let fake = remote_folders(diroxide_ops::FakeSwitches::default());
    let (mut app, mut runtime) = started_remote(&fake);
    planned(&mut app, &mut runtime);
    fake.switches_mut()
        .call_faults
        .push(diroxide_ops::CallFault::new(
            diroxide_ops::FakeCall::Stat,
            remote("/backup/notes.txt"),
            diroxide_vfs::VfsError::PermissionDenied,
        ));
    let (_, heard) = run_plan(&mut app, &mut runtime);
    assert_eq!(
        heard,
        [
            "Synchronize started: 2 items",
            "Synchronizing waits for an answer",
            "Could not synchronize notes.txt: permission was denied. Check the permissions, or use another folder.",
        ]
    );
    assert_eq!(
        fake.contents(&remote("/backup/notes.txt")).unwrap(),
        b"old notes"
    );
}

/// The fake cannot say a whole place is not writable (its capabilities
/// always say writable; a contract request in the report), so this holds
/// the nearest case: one file there that cannot be written. Its row
/// fails in words, nothing is written over it, and the others are done.
#[test]
fn a_file_that_cannot_be_written_on_an_sftp_place_is_said_and_left() {
    let switches = diroxide_ops::FakeSwitches {
        read_only: vec![remote("/backup/notes.txt")],
        ..Default::default()
    };
    let fake = remote_folders(switches);
    let (mut app, mut runtime) = started_remote(&fake);
    planned(&mut app, &mut runtime);
    let (_, heard) = run_plan(&mut app, &mut runtime);
    assert!(
        heard.iter().any(|l| l.contains("notes.txt")),
        "the row is said: {heard:?}"
    );
    assert_eq!(
        fake.contents(&remote("/backup/notes.txt")).unwrap(),
        b"old notes"
    );
    // The engine's error policy: the job waits for the owner's answer
    // on that item, and nothing more is written until then.
    assert_eq!(heard[1], "Synchronizing waits for an answer");
    assert!(app.dialogs.last().is_some_and(|(_, d)| {
        d.title()
            .starts_with("Could not synchronize notes.txt: permission was denied.")
    }));
}

#[test]
fn a_plugins_place_compares_and_updates_by_the_same_facts() {
    let fake = FakeProvider::new();
    let at = |path: &str| Place::parse(&format!("demo://box{path}")).unwrap();
    fake.add_folder(&at("/photos"));
    fake.add_folder(&at("/backup"));
    fake.add_file(&at("/photos/plan.md"), b"plan");
    let mut registry = Registry::new();
    registry.set_local(Arc::new(FakeProvider::new()));
    registry.register("demo", Arc::new(fake.clone()));
    let (mut app, mut runtime) = started_on(registry, at("/photos"), at("/backup"), &fake);
    compared(&mut app, &mut runtime);
    enter(&mut app, &mut runtime, SYNC);
    enter(&mut app, &mut runtime, &mode_id(SyncMode::UpdateThere));
    let (_, heard) = run_plan(&mut app, &mut runtime);
    assert_eq!(heard[0], "Synchronize started: 1 item");
    assert_eq!(fake.contents(&at("/backup/plan.md")).unwrap(), b"plan");
}

/// Here a local folder, there a folder inside an archive served by the
/// fake: reading it works, writing into it is refused at every door.
fn archive_bench() -> (App, Runtime, FakeProvider) {
    let fake = folders();
    let zip = local("/backup.zip").into_archive();
    fake.add_folder(&zip);
    fake.add_file(&zip.join("old.txt").unwrap(), b"old");
    fake.add_file(&zip.join("notes.txt").unwrap(), b"zip notes");
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    registry.set_archive(Arc::new(fake.clone()));
    let (app, runtime) = started_on(registry, local("/photos"), zip, &fake);
    (app, runtime, fake)
}

#[test]
fn a_mode_that_writes_into_an_archive_is_refused_before_any_plan() {
    let (mut app, mut runtime, fake) = archive_bench();
    let files = fake.snapshot();
    compared(&mut app, &mut runtime);
    enter(&mut app, &mut runtime, SYNC);
    for mode in [
        SyncMode::UpdateThere,
        SyncMode::MirrorThere,
        SyncMode::BothWays,
    ] {
        let said = enter(&mut app, &mut runtime, &mode_id(mode));
        assert_eq!(said, ["No writing into an archive: backup.zip"], "{mode:?}");
        assert_eq!(top(&app), Some("SyncModes"), "the modes stay");
    }
    cells(
        "No writing into an archive: backup.zip",
        "No writing into an archive",
        38,
    );
    // A mode that only reads the archive plans.
    enter(&mut app, &mut runtime, &mode_id(SyncMode::UpdateHere));
    assert_eq!(top(&app), Some("SyncPlan"));
    assert_eq!(fake.snapshot(), files);
}

#[test]
fn a_row_turned_toward_an_archive_is_refused_at_both_doors() {
    let (mut app, mut runtime, fake) = archive_bench();
    compared(&mut app, &mut runtime);
    enter(&mut app, &mut runtime, SYNC);
    enter(&mut app, &mut runtime, &mode_id(SyncMode::UpdateHere));
    let before = app.open_sync_plan().cloned().unwrap();
    let files = fake.snapshot();
    // The row's list.
    let row = row_starting(&app, "Skip: plan.md");
    enter(&mut app, &mut runtime, &row);
    let said = enter(&mut app, &mut runtime, TOWARD_THERE);
    assert_eq!(said, ["No writing into an archive: backup.zip"]);
    assert_eq!(top(&app), Some("SyncPlan"));
    // The command.
    let row = row_starting(&app, "Skip: plan.md");
    match app.dialogs.last_mut() {
        Some((_, Dialog::Choose { list, .. })) => assert!(list.focus_id(&row)),
        _ => panic!("no plan"),
    }
    let said = run(&mut app, &mut runtime, ids::SYNC_TOWARD_THERE);
    assert_eq!(said, ["No writing into an archive: backup.zip"]);
    assert_eq!(app.open_sync_plan(), Some(&before), "the row is as it was");
    assert_eq!(fake.snapshot(), files);
}

#[test]
fn a_panel_that_shows_a_list_is_refused_before_the_compare() {
    use diroxide_plugins::listers::ListerView;
    use diroxide_plugins::manifest::ListerSpec;
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    let view = ListerView {
        plugin_id: "demo".into(),
        plugin: "Demo".into(),
        spec: ListerSpec {
            id: "rows".into(),
            name: "Rows".into(),
            columns: Vec::new(),
            activate: None,
            actions: Vec::new(),
        },
        title: "Rows (Demo)".into(),
        rows: Vec::new(),
        panel: diroxide_plugins::panels::PanelChoice::Other,
        total: None,
        truncated: false,
    };
    let list = crate::plugins::lister::PanelList::new(
        crate::plugins::lister::Lister::new(view),
        "help",
        10,
    );
    let other = app.active.other();
    app.panel_mut(other).show_plugin_list(list);
    for id in [ids::COMPARE_FOLDERS, ids::SYNCHRONIZE] {
        let said = run(&mut app, &mut runtime, id);
        assert_eq!(said, [LIST_REFUSED]);
        assert!(app.dialogs.is_empty());
    }
    cells(LIST_REFUSED, LIST_REFUSED, 36);
}

#[test]
fn the_differences_open_as_a_list_in_the_results_lister() {
    use crate::app::searching::ListKind;
    let fake = folders();
    let (mut app, mut runtime) = started(&fake);
    compared(&mut app, &mut runtime);
    let said = enter(&mut app, &mut runtime, AS_LIST);
    let start = "Differences as a list, 3 files";
    cells(start, start, 30);
    assert_eq!(said[0], start);
    assert_eq!(app.list_kind(), Some(&ListKind::Compared));
}
