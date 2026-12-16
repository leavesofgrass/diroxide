//! The extended-attribute editor in the app, over the fake provider
//! serving the local places, so nothing a test does reaches the owner's
//! files: the list and its rows, a value shown in the editor's own list,
//! Add, Edit value and Remove each as one job with one undo, and every
//! safety line as a test. Every quoted line is checked with its cells.

use std::sync::Arc;

use diroxide_core::{Command, CommandId, Effect, FixedClock, Place, Timestamp, UtcOffset};
use diroxide_ops::FakeProvider;
use diroxide_vfs::Registry;

use super::*;
use crate::app::AppOptions;
use crate::runtime::Runtime;

fn local(path: &str) -> Place {
    if cfg!(windows) {
        Place::parse(&format!("D:{}", path.replace('/', "\\"))).unwrap()
    } else {
        Place::parse(path).unwrap()
    }
}

/// A folder with f1.txt, which carries a text note and four bytes, and
/// f2.txt, which carries nothing.
fn folder() -> FakeProvider {
    let fake = FakeProvider::new();
    fake.add_folder(&local("/docs"));
    fake.add_file(&local("/docs/f1.txt"), b"one");
    fake.add_file(&local("/docs/f2.txt"), b"two");
    let file = local("/docs/f1.txt");
    fake.set_extended_now(&file, "user.note", b"hello there!");
    fake.set_extended_now(&file, "user.icon", &[0, 159, 146, 150]);
    fake
}

fn started(fake: &FakeProvider) -> (App, Runtime) {
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    let mut options = AppOptions::new(local("/docs"), local("/docs"));
    options.clock = Arc::new(FixedClock::new(
        Timestamp::from_civil(2026, 11, 28, 18, 0, 0, UtcOffset::UTC).unwrap(),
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

fn labels(app: &App) -> Vec<String> {
    match app.dialogs.last() {
        Some((_, Dialog::Choose { list, .. })) => {
            list.rows().iter().map(|row| row.label.clone()).collect()
        }
        _ => Vec::new(),
    }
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

/// Types into the field on top and presses Enter.
fn typed(app: &mut App, runtime: &mut Runtime, text: &str) -> Vec<String> {
    match app.dialogs.last_mut() {
        Some((_, Dialog::Edit { field, .. })) => field.set_text(text),
        _ => panic!("no field on top"),
    }
    run(app, runtime, ids::ACCEPT)
}

fn field_text(app: &App) -> String {
    match app.dialogs.last() {
        Some((_, Dialog::Edit { field, .. })) => field.text().to_owned(),
        _ => panic!("no field on top"),
    }
}

fn focus_entry(app: &mut App, name: &str) {
    let side = app.active;
    assert!(
        app.panel_mut(side).list_mut().focus_id(name),
        "no entry {name}"
    );
}

fn cells(line: &str, n: usize) {
    assert_eq!(line.chars().count(), n, "{line}");
}

/// Opens the list of f1.txt's items.
fn opened(app: &mut App, runtime: &mut Runtime) -> Vec<String> {
    focus_entry(app, "f1.txt");
    run(app, runtime, ids::FILE_EXTENDED)
}

#[test]
fn the_list_names_the_file_and_its_rows_put_the_name_first() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    let said = opened(&mut app, &mut runtime);
    assert_eq!(said[0], "Reading attributes of f1.txt");
    cells(&said[0], 28);
    assert_eq!(app.dialog_purpose(), Some("ExtendedItems"));
    let title = "Extended attributes of f1.txt: 2";
    assert!(said.iter().any(|s| s.starts_with(title)), "{said:?}");
    assert_eq!(
        labels(&app),
        [
            "user.icon, bytes, 4 bytes, read only",
            "user.note, text, 12 bytes",
            "Add attribute",
        ]
    );
    // The reading was a job, and it is over.
    assert!(app.jobs.is_empty());
}

#[test]
fn several_marked_opens_the_focused_one_and_says_so_first() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    let side = app.active;
    app.panel_mut(side).list_mut().select_all();
    let said = opened(&mut app, &mut runtime);
    assert_eq!(said[0], "Several marked; showing the focused one.");
    cells(&said[0], 40);
    assert_eq!(said[1], "Reading attributes of f1.txt");
}

#[test]
fn a_text_value_is_shown_in_the_editors_own_list() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    opened(&mut app, &mut runtime);
    enter(&mut app, &mut runtime, "item:user.note");
    assert_eq!(app.dialog_purpose(), Some("ExtendedValue"));
    assert_eq!(
        labels(&app),
        ["Value: hello there!", "Edit value", "Remove attribute"]
    );
    // Bytes: read only, the size first, then hex; no Edit value.
    assert!(said(app.dialog_escape()).is_empty());
    assert_eq!(app.dialog_purpose(), Some("ExtendedItems"));
    enter(&mut app, &mut runtime, "item:user.icon");
    assert_eq!(
        labels(&app),
        [
            "Bytes, read only: 4 bytes",
            "00 9f 92 96",
            "Remove attribute"
        ]
    );
    let refused = run(&mut app, &mut runtime, ids::EXTENDED_EDIT);
    assert_eq!(refused, ["Bytes, read only: user.icon"]);
    cells(&refused[0], 27);
}

#[test]
fn edit_value_shows_the_present_value_and_is_one_job_with_one_undo() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    let file = local("/docs/f1.txt");
    opened(&mut app, &mut runtime);
    enter(&mut app, &mut runtime, "item:user.note");
    enter(&mut app, &mut runtime, "edit");
    assert_eq!(app.dialog_purpose(), Some("ExtendedEditValue"));
    // The field shows what the owner replaces.
    assert_eq!(field_text(&app), "hello there!");
    let said = typed(&mut app, &mut runtime, "goodbye");
    assert_eq!(said[0], "Changing user.note on f1.txt");
    let done = "Changed user.note on f1.txt.";
    cells(done, 28);
    assert!(said.iter().any(|s| s == done), "{said:?}");
    // Everything said, in order: the lane's start line, the shared
    // start line for this kind of job, the result.
    assert_eq!(
        said,
        [
            "Changing user.note on f1.txt",
            "Attribute edit started: 1 item",
            "Changed user.note on f1.txt.",
        ]
    );
    assert_eq!(fake.extended_now(&file, "user.note").unwrap(), b"goodbye");
    // The list was read again, and the focus is back on it.
    assert_eq!(app.dialog_purpose(), Some("ExtendedItems"));
    assert!(labels(&app).contains(&"user.note, text, 7 bytes".to_owned()));
    // One undo, from the panel, puts the old value back.
    app.dialog_escape();
    let undone = run(&mut app, &mut runtime, ids::UNDO);
    assert!(
        undone
            .iter()
            .any(|s| s == "Undid attribute edit: 1 item is back"),
        "{undone:?}"
    );
    assert_eq!(
        fake.extended_now(&file, "user.note").unwrap(),
        b"hello there!"
    );
}

#[test]
fn the_same_value_changes_nothing_and_escape_says_so() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    opened(&mut app, &mut runtime);
    enter(&mut app, &mut runtime, "item:user.note");
    enter(&mut app, &mut runtime, "edit");
    let same = typed(&mut app, &mut runtime, "hello there!");
    assert_eq!(same, ["Same value; nothing was changed."]);
    cells(&same[0], 32);
    let escaped = said(app.dialog_escape());
    assert_eq!(escaped, ["user.note was not changed."]);
    cells(&escaped[0], 26);
    // A value with a line break is not text, and is refused.
    enter(&mut app, &mut runtime, "edit");
    let refused = typed(&mut app, &mut runtime, "a\nb");
    assert_eq!(refused, ["Not text; only text values are written."]);
}

#[test]
fn remove_asks_first_starting_on_no() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    let file = local("/docs/f1.txt");
    opened(&mut app, &mut runtime);
    let asked = run(&mut app, &mut runtime, ids::EXTENDED_REMOVE);
    // The focus is on the first item, user.icon.
    assert_eq!(app.dialog_purpose(), Some("ExtendedRemove"));
    assert!(
        asked[0].starts_with("Remove user.icon from f1.txt? No is the default."),
        "{asked:?}"
    );
    // No: nothing changes.
    let no = run(&mut app, &mut runtime, ids::NO);
    assert_eq!(no, ["user.icon was not removed."]);
    cells(&no[0], 26);
    assert!(fake.extended_now(&file, "user.icon").is_some());
    // From the value's list, then Yes.
    enter(&mut app, &mut runtime, "item:user.note");
    let asked = enter(&mut app, &mut runtime, "remove");
    let question = "Remove user.note from f1.txt?";
    cells(question, 29);
    assert!(asked[0].starts_with(question), "{asked:?}");
    let yes = run(&mut app, &mut runtime, ids::YES);
    let done = "Removed user.note from f1.txt.";
    cells(done, 30);
    assert!(yes.iter().any(|s| s == done), "{yes:?}");
    assert_eq!(fake.extended_now(&file, "user.note"), None);
    assert_eq!(app.dialog_purpose(), Some("ExtendedItems"));
    app.dialog_escape();
    run(&mut app, &mut runtime, ids::UNDO);
    assert_eq!(
        fake.extended_now(&file, "user.note").unwrap(),
        b"hello there!"
    );
}

#[test]
fn add_checks_the_name_and_never_replaces() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    let file = local("/docs/f1.txt");
    opened(&mut app, &mut runtime);
    enter(&mut app, &mut runtime, "add");
    assert_eq!(app.dialog_purpose(), Some("ExtendedAddName"));
    // A name the entry carries points to Edit value.
    let there = typed(&mut app, &mut runtime, "user.note");
    assert_eq!(there, ["Already there: user.note. Use Edit value"]);
    cells(&there[0], 40);
    // A colon, a slash, a backslash, nothing at all.
    for (name, line) in [
        ("user.a:b", "Name has a colon: user.a:b"),
        ("user.a/b", "Name has a slash: user.a/b"),
        ("", "No name typed; nothing was added."),
    ] {
        assert_eq!(typed(&mut app, &mut runtime, name), [line]);
    }
    assert_eq!(app.dialog_purpose(), Some("ExtendedAddName"));
    typed(&mut app, &mut runtime, "user.new");
    assert_eq!(app.dialog_purpose(), Some("ExtendedAddValue"));
    // Another program makes the name before the plan: refused on the
    // fresh listing, and its value stays.
    fake.set_extended_now(&file, "user.new", b"theirs");
    let said = typed(&mut app, &mut runtime, "mine");
    assert_eq!(said[0], "Adding user.new to f1.txt");
    assert!(
        said.iter()
            .any(|s| s == "Already there: user.new. Use Edit value"),
        "{said:?}"
    );
    assert_eq!(fake.extended_now(&file, "user.new").unwrap(), b"theirs");
}

#[test]
fn escape_from_add_names_the_item_once_it_has_a_name() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    opened(&mut app, &mut runtime);
    // The name field: no name exists yet.
    enter(&mut app, &mut runtime, "add");
    assert_eq!(app.dialog_purpose(), Some("ExtendedAddName"));
    let escaped = said(app.dialog_escape());
    assert_eq!(escaped, ["Nothing was added."]);
    cells(&escaped[0], 18);
    // The new item's value: its name is said.
    enter(&mut app, &mut runtime, "add");
    typed(&mut app, &mut runtime, "user.new");
    assert_eq!(app.dialog_purpose(), Some("ExtendedAddValue"));
    let escaped = said(app.dialog_escape());
    assert_eq!(escaped, ["user.new was not added."]);
    cells(&escaped[0], 23);
    cells("user.note was not added.", 24);
}

#[test]
fn add_makes_a_new_item_as_one_job_with_one_undo() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    let file = local("/docs/f1.txt");
    opened(&mut app, &mut runtime);
    run(&mut app, &mut runtime, ids::EXTENDED_ADD);
    typed(&mut app, &mut runtime, "user.added");
    let said = typed(&mut app, &mut runtime, "a value");
    let done = "Added user.added to f1.txt.";
    assert!(said.iter().any(|s| s == done), "{said:?}");
    assert_eq!(fake.extended_now(&file, "user.added").unwrap(), b"a value");
    assert!(labels(&app).contains(&"user.added, text, 7 bytes".to_owned()));
    app.dialog_escape();
    run(&mut app, &mut runtime, ids::UNDO);
    assert_eq!(fake.extended_now(&file, "user.added"), None);
}

#[test]
fn a_system_name_can_never_be_added() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    opened(&mut app, &mut runtime);
    run(&mut app, &mut runtime, ids::EXTENDED_ADD);
    // The platform's own system name: `security.selinux` is an ordinary
    // name on a Mac, where the system's names start with `com.apple.`.
    let name = if cfg!(windows) {
        "user.x\u{1}"
    } else if cfg!(target_vendor = "apple") {
        "com.apple.system"
    } else {
        "security.selinux"
    };
    let refused = typed(&mut app, &mut runtime, name);
    assert_eq!(refused.len(), 1);
    assert_eq!(app.dialog_purpose(), Some("ExtendedAddName"));
}

#[test]
fn a_system_item_is_shown_and_never_changed() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    let file = local("/docs/f1.txt");
    // The platform's own system name, set as another program would.
    let name = if cfg!(windows) {
        "summary\u{5}"
    } else if cfg!(target_vendor = "apple") {
        "com.apple.system"
    } else {
        "security.selinux"
    };
    fake.set_extended_now(&file, name, b"system_u");
    opened(&mut app, &mut runtime);
    let id = format!("item:{name}");
    enter(&mut app, &mut runtime, &id);
    let rows = labels(&app);
    assert!(rows[0].starts_with("System item, read only: "), "{rows:?}");
    assert!(
        !rows
            .iter()
            .any(|r| r == "Edit value" || r == "Remove attribute")
    );
    for command in [ids::EXTENDED_EDIT, ids::EXTENDED_REMOVE] {
        let refused = run(&mut app, &mut runtime, command);
        assert!(
            refused[0].starts_with("System item, read only: "),
            "{refused:?}"
        );
    }
    assert_eq!(fake.extended_now(&file, name).unwrap(), b"system_u");
}

#[test]
fn an_item_over_the_cap_is_listed_and_never_changed() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    let file = local("/docs/f1.txt");
    fake.set_extended_now(&file, "user.big", &vec![b'a'; EXTENDED_MOST_BYTES + 1]);
    opened(&mut app, &mut runtime);
    assert!(labels(&app).contains(&"user.big, too large, 1.0 MB, read only".to_owned()));
    enter(&mut app, &mut runtime, "item:user.big");
    let refused = run(&mut app, &mut runtime, ids::EXTENDED_REMOVE);
    assert_eq!(refused, ["Too large to change with Undo: 1.0 MB"]);
}

#[test]
fn a_change_made_since_the_reading_is_refused() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    let file = local("/docs/f1.txt");
    opened(&mut app, &mut runtime);
    enter(&mut app, &mut runtime, "item:user.note");
    enter(&mut app, &mut runtime, "edit");
    fake.set_extended_now(&file, "user.note", b"someone else");
    let said = typed(&mut app, &mut runtime, "mine");
    let line = "Changed since read; not done: user.note";
    assert!(said.iter().any(|s| s == line), "{said:?}");
    assert_eq!(
        fake.extended_now(&file, "user.note").unwrap(),
        b"someone else"
    );
}

#[test]
fn the_commands_need_the_list_open() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    for command in [ids::EXTENDED_ADD, ids::EXTENDED_EDIT, ids::EXTENDED_REMOVE] {
        assert_eq!(
            run(&mut app, &mut runtime, command),
            ["Open Extended attributes first."]
        );
    }
    opened(&mut app, &mut runtime);
    let focused = enter_focus_add(&mut app);
    assert!(focused);
    let line = run(&mut app, &mut runtime, ids::EXTENDED_EDIT);
    assert_eq!(line, [CHOOSE_ITEM]);
    cells(CHOOSE_ITEM, 33);
}

fn enter_focus_add(app: &mut App) -> bool {
    match app.dialogs.last_mut() {
        Some((_, Dialog::Choose { list, .. })) => list.focus_id(ADD_ROW),
        _ => false,
    }
}

#[test]
fn an_empty_list_still_offers_add() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    focus_entry(&mut app, "f2.txt");
    let said = run(&mut app, &mut runtime, ids::FILE_EXTENDED);
    assert!(
        said.iter().any(|s| s.contains(" of f2.txt: none")),
        "{said:?}"
    );
    assert_eq!(labels(&app), ["Add attribute"]);
}

#[test]
fn a_job_that_is_not_the_editors_is_left_to_the_report() {
    let fake = folder();
    let (mut app, _runtime) = started(&fake);
    let report = diroxide_ops::JobReport::new(JobId::new(99), JobKind::EditExtended);
    assert_eq!(app.extended_job_lines(&report), None);
    let report = diroxide_ops::JobReport::new(JobId::new(99), JobKind::Copy);
    assert_eq!(app.extended_job_lines(&report), None);
}

#[test]
fn every_purpose_has_its_name() {
    let view = Box::new(ExtendedView {
        place: local("/docs/f1.txt"),
        listing: ExtendedListing { rows: Vec::new() },
    });
    let name = "user.note".to_owned();
    let all = [
        ExtendedWants::Items(view.clone()),
        ExtendedWants::Value {
            view: view.clone(),
            name: name.clone(),
        },
        ExtendedWants::AddName(view.clone()),
        ExtendedWants::AddValue {
            view: view.clone(),
            name: name.clone(),
        },
        ExtendedWants::EditValue {
            view: view.clone(),
            name: name.clone(),
        },
        ExtendedWants::Remove { view, name },
    ];
    let names: Vec<&str> = all.iter().map(ExtendedWants::purpose).collect();
    assert_eq!(
        names,
        [
            "ExtendedItems",
            "ExtendedValue",
            "ExtendedAddName",
            "ExtendedAddValue",
            "ExtendedEditValue",
            "ExtendedRemove",
        ]
    );
}
