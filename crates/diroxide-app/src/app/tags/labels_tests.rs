//! Edit labels as text (ruling R35), driven through the runtime with a
//! fake editor that never starts a program, on files made in the test's
//! temporary folder.

use super::*;
use crate::labels::LabelUndo;
use crate::tags_ui::{labels_text, read_labels_text};

#[test]
fn the_labels_words_fit_forty_cells() {
    for (line, n) in [
        (left_out_line(LEFT_COMMA, 2), 40),
        (left_out_line(LEFT_BREAK, 2), 34),
        (labels_read_line(2, 3), 38),
        (labels_read_line(0, 3), 33),
        (DONE_EDITING.to_owned(), 12),
        (LABELS_KEPT.to_owned(), 37),
    ] {
        assert_eq!(cells(&line), n, "{line}");
        fits(&line);
    }
}

#[test]
fn the_buffer_reads_back_by_the_names_written_every_file_once() {
    let names: Vec<String> = ["a.txt", "a.txt: b.txt", "c.txt"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let text = labels_text(&[
        (
            "a.txt".to_owned(),
            vec!["Work".to_owned(), "Urgent".to_owned()],
        ),
        ("a.txt: b.txt".to_owned(), Vec::new()),
        ("c.txt".to_owned(), vec!["Done".to_owned()]),
    ]);
    assert_eq!(text, "a.txt: Work, Urgent\na.txt: b.txt:\nc.txt: Done\n");
    let line = "report.pdf: Work, Urgent";
    assert_eq!(cells(line), 24);
    // The longest name written wins, never a guess from the colon.
    let read = read_labels_text(&names, &text).unwrap();
    assert_eq!(read[0], ["Work", "Urgent"]);
    assert!(read[1].is_empty());
    assert_eq!(read[2], ["Done"]);
    // A blank line is no file; spaces and empty parts are dropped.
    let read = read_labels_text(&names, "c.txt:\n\na.txt: b.txt: x ,, y\na.txt:\n").unwrap();
    assert_eq!(read[1], ["x", "y"]);
    for (text, line) in [
        ("a.txt:\nzzz: x\n", "Line 2: not one of the files"),
        ("a.txt:\na.txt: x\n", "Line 2: a.txt is there twice"),
        ("a.txt:\na.txt: b.txt:\n", "c.txt has no line"),
    ] {
        assert_eq!(read_labels_text(&names, text).unwrap_err(), line);
        fits(line);
    }
}

#[test]
fn labels_as_text_lists_the_change_asks_and_undoes_in_one_step() {
    let edit = |_: &str| "a.txt: Work\nb.txt: Urgent, Work\nc.txt:\n".to_owned();
    let files = [
        ("a.txt", b"a".to_vec()),
        ("b.txt", b"b".to_vec()),
        ("c.txt", b"c".to_vec()),
    ];
    let (mut f, editor) = fixture_editing(&files, edit);
    let a = place(&f.folder.join("a.txt"));
    let b = place(&f.folder.join("b.txt"));
    f.app.organize.labels.apply(
        &LabelChange::Add("Urgent".to_owned()),
        std::slice::from_ref(&a),
        None,
    );
    let said = f.run(ids::LABELS_AS_TEXT);
    // The question waits whether or not the editor's program does; the
    // fake one returns at once, so "Back in diroxide" follows it.
    assert!(
        said.contains(&"Done editing? No is the default. y or n".to_owned()),
        "{said:?}"
    );
    assert_eq!(
        editor.seen.lock().unwrap().as_slice(),
        ["a.txt: Urgent\nb.txt:\nc.txt:\n"]
    );
    let buffers = |f: &Fixture| {
        std::fs::read_dir(&f.state)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with("labels-"))
            .count()
    };
    assert_eq!(buffers(&f), 1);

    let said = f.yes();
    let count_line = "Labels read. 2 of 3 files will change.";
    assert_eq!(said[0], count_line);
    assert_eq!(cells(count_line), 38);
    assert_eq!(
        said.last().unwrap(),
        "Change labels on 2 files? No is the default. y or n"
    );
    assert_eq!(
        f.listing(),
        [
            "a.txt: adds Work; removes Urgent",
            "b.txt: adds Urgent, Work"
        ]
    );
    // Nothing changes before the Yes.
    assert_eq!(f.app.organize.labels.labels_of(&a), ["Urgent"]);

    let said = f.yes();
    assert!(
        said.iter()
            .any(|l| l.starts_with("Labels changed on 2 items")),
        "{said:?}"
    );
    assert_eq!(f.app.organize.labels.labels_of(&a), ["Work"]);
    assert_eq!(f.app.organize.labels.labels_of(&b), ["Urgent", "Work"]);
    assert_eq!(buffers(&f), 0, "the read buffer is removed");

    // One undo puts every file's labels back exactly.
    let said = f.run(ids::UNDO);
    assert_eq!(said.last().unwrap(), "Undid labels as text on 2 items");
    assert_eq!(cells("Undid labels as text on 3 items"), 31);
    assert_eq!(f.app.organize.labels.labels_of(&a), ["Urgent"]);
    assert!(f.app.organize.labels.labels_of(&b).is_empty());
}

#[test]
fn a_wrong_line_refuses_the_whole_buffer_and_keeps_the_edits() {
    let edit = |_: &str| "a.txt: Work\nnotes: x\n".to_owned();
    let files = [("a.txt", b"a".to_vec()), ("b.txt", b"b".to_vec())];
    let (mut f, _) = fixture_editing(&files, edit);
    let a = place(&f.folder.join("a.txt"));
    f.run(ids::LABELS_AS_TEXT);
    let said = f.yes();
    assert_eq!(said, ["Line 2: not one of the files", LABELS_KEPT]);
    assert!(f.app.organize.labels.labels_of(&a).is_empty());
    // The same files again open the same buffer.
    assert_eq!(f.app.tags.labels.len(), 1);
    f.run(ids::LABELS_AS_TEXT);
    assert_eq!(f.app.tags.labels.len(), 1);
}

#[test]
fn the_undo_sentence_of_labels_as_text_names_one_file_or_counts() {
    let p = |s: &str| Place::parse(s).unwrap();
    let place_a = if cfg!(windows) {
        p("C:\\x\\a.txt")
    } else {
        p("/x/a.txt")
    };
    let undo = LabelUndo {
        done: LabelChange::Exact(vec![(place_a.clone(), vec!["Work".to_owned()])]),
        before: vec![(place_a, Vec::new())],
        kept: Vec::new(),
        one: Some("a.txt".to_owned()),
    };
    let line = undo.sentence();
    assert_eq!(line, "Undid labels as text on a.txt");
    assert_eq!(cells(&line), 29);
}
