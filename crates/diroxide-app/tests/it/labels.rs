//! Labels through the app (plan commits 22 and 23): Set label on the
//! marked items, the favorite keys, Clear labels, one undo step taken in
//! turn with the jobs, the store through an injected state folder, and
//! the Labels list with its missing counts and its items.

use std::fs;
use std::path::PathBuf;

use diroxide_app::commands::ids;
use diroxide_app::labels::FILE;
use diroxide_config::Paths;
use diroxide_core::{ArgValue, Command, Side};
use diroxide_vfs::Registry;

use crate::support::{Session, fixture, place, settings, temp};

struct Fixture {
    _dir: tempfile::TempDir,
    work: PathBuf,
    paths: Paths,
    s: Session,
}

fn open() -> Fixture {
    let dir = temp();
    let work = fixture(dir.path());
    let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
    let s = Session::start(
        place(&work),
        place(&work),
        Registry::with_local(),
        Some(&paths),
        settings(),
    );
    Fixture {
        _dir: dir,
        work,
        paths,
        s,
    }
}

fn last(said: &[String]) -> &str {
    said.last().map(String::as_str).unwrap_or_default()
}

/// The spoken row of a name in the active panel.
fn row(s: &Session, name: &str) -> String {
    s.app
        .active_panel()
        .list()
        .rows()
        .iter()
        .find(|r| r.id == name)
        .map(|r| r.spoken())
        .unwrap_or_default()
}

#[test]
fn set_label_on_three_items_then_one_undo_step() {
    let mut f = open();
    f.s.focus("budget.xlsx");
    f.s.key("space");
    f.s.key("space");
    f.s.key("space");
    let said = f.s.key("alt+l");
    assert_eq!(f.s.dialog_title().as_deref(), Some("Set label on 3 items"));
    assert!(
        said[0].starts_with("Set label on 3 items, empty"),
        "{said:?}"
    );
    f.s.type_text("urg");
    let said = f.s.key("enter");
    assert_eq!(last(&said), "Label urgent added to 3 items");
    assert_eq!(f.s.dialog(), None);
    assert!(
        row(&f.s, "budget.xlsx").starts_with("budget.xlsx, selected, label: urgent"),
        "{}",
        row(&f.s, "budget.xlsx")
    );
    assert!(row(&f.s, "notes.txt").contains("label: urgent"));
    // The other panel shows the same folder: its rows say it too.
    let other = f.s.app.panel(Side::Right).list().rows();
    assert!(other.iter().any(|r| r.spoken().contains("label: urgent")));
    let said = f.s.key("ctrl+z");
    assert_eq!(last(&said), "Undid label urgent on 3 items");
    assert!(!row(&f.s, "budget.xlsx").contains("label"));
    // Nothing more to undo: the job log is empty.
    assert_eq!(last(&f.s.key("ctrl+z")), "Nothing to undo");
}

#[test]
fn a_new_name_makes_a_new_label_and_the_list_offers_it() {
    let mut f = open();
    f.s.focus("report.pdf");
    f.s.key("alt+l");
    f.s.type_text("Taxes");
    let said = f.s.key("enter");
    assert_eq!(
        last(&said),
        "Label taxes added to report.pdf; a new label, blue"
    );
    assert!(f.s.app.label_names().contains(&"Taxes".to_owned()));
    // The label is the seventh: its favorite key toggles it.
    let said = f.s.key("ctrl+7");
    assert_eq!(last(&said), "Label taxes removed from report.pdf");
    f.s.key("alt+l");
    f.s.key("escape");
    assert_eq!(f.s.dialog(), None);
}

#[test]
fn the_favorite_keys_toggle_the_first_labels() {
    let mut f = open();
    f.s.focus("report.pdf");
    assert_eq!(last(&f.s.key("ctrl+1")), "Label urgent added to report.pdf");
    assert_eq!(
        last(&f.s.key("ctrl+1")),
        "Label urgent removed from report.pdf"
    );
    assert_eq!(
        last(&f.s.key("ctrl+7")),
        "No label 7 yet. The Labels list has 6 labels."
    );
    f.s.key("ctrl+2");
    f.s.key("ctrl+5");
    assert!(row(&f.s, "report.pdf").starts_with("report.pdf, labels: waiting, keep"));
    let said = f.s.command(ids::LABEL_CLEAR);
    assert_eq!(last(&said), "Labels cleared from report.pdf");
    assert_eq!(
        last(&f.s.command(ids::UNDO)),
        "Undid clear labels on report.pdf"
    );
    // A command with a label applies it at once (banks, scripts).
    let said = f.s.run_command(
        Command::new(ids::LABEL_TOGGLE).with_arg("label", ArgValue::Text("Done".into())),
    );
    assert_eq!(last(&said), "Label done added to report.pdf");
    let said = f.s.command(ids::SORT_LABEL);
    assert_eq!(last(&said), "Sorted by label, A to Z");
}

#[test]
fn undo_takes_a_job_and_a_label_change_newest_first() {
    let mut f = open();
    f.s.focus("report.pdf");
    f.s.key("ctrl+1");
    let said = f.s.run_command(
        Command::new(ids::MAKE_FOLDER).with_arg("name", ArgValue::Text("Drafts".into())),
    );
    assert!(said.iter().any(|l| l.contains("Drafts")), "{said:?}");
    assert!(f.work.join("Drafts").is_dir());
    let said = f.s.key("ctrl+z");
    assert!(!said.iter().any(|l| l.contains("label")), "{said:?}");
    assert!(!f.work.join("Drafts").exists(), "{said:?}");
    let said = f.s.key("ctrl+z");
    assert_eq!(last(&said), "Undid label urgent on report.pdf");
}

#[test]
fn the_store_round_trips_through_the_state_folder() {
    let mut f = open();
    f.s.focus("report.pdf");
    f.s.key("ctrl+5");
    assert!(f.paths.state_file(FILE).exists());
    let again = Session::start(
        place(&f.work),
        place(&f.work),
        Registry::with_local(),
        Some(&f.paths),
        settings(),
    );
    assert!(
        row(&again, "report.pdf").starts_with("report.pdf, label: keep"),
        "{}",
        row(&again, "report.pdf")
    );
    assert_eq!(
        again
            .app
            .labels()
            .labels_of(&place(&f.work.join("report.pdf"))),
        ["Keep"]
    );
}

#[test]
fn the_labels_list_counts_missing_items_and_lists_a_labels_items() {
    let mut f = open();
    for name in ["budget.xlsx", "notes.txt", "report.pdf"] {
        f.s.focus(name);
        f.s.key("ctrl+1");
    }
    // Two of the three move away: their labels stay, now missing.
    fs::rename(
        f.work.join("budget.xlsx"),
        f.work.join("Backup").join("budget.xlsx"),
    )
    .unwrap();
    fs::rename(
        f.work.join("notes.txt"),
        f.work.join("Photos").join("notes.txt"),
    )
    .unwrap();
    let said = f.s.command(ids::LABELS);
    assert_eq!(f.s.dialog_title().as_deref(), Some("Labels, 6 labels"));
    assert!(
        said[0].starts_with("Labels, 6 labels, Urgent, label, 3 items, checking"),
        "{said:?}"
    );
    let focus = f.s.dialog().unwrap().focus_line();
    assert_eq!(
        focus,
        "Urgent, label, 3 items, 2 missing, orange, Ctrl+1, 1 of 6"
    );
    assert!(diroxide_core::format::within_cells(
        &focus,
        "Urgent, label, 3 items, 2 missing"
    ));
    assert!(
        f.s.said
            .iter()
            .any(|m| m.text == "Checked 3 labeled items: 2 missing"),
        "{:?}",
        f.s.said
    );
    let rows = f.s.app.dialog().map(|(_, d)| d.focus_line());
    assert!(rows.is_some());
    // Enter lists the label's items as search results (W3a), the
    // missing ones said so.
    let said = f.s.key("enter");
    assert_eq!(said[0], "Looking for 3 items labeled urgent", "{said:?}");
    // The folder watcher may say its own line about the two moved files
    // after it ("Folder changed: 0 added, 2 removed"), so the verdict is
    // looked for among what was said, not as the last line.
    assert!(
        said.iter()
            .any(|l| l == "Done: 1 item labeled urgent, 2 missing."),
        "{said:?}"
    );
    assert_eq!(f.s.dialog_title().as_deref(), Some("Results: label urgent"));
    let line = f.s.dialog().unwrap().focus_line();
    assert!(line.starts_with("report.pdf, in "), "{line}");
    f.s.key("down");
    let line = f.s.dialog().unwrap().focus_line();
    assert!(line.starts_with("budget.xlsx, missing, in "), "{line}");
    let said = f.s.key("enter");
    assert_eq!(
        last(&said),
        "budget.xlsx, gone since this list was made. Nothing was done."
    );
    f.s.key("home");
    f.s.key("enter");
    assert_eq!(f.s.dialog(), None);
    assert_eq!(f.s.focused(), "report.pdf");
    // The trash key in a label's results takes the label off that item.
    f.s.command(ids::LABELS);
    f.s.key("enter");
    f.s.key("down");
    let said = f.s.key("delete");
    // The folder's watch may announce the earlier removals in the same
    // breath on a loaded machine, so the label line is looked for, not
    // required to be last. The row now focused is said after it.
    let row = f.s.app.dialog().unwrap().1.focus_line();
    assert!(row.ends_with("of 2"), "{row}");
    let line = format!("Label urgent removed from budget.xlsx. {row}");
    assert!(said.contains(&line), "{said:?}");
    f.s.key("escape");
    assert_eq!(f.s.dialog_title().as_deref(), Some("Labels, 6 labels"));
    f.s.key("escape");
    assert_eq!(f.s.dialog(), None);
}

/// The details list's rows, as said.
fn detail_rows(s: &Session) -> Vec<String> {
    match s.dialog() {
        Some(diroxide_app::Dialog::Choose { list, .. }) => {
            list.rows().iter().map(|r| r.spoken()).collect()
        }
        other => panic!("no details list: {other:?}"),
    }
}

#[test]
fn a_note_and_a_field_show_in_the_details_and_follow_a_rename() {
    let mut f = open();
    f.s.focus("report.pdf");
    let said = f.s.run_command(
        Command::new(ids::LABEL_NOTE)
            .with_arg("note", ArgValue::Text("call about the invoice".into())),
    );
    assert_eq!(last(&said), "Note set on report.pdf");
    // Set field opens a field; name: value is typed.
    let said = f.s.command(ids::LABEL_FIELD);
    assert!(
        said[0].starts_with("Field on report.pdf, as name: value"),
        "{said:?}"
    );
    f.s.type_text("project: Apollo");
    let said = f.s.key("enter");
    assert_eq!(last(&said), "Field project set on report.pdf");
    assert_eq!(f.s.dialog(), None);
    f.s.key("ctrl+1");
    f.s.command(ids::DETAILS);
    let rows = detail_rows(&f.s);
    let at = |start: &str| {
        rows.iter()
            .position(|r| r == start)
            .unwrap_or_else(|| panic!("no {start}: {rows:?}"))
    };
    let labels = at("Labels: Urgent");
    assert_eq!(at("Note: call about the invoice"), labels + 1, "{rows:?}");
    assert_eq!(at("Project: Apollo"), labels + 2, "{rows:?}");
    f.s.key("escape");
    // A bad field is said in words, and the prompt stays.
    f.s.command(ids::LABEL_FIELD);
    f.s.type_text("Project Code: 7");
    let said = f.s.key("enter");
    assert_eq!(
        last(&said),
        "Field names use small letters, digits, - and _ only."
    );
    f.s.key("escape");
    // A rename takes the label, the note and the field along.
    f.s.focus("report.pdf");
    f.s.key("f2");
    f.s.type_text("-2026");
    let said = f.s.key("enter");
    assert!(
        said.iter()
            .any(|s| s == "Renamed report.pdf to report-2026.pdf"),
        "{said:?}"
    );
    let moved = place(&f.work.join("report-2026.pdf"));
    let store = f.s.app.labels();
    assert_eq!(store.labels_of(&moved), ["Urgent"]);
    assert_eq!(store.note_of(&moved), Some("call about the invoice"));
    assert_eq!(store.fields_of(&moved).unwrap()["project"], "Apollo");
    assert!(store.note_of(&place(&f.work.join("report.pdf"))).is_none());
    assert!(
        row(&f.s, "report-2026.pdf").contains("label: urgent"),
        "{}",
        row(&f.s, "report-2026.pdf")
    );
    // Undo of the rename brings them back with the file.
    f.s.key("ctrl+z");
    let back = place(&f.work.join("report.pdf"));
    assert_eq!(
        f.s.app.labels().note_of(&back),
        Some("call about the invoice")
    );
    // Saved in format 2, read back after a restart.
    let text = fs::read_to_string(f.paths.state_file(FILE)).unwrap();
    assert!(text.starts_with("format = 2\n"), "{text}");
    assert!(text.contains("note = \"call about the invoice\""), "{text}");
}
