//! The flat view, collections, recent files and the place list for
//! `diro -`, driven through the runtime on a folder of the test's own:
//! every collection and recent file is kept in that folder's state
//! folder, and no test opens, edits or runs a file.

use std::fs;
use std::path::Path;

use diroxide_config::{Paths, RecentAction};
use diroxide_core::{FixedClock, Key, Timestamp, UtcOffset};

use super::*;
use crate::app::flat::KEEP_OR_ONE;
use crate::app::{AppEvent, AppOptions};
use crate::runtime::Runtime;

struct Fixture {
    _dir: tempfile::TempDir,
    root: Place,
    state: PathBuf,
}

/// A folder `work` with a.txt, b/one.txt and b/deep/two.txt, and a state
/// folder beside it.
fn fixture() -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    fs::create_dir_all(work.join("b").join("deep")).unwrap();
    fs::write(work.join("a.txt"), "a").unwrap();
    fs::write(work.join("b").join("one.txt"), "one").unwrap();
    fs::write(work.join("b").join("deep").join("two.txt"), "two").unwrap();
    let state = dir.path().join("state");
    fs::create_dir_all(&state).unwrap();
    let root = Place::parse(&work.to_string_lossy()).unwrap();
    Fixture {
        _dir: dir,
        root,
        state,
    }
}

fn settle(app: &mut App, runtime: &mut Runtime, effects: Vec<Effect>) -> Vec<String> {
    runtime
        .run_until_idle(app, effects)
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Announce(message) => Some(message.text),
            _ => None,
        })
        .collect()
}

fn started(fixture: &Fixture) -> (App, Runtime) {
    let mut options = AppOptions::new(fixture.root.clone(), fixture.root.clone());
    options.clock = Arc::new(FixedClock::new(
        Timestamp::from_civil(2026, 11, 12, 10, 0, 0, UtcOffset::UTC).unwrap(),
        UtcOffset::UTC,
    ));
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    let paths = Paths::new(fixture.state.join("config"), fixture.state.clone());
    let mut runtime = crate::test_doors::local().with_paths(paths);
    let start = app.start();
    settle(&mut app, &mut runtime, start);
    (app, runtime)
}

fn run(app: &mut App, runtime: &mut Runtime, id: CommandId) -> Vec<String> {
    let effects = app.dispatch(&Command::new(id));
    settle(app, runtime, effects)
}

fn press(app: &mut App, runtime: &mut Runtime, text: &str) -> Vec<String> {
    let effects = app.handle(AppEvent::Key(Key::parse(text).unwrap()));
    settle(app, runtime, effects)
}

fn typed(app: &mut App, runtime: &mut Runtime, text: &str) -> Vec<String> {
    if let Some((_, Dialog::Edit { field, .. })) = app.dialogs.last_mut() {
        field.set_text(text);
    }
    let effects = app.accept();
    settle(app, runtime, effects)
}

fn focus(app: &mut App, name: &str) {
    let side = app.active;
    app.panels[side.index()].list_mut().focus_id(name);
}

fn top_rows(app: &App) -> Vec<ListRow> {
    match app.dialogs.last() {
        Some((_, Dialog::Choose { list, .. })) => list.rows().to_vec(),
        _ => Vec::new(),
    }
}

fn focus_row(app: &mut App, id: &str) {
    if let Some((_, Dialog::Choose { list, .. })) = app.dialogs.last_mut() {
        assert!(list.focus_id(id), "no row {id}");
    }
}

fn close(app: &mut App, runtime: &mut Runtime) {
    while !app.dialogs.is_empty() {
        let effects = app.dialog_escape();
        settle(app, runtime, effects);
    }
}

/// Presses a key and keeps only the recent-file asks it made; every
/// other request and effect is dropped, so no editor or program starts.
fn press_keeping(app: &mut App, text: &str) -> Vec<ListsAsk> {
    let _ = app.handle(AppEvent::Key(Key::parse(text).unwrap()));
    app.requests
        .drain(..)
        .filter_map(|request| match request {
            Request::Lists(ask) => Some(*ask),
            _ => None,
        })
        .collect()
}

fn cells(line: &str) -> usize {
    line.chars().count()
}

fn exists(fixture: &Fixture, name: &str) -> bool {
    Path::new(&fixture.root.join(name).unwrap().to_string()).exists()
}

#[test]
fn save_as_collection_then_open_it_and_the_trash_key_keeps_the_file() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    focus(&mut app, "a.txt");
    let said = run(&mut app, &mut runtime, ids::SAVE_AS_COLLECTION);
    assert_eq!(said, ["Collection name for 1 item, empty"]);
    let said = typed(&mut app, &mut runtime, "Trip photos");
    assert_eq!(said, ["Added 1 to Trip photos."]);

    let said = run(&mut app, &mut runtime, ids::COLLECTIONS);
    assert_eq!(said.len(), 1);
    assert!(
        said[0].starts_with("Collections, 1 list, Trip photos, collection, 1 item"),
        "{said:?}"
    );
    let rows = top_rows(&app);
    let words = "Trip photos, collection, 1 item";
    assert_eq!(rows[0].label, words);
    assert_eq!(cells(words), 31);
    assert_eq!(rows[1].label, "Rename a collection");
    assert_eq!(rows[2].label, "Remove a collection");

    let effects = app.accept();
    let said = settle(&mut app, &mut runtime, effects);
    // The list opens at once; the count line follows its last batch.
    let start = "Trip photos, checking 1 item";
    assert_eq!(said, [start, "Trip photos, collection, 1 item."]);
    assert_eq!(cells(start), 28);
    assert_eq!(cells("Trip photos, collection, 1 item"), 31);
    assert_eq!(
        app.list_kind(),
        Some(&ListKind::Collection("Trip photos".to_owned()))
    );

    // The trash key takes the item out; the file stays.
    let said = press(&mut app, &mut runtime, "delete");
    let words = "Removed 1 from Trip photos. The file was not touched. List is empty.";
    assert_eq!(said, [words]);
    assert_eq!(cells("Removed 1 from Trip photos."), 27);
    assert!(exists(&fixture, "a.txt"));
    assert!(top_rows(&app).is_empty());
}

#[test]
fn a_missing_item_is_said_and_remove_missing_takes_it_out() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let collections = diroxide_search::Collections::in_state_folder(&fixture.state);
    let gone = fixture.root.join("gone.txt").unwrap();
    let kept = fixture.root.join("a.txt").unwrap();
    collections
        .add("Trip photos", [kept, gone.clone()], app.clock.as_ref())
        .unwrap();

    let said = run(&mut app, &mut runtime, ids::COLLECTIONS);
    assert!(said[0].starts_with("Collections, 1 list"), "{said:?}");
    let effects = app.accept();
    let said = settle(&mut app, &mut runtime, effects);
    let start = "Trip photos, checking 2 items";
    let done = "Trip photos, collection, 2 items, 1 missing.";
    assert_eq!(said, [start, done]);
    assert_eq!(cells(done), 44);
    let rows = top_rows(&app);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[1].label, "gone.txt");
    assert_eq!(rows[1].details.first().map(String::as_str), Some("missing"));

    let said = run(&mut app, &mut runtime, ids::COLLECTION_REMOVE_MISSING);
    // The row now focused, after the count.
    let row = app.dialog().unwrap().1.focus_line();
    assert!(row.starts_with("a.txt, "), "{row}");
    let line = format!("Removed 1 from Trip photos. The file was not touched. {row}");
    assert_eq!(said, [line]);
    assert_eq!(top_rows(&app).len(), 1);
    let said = run(&mut app, &mut runtime, ids::COLLECTION_REMOVE_MISSING);
    assert_eq!(said, ["Nothing missing in Trip photos."]);
}

#[test]
fn remove_missing_outside_a_collection_says_where_to_go() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let said = run(&mut app, &mut runtime, ids::COLLECTION_REMOVE_MISSING);
    let line = "Open a collection first: Collections, in the Go menu.";
    assert_eq!(said, [line]);
    assert!(line.starts_with("Open a collection first"));
}

#[test]
fn collect_adds_to_collected_and_says_what_was_there() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    focus(&mut app, "a.txt");
    let said = run(&mut app, &mut runtime, ids::COLLECT);
    assert_eq!(said, ["Added 1 to Collected."]);
    let said = run(&mut app, &mut runtime, ids::COLLECT);
    assert_eq!(said, ["Added 0 to Collected. 1 was there already."]);
}

#[test]
fn the_collections_list_says_when_there_are_none() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let said = run(&mut app, &mut runtime, ids::COLLECTIONS);
    let line = "No collections yet. Save as collection makes one.";
    assert_eq!(said, [line]);
    assert_eq!(cells("No collections yet."), 19);
}

#[test]
fn a_saved_search_is_listed_as_a_live_collection_and_runs_on_open() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let query = diroxide_search::SearchQuery::everything(fixture.root.clone());
    let saved = diroxide_search::Saved::search("Large images", &query, app.clock.as_ref());
    saved
        .save(&fixture.state.join(diroxide_search::SAVED_FOLDER))
        .unwrap();
    let said = run(&mut app, &mut runtime, ids::COLLECTIONS);
    let words = "Large images, saved search, runs on open";
    assert_eq!(cells(words), 40);
    assert_eq!(top_rows(&app)[0].label, words);
    // No collection, so no rename and remove rows.
    assert_eq!(top_rows(&app).len(), 1);
    assert!(said[0].starts_with("Collections, 1 list"));
    let effects = app.accept();
    let said = settle(&mut app, &mut runtime, effects);
    assert!(
        said.first()
            .is_some_and(|l| l.starts_with("Running Large images")),
        "{said:?}"
    );
    assert_eq!(app.list_kind(), Some(&ListKind::Search));
}

#[test]
fn rename_and_remove_a_collection_from_the_collections_list() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let collections = diroxide_search::Collections::in_state_folder(&fixture.state);
    let item = fixture.root.join("a.txt").unwrap();
    collections
        .add("Trip photos", [item], app.clock.as_ref())
        .unwrap();

    run(&mut app, &mut runtime, ids::COLLECTIONS);
    focus_row(&mut app, RENAME_ROW);
    let effects = app.accept();
    let said = settle(&mut app, &mut runtime, effects);
    assert!(said[0].starts_with("Rename which collection"), "{said:?}");
    let effects = app.accept();
    let said = settle(&mut app, &mut runtime, effects);
    assert!(said[0].starts_with("New name for Trip photos"), "{said:?}");
    let said = typed(&mut app, &mut runtime, "Trip 2026");
    assert_eq!(said, ["Renamed Trip photos to Trip 2026."]);

    run(&mut app, &mut runtime, ids::COLLECTIONS);
    focus_row(&mut app, REMOVE_ROW);
    let effects = app.accept();
    settle(&mut app, &mut runtime, effects);
    let effects = app.accept();
    let said = settle(&mut app, &mut runtime, effects);
    assert!(
        said[0].starts_with("Remove collection Trip 2026? No is the default."),
        "{said:?}"
    );
    // Escape: nothing changes.
    let effects = app.dialog_escape();
    let said = settle(&mut app, &mut runtime, effects);
    assert_eq!(said, ["Nothing removed; Trip 2026 stays."]);
    assert!(collections.find("Trip 2026").is_some());
    assert!(exists(&fixture, "a.txt"));
}

#[test]
fn the_flat_view_lists_every_file_below_and_turns_off() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let said = run(&mut app, &mut runtime, ids::FLAT_VIEW);
    assert_eq!(said, ["Flat view of work, Start the flat view, 1 of 4"]);
    let labels: Vec<String> = top_rows(&app).into_iter().map(|r| r.label).collect();
    assert_eq!(
        labels,
        [
            "Start the flat view",
            "Depth: every level",
            "Files only: yes",
            "Hidden files: left out"
        ]
    );

    // A setting changes and is said as the form opens on it.
    focus_row(&mut app, "files-only");
    let effects = app.accept();
    let said = settle(&mut app, &mut runtime, effects);
    assert_eq!(
        said,
        ["Flat view of work, Files only: no, folders too, 3 of 4"]
    );
    let effects = app.accept();
    settle(&mut app, &mut runtime, effects);

    focus_row(&mut app, "start");
    let effects = app.accept();
    let said = settle(&mut app, &mut runtime, effects);
    let done = "Flat view on, 3 files in 3 folders.";
    assert_eq!(said, ["Flat view of work: listing files only", done]);
    assert_eq!(cells("Flat view on, 14 files in 4 folders"), 35);
    assert_eq!(app.list_kind(), Some(&ListKind::Flat));
    let mut labels: Vec<String> = top_rows(&app).into_iter().map(|r| r.label).collect();
    labels.sort();
    assert_eq!(labels, ["a.txt", "one.txt", "two.txt"]);

    // The refining filter matches the folder text after the name too:
    // "*deep*" names no file here, only the folder two.txt is in.
    let said = press(&mut app, &mut runtime, "ctrl+s");
    assert_eq!(said, ["Refine results, empty"]);
    let said = typed(&mut app, &mut runtime, "*deep*");
    let line = "Refined: 1 of 3 shown";
    assert_eq!(said, [line]);
    assert_eq!(cells(line), 21);
    let labels: Vec<String> = top_rows(&app).into_iter().map(|r| r.label).collect();
    assert_eq!(labels, ["two.txt"]);
    let said = press(&mut app, &mut runtime, "ctrl+s");
    assert_eq!(said, ["Refine results: *deep*"]);
    let said = typed(&mut app, &mut runtime, "one*");
    assert_eq!(said, ["Refined: 1 of 3 shown"], "a name still matches");

    let said = run(&mut app, &mut runtime, ids::FLAT_VIEW);
    assert_eq!(said, ["Flat view off. work."]);
    assert_eq!(cells("Flat view off. work."), 20);
    assert!(app.dialogs.is_empty());
}

/// Move out of a flat view asks "Keep folders, or all in one folder?" on
/// Keep folders; Keep folders makes b/deep in the other panel's folder
/// and moves each file into its own folder (lane AS).
#[test]
fn moving_out_of_a_flat_view_keeps_the_folders_first() {
    let fixture = fixture();
    let out = fixture.root.parent().unwrap().join("out").unwrap();
    fs::create_dir_all(out.to_string()).unwrap();
    let mut options = AppOptions::new(fixture.root.clone(), out.clone());
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    let paths = Paths::new(fixture.state.join("config"), fixture.state.clone());
    let mut runtime = crate::test_doors::local().with_paths(paths);
    let start = app.start();
    settle(&mut app, &mut runtime, start);

    run(&mut app, &mut runtime, ids::FLAT_VIEW);
    focus_row(&mut app, "start");
    let effects = app.accept();
    settle(&mut app, &mut runtime, effects);
    // Mark every row: two.txt, two levels down, moves too (alpha 6).
    for _ in 0..3 {
        press(&mut app, &mut runtime, "space");
    }

    let said = press(&mut app, &mut runtime, "f6");
    assert_eq!(cells(KEEP_OR_ONE), 35);
    assert_eq!(
        said,
        [format!(
            "{KEEP_OR_ONE}, Keep folders, as below the flat view, 1 of 2"
        )]
    );
    for row in top_rows(&app) {
        assert!(cells(&row.label) <= 40, "{}", row.label);
    }
    // Escape does nothing and says so.
    let effects = app.dialog_escape();
    let said = settle(&mut app, &mut runtime, effects);
    assert_eq!(said, ["Nothing moved."]);
    assert!(app.results_shown());

    press(&mut app, &mut runtime, "f6");
    let effects = app.accept();
    let mut said = settle(&mut app, &mut runtime, effects);
    // The plan is confirmed as any move's is.
    if app.dialog_purpose().is_some() && !app.results_shown() {
        let effects = app.handle(AppEvent::Key(Key::parse("y").unwrap()));
        said.extend(settle(&mut app, &mut runtime, effects));
    }
    let landed = |path: &[&str]| {
        let mut place = out.clone();
        for name in path {
            place = place.join(name).unwrap();
        }
        Path::new(&place.to_string()).exists()
    };
    assert!(landed(&["a.txt"]), "{said:?}");
    assert!(landed(&["b", "one.txt"]), "b is made in out: {said:?}");
    assert!(
        landed(&["b", "deep", "two.txt"]),
        "every level is made: {said:?}"
    );
    assert!(!exists(&fixture, "a.txt"));
}

/// Copy out of a flat view keeps the folders too, three levels deep, and
/// asks about a name already taken rather than write over it; its undo
/// takes the copies and the folders it made away (alpha 6, lane FA).
#[test]
fn copying_out_of_a_flat_view_keeps_folders_three_levels_deep() {
    let fixture = fixture();
    let work = Path::new(&fixture.root.to_string()).to_path_buf();
    fs::create_dir_all(work.join("b").join("deep").join("c")).unwrap();
    fs::write(work.join("b").join("deep").join("c").join("three.txt"), "3").unwrap();
    let out_dir = work.parent().unwrap().join("out");
    // A name already taken in the destination: the job asks.
    fs::create_dir_all(&out_dir).unwrap();
    fs::write(out_dir.join("a.txt"), "already here").unwrap();
    let out = Place::parse(&out_dir.to_string_lossy()).unwrap();
    let mut options = AppOptions::new(fixture.root.clone(), out.clone());
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    let paths = Paths::new(fixture.state.join("config"), fixture.state.clone());
    let mut runtime = crate::test_doors::local().with_paths(paths);
    let start = app.start();
    settle(&mut app, &mut runtime, start);

    run(&mut app, &mut runtime, ids::FLAT_VIEW);
    focus_row(&mut app, "start");
    let effects = app.accept();
    settle(&mut app, &mut runtime, effects);
    for _ in 0..4 {
        press(&mut app, &mut runtime, "space");
    }
    let said = press(&mut app, &mut runtime, "f5");
    assert!(said[0].starts_with(KEEP_OR_ONE), "{said:?}");
    let effects = app.accept();
    let mut said = settle(&mut app, &mut runtime, effects);
    // Any question on the way (the plan, the taken name): the plan's
    // Yes, and Skip for the name taken, so nothing is written over.
    for _ in 0..4 {
        if app.dialogs.is_empty() || app.results_shown() && app.dialog_purpose().is_none() {
            break;
        }
        // The name taken: a choice list, where s goes to a Skip row.
        let keys: &[&str] = if matches!(app.dialogs.last(), Some((_, Dialog::Question { .. }))) {
            &["s", "enter"]
        } else {
            &["y"]
        };
        for key in keys {
            let effects = app.handle(AppEvent::Key(Key::parse(key).unwrap()));
            said.extend(settle(&mut app, &mut runtime, effects));
        }
    }
    let three = out_dir.join("b").join("deep").join("c").join("three.txt");
    assert!(three.exists(), "three levels made: {said:?}");
    assert!(out_dir.join("b").join("one.txt").exists(), "{said:?}");
    assert_eq!(
        fs::read_to_string(out_dir.join("a.txt")).unwrap(),
        "already here",
        "a name taken is never written over"
    );
    assert!(exists(&fixture, "a.txt"), "a copy leaves the source");
    // Undo takes the copies and the folders made away.
    close(&mut app, &mut runtime);
    let undone = run(&mut app, &mut runtime, ids::UNDO);
    if app.dialog_purpose().is_some() {
        let effects = app.handle(AppEvent::Key(Key::parse("y").unwrap()));
        settle(&mut app, &mut runtime, effects);
    }
    // What the undo's own report kept back, and every path left in the
    // destination and in the work folder: the said lines alone do not
    // carry a skip's words, so a failure here names what stayed and why
    // (lane MC, after CI failed on macOS only).
    let why = undo_record(&app);
    let left = format!(
        "said {undone:?}; {why}; left in out: {:?}; left in work: {:?}",
        left_in(&out_dir),
        left_in(&work)
    );
    assert!(!three.exists(), "{left}");
    assert!(!out_dir.join("b").exists(), "the folders made go: {left}");
    assert!(out_dir.join("a.txt").exists(), "{left}");
    // Three copies went to the trash; the folders removed are not copies.
    let line = "Undid copy: 3 copies are in the trash";
    assert!(undone.iter().any(|said| said == line), "{left}");
    assert_eq!(cells(line), 37);
}

/// Every path under `dir`, relative to it with `/` between names, files
/// and folders alike, sorted; hidden names included, since a file the
/// system adds is what a kept folder may hold.
fn left_in(dir: &Path) -> Vec<String> {
    fn walk(base: &Path, dir: &Path, found: &mut Vec<String>) {
        let Ok(items) = fs::read_dir(dir) else {
            return;
        };
        for item in items.flatten() {
            let path = item.path();
            let relative = path
                .strip_prefix(base)
                .map_or_else(|_| path.clone(), Path::to_path_buf);
            let words: Vec<String> = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            let is_folder = item.file_type().is_ok_and(|kind| kind.is_dir());
            found.push(if is_folder {
                format!("{}/", words.join("/"))
            } else {
                words.join("/")
            });
            if is_folder {
                walk(base, &path, found);
            }
        }
    }
    let mut found = Vec::new();
    walk(dir, dir, &mut found);
    found.sort();
    found
}

/// The newest finished job's own words: its summary, then what it
/// skipped, failed and warned of, each "name: reason".
fn undo_record(app: &App) -> String {
    app.jobs.history().last().map_or_else(
        || "no job finished".to_owned(),
        |job| {
            format!(
                "undo job: {}; skipped {:?}; failed {:?}; warnings {:?}; done {}",
                job.summary, job.skipped, job.failed, job.warnings, job.done
            )
        },
    )
}

#[test]
fn the_flat_view_takes_a_depth() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    run(&mut app, &mut runtime, ids::FLAT_VIEW);
    focus_row(&mut app, "depth");
    let effects = app.accept();
    let said = settle(&mut app, &mut runtime, effects);
    assert!(
        said[0].starts_with("Depth, empty or 0 for every level"),
        "{said:?}"
    );
    let said = typed(&mut app, &mut runtime, "two");
    assert_eq!(
        said,
        ["Depth is a number of levels: 1 for this folder's files."]
    );
    let said = typed(&mut app, &mut runtime, "1");
    assert_eq!(said, ["Flat view of work, Depth: 1 level, 2 of 4"]);
    focus_row(&mut app, "start");
    let effects = app.accept();
    let said = settle(&mut app, &mut runtime, effects);
    assert_eq!(said[1], "Flat view on, 1 file in 1 folder.");
}

#[test]
fn a_stopped_flat_view_says_where_it_stopped() {
    let summary_words = {
        let fixture = fixture();
        let control = diroxide_search::SearchControl::new();
        control.cancel();
        let registry = diroxide_vfs::Registry::with_local();
        let mut sink = diroxide_search::FnSink(|_| {});
        let summary = diroxide_search::flat_view(
            &fixture.root,
            &FlatOptions::new(),
            &registry,
            &control,
            &mut sink,
        )
        .unwrap();
        summary.on_words()
    };
    assert!(summary_words.starts_with("Stopped at "), "{summary_words}");
    assert_eq!(cells("Stopped at 4,200 entries"), 24);
}

#[test]
fn recent_files_are_kept_listed_newest_first_and_cleared() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let said = run(&mut app, &mut runtime, ids::RECENT_FILES);
    assert_eq!(said, ["Recent: no files."]);

    // F4 on a file asks for it to be kept; the editor is not started
    // here, only the ask is made.
    focus(&mut app, "a.txt");
    let asks = press_keeping(&mut app, "f4");
    assert_eq!(asks.len(), 1, "{asks:?}");
    assert!(matches!(
        &asks[0],
        ListsAsk::Record {
            action: RecentAction::Edited,
            ..
        }
    ));
    for ask in asks {
        app.lists_ask(ask);
    }
    settle(&mut app, &mut runtime, Vec::new());

    // Enter on a file in a list from diro - is kept too: the program is
    // not started here.
    let one = fixture.root.join("b").unwrap().join("one.txt").unwrap();
    let effects = app.open_place_list("Standard input", "1 path from standard input", vec![one]);
    settle(&mut app, &mut runtime, effects);
    let asks = press_keeping(&mut app, "enter");
    assert_eq!(asks.len(), 1, "{asks:?}");
    assert!(matches!(
        &asks[0],
        ListsAsk::Record {
            action: RecentAction::Opened,
            ..
        }
    ));
    close(&mut app, &mut runtime);
    for ask in asks {
        app.lists_ask(ask);
    }
    settle(&mut app, &mut runtime, Vec::new());

    let said = run(&mut app, &mut runtime, ids::RECENT_FILES);
    let start = "Recent: 2 files, newest one.txt, today";
    // The list from diro - was there first, once this session.
    assert_eq!(said, [start, "Replaces the search results."]);
    assert!(cells(start) <= 40);
    let rows = top_rows(&app);
    assert_eq!(rows[0].label, "one.txt");
    assert_eq!(rows[0].details[0], "opened today, 10:00 AM");
    assert_eq!(rows[1].label, "a.txt");
    assert_eq!(rows[1].details[0], "edited today, 10:00 AM");

    let said = run(&mut app, &mut runtime, ids::RECENT_CLEAR);
    assert_eq!(said, ["Cleared 2 recent files."]);
    assert!(app.dialogs.is_empty());
    close(&mut app, &mut runtime);
    let said = run(&mut app, &mut runtime, ids::RECENT_FILES);
    assert_eq!(said, ["Recent: no files."]);
    close(&mut app, &mut runtime);

    // F3 views a file and is never kept (question 138).
    focus(&mut app, "a.txt");
    assert!(press_keeping(&mut app, "f3").is_empty(), "F3 is never kept");
}

#[test]
fn recent_files_off_keeps_nothing_and_says_so() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    app.settings.recent_files = false;
    focus(&mut app, "a.txt");
    assert!(
        press_keeping(&mut app, "f4").is_empty(),
        "nothing kept while the setting is off"
    );
    let said = run(&mut app, &mut runtime, ids::RECENT_FILES);
    let line = "Recent files are off in Settings.";
    assert_eq!(said, [line]);
    assert_eq!(cells(line), 33);
}

#[test]
fn a_list_of_places_opens_in_the_lister_for_diro_dash() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let places = vec![
        fixture.root.join("a.txt").unwrap(),
        fixture.root.join("b").unwrap(),
        fixture.root.join("gone.txt").unwrap(),
    ];
    let start = "3 paths from standard input";
    assert_eq!(cells(start), 27);
    let effects = app.open_place_list("Standard input", start, places);
    let said = settle(&mut app, &mut runtime, effects);
    assert_eq!(said, ["3 paths from standard input, 1 missing"]);
    assert_eq!(top_rows(&app).len(), 3);
    let effects = app.open_place_list("Standard input", start, Vec::new());
    let said = settle(&mut app, &mut runtime, effects);
    assert_eq!(said, ["3 paths from standard input: nothing to list."]);
}

/// `diro -` asks for its list before the frontend starts the app; the
/// start opens it over the panels (lane AS).
#[test]
fn a_list_asked_for_at_start_opens_after_the_panels() {
    let fixture = fixture();
    let mut options = AppOptions::new(fixture.root.clone(), fixture.root.clone());
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    let paths = Paths::new(fixture.state.join("config"), fixture.state.clone());
    let mut runtime = crate::test_doors::local().with_paths(paths);
    let places = vec![
        fixture.root.join("a.txt").unwrap(),
        fixture.root.join("b").unwrap(),
        fixture.root.join("gone.txt").unwrap(),
    ];
    app.open_place_list_at_start("Standard input", "3 paths from standard input", places);
    let start = app.start();
    let said = settle(&mut app, &mut runtime, start);
    let line = "3 paths from standard input, 1 missing";
    assert_eq!(said.iter().filter(|s| *s == line).count(), 1, "{said:?}");
    assert_eq!(cells(line), 38);
    // The panel's arrival line first, the list's start line after it
    // (ruling R44).
    let leaf = format!("{}, ", fixture.root.name().unwrap());
    let arrival = said.iter().position(|s| s.starts_with(&leaf));
    let start = said.iter().position(|s| s == line);
    assert!(arrival.is_some() && arrival < start, "{said:?}");
    assert!(app.results_shown());
    assert_eq!(top_rows(&app).len(), 3);
}

/// A panel that cannot list at start still opens `diro -`'s list, once,
/// after the panel's failure is said.
#[test]
fn a_list_asked_for_at_start_opens_once_when_the_panel_fails() {
    let fixture = fixture();
    let missing = fixture.root.join("no-such-folder").unwrap();
    let mut options = AppOptions::new(missing.clone(), missing);
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    let paths = Paths::new(fixture.state.join("config"), fixture.state.clone());
    let mut runtime = crate::test_doors::local().with_paths(paths);
    let places = vec![fixture.root.join("a.txt").unwrap()];
    app.open_place_list_at_start("Standard input", "1 path from standard input", places);
    let start = app.start();
    let said = settle(&mut app, &mut runtime, start);
    let line = "1 path from standard input";
    let opened = said.iter().filter(|s| s.starts_with(line)).count();
    assert_eq!(opened, 1, "{said:?}");
    assert!(app.results_shown(), "{said:?}");
}

#[test]
fn save_as_collection_keeps_the_list_on_the_screen() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let places = vec![
        fixture.root.join("a.txt").unwrap(),
        fixture.root.join("b").unwrap(),
    ];
    let effects = app.open_place_list("Standard input", "2 paths from standard input", places);
    settle(&mut app, &mut runtime, effects);
    let said = run(&mut app, &mut runtime, ids::SAVE_AS_COLLECTION);
    assert_eq!(said, ["Collection name for 2 items, empty"]);
    let said = typed(&mut app, &mut runtime, "From a shell");
    assert_eq!(said, ["Added 2 to From a shell."]);
    // The list stays on the screen after the name, so a second save
    // keeps it again; with no list, the panel's focused entry.
    assert!(app.results_shown());
    let said = run(&mut app, &mut runtime, ids::SAVE_AS_COLLECTION);
    assert_eq!(said, ["Collection name for 2 items, empty"]);
    close(&mut app, &mut runtime);
    let said = run(&mut app, &mut runtime, ids::SAVE_AS_COLLECTION);
    close(&mut app, &mut runtime);
    assert_eq!(
        said,
        ["Collection name for 1 item, empty"],
        "the panel's focused entry"
    );
    assert_eq!(cells(NOTHING_TO_SAVE), 36);
}

/// Runs a command the way the owner does over an open list: the palette
/// opens on top of the lister, its row is chosen and Enter runs it.
fn through_palette(app: &mut App, runtime: &mut Runtime, id: &CommandId) -> Vec<String> {
    let effects = app.handle(AppEvent::Command(Command::new(ids::PALETTE)));
    settle(app, runtime, effects);
    match app.dialogs.last_mut() {
        Some((
            _,
            Dialog::Edit {
                candidates: Some(list),
                in_list,
                ..
            },
        )) => {
            assert!(list.focus_id(id.as_str()), "no palette row {id:?}");
            *in_list = true;
        }
        _ => panic!("the palette did not open"),
    }
    let effects = app.accept();
    settle(app, runtime, effects)
}

#[test]
fn the_palette_saves_collects_and_removes_missing_over_an_open_list() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let places = vec![
        fixture.root.join("a.txt").unwrap(),
        fixture.root.join("b").unwrap(),
    ];
    let effects = app.open_place_list("Standard input", "2 paths from standard input", places);
    settle(&mut app, &mut runtime, effects);

    // Save as collection keeps the list's two rows, not the panel's entry.
    let said = through_palette(&mut app, &mut runtime, &ids::SAVE_AS_COLLECTION);
    let line = "Collection name for 2 items, empty";
    assert_eq!(said, [line]);
    assert_eq!(cells(line), 34);
    let said = typed(&mut app, &mut runtime, "From a shell");
    assert_eq!(said, ["Added 2 to From a shell."]);
    assert!(app.results_shown(), "the list stays on the screen");

    // Collect takes the focused row.
    let said = through_palette(&mut app, &mut runtime, &ids::COLLECT);
    let line = "Added 1 to Collected.";
    assert_eq!(said, [line]);
    assert_eq!(cells(line), 21);
    assert!(app.results_shown());

    // Remove missing items, over a collection with a gone item.
    close(&mut app, &mut runtime);
    let collections = diroxide_search::Collections::in_state_folder(&fixture.state);
    let gone = fixture.root.join("gone.txt").unwrap();
    collections
        .add("Trip photos", [gone], app.clock.as_ref())
        .unwrap();
    run(&mut app, &mut runtime, ids::COLLECTIONS);
    focus_row(&mut app, "Trip photos");
    let effects = app.accept();
    settle(&mut app, &mut runtime, effects);
    let said = through_palette(&mut app, &mut runtime, &ids::COLLECTION_REMOVE_MISSING);
    let line = "Removed 1 from Trip photos. The file was not touched. List is empty.";
    assert_eq!(said, [line]);
    assert!(app.results_shown());
    assert!(top_rows(&app).is_empty());
}

#[test]
fn the_results_actions_list_offers_save_as_collection() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let places = vec![fixture.root.join("a.txt").unwrap()];
    let effects = app.open_place_list("Standard input", "1 path from standard input", places);
    settle(&mut app, &mut runtime, effects);
    press(&mut app, &mut runtime, "shift+f10");
    let labels: Vec<String> = top_rows(&app).into_iter().map(|r| r.label).collect();
    assert!(
        labels.iter().any(|l| l == "Save as collection"),
        "{labels:?}"
    );
    assert!(labels.iter().any(|l| l == "Collect"), "{labels:?}");
    assert!(!labels.iter().any(|l| l == "Remove missing items"));
    focus_row(&mut app, ids::SAVE_AS_COLLECTION.as_str());
    let effects = app.accept();
    let said = settle(&mut app, &mut runtime, effects);
    assert_eq!(said, ["Collection name for 1 item, empty"]);
}

#[test]
fn without_a_state_folder_the_lists_say_so() {
    let fixture = fixture();
    let mut options = AppOptions::new(fixture.root.clone(), fixture.root.clone());
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    let mut runtime = crate::test_doors::local();
    let start = app.start();
    settle(&mut app, &mut runtime, start);
    let said = run(&mut app, &mut runtime, ids::COLLECTIONS);
    assert_eq!(said, ["Lists need a state folder, and this run has none."]);
}

#[test]
fn every_purpose_has_a_name() {
    let root = Place::parse(env!("CARGO_MANIFEST_DIR")).unwrap();
    let wants = [
        ListsWants::Collections {
            side: Side::Left,
            purpose: ListPurpose::Open,
        },
        ListsWants::SaveName { places: Vec::new() },
        ListsWants::RenameName { old: String::new() },
        ListsWants::RemoveCollection {
            side: Side::Left,
            name: String::new(),
            path: PathBuf::new(),
        },
        ListsWants::FlatForm {
            side: Side::Left,
            root: root.clone(),
            options: FlatOptions::new(),
        },
        ListsWants::FlatDepth {
            side: Side::Left,
            root,
            options: FlatOptions::new(),
        },
    ];
    let names: Vec<&str> = wants.iter().map(ListsWants::purpose).collect();
    assert_eq!(
        names,
        [
            "Collections",
            "CollectionName",
            "CollectionRename",
            "CollectionRemove",
            "FlatView",
            "FlatViewDepth"
        ]
    );
}

/// The rows of the open results list, each spoken whole.
fn spoken_rows(app: &App) -> Vec<String> {
    top_rows(app).iter().map(ListRow::spoken).collect()
}

/// The open list's rows rebuilt from its hits: the refining filter set
/// and taken off again.
fn rebuilt_rows(app: &mut App, runtime: &mut Runtime) -> Vec<String> {
    press(app, runtime, "ctrl+s");
    typed(app, runtime, "*");
    press(app, runtime, "ctrl+s");
    typed(app, runtime, "");
    spoken_rows(app)
}

/// The flat view's rows drop the flat view's own folder (alpha 6, lane
/// FA): "two.txt, in b/deep", a file directly in it its name alone; a
/// streamed row equals the same hit's row rebuilt.
#[test]
fn a_flat_views_rows_say_the_folders_below_it_only() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    run(&mut app, &mut runtime, ids::FLAT_VIEW);
    focus_row(&mut app, "start");
    let effects = app.accept();
    settle(&mut app, &mut runtime, effects);
    let mut streamed = spoken_rows(&app);
    streamed.sort();
    let sizes: Vec<String> = streamed.clone();
    assert_eq!(sizes.len(), 3);
    assert!(sizes[0].starts_with("a.txt"), "{sizes:?}");
    assert!(!sizes[0].contains(", in "), "directly in it: {sizes:?}");
    assert!(sizes[1].starts_with("one.txt, in b,"), "{sizes:?}");
    assert!(sizes[2].starts_with("two.txt, in b/deep,"), "{sizes:?}");
    assert!(
        sizes.iter().all(|row| !row.contains("in work")),
        "{sizes:?}"
    );
    assert_eq!(cells("two.txt, in b/deep"), 18);
    let mut rebuilt = rebuilt_rows(&mut app, &mut runtime);
    rebuilt.sort();
    assert_eq!(rebuilt, streamed, "a streamed row equals its rebuilt row");
    // The filter matches the folder words the row says.
    press(&mut app, &mut runtime, "ctrl+s");
    let said = typed(&mut app, &mut runtime, "*work*");
    assert_eq!(
        said,
        ["Refined: 0 of 3 shown"],
        "the root's name is not said"
    );
}

/// A collection's rows keep their own words, and a streamed row equals
/// its rebuilt row, "missing" included.
#[test]
fn a_collections_streamed_rows_equal_its_rebuilt_rows() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let collections = diroxide_search::Collections::in_state_folder(&fixture.state);
    let places = [
        fixture.root.join("a.txt").unwrap(),
        fixture.root.join("gone.txt").unwrap(),
    ];
    collections
        .add("Trip photos", places, app.clock.as_ref())
        .unwrap();
    run(&mut app, &mut runtime, ids::COLLECTIONS);
    let effects = app.accept();
    settle(&mut app, &mut runtime, effects);
    let streamed = spoken_rows(&app);
    assert_eq!(streamed.len(), 2);
    assert!(streamed[1].starts_with("gone.txt, missing"), "{streamed:?}");
    // Not a flat view: the whole folder, as before.
    let folder = format!("in {}", fixture.root);
    assert!(streamed[0].contains(&folder), "{streamed:?}");
    assert_eq!(rebuilt_rows(&mut app, &mut runtime), streamed);
}

/// A search's streamed rows equal its rebuilt rows, and keep the start's
/// own name: "two.txt, in work/b/deep" (every other list's words stay).
#[test]
fn a_searchs_streamed_rows_equal_its_rebuilt_rows() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let query = diroxide_search::SearchQuery::names(fixture.root.clone(), "*.txt");
    let effects = app.start_query_search(query, None);
    settle(&mut app, &mut runtime, effects);
    assert_eq!(app.list_kind(), Some(&ListKind::Search));
    let mut streamed = spoken_rows(&app);
    streamed.sort();
    assert_eq!(streamed.len(), 3, "{streamed:?}");
    assert!(
        streamed[2].starts_with("two.txt, in work/b/deep"),
        "{streamed:?}"
    );
    let mut rebuilt = rebuilt_rows(&mut app, &mut runtime);
    rebuilt.sort();
    assert_eq!(rebuilt, streamed);
}

/// The flat view's settings come back while `flat.remember` is on, for
/// the session only; with it off the form starts fresh.
#[test]
fn the_flat_views_settings_are_remembered_for_the_session() {
    for remember in [true, false] {
        let fixture = fixture();
        let mut options = AppOptions::new(fixture.root.clone(), fixture.root.clone());
        options.settings.dialog_settle_ms = 0;
        options.settings.flat.remember = remember;
        let mut app = App::new(options);
        let paths = Paths::new(fixture.state.join("config"), fixture.state.clone());
        let mut runtime = crate::test_doors::local().with_paths(paths);
        let start = app.start();
        settle(&mut app, &mut runtime, start);
        run(&mut app, &mut runtime, ids::FLAT_VIEW);
        focus_row(&mut app, "files-only");
        let effects = app.accept();
        settle(&mut app, &mut runtime, effects);
        focus_row(&mut app, "start");
        let effects = app.accept();
        settle(&mut app, &mut runtime, effects);
        run(&mut app, &mut runtime, ids::FLAT_VIEW);
        assert!(app.dialogs.is_empty(), "flat view off");
        run(&mut app, &mut runtime, ids::FLAT_VIEW);
        let files = top_rows(&app)
            .into_iter()
            .find(|row| row.id == "files-only")
            .unwrap()
            .label;
        let want = if remember {
            "Files only: no, folders too"
        } else {
            "Files only: yes"
        };
        assert_eq!(files, want, "remember {remember}");
    }
}

/// A large collection is checked in batches: the list is open from the
/// start, the count line comes with the last batch, and Escape's stop
/// ends the checking with the count so far.
#[test]
fn a_collections_items_are_checked_in_batches_and_a_stop_ends_it() {
    let fixture = fixture();
    let (mut app, mut runtime) = started(&fixture);
    let collections = diroxide_search::Collections::in_state_folder(&fixture.state);
    let places: Vec<Place> = (0..120)
        .map(|n| fixture.root.join(&format!("gone{n}.txt")).unwrap())
        .chain([fixture.root.join("a.txt").unwrap()])
        .collect();
    collections.add("Big", places, app.clock.as_ref()).unwrap();
    run(&mut app, &mut runtime, ids::COLLECTIONS);
    let effects = app.accept();
    let said = settle(&mut app, &mut runtime, effects);
    assert_eq!(said[0], "Big, checking 121 items");
    assert_eq!(
        said.last().unwrap(),
        "Big, collection, 121 items, 120 missing."
    );
    assert_eq!(top_rows(&app).len(), 121);
    let stopped = items_checked_line("Big", 50, 2_000, 50, 0, true);
    assert_eq!(stopped, "Big: stopped, 50 of 2,000 items checked.");
    assert_eq!(cells(&stopped), 40);
    // Escape's stop between two batches.
    close(&mut app, &mut runtime);
    let places: Vec<Place> = (0..3_000)
        .map(|n| fixture.root.join(&format!("many{n}.txt")).unwrap())
        .collect();
    collections.add("Many", places, app.clock.as_ref()).unwrap();
    run(&mut app, &mut runtime, ids::COLLECTIONS);
    let at = top_rows(&app).iter().position(|r| r.id == "Many").unwrap();
    assert!(app.focus_dialog_row(at));
    let effects = app.accept();
    runtime.carry_out(&mut app, effects);
    // The list opens, and its checking starts: then the stop.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while app.list_kind() != Some(&ListKind::Collection("Many".to_owned()))
        && std::time::Instant::now() < deadline
    {
        for event in runtime.wait(std::time::Duration::from_millis(20)) {
            let effects = app.handle(event);
            runtime.carry_out(&mut app, effects);
        }
    }
    app.request(Request::StopSearch);
    let said = settle(&mut app, &mut runtime, Vec::new());
    let last = said.last().cloned().unwrap_or_default();
    assert!(last.starts_with("Many: stopped, "), "{said:?}");
    assert!(top_rows(&app).len() < 3_000, "the checking stopped");
}
