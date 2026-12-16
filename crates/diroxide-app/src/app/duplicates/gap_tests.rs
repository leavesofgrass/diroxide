//! The known gaps of the duplicates dialog, closed in alpha 6 (lane FA):
//! marks kept after Escape, the scope "a collection", Pause and Cancel
//! from the Jobs list, and the hash cache's row. Over the fake provider
//! serving the local places, with a state folder of the test's own.

use std::sync::Arc;
use std::time::{Duration, Instant};

use diroxide_config::Paths;
use diroxide_core::{Command, CommandId, Effect, FixedClock, Timestamp, UtcOffset};
use diroxide_ops::FakeProvider;
use diroxide_search::Collections;
use diroxide_vfs::Registry;

use super::*;
use crate::app::{AppEvent, AppOptions};
use crate::dups_ui::{CACHE_NOT_READ, CACHE_NOT_SAVED, WHICH_COLLECTION};
use crate::jobs::QueueRequest;
use crate::runtime::Runtime;

fn local(path: &str) -> Place {
    if cfg!(windows) {
        Place::parse(&format!("D:{}", path.replace('/', "\\"))).unwrap()
    } else {
        Place::parse(path).unwrap()
    }
}

/// Two copies of one text and one other text.
fn folder() -> FakeProvider {
    let fake = FakeProvider::new();
    fake.add_folder(&local("/docs"));
    fake.add_folder(&local("/docs/keep"));
    fake.add_file(&local("/docs/keep/a.txt"), b"alpha bytes");
    fake.add_file(&local("/docs/b.txt"), b"alpha bytes");
    fake.add_file(&local("/docs/c.txt"), b"alpha bytes");
    fake.add_file(&local("/docs/other.txt"), b"something else");
    fake
}

struct Rig {
    app: App,
    runtime: Runtime,
    _state: Option<tempfile::TempDir>,
}

fn clock() -> Arc<FixedClock> {
    Arc::new(FixedClock::new(
        Timestamp::from_civil(2026, 11, 28, 19, 0, 0, UtcOffset::UTC).unwrap(),
        UtcOffset::UTC,
    ))
}

/// The app over the fake; with `state`, a state folder of the test's own
/// under its temporary folder, never the owner's.
fn rig(fake: &FakeProvider, state: bool, cache: bool) -> Rig {
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    let mut options = AppOptions::new(local("/docs"), local("/docs/keep"));
    options.clock = clock();
    options.settings.dialog_settle_ms = 0;
    options.settings.duplicates.hash_cache = cache;
    let mut app = App::new(options);
    let mut runtime =
        crate::test_doors::runtime(Arc::new(registry)).with_trash_bin(Arc::new(fake.trash_list()));
    let dir = state.then(|| tempfile::tempdir().unwrap());
    if let Some(dir) = &dir {
        let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
        runtime = runtime.with_paths(paths);
    }
    let start = app.start();
    runtime.run_until_idle(&mut app, start);
    Rig {
        app,
        runtime,
        _state: dir,
    }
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

impl Rig {
    fn key(&mut self, name: &str) -> Vec<String> {
        let effects = self.app.handle(AppEvent::Key(Key::parse(name).unwrap()));
        said(self.runtime.run_until_idle(&mut self.app, effects))
    }

    fn command(&mut self, id: CommandId) -> Vec<String> {
        let effects = self.app.dispatch(&Command::new(id));
        said(self.runtime.run_until_idle(&mut self.app, effects))
    }

    fn rows(&self) -> Vec<(String, String)> {
        match self.app.dialogs.last() {
            Some((_, Dialog::Choose { list, .. })) => list
                .rows()
                .iter()
                .map(|r| (r.id.clone(), r.label.clone()))
                .collect(),
            _ => Vec::new(),
        }
    }

    fn enter_on(&mut self, id: &str) -> Vec<String> {
        let at = self.rows().iter().position(|(row, _)| row == id);
        let at = at.unwrap_or_else(|| panic!("no row {id}: {:?}", self.rows()));
        assert!(self.app.focus_dialog_row(at));
        self.key("enter")
    }

    /// The groups, the copies outside keep marked.
    fn marked_groups(&mut self) {
        let mut setup = self
            .app
            .dups_setup(Side::Left, DupScope::ThisFolder)
            .unwrap();
        setup.ask_above = None;
        let effects = self.app.start_dups(setup);
        self.runtime.run_until_idle(&mut self.app, effects);
        assert_eq!(self.app.dialog_purpose(), Some("DupsGroups"));
        self.command(ids::DUPS_KEEP);
        self.enter_on("shortest");
        assert_eq!(self.app.dialog_purpose(), Some("DupsGroups"));
    }
}

#[test]
fn marks_kept_after_escape_come_back_only_as_the_groups_list() {
    let fake = folder();
    let mut rig = rig(&fake, false, false);
    rig.marked_groups();
    assert_eq!(rig.key("escape"), Vec::<String>::new());
    assert_eq!(rig.app.dialog_purpose(), None);
    // While the list is closed no act reaches the kept marks.
    for id in [ids::DUPS_LINK, ids::DUPS_DELETE_FOR_GOOD, ids::DUPS_KEEP] {
        assert_eq!(rig.command(id), [NO_GROUPS_OPEN]);
        assert_eq!(rig.app.dialog_purpose(), None);
    }
    // They come back as a row of Find duplicates.
    rig.command(ids::FIND_DUPLICATES);
    let last = rig
        .rows()
        .into_iter()
        .find(|(id, _)| id == "last")
        .map(|(_, label)| label)
        .unwrap();
    assert_eq!(last, "Last search: 1 group, 2 marked");
    assert_eq!(last.chars().count(), 30);
    // Enter shows the groups, every mark, before any action row.
    rig.enter_on("last");
    assert_eq!(rig.app.dialog_purpose(), Some("DupsGroups"));
    assert_eq!(rig.app.top_row_id().as_deref(), Some("g0"));
    let marks = match rig.app.dialogs.last() {
        Some((_, Dialog::Choose { list, .. })) => list.rows()[0].details.clone(),
        _ => Vec::new(),
    };
    assert_eq!(marks, ["2 marked"]);
    // A new search drops them.
    rig.key("escape");
    let effects = rig.app.start_dups(
        rig.app
            .dups_setup(Side::Left, DupScope::ThisFolder)
            .unwrap(),
    );
    rig.runtime.run_until_idle(&mut rig.app, effects);
    rig.key("escape");
    rig.app.dups.kept = None;
    rig.command(ids::FIND_DUPLICATES);
    assert!(rig.rows().iter().all(|(id, _)| id != "last"));
}

#[test]
fn a_new_search_and_a_job_drop_the_kept_marks() {
    let fake = folder();
    let mut rig = rig(&fake, false, false);
    rig.marked_groups();
    rig.key("escape");
    assert!(rig.app.dups.kept.is_some());
    let setup = rig
        .app
        .dups_setup(Side::Left, DupScope::ThisFolder)
        .unwrap();
    let _ = rig.app.start_dups(setup);
    assert!(rig.app.dups.kept.is_none(), "a new search drops them");
    // A groups list closed another way than Escape loses its marks.
    let mut rig = self::rig(&fake, false, false);
    rig.marked_groups();
    let effects = rig.app.close_all();
    rig.runtime.run_until_idle(&mut rig.app, effects);
    assert!(rig.app.dups.kept.is_none());
}

#[test]
fn a_collection_is_searched_through_its_items_and_the_gone_are_said() {
    let fake = folder();
    let mut rig = rig(&fake, true, false);
    let state = rig._state.as_ref().unwrap().path().join("state");
    std::fs::create_dir_all(&state).unwrap();
    let collections = Collections::in_state_folder(&state);
    let items = vec![
        local("/docs/b.txt"),
        local("/docs/c.txt"),
        local("/docs/gone.txt"),
    ];
    collections
        .add("Trip photos", items, clock().as_ref())
        .unwrap();
    let opened = rig.command(ids::FIND_DUPLICATES);
    assert!(
        rig.rows()
            .iter()
            .any(|(id, label)| id == "collection" && label == "In a collection"),
        "{opened:?}"
    );
    assert_eq!(IN_A_COLLECTION.chars().count(), 15);
    let listed = rig.enter_on("collection");
    assert!(listed[0].starts_with(WHICH_COLLECTION), "{listed:?}");
    assert_eq!(WHICH_COLLECTION.chars().count(), 35);
    let options = rig.enter_on("Trip photos");
    assert_eq!(rig.app.dialog_purpose(), Some("DupsOptions"), "{options:?}");
    let gone = "1 item gone, not searched.";
    assert!(options.iter().any(|s| s == gone), "{options:?}");
    assert_eq!(gone.chars().count(), 26);
    let find = rig.rows()[0].1.clone();
    assert_eq!(find, "Find now: collection Trip photos");
    let found = rig.enter_on("find");
    assert_eq!(rig.app.dialog_purpose(), Some("DupsGroups"), "{found:?}");
    assert!(
        found.iter().any(|s| s.starts_with("1 group, 2 files")),
        "{found:?}"
    );
}

#[test]
fn the_cache_row_follows_the_setting_and_the_cache_lives_in_the_state_folder() {
    let fake = folder();
    let mut rig = rig(&fake, true, true);
    let state = rig._state.as_ref().unwrap().path().join("state");
    rig.command(ids::FIND_DUPLICATES);
    rig.enter_on("this");
    let cache = rig
        .rows()
        .into_iter()
        .find(|(id, _)| id == "cache")
        .unwrap();
    assert_eq!(cache.1, "Hash cache: on");
    assert_eq!(cache.1.chars().count(), 14);
    // Changed for this search, and said.
    assert_eq!(rig.enter_on("cache"), ["Hash cache: off, reads every file"]);
    assert_eq!("Hash cache: off, reads every file".chars().count(), 33);
    assert_eq!(rig.enter_on("cache"), ["Hash cache: on"]);
    let found = rig.enter_on("find");
    assert_eq!(rig.app.dialog_purpose(), Some("DupsGroups"), "{found:?}");
    assert!(state.join("duplicates-hash-cache.json").exists());
    assert_eq!(CACHE_NOT_READ.chars().count(), 29);
    assert_eq!(CACHE_NOT_SAVED.chars().count(), 30);
    // With the setting off, no cache file is opened or written.
    let mut rig = self::rig(&fake, true, false);
    let state = rig._state.as_ref().unwrap().path().join("state");
    rig.command(ids::FIND_DUPLICATES);
    rig.enter_on("this");
    let cache = rig
        .rows()
        .into_iter()
        .find(|(id, _)| id == "cache")
        .unwrap();
    assert_eq!(cache.1, "Hash cache: off, reads every file");
    rig.enter_on("find");
    assert!(!state.join("duplicates-hash-cache.json").exists());
}

/// Hands events to the app until `done` says so, or a minute passes;
/// returns the progress lines that said a pause.
fn pump(rig: &mut Rig, done: impl Fn(&App) -> bool) -> usize {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut paused = 0;
    while !done(&rig.app) && Instant::now() < deadline {
        for event in rig.runtime.wait(Duration::from_millis(50)) {
            if let AppEvent::Duplicates(note) = &event
                && let DupsNote::Progress { progress, .. } = note.as_ref()
                && progress.paused
            {
                paused += 1;
            }
            let effects = rig.app.handle(event);
            rig.runtime.carry_out(&mut rig.app, effects);
        }
    }
    paused
}

fn slow_folder() -> FakeProvider {
    let fake = folder();
    for n in 0..6 {
        fake.add_file(&local(&format!("/docs/more{n}.txt")), b"more bytes");
    }
    fake.switches_mut().latency.per_call = Duration::from_millis(15);
    fake
}

#[test]
fn pause_from_the_jobs_list_holds_the_search_once_and_resume_goes_on() {
    let fake = slow_folder();
    let mut rig = rig(&fake, false, false);
    let mut setup = rig
        .app
        .dups_setup(Side::Left, DupScope::ThisFolder)
        .unwrap();
    setup.ask_above = None;
    setup.interval_ms = 250;
    let effects = rig.app.start_dups(setup);
    rig.runtime.carry_out(&mut rig.app, effects);
    let job = rig.app.jobs.newest().unwrap();
    rig.app.request(Request::Queue(QueueRequest::Pause(job)));
    rig.runtime.carry_out(&mut rig.app, Vec::new());
    let heard = pump(&mut rig, |app| app.jobs.line().contains("paused"));
    assert_eq!(heard, 1, "a pause is said once: {}", rig.app.jobs.line());
    assert!(rig.app.dialog_purpose().is_none(), "it holds");
    rig.app.request(Request::Queue(QueueRequest::Resume(job)));
    rig.runtime.carry_out(&mut rig.app, Vec::new());
    let more = pump(&mut rig, |app| app.dialog_purpose() == Some("DupsGroups"));
    assert_eq!(more, 0, "no second pause line");
    assert_eq!(rig.app.dialog_purpose(), Some("DupsGroups"));
}

#[test]
fn cancel_from_the_jobs_list_still_stops_the_search() {
    let fake = slow_folder();
    let mut rig = rig(&fake, false, false);
    let mut setup = rig
        .app
        .dups_setup(Side::Left, DupScope::ThisFolder)
        .unwrap();
    setup.ask_above = None;
    let effects = rig.app.start_dups(setup);
    rig.runtime.carry_out(&mut rig.app, effects);
    let job = rig.app.jobs.newest().unwrap();
    let effects = rig.app.cancel_job(job);
    let mut heard = said(rig.runtime.carry_out(&mut rig.app, effects));
    if matches!(rig.app.dialogs.last(), Some((_, Dialog::Confirm { .. }))) {
        let effects = rig.app.handle(AppEvent::Key(Key::parse("y").unwrap()));
        heard.extend(said(rig.runtime.carry_out(&mut rig.app, effects)));
    }
    let deadline = Instant::now() + Duration::from_secs(60);
    while rig.app.jobs.kind_of(job).is_some() && Instant::now() < deadline {
        for event in rig.runtime.wait(Duration::from_millis(50)) {
            let effects = rig.app.handle(event);
            heard.extend(said(rig.runtime.carry_out(&mut rig.app, effects)));
        }
    }
    assert!(
        heard
            .iter()
            .any(|s| s == "Finding duplicates was cancelled."),
        "{heard:?}"
    );
    assert!(rig.app.jobs.kind_of(job).is_none());
}
