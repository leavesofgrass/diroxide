//! Alpha 6's lists drawn by the terminal (lane CL, commit 60): each read
//! as a 40-cell display gets it, the meaning in the first 40 cells and
//! the hardware cursor on the focused row; and the order of `diro -`'s
//! start line beside the panel's arrival line. The places are the test's
//! own folder; nothing is trashed, nothing runs.

// Test helpers: a failure is the test's.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use diroxide_app::{App, Runtime};
use diroxide_cli::OpenOptions;
use diroxide_config::Paths;
use diroxide_core::format::{BRAILLE_CELLS, within_cells};
use diroxide_core::{Key, Place};
use diroxide_theme::ColorSupport;
use diroxide_tui::{Screen, Session, TuiOptions};
use diroxide_vfs::Registry;
use ratatui::Terminal;
use ratatui::backend::TestBackend;

fn place(path: &Path) -> Place {
    Place::parse(path.to_str().unwrap()).unwrap()
}

/// A folder with two files, the test's config with a saved task, and its
/// own state folder.
fn home() -> (tempfile::TempDir, Paths) {
    let dir = tempfile::Builder::new()
        .prefix("cli-lists-")
        .tempdir()
        .unwrap();
    let work = dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    fs::write(work.join("notes.txt"), b"notes").unwrap();
    fs::write(work.join("report.md"), b"# Report\n").unwrap();
    let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
    fs::create_dir_all(paths.config_dir.join(Paths::TASKS)).unwrap();
    fs::write(
        paths.config_file(Paths::SETTINGS),
        "dialog_settle_ms = 0\nscreen_reader_mode = \"on\"\n",
    )
    .unwrap();
    fs::write(
        paths
            .config_dir
            .join(Paths::TASKS)
            .join("photos-to-nas.toml"),
        format!(
            "name = \"photos-to-nas\"\nkind = \"synchronize\"\nhere = '{}'\nthere = '{}'\nmode = \"mirror-there\"\n",
            work.display(),
            dir.path().join("copy").display()
        ),
    )
    .unwrap();
    (dir, paths)
}

fn build(dir: &Path, paths: &Paths) -> (App, Runtime) {
    let options = OpenOptions {
        places: vec![dir.join("work").to_str().unwrap().to_owned()],
        ..OpenOptions::default()
    };
    diroxide_cli::open::build_on(
        &options,
        Some(paths),
        &place(dir),
        Arc::new(Registry::with_local()),
    )
    .unwrap()
}

fn session<'a>(app: &'a mut App, runtime: &'a mut Runtime) -> Session<'a, TestBackend> {
    app.set_headless(true);
    let terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let options = TuiOptions {
        screen_reader: app.screen_reader(),
        color: Some(ColorSupport::NoColor),
        ..TuiOptions::default()
    };
    Session::new(app, runtime, terminal, options)
}

/// Steps a fifth of a second at a time, as a person pressing keys does.
struct Clock(std::cell::Cell<Instant>);

impl Clock {
    fn new() -> Self {
        Self(std::cell::Cell::new(Instant::now()))
    }

    fn settle(&self, s: &mut Session<'_, TestBackend>) {
        let now = self.0.get();
        s.settle(now, Duration::from_secs(20));
        s.tick(now);
        s.draw(now).unwrap();
        self.0.set(now + Duration::from_millis(200));
        s.tick(self.0.get());
        s.draw(self.0.get()).unwrap();
    }

    fn press(&self, s: &mut Session<'_, TestBackend>, key: &str) -> Screen {
        s.key(Key::parse(key).unwrap(), self.0.get());
        self.settle(s);
        s.screen()
    }

    fn type_text(&self, s: &mut Session<'_, TestBackend>, text: &str) {
        for c in text.chars() {
            s.key(
                Key::new(
                    diroxide_core::KeyCode::Char(c),
                    diroxide_core::Modifiers::NONE,
                ),
                self.0.get(),
            );
        }
        self.settle(s);
    }
}

/// The hardware cursor is on a line that starts with `row` from the
/// cursor's cell, and the line says it within its first 40 cells.
fn cursor_on(s: &Session<'_, TestBackend>, row: &str) {
    let screen = s.screen();
    let backend = s.terminal().backend();
    assert!(backend.cursor_visible());
    let at = backend.cursor_position();
    let line = &screen.lines[usize::from(at.y)];
    let start: String = line.chars().skip(usize::from(at.x)).collect();
    assert!(
        start.starts_with(row),
        "the cursor's line \"{line}\" does not start with {row}: {:#?}",
        screen.lines
    );
    assert!(within_cells(&start, row), "{start}");
}

#[test]
fn the_tasks_list_reads_name_first_with_the_cursor_on_its_row() {
    let (dir, paths) = home();
    let (mut app, mut runtime) = build(dir.path(), &paths);
    let mut s = session(&mut app, &mut runtime);
    let clock = Clock::new();
    s.start(clock.0.get());
    clock.settle(&mut s);
    clock.press(&mut s, "ctrl+p");
    clock.type_text(&mut s, "tasks");
    clock.press(&mut s, "enter");
    // The list's own load is off the input thread: let it arrive.
    for _ in 0..10 {
        clock.settle(&mut s);
    }
    let screen = s.screen();
    let row = "Photos to nas, synchronize, mirror there";
    assert!(
        screen.lines.iter().any(|l| l.contains(row)),
        "{:#?}",
        screen.lines
    );
    cursor_on(&s, row);
    let said: Vec<String> = s.said().iter().map(|m| m.text.clone()).collect();
    let name = said
        .iter()
        .find(|l| l.starts_with("Tasks: "))
        .unwrap_or_else(|| panic!("{said:#?}"));
    assert!(within_cells(name, "Tasks: 1 saved"), "{name}");
    assert!(row.chars().count() <= BRAILLE_CELLS);
}

#[test]
fn the_standard_input_list_opens_with_its_start_line_and_the_cursor_on_a_path() {
    let (dir, paths) = home();
    let (mut app, mut runtime) = build(dir.path(), &paths);
    let work = dir.path().join("work");
    app.open_place_list_at_start(
        diroxide_cli::cmd::stdin_list::TITLE,
        "2 paths from standard input",
        vec![
            place(&work.join("notes.txt")),
            place(&work.join("report.md")),
        ],
    );
    let mut s = session(&mut app, &mut runtime);
    let clock = Clock::new();
    s.start(clock.0.get());
    for _ in 0..10 {
        clock.settle(&mut s);
    }
    let said: Vec<String> = s.said().iter().map(|m| m.text.clone()).collect();
    let list = said
        .iter()
        .position(|l| l.starts_with("2 paths from standard input"))
        .unwrap_or_else(|| panic!("{said:#?}"));
    let arrival = said
        .iter()
        .position(|l| l.starts_with("work"))
        .unwrap_or_else(|| panic!("{said:#?}"));
    // Today's order: the list's start line is said before the panel's
    // arrival line. It should be after it (alpha 5's left item, ruling
    // R44): the order is made in the app's start (`App::start`,
    // `app/searching.rs`), the stage 5 lane's to fix. When it is fixed
    // this assertion flips to `arrival < list`.
    assert!(list < arrival, "{said:#?}");
    assert!(within_cells(&said[list], "2 paths from standard input"));
    cursor_on(&s, "notes.txt");
}
