//! Tag editing in the app, driven through the runtime on files of its own
//! made from fixed bytes in the test's temporary folder: never a file of
//! the owner's, nothing decoded, nothing played. The runtime's local
//! provider runs the swaps on disk with the trash switched off, so no
//! test touches a real trash; the trash path and the engine's undo run on
//! the fake provider.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use diroxide_config::Paths;
use diroxide_core::{ConflictAnswer, ErrorAction, FixedClock, Key, Timestamp, UtcOffset};
use diroxide_meta::tags::{tag_swap_plan, write_tags};
use diroxide_ops::{Conflict, Engine, FakeProvider, ItemError, JobControl, JobProgress, JobSink};
use diroxide_vfs::Registry;

use super::*;
use crate::app::{AppEvent, AppOptions};
use crate::runtime::{Launcher, Program, Runtime};

fn cells(line: &str) -> usize {
    line.chars().count()
}

fn fits(line: &str) {
    assert!(cells(line) <= 40, "{line}: {} cells, over 40", cells(line));
}

// ---------------------------------------------------------------------
// Fixtures from fixed bytes, as the metadata crate's own tests make them.

const FRAME_BYTES: usize = 417;
const SONG_FRAMES: usize = 462;

/// An ID3 version 2.3 tag of frames, each (id, body).
fn id3v23(frames: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (id, value) in frames {
        body.extend_from_slice(id.as_bytes());
        body.extend_from_slice(&u32::try_from(value.len()).unwrap().to_be_bytes());
        body.extend_from_slice(&[0, 0]);
        body.extend_from_slice(value);
    }
    let size = u32::try_from(body.len()).unwrap();
    let mut out = b"ID3\x03\x00\x00".to_vec();
    out.extend_from_slice(&[
        ((size >> 21) & 0x7F) as u8,
        ((size >> 14) & 0x7F) as u8,
        ((size >> 7) & 0x7F) as u8,
        (size & 0x7F) as u8,
    ]);
    out.extend_from_slice(&body);
    out
}

/// A text frame's body: the Latin-1 encoding byte, then the text.
fn text(value: &str) -> Vec<u8> {
    let mut out = vec![0];
    out.extend_from_slice(value.as_bytes());
    out
}

/// Silent MPEG-1 Layer III frames at 128 kbps and 44.1 kHz.
fn frames(count: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(count * FRAME_BYTES);
    for _ in 0..count {
        out.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        out.extend(std::iter::repeat_n(0u8, FRAME_BYTES - 4));
    }
    out
}

/// A song with a title, the placeholder artist and an album.
fn song(title: &str) -> Vec<u8> {
    let mut out = id3v23(&[
        ("TIT2", text(title)),
        ("TPE1", text("Ada Example")),
        ("TALB", text("Example Album")),
    ]);
    out.extend(frames(SONG_FRAMES));
    out
}

/// Bytes that stand for a picture: no real image, only a marker to find.
const COVER: &[u8] = b"\x89PNG\r\n\x1a\ndiroxide-test-cover-marker-0123456789";

/// A song with a cover picture frame.
fn song_with_cover() -> Vec<u8> {
    let mut picture = vec![0];
    picture.extend_from_slice(b"image/png\0");
    picture.push(3);
    picture.push(0);
    picture.extend_from_slice(COVER);
    let mut out = id3v23(&[
        ("TIT2", text("Example Song")),
        ("TPE1", text("Ada Example")),
        ("APIC", picture),
    ]);
    out.extend(frames(SONG_FRAMES));
    out
}

fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn place(path: &Path) -> Place {
    Place::parse(path.to_str().unwrap()).unwrap()
}

struct Fixture {
    _dir: tempfile::TempDir,
    folder: PathBuf,
    state: PathBuf,
    app: App,
    runtime: Runtime,
}

/// An editor that never starts: it rewrites the file it is given with a
/// function, as the owner would, and keeps what it saw.
struct FakeEditor {
    edit: Box<dyn Fn(&str) -> String + Send + Sync>,
    seen: Mutex<Vec<String>>,
}

impl Launcher for FakeEditor {
    fn run(&self, program: &Program) -> Result<Option<i32>, String> {
        let file = program
            .args
            .last()
            .and_then(|arg| arg.to_str())
            .ok_or_else(|| "no file".to_owned())?
            .to_owned();
        let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
        if let Ok(mut seen) = self.seen.lock() {
            seen.push(text.clone());
        }
        std::fs::write(&file, (self.edit)(&text)).map_err(|e| e.to_string())?;
        Ok(Some(0))
    }

    fn shell(&self) -> (std::ffi::OsString, Vec<std::ffi::OsString>) {
        ("sh".into(), vec!["-c".into()])
    }

    fn editor(&self) -> std::ffi::OsString {
        "fake-editor".into()
    }
}

/// A folder of songs, made here, the app on it with every entry marked
/// and the trash switched off.
fn fixture(files: &[(&str, Vec<u8>)]) -> Fixture {
    fixture_editing(files, |text| text.to_owned()).0
}

/// The same, with a fake editor that edits a buffer with `edit`.
fn fixture_editing(
    files: &[(&str, Vec<u8>)],
    edit: impl Fn(&str) -> String + Send + Sync + 'static,
) -> (Fixture, Arc<FakeEditor>) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("music");
    let state = dir.path().join("state");
    let config = dir.path().join("config");
    for made in [&folder, &state, &config] {
        std::fs::create_dir_all(made).unwrap();
    }
    for (name, bytes) in files {
        std::fs::write(folder.join(name), bytes).unwrap();
    }
    let mut options = AppOptions::new(place(&folder), place(dir.path()));
    options.clock = Arc::new(FixedClock::new(
        Timestamp::from_civil(2026, 11, 28, 18, 0, 0, UtcOffset::UTC).unwrap(),
        UtcOffset::UTC,
    ));
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    app.tags.no_trash = true;
    let editor = Arc::new(FakeEditor {
        edit: Box::new(edit),
        seen: Mutex::new(Vec::new()),
    });
    let mut runtime = crate::test_doors::local()
        .with_paths(Paths::new(config, state.clone()))
        .with_launcher(editor.clone());
    let start = app.start();
    runtime.run_until_idle(&mut app, start);
    let mut fixture = Fixture {
        _dir: dir,
        folder,
        state,
        app,
        runtime,
    };
    fixture.run(ids::SELECT_ALL);
    (fixture, editor)
}

impl Fixture {
    fn settle(&mut self, effects: Vec<Effect>) -> Vec<String> {
        self.runtime
            .run_until_idle(&mut self.app, effects)
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Announce(message) => Some(message.text),
                _ => None,
            })
            .collect()
    }

    fn run(&mut self, id: CommandId) -> Vec<String> {
        let effects = self.app.dispatch(&Command::new(id));
        self.settle(effects)
    }

    fn enter(&mut self, row: &str) -> Vec<String> {
        match self.app.dialogs.last_mut() {
            Some((_, Dialog::Choose { list, .. })) => {
                assert!(list.focus_id(row), "no row {row} in {}", list.title());
            }
            other => panic!("not a list: {other:?}"),
        }
        self.run(ids::ACCEPT)
    }

    fn answer(&mut self, text: &str) -> Vec<String> {
        match self.app.dialogs.last_mut() {
            Some((_, Dialog::Edit { field, .. })) => field.set_text(text),
            other => panic!("not a field: {other:?}"),
        }
        self.run(ids::ACCEPT)
    }

    fn yes(&mut self) -> Vec<String> {
        let effects = self.app.handle(AppEvent::Key(Key::parse("y").unwrap()));
        self.settle(effects)
    }

    fn rows(&self) -> Vec<String> {
        match self.app.dialogs.last() {
            Some((_, Dialog::Choose { list, .. })) => {
                list.rows().iter().map(|row| row.name()).collect()
            }
            _ => Vec::new(),
        }
    }

    fn title(&self) -> String {
        self.app
            .dialogs
            .last()
            .map(|(_, dialog)| dialog.title())
            .unwrap_or_default()
    }

    fn listing(&self) -> Vec<String> {
        match self.app.dialogs.last() {
            Some((_, Dialog::Confirm { listing, .. })) => listing.clone(),
            other => panic!("not a question: {other:?}"),
        }
    }

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn bytes(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.folder.join(name)).unwrap()
    }

    /// A file's title as the library reads it back (the written text may
    /// be in UTF-16, so its bytes are not searched).
    fn title_of(&self, name: &str) -> Option<String> {
        let tags = diroxide_meta::tags::read_tags(&self.folder.join(name)).unwrap();
        tags.fields
            .into_iter()
            .find(|(field, _)| *field == TagField::Title)
            .and_then(|(_, value)| value)
    }
}

// ---------------------------------------------------------------------
// The words, each with its cell count.

#[test]
fn the_words_fit_forty_cells() {
    for (line, n) in [
        (write_words(3, 2), 23),
        (wrote_line(3, 2), 24),
        (wrote_line(1, 1), 22),
        (NOT_HERE.to_owned(), 38),
        (NO_FILE.to_owned(), 33),
        (waits_line("song.mp3"), 38),
        (newer_copy_line("song.mp3.diro-tags.tmp"), 39),
        ("The old files are in the trash.".to_owned(), 31),
        ("The staged copy goes to the trash.".to_owned(), 34),
        ("2 staged copies go to the trash.".to_owned(), 32),
        ("Tags not written: 1 file refused.".to_owned(), 33),
        ("Tag write cancelled; nothing swapped.".to_owned(), 37),
        ("Tag write stopped at song.mp3.".to_owned(), 30),
        ("Undid tag write: 2 items are back".to_owned(), 33),
        ("Write: no tag changed yet".to_owned(), 25),
        ("Title: several values".to_owned(), 21),
    ] {
        assert_eq!(cells(&line), n, "{line}");
        fits(&line);
    }
    assert_eq!(cells(SEVERAL), 14);
}

// ---------------------------------------------------------------------
// One file: the form, a field, the write, Undo.

#[test]
fn one_file_is_read_into_the_form_written_and_undone() {
    let original = song("Example Song");
    let mut f = fixture(&[("song.mp3", original.clone())]);
    let said = f.run(ids::EDIT_TAGS);
    assert_eq!(said[0], "Reading tags of song.mp3");
    let title = "Tags of song.mp3: 3 filled, ID3 version 2";
    assert_eq!(f.title(), title);
    assert_eq!(cells(title), 41);
    // The count and its word end at cell 26.
    assert_eq!(cells("Tags of song.mp3: 3 filled"), 26);
    let rows = f.rows();
    assert_eq!(rows[0], "Title: Example Song");
    assert_eq!(rows[1], "Artist: Ada Example");
    assert_eq!(rows[3], "Album artist: empty");
    assert_eq!(rows[9], "Write: no tag changed yet");
    for row in &rows {
        fits(row);
    }

    // A bad value says the field's rule alone, and the field stays.
    f.enter("field-4");
    assert_eq!(f.title(), "Track for song.mp3");
    let said = f.answer("seven");
    assert_eq!(said, ["Track takes a number, or 3 of 12"]);
    assert_eq!(cells(&said[0]), 32);
    assert_eq!(f.title(), "Track for song.mp3");
    let said = f.answer("3/12");
    assert_eq!(said.last().unwrap(), "Track: 3 of 12, changed");
    assert_eq!(f.title(), title);

    f.enter("field-0");
    let said = f.answer("New Title");
    assert_eq!(said.last().unwrap(), "Title: New Title, changed");
    assert_eq!(f.rows()[9], "Write 2 tags to 1 file");

    // The write lists each value, then asks, starting on No; nothing is
    // staged before the Yes.
    let said = f.enter("write");
    let question = "Write 2 tags to 1 file? No is the default. y or n";
    assert_eq!(said[0], question);
    assert_eq!(
        f.listing(),
        [
            "Title: New Title, was Example Song",
            "Track: 3 of 12, was empty",
        ]
    );
    assert_eq!(cells("Title: New Title, was Example Song"), 34);
    assert_eq!(cells("Title: Crow song, was Example Song"), 34);
    for line in f.listing() {
        fits(&line);
    }
    assert_eq!(f.names(), ["song.mp3"]);

    let said = f.yes();
    assert!(
        said.contains(&"Writing tags to song.mp3".to_owned()),
        "{said:?}"
    );
    let wrote = said.iter().find(|l| l.starts_with("Wrote")).unwrap();
    // The two lines are said as one, the old file's after the result.
    assert_eq!(
        wrote,
        "Wrote 2 tags to 1 file. Old file kept: song.mp3.diro-old-1"
    );
    fits("Wrote 2 tags to 1 file.");
    fits("Old file kept: song.mp3.diro-old-1");
    assert_eq!(f.names(), ["song.mp3", "song.mp3.diro-old-1"]);
    assert_eq!(f.bytes("song.mp3.diro-old-1"), original);
    assert_eq!(f.title_of("song.mp3").as_deref(), Some("New Title"));
    assert!(f.app.dialogs.is_empty());
    // The copy is made beside the file, never in diroxide's own folders.
    let in_state = std::fs::read_dir(&f.state)
        .unwrap()
        .filter_map(Result::ok)
        .any(|e| e.file_name().to_string_lossy().contains("diro-tags"));
    assert!(!in_state);

    // Undo: the old file back under its name, the written one beside it
    // under the copy's name (no trash here).
    let said = f.run(ids::UNDO);
    assert!(
        said.iter().any(|l| l.starts_with("Undid tag write")),
        "{said:?}"
    );
    assert_eq!(f.bytes("song.mp3"), original);
    assert_eq!(f.names(), ["song.mp3", "song.mp3.diro-tags.tmp"]);
    let written = f.bytes("song.mp3.diro-tags.tmp");
    assert_ne!(written, original, "the written copy is kept beside it");
}

#[test]
fn escape_writes_nothing() {
    let mut f = fixture(&[("song.mp3", song("Example Song"))]);
    f.run(ids::EDIT_TAGS);
    f.enter("field-0");
    f.answer("Other");
    f.enter("write");
    let effects = f.app.dialog_escape();
    let said = f.settle(effects);
    assert_eq!(said.last().unwrap(), "Nothing written yet.");
    assert_eq!(f.title(), "Tags of song.mp3: 3 filled, ID3 version 2");
    let effects = f.app.dialog_escape();
    let said = f.settle(effects);
    assert_eq!(said.last().unwrap(), "Nothing written.");
    assert_eq!(f.names(), ["song.mp3"]);
}

// ---------------------------------------------------------------------
// Several files: several values, all or nothing.

#[test]
fn several_files_say_several_values_and_list_every_file() {
    let mut f = fixture(&[("a.mp3", song("First")), ("b.mp3", song("Second"))]);
    f.run(ids::EDIT_TAGS);
    assert_eq!(f.title(), "Tags of 2 files: ID3 version 2");
    assert_eq!(f.rows()[0], "Title: several values");
    assert_eq!(f.rows()[1], "Artist: Ada Example");
    f.enter("field-0");
    assert_eq!(f.title(), "Title for 2 files");
    f.answer("Same");
    let said = f.enter("write");
    assert_eq!(
        said[0],
        "Write 2 tags to 2 files? No is the default. y or n"
    );
    assert_eq!(
        f.listing(),
        [
            "a.mp3, title: Same, was First",
            "b.mp3, title: Same, was Second",
        ]
    );
    assert_eq!(cells("a.mp3, title: Same, was First"), 29);
    let said = f.yes();
    assert!(
        said.iter()
            .any(|l| l.starts_with("Wrote 2 tags to 2 files.")),
        "{said:?}"
    );
    assert_eq!(f.title_of("a.mp3").as_deref(), Some("Same"));
    assert_eq!(f.title_of("b.mp3").as_deref(), Some("Same"));
    // One undo for both files.
    f.run(ids::UNDO);
    assert!(contains(&f.bytes("a.mp3"), b"First"));
    assert!(contains(&f.bytes("b.mp3"), b"Second"));
}

#[test]
fn one_refused_file_swaps_nothing_and_names_the_staged_copy() {
    let mut f = fixture(&[("a.mp3", song("First")), ("b.mp3", song("Second"))]);
    f.run(ids::EDIT_TAGS);
    f.enter("field-0");
    f.answer("Same");
    f.enter("write");
    // The second file turns read-only between the question and the Yes.
    let b = f.folder.join("b.mp3");
    let mut permissions = std::fs::metadata(&b).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&b, permissions.clone()).unwrap();
    let said = f.yes();
    #[allow(clippy::permissions_set_readonly_false, reason = "the test's own file")]
    permissions.set_readonly(false);
    std::fs::set_permissions(&b, permissions).unwrap();
    assert!(
        said.contains(&"Tags not written: 1 file refused.".to_owned()),
        "{said:?}"
    );
    assert!(
        said.contains(&"b.mp3 is read-only; not written.".to_owned()),
        "{said:?}"
    );
    assert!(
        said.contains(&"a.mp3.diro-tags.tmp: left by a tag write".to_owned()),
        "{said:?}"
    );
    // Both originals whole; the staged copy kept, named, never deleted.
    assert!(contains(&f.bytes("a.mp3"), b"First"));
    assert!(contains(&f.bytes("b.mp3"), b"Second"));
    assert_eq!(f.names(), ["a.mp3", "a.mp3.diro-tags.tmp", "b.mp3"]);
    assert!(held_writes(&f.app).is_empty());
}

// ---------------------------------------------------------------------
// What an interrupted write left (ruling R36).

#[test]
fn a_leftover_beside_a_file_is_said_first_and_refuses_the_write() {
    let mut f = fixture(&[
        ("song.mp3", song("Example Song")),
        ("song.mp3.diro-old-1", song("Older")),
    ]);
    let said = f.run(ids::EDIT_TAGS);
    let first = said
        .iter()
        .position(|l| l == "song.mp3.diro-old-1: left by a tag write")
        .unwrap_or_else(|| panic!("{said:?}"));
    assert_eq!(said[first + 1], "song.mp3: no write until that is gone.");
    fits(&said[first]);
    fits(&said[first + 1]);
    assert!(f.app.dialogs.is_empty() || f.title() != "Tags of song.mp3: 3 filled, ID3 version 2");
    assert_eq!(f.names(), ["song.mp3", "song.mp3.diro-old-1"]);
}

// ---------------------------------------------------------------------
// What the copy keeps (lane LF2, item 2a).

#[test]
fn a_hard_linked_file_is_refused_and_opens_no_form() {
    let mut f = fixture(&[("song.mp3", song("Example Song"))]);
    std::fs::hard_link(f.folder.join("song.mp3"), f.folder.join("other.mp3")).unwrap();
    let said = f.run(ids::EDIT_TAGS);
    let line = "song.mp3: other names keep the old tags.";
    assert!(said.contains(&line.to_owned()), "{said:?}");
    assert_eq!(cells(line), 40);
    assert!(said.contains(&NO_FILE.to_owned()), "{said:?}");
    assert!(f.app.dialogs.is_empty());
    assert_eq!(f.names(), ["other.mp3", "song.mp3"]);
}

/// The form opened from a read made by hand, as the runtime answers it,
/// with a count of names and of streams the harness sets.
fn form_read_by_hand(f: &mut Fixture, hard_links: Option<u64>, streams: usize) {
    let path = f.folder.join("song.mp3");
    let read = TagsRead {
        place: place(&path),
        result: Ok(diroxide_meta::tags::read_tags(&path).unwrap()),
        leftovers: Vec::new(),
        hard_links,
        streams,
    };
    let effects = f.app.tags_read(JobId::new(900), 900, vec![read], false);
    f.settle(effects);
    assert_eq!(f.title(), "Tags of song.mp3: 3 filled, ID3 version 2");
}

#[test]
fn an_unknown_count_of_names_is_said_before_the_values() {
    let mut f = fixture(&[("song.mp3", song("Example Song"))]);
    form_read_by_hand(&mut f, None, 0);
    f.enter("field-0");
    f.answer("Crow song");
    let said = f.enter("write");
    assert_eq!(said[0], "Write 1 tag to 1 file? No is the default. y or n");
    let listing = f.listing();
    assert_eq!(listing[0], "song.mp3 may have other names.");
    assert_eq!(cells(&listing[0]), 30);
    assert_eq!(listing.len(), 2);
    for line in &listing {
        fits(line);
    }
}

#[test]
fn streams_a_copy_does_not_keep_are_said_before_the_values() {
    let mut f = fixture(&[("song.mp3", song("Example Song"))]);
    form_read_by_hand(&mut f, Some(1), 1);
    f.enter("field-0");
    f.answer("Crow song");
    f.enter("write");
    let listing = f.listing();
    assert_eq!(listing[0], "song.mp3: 1 stream is not kept.");
    assert_eq!(cells(&listing[0]), 31);
    assert_eq!(listing.len(), 2);

    let two = streams_not_kept_line("song.mp3", 2);
    assert_eq!(two, "song.mp3: 2 streams are not kept.");
    assert_eq!(cells(&two), 33);

    // A file with none, and a known count, gets no such line.
    let mut f = fixture(&[("song.mp3", song("Example Song"))]);
    form_read_by_hand(&mut f, Some(1), 0);
    f.enter("field-0");
    f.answer("Crow song");
    f.enter("write");
    assert_eq!(f.listing().len(), 1);
}

#[test]
fn the_runtime_reads_one_name_for_a_plain_file() {
    let mut f = fixture(&[("song.mp3", song("Example Song"))]);
    f.run(ids::EDIT_TAGS);
    f.enter("field-0");
    f.answer("Crow song");
    f.enter("write");
    // A file made here has one name and no stream: only its value.
    assert_eq!(f.listing().len(), 1);
}

#[test]
fn the_forms_help_says_where_cancel_stops() {
    let sentence = "Cancel stops a write between files, never inside one.";
    assert!(FORM_HELP.ends_with(sentence));
    assert_eq!(cells(sentence), 53);
    let mut f = fixture(&[("song.mp3", song("Example Song"))]);
    f.run(ids::EDIT_TAGS);
    match f.app.dialogs.last() {
        Some((_, Dialog::Choose { list, .. })) => {
            assert!(list.help().ends_with(sentence), "{}", list.help());
        }
        other => panic!("not the form: {other:?}"),
    }
}

// ---------------------------------------------------------------------
// The cleanup's undo (lane LF2, item 2).

/// A trash record as the journal gives it back.
fn trash_record(places: &[Place]) -> UndoRecord {
    UndoRecord {
        job: Some(JobId::new(41)),
        kind: Some(JobKind::Trash),
        trashed: places.to_vec(),
        ..UndoRecord::default()
    }
}

#[test]
fn undo_of_a_cleanup_says_the_copies_stay_and_starts_nothing() {
    let mut f = fixture(&[("song.mp3", song("Example Song"))]);
    let copy = place(&f.folder.join("song.mp3.diro-tags.tmp"));
    // A rename before it, as the log would hold it.
    let rename = UndoRecord {
        job: Some(JobId::new(40)),
        kind: Some(JobKind::Rename),
        moves: vec![(
            place(&f.folder.join("old.mp3")),
            place(&f.folder.join("song.mp3")),
        )],
        ..UndoRecord::default()
    };
    f.app.undo.record(rename.clone());
    let cleanup = trash_record(std::slice::from_ref(&copy));
    assert!(is_tag_cleanup(&cleanup));
    f.app.undo.record(cleanup);
    f.app.requests.clear();
    let effects = f.app.dispatch(&Command::new(ids::UNDO));
    let said: Vec<String> = effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Announce(message) => Some(message.text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(said, [CLEANUP_NOT_UNDONE]);
    assert_eq!(cells(CLEANUP_NOT_UNDONE), 40);
    // No job was started: no flow, nothing asked of the runtime.
    assert!(f.app.flows.is_empty());
    assert!(f.app.requests.is_empty());
    // The next Undo reaches the rename.
    assert_eq!(f.app.undo.last(), Some(&rename));
}

#[test]
fn a_trash_record_of_an_ordinary_file_is_not_a_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let song = place(&dir.path().join("song.mp3"));
    let copy = place(&dir.path().join("song.mp3.diro-tags-2.tmp"));
    let old = place(&dir.path().join("song.mp3.diro-old-1"));
    assert!(is_tag_cleanup(&trash_record(std::slice::from_ref(&copy))));
    assert!(!is_tag_cleanup(&trash_record(std::slice::from_ref(&song))));
    // Every trashed place must be a copy's.
    assert!(!is_tag_cleanup(&trash_record(&[copy.clone(), song])));
    assert!(!is_tag_cleanup(&trash_record(&[old])));
    assert!(!is_tag_cleanup(&trash_record(&[])));
    // A job of another kind, or one that also moved, is not.
    let mut other = trash_record(std::slice::from_ref(&copy));
    other.kind = Some(JobKind::DeletePermanently);
    assert!(!is_tag_cleanup(&other));
    let mut moved = trash_record(std::slice::from_ref(&copy));
    moved.moves = vec![(copy.clone(), copy)];
    assert!(!is_tag_cleanup(&moved));
}

// ---------------------------------------------------------------------
// The library under the form: cover art kept (lane RT's gap).

#[test]
fn a_tag_write_keeps_the_cover_picture() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cover.mp3");
    std::fs::write(&path, song_with_cover()).unwrap();
    let staged = write_tags(&path, &[(TagField::Title, Some("New".to_owned()))]).unwrap();
    let written = std::fs::read(&staged.staged).unwrap();
    assert!(contains(&written, COVER), "the picture's bytes are gone");
    assert!(contains(&std::fs::read(&path).unwrap(), b"Example Song"));
}

// ---------------------------------------------------------------------
// The trash path and the engine's undo, on the fake provider.

struct Quiet;

impl JobSink for Quiet {
    fn progress(&self, _progress: &JobProgress) {}
    fn conflict(&self, _conflict: &Conflict) -> ConflictAnswer {
        ConflictAnswer::skip()
    }
    fn error(&self, _error: &ItemError) -> ErrorAction {
        ErrorAction::Skip
    }
}

fn fake_engine(fake: &FakeProvider) -> Engine {
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    Engine::new(Arc::new(registry))
}

/// Two songs staged on disk, their swaps planned with a trash, and the
/// same files given to the fake provider at the same places.
fn staged_pair(dir: &Path, fake: &FakeProvider) -> Vec<TagSwap> {
    let mut swaps = Vec::new();
    for name in ["a.mp3", "b.mp3"] {
        let path = dir.join(name);
        std::fs::write(&path, song("Old")).unwrap();
        let staged = write_tags(&path, &[(TagField::Title, Some("New".to_owned()))]).unwrap();
        fake.add_file(&place(&path), b"old tags");
        fake.add_file(&place(&staged.staged), b"new tags");
        swaps.push(tag_swap_plan(JobId::new(7), &staged, true).unwrap());
    }
    swaps
}

#[test]
fn the_joined_write_trashes_the_old_files_last_with_one_undo() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeProvider::new();
    let swaps = staged_pair(dir.path(), &fake);
    let plan = joined_swap_plan(JobId::new(7), &swaps);
    assert_eq!(plan.kind, JobKind::EditTags);
    assert_eq!(plan.steps.len(), 6);
    assert!(matches!(plan.steps[2], Step::Trash { .. }));
    assert_eq!(old_files_lines(&swaps), ["The old files are in the trash."]);
    let engine = fake_engine(&fake);
    let report = engine.run(&plan, &JobControl::new(), &Quiet);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    for swap in &swaps {
        assert_eq!(fake.contents(&swap.original).unwrap(), b"new tags");
        assert!(fake.in_trash(&swap.aside));
    }
    // One undo, the last file first, puts both old files back.
    let undo = joined_undo_plan(JobId::new(8), &swaps);
    assert_eq!(undo.kind, JobKind::Undo);
    assert_eq!(
        undo.steps.first(),
        Some(&Step::Restore {
            place: swaps[1].aside.clone()
        })
    );
    let back = engine.run(&undo, &JobControl::new(), &Quiet);
    assert!(back.failed.is_empty(), "{:?}", back.failed);
    for swap in &swaps {
        assert_eq!(fake.contents(&swap.original).unwrap(), b"old tags");
        assert!(fake.in_trash(&swap.staged));
    }
}

#[test]
fn after_a_restart_the_engines_undo_keeps_the_newer_copy_beside() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeProvider::new();
    let swaps = staged_pair(dir.path(), &fake);
    let plan = joined_swap_plan(JobId::new(7), &swaps);
    let engine = fake_engine(&fake);
    let report = engine.run(&plan, &JobControl::new(), &Quiet);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    // The session's swaps are gone: the record alone is undone.
    let copies = newer_copies(&report.undo);
    assert_eq!(copies, ["a.mp3.diro-tags.tmp", "b.mp3.diro-tags.tmp"]);
    let generic = engine.plan_undo(&report.undo, JobId::new(9)).unwrap();
    let back = engine.run(&generic, &JobControl::new(), &Quiet);
    assert!(back.failed.is_empty(), "{:?}", back.failed);
    for swap in &swaps {
        // The old file is back under its name; the newer copy is beside
        // it under the copy's name, as the line says.
        assert_eq!(fake.contents(&swap.original).unwrap(), b"old tags");
        assert_eq!(fake.contents(&swap.staged).unwrap(), b"new tags");
    }
    let line = newer_copy_line(&copies[0]);
    assert_eq!(line, "Newer copy kept: a.mp3.diro-tags.tmp");
    fits(&line);
}

#[test]
fn a_stopped_write_names_the_file_and_what_is_left() {
    let dir = tempfile::tempdir().unwrap();
    let fake = FakeProvider::new();
    let swaps = staged_pair(dir.path(), &fake);
    // The first file swapped whole; the second renamed aside, then
    // stopped.
    let mut report = JobReport::new(JobId::new(7), JobKind::EditTags);
    report.done = vec![
        swaps[0].original.clone(),
        swaps[0].staged.clone(),
        swaps[0].aside.clone(),
        swaps[1].original.clone(),
    ];
    report.failed = vec![(swaps[1].staged.clone(), "refused".to_owned())];
    report.stopped = true;
    let (lines, whole) = stopped_lines(&swaps, &report);
    assert_eq!(
        lines,
        [
            "Tag write stopped at b.mp3.",
            "b.mp3.diro-old-1: left by a tag write",
            "b.mp3.diro-tags.tmp: left by a tag write",
        ]
    );
    for line in &lines {
        fits(line);
    }
    assert_eq!(whole.len(), 1);
}

#[path = "labels_tests.rs"]
mod labels_tests;
