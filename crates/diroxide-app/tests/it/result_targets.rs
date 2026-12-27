//! Safe targets on the search results (alpha 7, lane RP1): every file of a
//! Copy, Move, Move to the trash or Delete for good is checked just before
//! it, and when one is gone nothing is done and the line says how many;
//! the row says "gone"; View and Edit check the focused file; and an
//! action that waits for its check goes on only when nothing moved
//! meanwhile. Every trash here is a folder of the test's own.

use std::fs;
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use diroxide_app::commands::ids;
use diroxide_app::{Answer, AppEvent, Dialog, Request};
use diroxide_config::Paths;
use diroxide_core::format::within_cells;
use diroxide_core::{Entry, EntryKind, ListModel, Place};
use diroxide_search::{Collections, Freshness, SearchHit, stale_check};
use diroxide_vfs::{
    AttributeChange, Capabilities, FileWriter, OpContext, Provider, VfsError, WriteMode,
};

use crate::archives::demo;
use crate::results_commands::through_palette;
use crate::support::{
    Recorder, Session, Setup, TestTrash, fixture, place, quiet_runtime, registry_with_trash, temp,
};

/// The keys of the four jobs.
const JOB_KEYS: [&str; 4] = ["f5", "f6", "delete", "shift+delete"];

struct Fixture {
    dir: tempfile::TempDir,
    work: PathBuf,
    trash: Arc<TestTrash>,
    recorder: Arc<Recorder>,
    s: Session,
}

fn open() -> Fixture {
    let dir = temp();
    let work = fixture(dir.path());
    let out = dir.path().join("out");
    fs::create_dir_all(&out).unwrap();
    let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
    let (registry, trash) = registry_with_trash(&dir.path().join("bin"));
    let setup = Setup {
        paths: Some(paths),
        ..Setup::default()
    };
    let recorder = Arc::clone(&setup.recorder);
    let s = Session::open(place(&work), place(&out), registry, setup);
    Fixture {
        dir,
        work,
        trash,
        recorder,
        s,
    }
}

impl Fixture {
    /// The key's job goes on: its question is asked, and answered No; the
    /// trash, which may not ask, takes the files to the test's own.
    fn goes_on(&mut self, key: &str, files: usize) {
        let said = self.s.key(key);
        if asks(&self.s) {
            self.s.key("n");
            self.nothing_done();
        } else {
            assert_eq!(key, "delete", "{said:?}");
            assert_eq!(self.trash.count(), files, "{said:?}");
        }
    }

    /// Nothing went anywhere: no job, no question.
    fn nothing_done(&self) {
        assert!(self.s.app.results_shown());
        assert!(!asks(&self.s), "{:?}", self.s.dialog());
        assert_eq!(self.trash.count(), 0);
        let out = fs::read_dir(self.dir.path().join("out")).unwrap();
        assert_eq!(out.count(), 0);
    }
}

fn asks(s: &Session) -> bool {
    matches!(s.dialog(), Some(Dialog::Confirm { .. }))
}

fn list(s: &Session) -> &ListModel {
    match s.dialog() {
        Some(Dialog::Choose { list, .. }) => list,
        other => panic!("not a list: {other:?}"),
    }
}

fn search(s: &mut Session, expression: &str) {
    s.key("ctrl+f");
    s.type_text(expression);
    s.key("enter");
    assert!(s.app.results_shown());
}

fn focus_row(s: &mut Session, label: &str) {
    let at = list(s).rows().iter().position(|r| r.label == label);
    assert!(s.app.focus_dialog_row(at.unwrap()));
}

/// The rows' first words after the name.
fn first_details(s: &Session) -> Vec<(String, String)> {
    let rows = list(s).rows().iter();
    rows.map(|r| (r.label.clone(), r.details[0].clone()))
        .collect()
}

/// Presses a key and gives back the check it asks for, not carried out.
fn check_asked(s: &mut Session, key: &str) -> Option<(u64, u64, Vec<SearchHit>)> {
    let said = s.key_quiet(key);
    assert!(said.is_empty(), "{key}: {said:?}");
    check_in(s)
}

fn check_in(s: &mut Session) -> Option<(u64, u64, Vec<SearchHit>)> {
    s.app.take_requests().into_iter().find_map(|r| match r {
        Request::CheckTargets {
            search,
            token,
            hits,
        } => Some((search, token, hits)),
        _ => None,
    })
}

/// Answers a check: every file as listed.
fn answer_fresh(s: &mut Session, check: &(u64, u64, Vec<SearchHit>)) -> Vec<String> {
    let (search, token, hits) = check;
    let results = hits
        .iter()
        .map(|h| (h.place.clone(), Freshness::Fresh))
        .collect();
    let effects = s.app.handle(AppEvent::TargetsChecked {
        search: *search,
        token: *token,
        results,
    });
    s.run(effects)
}

#[test]
fn marked_files_that_are_gone_stop_the_whole_job_and_are_named() {
    for key in JOB_KEYS {
        let mut f = open();
        search(&mut f.s, "*.txt");
        f.s.key("ctrl+a");
        let focused = list(&f.s).focused().unwrap().id.clone();
        // Neither had the focus, so no check of a row saw them.
        fs::remove_file(f.work.join("notes.txt")).unwrap();
        fs::remove_file(f.work.join("R\u{e9}sum\u{e9}.txt")).unwrap();
        let first = list(&f.s)
            .rows()
            .iter()
            .map(|r| r.label.clone())
            .find(|l| l == "notes.txt" || l.starts_with('R'))
            .unwrap();
        let said = f.s.key(key);
        let line = format!("2 of 4 are gone. Nothing was done. First: {first}.");
        assert_eq!(said, [line.as_str()], "{key}");
        assert!(within_cells(&line, "2 of 4 are gone. Nothing was done."));
        f.nothing_done();
        assert!(f.work.join("raccoon \u{1f99d}.txt").exists());
        // The gone rows say so first; the marks and the focus stay.
        for (label, detail) in first_details(&f.s) {
            let gone = !f.work.join(&label).exists();
            assert_eq!(detail == "gone", gone, "{label}: {detail}");
        }
        assert_eq!(list(&f.s).selected_count(), 4);
        assert_eq!(list(&f.s).focused().unwrap().id, focused);
        // Taken out of the results, the others go on.
        let said = through_palette(&mut f.s, &ids::SELECT_NONE);
        assert_eq!(said, ["Nothing selected"], "the marks of the results");
        for label in ["notes.txt", "R\u{e9}sum\u{e9}.txt"] {
            focus_row(&mut f.s, label);
            f.s.command(ids::SEARCH_REMOVE_ROW);
        }
        f.s.key("ctrl+a");
        f.goes_on(key, 2);
    }
}

#[test]
fn one_of_several_gone_reads_as_one() {
    let mut f = open();
    search(&mut f.s, "*.txt");
    f.s.key("ctrl+a");
    fs::remove_file(f.work.join("notes.txt")).unwrap();
    // From the palette, the same as by the key.
    f.s.command(ids::PALETTE);
    let at = match f.s.dialog() {
        Some(Dialog::Edit {
            candidates: Some(list),
            ..
        }) => list.rows().iter().position(|r| r.id == ids::COPY.as_str()),
        other => panic!("{other:?}"),
    };
    assert!(f.s.app.focus_dialog_row(at.unwrap()));
    let said = f.s.key("enter");
    assert_eq!(
        said,
        ["1 of 4 is gone. Nothing was done. First: notes.txt."]
    );
    f.nothing_done();
}

#[test]
fn the_only_target_gone_is_named_and_one_that_came_back_is_not_refused() {
    for key in JOB_KEYS {
        let mut f = open();
        search(&mut f.s, "notes*");
        fs::remove_file(f.work.join("notes.txt")).unwrap();
        for _ in 0..2 {
            assert_eq!(f.s.key(key), ["Gone: notes.txt. Nothing was done."]);
            f.nothing_done();
        }
        assert_eq!(first_details(&f.s)[0].1, "gone");
        // The focused row's own check has nothing to add.
        f.s.clock.advance(1);
        let effects = f.s.app.app_tick();
        assert!(f.s.run(effects).is_empty());
        // Checked again at each press, not remembered. The new file is
        // not the one listed: all but Copy say so first (lane RP1b).
        fs::write(f.work.join("notes.txt"), b"notes, again").unwrap();
        if key != "f5" {
            assert_eq!(
                f.s.key(key),
                ["Changed since listed: notes.txt. Press again to go on."]
            );
            f.nothing_done();
            assert_eq!(first_details(&f.s)[0].1, "changed");
            f.s.clock.advance(2);
        }
        f.goes_on(key, 1);
        assert_ne!(first_details(&f.s)[0].1, "gone");
    }
}

#[test]
fn a_copy_of_a_changed_file_goes_on_and_its_row_still_says_so_later() {
    let mut f = open();
    search(&mut f.s, "notes*");
    fs::write(f.work.join("notes.txt"), b"other words").unwrap();
    f.s.key("f5");
    assert!(asks(&f.s));
    f.s.key("n");
    f.s.key("end");
    f.s.clock.advance(1);
    let effects = f.s.app.app_tick();
    assert_eq!(
        f.s.run(effects),
        ["notes.txt, changed since this list was made"]
    );
}

#[test]
fn view_and_edit_take_the_focused_file_and_not_the_marked_ones() {
    let mut f = open();
    search(&mut f.s, "*.txt");
    f.s.key("ctrl+a");
    fs::remove_file(f.work.join("notes.txt")).unwrap();
    focus_row(&mut f.s, "raccoon \u{1f99d}.txt");
    f.s.key("f3");
    assert!(f.s.app.viewer_open());
    f.s.key("escape");
    f.s.key("f4");
    assert_eq!(f.recorder.programs.lock().unwrap().len(), 1);
    focus_row(&mut f.s, "notes.txt");
    for key in ["f3", "f4"] {
        let said = f.s.key(key);
        assert_eq!(
            said,
            ["notes.txt, gone since this list was made. Nothing was done."],
            "{key}"
        );
    }
    assert!(!f.s.app.viewer_open());
    assert_eq!(f.recorder.programs.lock().unwrap().len(), 1);
}

#[test]
fn an_untouched_folder_and_untouched_rows_of_one_file_are_as_listed() {
    let mut f = open();
    fs::write(f.work.join("lines.txt"), "jimothy one\njimothy two\n").unwrap();
    let (registry, _) = registry_with_trash(&f.dir.path().join("bin2"));
    let fresh = |hits: &[SearchHit]| {
        for hit in hits {
            let state = stale_check(hit, &registry, &OpContext::new());
            assert_eq!(state, Freshness::Fresh, "{}", hit.place);
        }
    };
    // Folders just written into: on Windows the listing's time for one can
    // lag behind its own, so a folder's time is not compared (lane RP1b).
    for name in ["Quiet one", "Quiet two"] {
        fs::create_dir(f.work.join(name)).unwrap();
        fs::write(f.work.join(name).join("crow.txt"), b"caw").unwrap();
    }
    let folders = "Quiet* and kind folder";
    search(&mut f.s, folders);
    f.s.key("ctrl+a");
    let (_, _, hits) = check_asked(&mut f.s, "f5").unwrap();
    assert_eq!(hits.len(), 2);
    fresh(&hits);
    // Written into after the search too.
    fs::write(f.work.join("Quiet one").join("new.txt"), b"caw").unwrap();
    fresh(&hits);
    f.s.key("escape");
    f.s.key("escape");
    // One row for each matching line: two rows, one file.
    f.s.key("ctrl+f");
    f.s.key("home");
    f.s.key("down");
    f.s.key("enter");
    for _ in 0..folders.len() {
        f.s.key("backspace");
    }
    f.s.key("enter");
    f.s.key("escape");
    f.s.key("ctrl+f");
    let rows = list(&f.s).rows().iter().position(|r| r.id == "rows");
    assert!(f.s.app.focus_dialog_row(rows.unwrap()));
    f.s.key("enter");
    for key in ["home", "down", "down"] {
        f.s.key(key);
    }
    f.s.type_text("jimothy");
    f.s.key("enter");
    let lines = |s: &Session| {
        let rows = list(s).rows().iter();
        rows.filter(|r| r.label == "lines.txt").count()
    };
    assert_eq!(lines(&f.s), 2, "{:?}", list(&f.s).rows());
    f.s.key("ctrl+a");
    let (_, _, hits) = check_asked(&mut f.s, "f5").unwrap();
    assert_eq!(hits.len(), 2, "lines.txt once, and the raccoon");
    fresh(&hits);
    f.s.key("escape");
    // Gone, the count is of files, and both rows of it say so.
    fs::remove_file(f.work.join("lines.txt")).unwrap();
    let said = f.s.key("f5");
    assert_eq!(
        said,
        ["1 of 2 is gone. Nothing was done. First: lines.txt."]
    );
    let details = first_details(&f.s);
    let gone = details.iter().filter(|(_, d)| d == "gone");
    assert_eq!(gone.count(), 2, "{details:?}");
}

#[test]
fn escape_stops_the_check_and_not_the_list() {
    let mut f = open();
    search(&mut f.s, "notes*");
    let check = check_asked(&mut f.s, "delete").unwrap();
    let said = f.s.key_quiet("escape");
    assert_eq!(said, ["Check stopped. Nothing was done."]);
    assert!(f.s.app.take_requests().contains(&Request::StopTargetCheck));
    assert!(f.s.app.results_shown());
    // A late answer does nothing.
    assert!(answer_fresh(&mut f.s, &check).is_empty());
    f.nothing_done();
    let said = f.s.key("escape");
    assert!(said[0].starts_with("Results closed."), "{said:?}");
}

#[test]
fn a_second_press_while_the_check_runs_does_nothing() {
    let mut f = open();
    search(&mut f.s, "notes*");
    let check = check_asked(&mut f.s, "f5").unwrap();
    assert_eq!(check_asked(&mut f.s, "f5"), None);
    // Say Status changes nothing.
    assert_eq!(f.s.key_quiet("ctrl+d").len(), 1);
    let said = answer_fresh(&mut f.s, &check);
    assert!(asks(&f.s), "{said:?}");
    // The answer counts once.
    f.s.key("n");
    assert!(answer_fresh(&mut f.s, &check).is_empty());
    f.nothing_done();
}

#[test]
fn anything_else_he_does_meanwhile_lets_the_action_go() {
    type Move = (&'static str, fn(&mut Session));
    let moves: [Move; 8] = [
        ("down and back up", |s| {
            s.key_quiet("down");
            s.key_quiet("up");
        }),
        ("a letter and back", |s| {
            s.key_quiet("r");
            s.key_quiet("home");
        }),
        ("a click", |s| {
            assert!(s.app.focus_dialog_row(1));
        }),
        ("a mark", |s| {
            s.key_quiet("ctrl+a");
        }),
        ("the palette opened and closed", |s| {
            s.key_quiet("ctrl+p");
            s.key_quiet("escape");
        }),
        ("the list closed and opened again", |s| {
            let id = s.app.dialog().unwrap().0;
            s.app.handle(AppEvent::Answer {
                dialog: id,
                answer: Answer::Cancel,
            });
            s.command(ids::SEARCH_RESULTS);
        }),
        ("a new search", |s| {
            s.key_quiet("ctrl+f");
            s.key("home");
            s.key("enter");
        }),
        ("another action", |s| {
            assert!(check_asked(s, "f6").is_some());
        }),
    ];
    for (what, act) in moves {
        let mut f = open();
        search(&mut f.s, "*.txt");
        let check = check_asked(&mut f.s, "f5").unwrap();
        act(&mut f.s);
        let said = answer_fresh(&mut f.s, &check);
        assert!(said.is_empty(), "{what}: {said:?}");
        assert!(!asks(&f.s), "{what}");
        f.nothing_done();
    }
}

#[test]
fn a_check_that_takes_long_says_so_once_with_the_count() {
    let mut f = open();
    search(&mut f.s, "*.txt");
    f.s.key("ctrl+a");
    let (search, token, _) = check_asked(&mut f.s, "f5").unwrap();
    let mut slow = |token| {
        let effects = f.s.app.handle(AppEvent::TargetsSlow { search, token });
        f.s.run_quiet(effects)
    };
    assert!(slow(token + 1).is_empty(), "another check's");
    assert_eq!(slow(token), ["Checking 4 files. Escape stops."]);
    f.s.key_quiet("escape");
    let effects = f.s.app.handle(AppEvent::TargetsSlow { search, token });
    assert!(f.s.run_quiet(effects).is_empty(), "a stopped one's");
}

#[test]
fn a_row_check_answered_meanwhile_says_nothing_twice() {
    let mut f = open();
    search(&mut f.s, "notes*");
    let row = list(&f.s).focused().unwrap().id.clone();
    fs::remove_file(f.work.join("notes.txt")).unwrap();
    let (search, ..) = check_asked(&mut f.s, "f5").unwrap();
    let late = |s: &mut Session| {
        let effects = s.app.handle(AppEvent::StaleChecked {
            search,
            row: row.clone(),
            freshness: Freshness::Gone,
        });
        s.run_quiet(effects)
    };
    assert!(late(&mut f.s).is_empty(), "before the action's answer");
    f.s.key_quiet("escape");
    assert_eq!(f.s.key("f5"), ["Gone: notes.txt. Nothing was done."]);
    assert!(late(&mut f.s).is_empty(), "and after it");
}

#[test]
fn in_a_collections_list_a_gone_item_stops_the_other_keys_and_is_still_taken_out() {
    let mut f = open();
    let places = ["report.pdf", "gone.txt", "notes.txt"].map(|n| place(&f.work.join(n)));
    let store = Collections::in_state_folder(&f.dir.path().join("state"));
    store
        .add("Trip photos", places.to_vec(), f.s.clock.as_ref())
        .unwrap();
    f.s.command(ids::COLLECTIONS);
    f.s.key("enter");
    f.s.key("ctrl+a");
    for key in ["f5", "f6", "shift+delete"] {
        assert_eq!(
            f.s.key(key),
            ["1 of 3 is gone. Nothing was done. First: gone.txt."],
            "{key}"
        );
        f.nothing_done();
    }
    // The word there stays "missing", said once.
    let row = list(&f.s).rows().iter().find(|r| r.label == "gone.txt");
    let details = &row.unwrap().details;
    assert_eq!(details[0], "missing");
    assert!(!details.contains(&"gone".to_owned()), "{details:?}");
    // The trash key takes the items out, the gone one too.
    let said = f.s.key("delete");
    assert!(
        said[0].starts_with("Removed 3 from Trip photos."),
        "{said:?}"
    );
    f.nothing_done();
    assert!(f.work.join("report.pdf").exists());
}

#[test]
fn in_a_labels_list_a_gone_item_stops_the_other_keys_and_is_still_taken_out() {
    let mut f = open();
    for name in ["notes.txt", "report.pdf"] {
        f.s.focus(name);
        f.s.key("ctrl+1");
    }
    fs::remove_file(f.work.join("notes.txt")).unwrap();
    f.s.command(ids::LABELS);
    f.s.key("enter");
    f.s.key("ctrl+a");
    for key in ["f5", "f6", "shift+delete"] {
        assert_eq!(
            f.s.key(key),
            ["1 of 2 is gone. Nothing was done. First: notes.txt."],
            "{key}"
        );
        f.nothing_done();
    }
    let said = f.s.key("delete");
    assert!(
        said[0].starts_with("Label urgent removed from 2 items."),
        "{said:?}"
    );
    f.nothing_done();
}

#[test]
fn members_of_an_archive_that_is_gone_are_gone_and_a_refusal_comes_first() {
    let dir = temp();
    let demo = demo(dir.path());
    let (registry, trash) = registry_with_trash(&dir.path().join("bin"));
    let out = demo.join("out");
    let mut s = Session::open(place(&demo), place(&out), registry, Setup::default());
    crate::search_archives::search(&mut s, "name a.txt or name d.txt", "", true);
    s.key("ctrl+a");
    // Refused before any file is read: no check is asked for.
    let said = s.key_quiet("f6");
    assert_eq!(
        said,
        ["Archives are read only here. Use Pack to make a new one."]
    );
    assert_eq!(check_in(&mut s), None);
    // Untouched, the members go on.
    s.key("f5");
    assert!(asks(&s));
    s.key("n");
    fs::rename(demo.join("course.zip"), demo.join("moved.zip")).unwrap();
    for key in ["f5", "delete"] {
        let said = s.key(key);
        assert_eq!(said.len(), 1, "{key}: {said:?}");
        assert!(
            said[0].starts_with("2 of 2 are gone. Nothing was done. First: "),
            "{key}: {said:?}"
        );
        assert!(!asks(&s));
    }
    assert_eq!(trash.count(), 0);
}

/// A place whose facts wait until the test lets them through: `held://`.
#[derive(Debug)]
struct Held(Mutex<Receiver<()>>);

impl Provider for Held {
    fn scheme(&self) -> &str {
        "held"
    }
    fn capabilities(&self, _: &Place) -> Capabilities {
        Capabilities::read_only()
    }
    fn list(&self, _: &Place, _: &OpContext) -> Result<Vec<Entry>, VfsError> {
        Ok(Vec::new())
    }
    fn stat(&self, _: &Place, _: &OpContext) -> Result<Entry, VfsError> {
        let _ = self.0.lock().unwrap().recv();
        Err(VfsError::NotFound)
    }
    fn read(&self, _: &Place, _: &OpContext) -> Result<Box<dyn Read + Send>, VfsError> {
        Err(VfsError::NotFound)
    }
    fn write(
        &self,
        _: &Place,
        _: WriteMode,
        _: &OpContext,
    ) -> Result<Box<dyn FileWriter>, VfsError> {
        Err(VfsError::ReadOnlyFilesystem)
    }
    fn create_dir(&self, _: &Place, _: &OpContext) -> Result<(), VfsError> {
        Err(VfsError::ReadOnlyFilesystem)
    }
    fn rename(&self, _: &Place, _: &Place, _: &OpContext) -> Result<(), VfsError> {
        Err(VfsError::ReadOnlyFilesystem)
    }
    fn remove(&self, _: &Place, _: &OpContext) -> Result<(), VfsError> {
        Err(VfsError::ReadOnlyFilesystem)
    }
    fn set_attributes(
        &self,
        _: &Place,
        _: &AttributeChange,
        _: &OpContext,
    ) -> Result<AttributeChange, VfsError> {
        Err(VfsError::ReadOnlyFilesystem)
    }
}

/// A runtime over the held place, what lets its facts through, and a hit
/// there.
fn held() -> (
    diroxide_app::Runtime,
    Sender<()>,
    SearchHit,
    tempfile::TempDir,
) {
    let dir = temp();
    let (mut registry, _) = registry_with_trash(&dir.path().join("bin"));
    let (let_go, held) = channel();
    registry.register(
        "held",
        Arc::new(Held(Mutex::new(held))) as Arc<dyn Provider>,
    );
    let at = Place::parse("held://box/a.txt").unwrap();
    let hit = SearchHit::new(at, Entry::new("a.txt", EntryKind::File));
    (quiet_runtime(Arc::new(registry)), let_go, hit, dir)
}

/// The runtime's events until it is idle, half a minute at most.
fn events(runtime: &mut diroxide_app::Runtime, until_first: bool) -> Vec<AppEvent> {
    let end = Instant::now() + Duration::from_secs(30);
    let mut all = Vec::new();
    while Instant::now() < end {
        let busy = runtime.is_busy();
        all.extend(runtime.poll());
        if !busy || (until_first && !all.is_empty()) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    all
}

#[test]
fn one_check_answers_once_for_all_and_says_when_it_is_slow() {
    let (mut runtime, let_go, hit, _dir) = held();
    runtime.request(Request::CheckTargets {
        search: 3,
        token: 9,
        hits: vec![hit.clone(), hit.clone()],
    });
    let first = events(&mut runtime, true);
    assert!(
        matches!(
            first[..],
            [AppEvent::TargetsSlow {
                search: 3,
                token: 9
            }]
        ),
        "{first:?}"
    );
    let_go.send(()).unwrap();
    let_go.send(()).unwrap();
    let rest = events(&mut runtime, false);
    match &rest[..] {
        [
            AppEvent::TargetsChecked {
                search: 3,
                token: 9,
                results,
            },
        ] => {
            let gone = (hit.place.clone(), Freshness::Gone);
            assert_eq!(results, &[gone.clone(), gone]);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_stopped_check_and_one_replaced_by_another_answer_nothing() {
    let (mut runtime, let_go, hit, _dir) = held();
    let check = |token| Request::CheckTargets {
        search: 1,
        token,
        hits: vec![hit.clone()],
    };
    runtime.request(check(1));
    runtime.request(Request::StopTargetCheck);
    let_go.send(()).unwrap();
    let said = events(&mut runtime, false);
    assert!(said.is_empty(), "{said:?}");
    runtime.request(check(2));
    runtime.request(check(3));
    let_go.send(()).unwrap();
    let_go.send(()).unwrap();
    let said = events(&mut runtime, false);
    assert!(
        matches!(said[..], [AppEvent::TargetsChecked { token: 3, .. }]),
        "{said:?}"
    );
}
