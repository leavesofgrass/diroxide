//! `diro archive add` on the fake disk with its own trash: no test here
//! writes to a real folder or reaches the computer's trash.

use super::super::tests::{CANARY, args, now, session_in};
use super::super::{Asker, NOT_ASKED, NoAsker, Script, help_text, parse, run_with};
use super::*;
use diroxide_archive::{ArchiveFormat, ArchiveProvider, Limits, PackRequest};
use diroxide_core::{FixedClock, Place, UtcOffset};
use diroxide_ops::{CallFault, FakeCall, FakeProvider};
use diroxide_vfs::Registry;

/// `course.zip` holding `notes.txt` and `week1/a.txt`, and beside it the
/// folder `src`, the current folder, with a `notes.txt` of its own, a new
/// `todo.txt` and the folder `week2`.
struct Disk {
    fake: FakeProvider,
    registry: Arc<Registry>,
    archives: Arc<ArchiveProvider>,
    root: Place,
    protected: Vec<Place>,
}

fn under(place: &Place, path: &str) -> Place {
    path.split('/')
        .fold(place.clone(), |at, name| at.join(name).unwrap())
}

impl Disk {
    fn new() -> Self {
        let root = Place::parse(if cfg!(windows) { "D:/fake" } else { "/fake" }).unwrap();
        let fake = FakeProvider::new();
        let mut registry = Registry::new();
        registry.set_local(Arc::new(fake.clone()));
        let (registry, archives) = ArchiveProvider::install(registry, Limits::default());
        let disk = Self {
            fake,
            registry,
            archives,
            root,
            protected: Vec::new(),
        };
        disk.file("old/notes.txt", "old notes");
        disk.file("old/week1/a.txt", "alpha");
        disk.file("src/notes.txt", "new notes, longer");
        disk.file("src/todo.txt", "todo");
        disk.file("src/week2/b.txt", "beta");
        disk.file("src/week2/c.txt", "gamma");
        disk.pack("course.zip", ArchiveFormat::Zip, None);
        disk
    }

    fn at(&self, path: &str) -> Place {
        under(&self.root, path)
    }

    fn file(&self, path: &str, text: &str) {
        self.fake.add_file(&self.at(path), text.as_bytes());
    }

    /// Packs the folder `old`'s two items into an archive.
    fn pack(&self, name: &str, format: ArchiveFormat, password: Option<&str>) {
        let sources = vec![self.at("old/notes.txt"), self.at("old/week1")];
        let mut request = PackRequest::new(sources, self.at(name), format);
        request.password = password.map(|text| Secret::new(text.to_owned()));
        diroxide_archive::pack(&request, &self.registry, &Default::default()).unwrap();
    }

    fn has(&self, path: &str) -> bool {
        self.fake.exists(&self.at(path))
    }

    fn zip(&self) -> Vec<u8> {
        self.fake.contents(&self.at("course.zip")).unwrap()
    }

    fn run_in(&self, asker: &dyn Asker, list: &[&str], input: &[u8]) -> (i32, String) {
        let clock = FixedClock::new(now(), UtcOffset::UTC);
        let here = self.at("src");
        let mut session = session_in(&clock, &here, asker);
        session.registry = Arc::clone(&self.registry);
        session.archives = Arc::clone(&self.archives);
        session.protected = self.protected.clone();
        let parsed = parse(&args(list)).unwrap();
        let mut out = Vec::new();
        let code = run_with(&parsed, &mut &input[..], &mut out, &session);
        let text = String::from_utf8(out).unwrap();
        match code {
            Ok(code) => (code, text),
            Err(error) => (-1, format!("{text}{error}")),
        }
    }

    /// Adds to `course.zip` with `--yes`.
    fn add(&self, list: &[&str]) -> (i32, String) {
        let mut all = vec!["add", "../course.zip", "--yes"];
        all.extend(list);
        self.run_in(&NoAsker, &all, b"")
    }

    /// The paths in `course.zip`.
    fn members(&self) -> Vec<String> {
        let (code, text) = self.run_in(&NoAsker, &["list", "-0", "../course.zip"], b"");
        assert_eq!(code, 0, "{text}");
        text.split_terminator('\0').map(str::to_owned).collect()
    }

    /// The text of a member of `course.zip`.
    fn member(&self, path: &str) -> String {
        let place = under(&self.at("course.zip").into_archive(), path);
        let provider = self.registry.resolve(&place).unwrap();
        let mut reader = provider.read(&place, &Default::default()).unwrap();
        let mut text = String::new();
        reader.read_to_string(&mut text).unwrap();
        text
    }

    /// Runs what must change nothing: the zip's bytes, the sources and the
    /// trash stay as they were.
    fn refused(&self, asker: &dyn Asker, list: &[&str]) -> (i32, String) {
        let before = self.fake.snapshot();
        let trashed = self.fake.trashed();
        let result = self.run_in(asker, list, b"");
        assert_eq!(self.fake.snapshot(), before, "{}", result.1);
        assert_eq!(self.fake.trashed(), trashed);
        result
    }
}

fn has_line(text: &str, wanted: &str) -> bool {
    text.lines().any(|line| line == wanted)
}

#[test]
fn every_flag_is_read_and_wrong_use_is_refused() {
    let parsed = parse(&args(&[
        "add",
        "a.zip",
        "x",
        "y",
        "--into=week1/sub",
        "--keep-both",
        "--move",
        "--yes",
    ]));
    assert_eq!(
        parsed,
        Ok(ArchiveArgs::Add(AddArgs {
            archive: "a.zip".into(),
            items: vec!["x".into(), "y".into()],
            stdin: None,
            into: "week1/sub".into(),
            taken: Some(ConflictAction::KeepBoth),
            moving: true,
            yes: true,
        }))
    );
    for (flag, action) in [
        ("--replace", ConflictAction::Replace),
        ("--skip", ConflictAction::Skip),
    ] {
        let Ok(ArchiveArgs::Add(parsed)) = parse(&args(&["add", "a.zip", "x", flag])) else {
            panic!("not an add");
        };
        assert_eq!(parsed.taken, Some(action));
        assert!(!parsed.moving && !parsed.yes);
    }
    for (list, separator) in [
        (&["add", "a.zip", "-"][..], Separator::Nul),
        (&["add", "a.zip", "-", "--lines"], Separator::Lines),
    ] {
        let Ok(ArchiveArgs::Add(parsed)) = parse(&args(list)) else {
            panic!("not an add");
        };
        assert_eq!(parsed.stdin, Some(separator));
        assert!(parsed.items.is_empty());
    }
    assert_eq!(
        parse(&args(&["add", "a.zip", "--help"])),
        Ok(ArchiveArgs::Help)
    );
    for list in [&["add"][..], &["add", "a.zip"]] {
        assert_eq!(
            parse(&args(list)),
            Err(CliError::Missing("archive add".into()))
        );
    }
    assert_eq!(
        parse(&args(&["add", "a.zip", "x", "--into"])),
        Err(CliError::Missing("--into".into()))
    );
    // What pack has and add has not.
    for flag in ["--password", "-0", "--json", "--bogus"] {
        assert_eq!(
            parse(&args(&["add", "a.zip", "x", flag])),
            Err(CliError::UnknownOption(flag.into()))
        );
    }
    for wrong in [
        &["add", "a.zip", "x", "--replace", "--skip"][..],
        &["add", "a.zip", "x", "--skip", "--keep-both"],
        &["add", "a.zip", "x", "-"],
        &["add", "a.zip", "x", "--lines"],
    ] {
        assert!(
            matches!(parse(&args(wrong)), Err(CliError::Failed(_))),
            "{wrong:?}"
        );
    }
    assert!(help_text().contains("diro archive add ARCHIVE ITEM..."));
}

#[test]
fn a_file_and_a_folder_are_added_and_the_old_zip_is_in_the_trash() {
    let disk = Disk::new();
    let old = disk.zip();
    let asker = Script::answering(&[true], &[]);
    let (code, text) = disk.run_in(&asker, &["add", "../course.zip", "todo.txt", "week2"], b"");
    assert_eq!(code, 0, "{text}");
    assert_eq!(asker.asked(), ["Copy 2 items into course.zip? y or n"]);
    assert!(text.starts_with("Copy 2 items into course.zip\n"), "{text}");
    for wanted in [
        "Old copy: to the trash",
        "Copied 2 items into course.zip",
        "Old copy of course.zip is in the trash",
    ] {
        assert!(has_line(&text, wanted), "{wanted}: {text}");
    }
    assert!(
        !text.contains("Undo") && !text.contains("Sources"),
        "{text}"
    );
    let mut members = disk.members();
    members.sort();
    assert_eq!(
        members,
        [
            "notes.txt",
            "todo.txt",
            "week1",
            "week1/a.txt",
            "week2",
            "week2/b.txt",
            "week2/c.txt"
        ]
    );
    assert_eq!(disk.fake.trash_contents(), [old]);
    assert!(disk.has("src/todo.txt") && disk.has("src/week2/b.txt"));
}

#[test]
fn it_asks_first_and_no_or_no_terminal_changes_nothing() {
    let disk = Disk::new();
    let list = ["add", "../course.zip", "todo.txt"];
    let no = Script::answering(&[false], &[]);
    let (code, text) = disk.refused(&no, &list);
    assert_eq!(code, 1);
    assert_eq!(no.asked().len(), 1);
    assert!(
        text.starts_with("Copy todo.txt into course.zip\n"),
        "{text}"
    );
    assert!(text.ends_with("\nNothing added to course.zip.\n"), "{text}");
    let (code, text) = disk.refused(&NoAsker, &list);
    assert_eq!(code, 1);
    let end = format!(
        "Copy todo.txt into course.zip? y or n\n{NOT_ASKED}\nNothing added to course.zip.\n"
    );
    assert!(text.ends_with(&end), "{text}");
}

#[test]
fn yes_asks_nothing_and_still_says_the_rows() {
    let disk = Disk::new();
    let asker = Script::answering(&[], &[]);
    let list = ["add", "../course.zip", "todo.txt", "--yes"];
    let (code, text) = disk.run_in(&asker, &list, b"");
    assert_eq!(code, 0, "{text}");
    assert!(asker.asked().is_empty());
    assert!(
        text.starts_with("Copy todo.txt into course.zip\n"),
        "{text}"
    );
    assert!(!text.contains("y or n"), "{text}");
}

#[test]
fn into_puts_the_items_in_a_folder_of_the_zip() {
    let disk = Disk::new();
    let (code, text) = disk.add(&["todo.txt", "--into", "week1"]);
    assert_eq!(code, 0, "{text}");
    assert!(has_line(&text, "Into folder week1"), "{text}");
    assert!(disk.members().contains(&"week1/todo.txt".to_owned()));
    let list = ["add", "../course.zip", "todo.txt", "--into", "week9"];
    let (code, text) = disk.refused(&NoAsker, &list);
    assert_eq!((code, text.as_str()), (-1, "week9 is not in course.zip"));
}

#[test]
fn a_taken_name_with_no_answer_is_said_and_nothing_is_written() {
    let disk = Disk::new();
    disk.file("src/week1/a.txt", "another alpha");
    // Even with --yes: that answers the question, not the names.
    let list = ["add", "../course.zip", "notes.txt", "week1", "--yes"];
    let (code, text) = disk.refused(&NoAsker, &list);
    assert_eq!(code, 1);
    assert_eq!(
        text,
        "Name taken: notes.txt\n\
         Name taken: week1/a.txt\n\
         Nothing added to course.zip.\n\
         Give --replace, --skip or --keep-both\n"
    );
}

#[test]
fn twenty_taken_names_are_said_then_a_count() {
    let disk = Disk::new();
    for n in 10..33 {
        disk.file(&format!("src/many/f{n}.txt"), "x");
    }
    let (code, text) = disk.add(&["many"]);
    assert_eq!(code, 0, "{text}");
    let (code, text) = disk.refused(&NoAsker, &["add", "../course.zip", "many"]);
    assert_eq!(code, 1);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines.len(), 23, "{text}");
    assert_eq!(lines[0], "Name taken: many/f10.txt");
    assert_eq!(lines[20], "And 3 more names taken.");
}

#[test]
fn replace_skip_and_keep_both_answer_every_taken_name() {
    let disk = Disk::new();
    let (code, text) = disk.add(&["notes.txt", "--replace"]);
    assert_eq!(code, 0, "{text}");
    assert!(has_line(&text, "Replaces 1 file in the zip"), "{text}");
    assert_eq!(disk.member("notes.txt"), "new notes, longer");

    let disk = Disk::new();
    let (code, text) = disk.add(&["notes.txt", "todo.txt", "--skip"]);
    assert_eq!(code, 3, "{text}");
    assert!(has_line(&text, "1 skipped: name taken"), "{text}");
    assert_eq!(disk.member("notes.txt"), "old notes");
    assert_eq!(disk.member("todo.txt"), "todo");

    let disk = Disk::new();
    let (code, text) = disk.add(&["notes.txt", "--keep-both"]);
    assert_eq!(code, 0, "{text}");
    assert_eq!(disk.member("notes.txt"), "old notes");
    assert_eq!(disk.member("notes (2).txt"), "new notes, longer");
}

#[test]
fn skipping_every_name_is_a_refusal() {
    let disk = Disk::new();
    let list = [
        "add",
        "../course.zip",
        "notes.txt",
        "--skip",
        "--move",
        "--yes",
    ];
    let (code, text) = disk.refused(&NoAsker, &list);
    assert_eq!(
        (code, text.as_str()),
        (-1, "Nothing to add to course.zip: 1 skipped")
    );
}

#[test]
fn what_cannot_be_added_to_is_refused_in_the_crates_words() {
    let disk = Disk::new();
    disk.pack("backup.7z", ArchiveFormat::SevenZ, None);
    for (list, said) in [
        (
            &["add", "../backup.7z", "todo.txt"][..],
            diroxide_archive::rewrite::ZIP_ONLY,
        ),
        (
            &["add", "../course.zip", "../course.zip"],
            "course.zip cannot be added to itself",
        ),
    ] {
        let (code, text) = disk.refused(&NoAsker, list);
        assert_eq!((code, text.as_str()), (-1, said));
    }
    let (code, text) = disk.refused(&NoAsker, &["add", "../course.zip", "nope.txt"]);
    assert_eq!(code, -1);
    assert!(text.starts_with("Could not add nope.txt: "), "{text}");
    let (code, text) = disk.refused(&NoAsker, &["add", "../nope.zip", "todo.txt"]);
    assert_eq!(code, -1);
    assert!(text.starts_with("Could not add to nope.zip: "), "{text}");
}

#[test]
fn the_items_come_from_standard_input() {
    let disk = Disk::new();
    let list = ["add", "../course.zip", "-", "--yes"];
    for (input, said) in [
        (&b""[..], "List is empty. Nothing to add.\n"),
        (b"todo.txt\n", "No NUL separators found. Use --lines.\n"),
        (
            b"\xff\0",
            "Could not add item 1: the name is not valid Unicode. Nothing was added.\n",
        ),
    ] {
        assert_eq!(disk.run_in(&NoAsker, &list, input), (1, said.to_owned()));
    }
    let (code, text) = disk.run_in(&NoAsker, &list, b"todo.txt\0week2\0");
    assert_eq!(code, 0, "{text}");
    assert!(has_line(&text, "Copied 2 items into course.zip"), "{text}");
}

#[test]
fn a_locked_zip_asks_its_password_and_never_shows_it() {
    let disk = Disk::new();
    disk.pack("locked.zip", ArchiveFormat::Zip, Some(CANARY));
    let asker = Script::answering(&[true, true], &[Some("wrong-one"), Some(CANARY)]);
    let list = ["add", "../locked.zip", "todo.txt"];
    let (code, text) = disk.run_in(&asker, &list, b"");
    assert_eq!(code, 0, "{text}");
    assert_eq!(
        asker.asked(),
        [
            "Copy todo.txt into locked.zip? y or n",
            "Password for locked.zip (hidden): ",
            "Wrong password for locked.zip. Try again? y or n",
            "Password for locked.zip (hidden): ",
        ]
    );
    assert!(!text.contains(CANARY));
    let (_, listing) = disk.run_in(&NoAsker, &["list", "../locked.zip"], b"");
    assert!(listing.contains("todo.txt, locked, file"), "{listing}");
    // With nobody to ask, the zip stays as it is.
    let list = ["add", "../locked.zip", "week2", "--yes", "--move"];
    let (code, text) = disk.refused(&NoAsker, &list);
    assert_eq!(code, 1, "{text}");
    assert!(has_line(&text, "locked.zip is unchanged"), "{text}");
    assert!(text.contains("No password taken: "), "{text}");
}

#[test]
fn a_source_with_hidden_names_asks_its_password_once() {
    let disk = Disk::new();
    let mut request = PackRequest::new(
        vec![disk.at("src/todo.txt")],
        disk.at("hidden.7z"),
        ArchiveFormat::SevenZ,
    );
    request.password = Some(Secret::new(CANARY.to_owned()));
    request.encrypt_names = true;
    diroxide_archive::pack(&request, &disk.registry, &Default::default()).unwrap();
    let asker = Script::answering(&[true], &[Some(CANARY)]);
    let list = ["add", "../course.zip", "../hidden.7z!todo.txt"];
    let (code, text) = disk.run_in(&asker, &list, b"");
    assert_eq!(code, 0, "{text}");
    assert_eq!(
        asker.asked(),
        [
            "Password for hidden.7z (hidden): ",
            "Copy todo.txt into course.zip? y or n"
        ]
    );
    assert_eq!(disk.member("todo.txt"), "todo");
}

#[test]
fn move_sends_the_sources_to_the_trash_afterwards() {
    let disk = Disk::new();
    let asker = Script::answering(&[true], &[]);
    let list = ["add", "../course.zip", "todo.txt", "week2", "--move"];
    let (code, text) = disk.run_in(&asker, &list, b"");
    assert_eq!(code, 0, "{text}");
    assert_eq!(asker.asked(), ["Move 2 items into course.zip? y or n"]);
    let steady: Vec<&str> = text
        .lines()
        .filter(|l| !l.starts_with("Rewrites all"))
        .collect();
    // Two files in a folder, the folder, and a file are the four.
    assert_eq!(
        steady,
        [
            "Move 2 items into course.zip",
            "Adds 3 files, 13 bytes",
            "Sources removed after the zip is tested",
            "Zip comments and extra fields are lost",
            "Compression redone: stored stays stored",
            "Old copy: to the trash",
            "Moved 2 items into course.zip",
            "Checked 7 of 7 entries, all good.",
            "Old copy of course.zip is in the trash",
            "Sources: 4 in the trash",
        ],
        "{text}"
    );
    for line in steady {
        assert!(line.chars().count() <= 40, "{line}");
    }
    assert!(!disk.has("src/todo.txt") && !disk.has("src/week2"));
    assert!(disk.fake.in_trash(&disk.at("src/todo.txt")));
    assert_eq!(disk.member("week2/b.txt"), "beta");
}

#[test]
fn move_leaves_a_skipped_file_where_it_is() {
    let disk = Disk::new();
    let (code, text) = disk.add(&["notes.txt", "todo.txt", "--skip", "--move"]);
    assert_eq!(code, 3, "{text}");
    assert!(disk.has("src/notes.txt") && !disk.has("src/todo.txt"));
    assert!(has_line(&text, "Sources: 1 in the trash"), "{text}");
}

#[test]
fn move_refuses_an_archive_the_zip_itself_and_a_protected_folder() {
    let mut disk = Disk::new();
    let list = ["add", "../course.zip", "../course.zip!notes.txt", "--move"];
    let (code, text) = disk.refused(&NoAsker, &list);
    assert_eq!((code, text.as_str()), (-1, MOVE_FROM_ARCHIVE));

    let twin = disk.at("src/twin.zip");
    disk.fake.add_hard_link(&twin, &disk.at("course.zip"));
    let list = ["add", "../course.zip", "twin.zip", "--move", "--yes"];
    let (code, text) = disk.refused(&NoAsker, &list);
    assert_eq!(
        (code, text.as_str()),
        (-1, "Source reaches course.zip: not moved")
    );

    disk.protected = vec![disk.at("src/week2")];
    let list = ["add", "../course.zip", "week2", "--move", "--yes"];
    let (code, text) = disk.refused(&NoAsker, &list);
    assert_eq!((code, text.as_str()), (-1, "Not moved, protected: week2"));
}

#[test]
fn a_place_with_no_trash_is_said_before_the_question_and_after() {
    let disk = Disk::new();
    disk.fake.switches_mut().no_trash = true;
    let (code, text) = disk.add(&["todo.txt", "--move"]);
    assert_eq!(code, 0, "{text}");
    let said = "No trash: sources removed for good\n\
                No trash: old copy is not kept\n\
                Move todo.txt into course.zip\n";
    assert!(text.starts_with(said), "{text}");
    assert!(!text.contains("Old copy: "), "{text}");
    assert!(
        has_line(&text, "Old copy of course.zip was not kept"),
        "{text}"
    );
    assert!(text.ends_with("\nSources: 1 removed for good\n"), "{text}");
    assert!(!disk.has("src/todo.txt"));
    // A copy says nothing about sources.
    let (code, text) = disk.add(&["week2"]);
    assert_eq!(code, 0, "{text}");
    assert!(
        text.starts_with("No trash: old copy is not kept\n"),
        "{text}"
    );
}

#[test]
fn a_source_that_could_not_go_is_named_and_the_code_is_partly_done() {
    let disk = Disk::new();
    let fault = CallFault::new(FakeCall::Trash, disk.at("src/todo.txt"), VfsError::InUse);
    disk.fake.switches_mut().call_faults.push(fault);
    let (code, text) = disk.add(&["todo.txt", "week2/b.txt", "--move"]);
    assert_eq!(code, 3, "{text}");
    assert!(disk.has("src/todo.txt") && !disk.has("src/week2/b.txt"));
    assert!(
        text.ends_with("\nSources: 1 in the trash\nNot removed: todo.txt\n"),
        "{text}"
    );

    let removed = Removed {
        lost: vec![disk.at("src/todo.txt")],
        ..Removed::default()
    };
    assert_eq!(removed_lines(&removed), ["Not in the trash: todo.txt"]);
}

#[test]
fn every_line_says_its_meaning_in_40_cells() {
    let nothing = nothing_added("course.zip");
    for line in [
        NO_TRASH_SOURCES,
        NO_TRASH_OLD_COPY,
        OLD_COPY_TO_TRASH,
        GIVE_AN_ANSWER,
        LIST_WORDS.empty,
        LIST_WORDS.nothing,
        nothing.as_str(),
        "And 1,234 more names taken.",
        "Sources: 1,234 removed for good",
    ] {
        assert!(line.chars().count() <= 40, "{line}");
    }
    assert!(diroxide_core::format::within_cells(
        MOVE_FROM_ARCHIVE,
        "Move from an archive is refused."
    ));
}
