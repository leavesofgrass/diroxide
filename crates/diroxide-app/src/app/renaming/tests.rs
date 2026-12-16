//! Batch rename in the app, driven through the runtime on folders of its
//! own made in the temporary folder: the rules list, the preview, apply
//! with its recheck and one job, the editor door through a fake editor
//! that never starts a program, and the presets.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use diroxide_config::Paths;
use diroxide_core::{FixedClock, Timestamp, UtcOffset};

use super::*;
use crate::app::{AppEvent, AppOptions};
use crate::runtime::{Launcher, Program, Runtime};

/// An editor that never starts: it rewrites the file it is given with a
/// function, as the owner would in the editor, and keeps what it saw.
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

struct Fixture {
    _dir: tempfile::TempDir,
    folder: PathBuf,
    state: PathBuf,
    config: PathBuf,
    app: App,
    runtime: Runtime,
    editor: Arc<FakeEditor>,
}

fn place(path: &Path) -> Place {
    Place::parse(path.to_str().unwrap()).unwrap()
}

/// A folder of photos, its files made here, the app on it with every
/// entry marked.
fn fixture(names: &[&str], edit: impl Fn(&str) -> String + Send + Sync + 'static) -> Fixture {
    let files: Vec<(&str, Vec<u8>)> = names
        .iter()
        .map(|name| (*name, name.as_bytes().to_vec()))
        .collect();
    fixture_with(&files, edit)
}

/// The same, each file with the bytes given.
fn fixture_with(
    files: &[(&str, Vec<u8>)],
    edit: impl Fn(&str) -> String + Send + Sync + 'static,
) -> Fixture {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("photos");
    let state = dir.path().join("state");
    let config = dir.path().join("config");
    for made in [&folder, &state, &config] {
        std::fs::create_dir_all(made).unwrap();
    }
    for (name, data) in files {
        std::fs::write(folder.join(name), data).unwrap();
    }
    let mut options = AppOptions::new(place(&folder), place(dir.path()));
    options.clock = Arc::new(FixedClock::new(
        Timestamp::from_civil(2026, 11, 12, 16, 0, 0, UtcOffset::UTC).unwrap(),
        UtcOffset::UTC,
    ));
    options.settings.dialog_settle_ms = 0;
    let editor = Arc::new(FakeEditor {
        edit: Box::new(edit),
        seen: Mutex::new(Vec::new()),
    });
    let mut app = App::new(options);
    // Every details read goes through a runner that starts nothing.
    app.set_tool_runner(Arc::new(diroxide_vfs::NoTools));
    let mut runtime = crate::test_doors::local()
        .with_paths(Paths::new(config.clone(), state.clone()))
        .with_launcher(editor.clone());
    let start = app.start();
    runtime.run_until_idle(&mut app, start);
    let mut fixture = Fixture {
        _dir: dir,
        folder,
        state,
        config,
        app,
        runtime,
        editor,
    };
    fixture.run(ids::SELECT_ALL);
    fixture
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

    /// Enter on a row of the list on top, by its id.
    fn enter(&mut self, row: &str) -> Vec<String> {
        match self.app.dialogs.last_mut() {
            Some((_, Dialog::Choose { list, .. })) => {
                assert!(list.focus_id(row), "no row {row} in {}", list.title());
            }
            other => panic!("not a list: {other:?}"),
        }
        self.run(ids::ACCEPT)
    }

    /// Types a field's whole text and presses Enter.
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

    fn key(&mut self, text: &str) -> Vec<String> {
        // Through the key path, as the owner presses it (lane AS).
        let key = Key::parse(text).unwrap();
        let effects = self.app.handle(AppEvent::Key(key));
        self.settle(effects)
    }

    /// The rows of the list on top.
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

    fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.folder)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    /// Adds a plain replacement through the prompts.
    fn add_replace(&mut self, find: &str, with: &str) -> Vec<String> {
        self.enter("add");
        self.enter("replace");
        self.answer(find);
        self.answer(with)
    }
}

fn fits(line: &str) {
    assert!(line.chars().count() <= 40, "{line}: over 40 cells");
}

const PHOTOS: [&str; 3] = ["IMG_0001.jpg", "IMG_0002.jpg", "IMG_0003.jpg"];

fn unchanged(text: &str) -> String {
    text.to_owned()
}

#[test]
fn the_rules_list_opens_on_the_marked_files_and_says_the_count_once() {
    let mut f = fixture(&PHOTOS, unchanged);
    let said = f.run(ids::BATCH_RENAME);
    assert_eq!(
        said[0],
        "Batch rename, 3 files, Reading the folder first, 1 of 12"
    );
    assert_eq!(said[1], "No file would change.");
    assert_eq!(said.len(), 2);
    fits(READING);
    assert_eq!(f.title(), "Batch rename, 3 files");
    // A rule made by its prompts: the count line said once, no row read.
    let said = f.add_replace("IMG_", "trip-");
    assert_eq!(said, ["3 of 3 files will change. No problems."]);
    fits(&said[0]);
    let rows = f.rows();
    assert_eq!(rows[0], "3 of 3 files will change. No problems.");
    assert_eq!(rows[1], "Rename now");
    assert_eq!(rows[2], "Replace IMG_ with trip-, in the name");
    assert_eq!(rows[3], "Add a rule");
    assert_eq!(rows[4], "Counter: from 1, step 1, 1 digit");
    for row in &rows[1..] {
        fits(row);
    }
}

#[test]
fn the_preview_is_named_by_the_count_line_and_space_skips_a_row() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.add_replace("IMG_", "trip-");
    let said = f.enter("count");
    assert!(
        said[0].starts_with("3 of 3 files will change. No problems., "),
        "{said:?}"
    );
    assert_eq!(
        f.rows(),
        [
            "IMG_0001.jpg becomes trip-0001.jpg",
            "IMG_0002.jpg becomes trip-0002.jpg",
            "IMG_0003.jpg becomes trip-0003.jpg",
        ]
    );
    fits(&f.rows()[0]);
    // Space skips the focused row and says it once; again takes it back.
    let said = f.key("space");
    assert_eq!(said, ["Skipped by you: IMG_0001.jpg"]);
    assert_eq!(f.title(), "2 of 3 files will change. No problems.");
    let said = f.key("space");
    assert_eq!(said, ["IMG_0001.jpg becomes trip-0001.jpg"]);
    // F2 edits the row's new name.
    f.key("f2");
    assert_eq!(f.title(), "New name for IMG_0001.jpg");
    let said = f.answer("first.jpg");
    // The engine's row words: the state and the old name in the first
    // 40 cells, the new name after them (45 cells in all).
    assert_eq!(said, ["Edited by you: IMG_0001.jpg becomes first.jpg"]);
    fits("Edited by you: IMG_0001.jpg becomes");
    // Say both names, from the row's actions.
    f.enter("0");
    let said = f.enter("both");
    assert_eq!(said, ["Old: IMG_0001.jpg. New: first.jpg"]);
}

#[test]
fn problems_come_first_and_rename_now_refuses_with_the_focus_on_one() {
    let mut f = fixture(&["a.txt", "b.txt", "c.txt"], unchanged);
    f.run(ids::BATCH_RENAME);
    // Every name becomes the same, so every row clashes.
    f.enter("add");
    f.enter("template");
    let said = f.enter("type");
    assert_eq!(said[0], "Template, empty");
    f.answer("same");
    let rows = f.rows();
    assert_eq!(rows[0], "3 problems. 0 of 3 files will change.");
    fits(&rows[0]);
    let said = f.enter("apply");
    assert_eq!(said.len(), 1, "{said:?}");
    assert_eq!(&said[0][..26], "Cannot rename: 3 problems.");
    // The preview is on top, problems first, the focus on the first.
    let rows = f.rows();
    assert!(
        rows.iter().all(|row| row.starts_with("Problem, ")),
        "{rows:?}"
    );
    let focused = match f.app.dialogs.last() {
        Some((_, Dialog::Choose { list, .. })) => list.focus_index(),
        _ => None,
    };
    assert_eq!(focused, Some(0));
    // Next problem walks them; Make names unique numbers the clashes.
    let said = f.run(ids::RENAME_NEXT_PROBLEM);
    assert!(said[0].starts_with("Problem, "), "{said:?}");
    let said = f.run(ids::RENAME_MAKE_UNIQUE);
    assert_eq!(
        said,
        ["Numbered the clashes. 3 of 3 files will change. No problems."]
    );
    assert!(
        f.rows().iter().any(|row| row.contains("same (2).txt")),
        "{:?}",
        f.rows()
    );
}

#[test]
fn yes_reads_the_folder_again_and_renames_in_one_job_with_one_undo() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.add_replace("IMG_", "trip-");
    let said = f.enter("apply");
    // The folder's own name, "No is the default" inside 40 cells (lane
    // AS).
    let question = "Rename 3 files in photos? No is the default. y or n";
    assert_eq!(said, [question]);
    assert_eq!(
        "Rename 3 files in photos? No is the default."
            .chars()
            .count(),
        44
    );
    assert_eq!("Rename 3 files in photos? No is".chars().count(), 31);
    let said = f.yes();
    assert!(
        said.contains(&"Checking the folder again.".to_owned()),
        "{said:?}"
    );
    assert_eq!(
        f.names(),
        ["trip-0001.jpg", "trip-0002.jpg", "trip-0003.jpg"]
    );
    assert!(f.app.dialogs.is_empty(), "the batch's dialogs close");
    // The batch's finish line (lane AS): "Renamed 50 files." is 17 cells.
    assert!(said.contains(&"Renamed 3 files.".to_owned()), "{said:?}");
    assert_eq!("Renamed 50 files.".chars().count(), 17);
    // One undo brings every name back.
    f.run(ids::UNDO);
    assert_eq!(f.names(), PHOTOS);
    // The last rules are kept for the next batch.
    assert!(f.state.join(crate::rename_batch::LAST_FILE).is_file());
    f.run(ids::SELECT_ALL);
    let said = f.run(ids::BATCH_RENAME);
    assert_eq!(
        said[1],
        "The last rules used: 3 of 3 files will change. No problems."
    );
}

#[test]
fn a_change_in_the_folder_before_yes_is_refused_in_words() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.add_replace("IMG_0001", "taken");
    f.enter("apply");
    std::fs::write(f.folder.join("taken.jpg"), b"new").unwrap();
    let said = f.yes();
    assert!(
        said.iter()
            .any(|line| line.starts_with("The folder changed since the preview: name taken")),
        "{said:?}"
    );
    assert!(f.folder.join("IMG_0001.jpg").is_file());
}

#[test]
fn the_editor_door_reads_keyed_lines_back_and_keeps_a_refused_buffer() {
    let mut f = fixture(&PHOTOS, |text| text.replacen("IMG_0002", "middle", 1));
    f.run(ids::BATCH_RENAME);
    let said = f.enter("editor");
    // The question is there before the editor takes the screen, and
    // stays after it hands the screen back.
    assert_eq!(said[0], "Done editing? No is the default. y or n");
    assert_eq!(said[1], "Back in diroxide, photos");
    let buffer = f.state.join(crate::rename_batch::buffer_name(1));
    assert!(buffer.is_file(), "the buffer is in the state folder");
    let seen = f.editor.seen.lock().unwrap().clone();
    assert_eq!(
        seen[0].lines().next(),
        Some("IMG_0001.jpg (was IMG_0001.jpg)")
    );
    let said = f.yes();
    assert_eq!(said, ["Names read. 1 of 3 files will change. No problems."]);
    assert!(!buffer.exists(), "the buffer goes once its names are read");
    f.enter("count");
    assert!(
        f.rows()
            .contains(&"Edited by you: IMG_0002.jpg becomes middle.jpg".to_owned()),
        "{:?}",
        f.rows()
    );
}

#[test]
fn a_lost_line_in_the_buffer_renames_nothing_and_keeps_the_edits() {
    let mut f = fixture(&PHOTOS, |text| {
        text.lines().take(2).map(|l| format!("{l}\n")).collect()
    });
    f.run(ids::BATCH_RENAME);
    f.enter("editor");
    let said = f.yes();
    assert_eq!(
        said,
        [
            "Names not read: 1 file has no line. Nothing renamed.",
            "Put back a line for each file; to keep a name, leave its line as it is. Your edits are kept.",
        ]
    );
    let buffer = f.state.join(crate::rename_batch::buffer_name(1));
    assert!(buffer.is_file(), "kept for another try");
    assert_eq!(f.names(), PHOTOS);
}

#[test]
fn presets_save_load_and_delete_through_their_file() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.add_replace("IMG_", "trip-");
    f.enter("presets");
    assert_eq!(f.title(), "Rename presets, 0 saved");
    f.enter("save");
    let said = f.answer("Trip");
    assert_eq!(said, ["Saved preset Trip."]);
    f.runtime.run_until_idle(&mut f.app, Vec::new());
    let file = f.config.join(crate::rename_batch::PRESETS_FILE);
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("Trip"), "{text}");
    // Remove the rule, then load the preset back.
    f.run(ids::RENAME_PRESETS);
    assert_eq!(f.rows(), ["Save these rules as a preset", "Trip: 1 rule"]);
    f.enter("preset-0");
    let said = f.enter("load");
    assert_eq!(
        said,
        ["Loaded Trip: 3 of 3 files will change. No problems."]
    );
    // Delete asks first, starting on No.
    f.enter("presets");
    f.enter("preset-0");
    let said = f.enter("delete");
    assert_eq!(said, ["Delete preset Trip? No is the default. y or n"]);
    let said = f.yes();
    assert_eq!(said.last().unwrap(), "Deleted preset Trip.");
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(!text.contains("Trip"), "{text}");
}

#[test]
fn rules_change_move_and_go_and_the_counter_is_typed() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.enter("add");
    f.enter("case");
    let said = f.enter("lower");
    assert_eq!(said, ["3 of 3 files will change. No problems."]);
    f.add_replace("IMG_", "trip-");
    assert_eq!(f.rows()[2], "Change case to lowercase, in the name");
    f.enter("rule-1");
    let said = f.enter("up");
    assert_eq!(said, ["Now rule 1. 3 of 3 files will change. No problems."]);
    assert_eq!(f.rows()[2], "Replace IMG_ with trip-, in the name");
    f.enter("rule-0");
    let said = f.enter("part");
    assert!(
        said[0].starts_with("Rule 1 edits the extension."),
        "{said:?}"
    );
    f.enter("rule-0");
    f.enter("remove");
    f.enter("counter");
    let said = f.answer("1, 1, 99");
    assert_eq!(said, ["Counter not read: digits from 1 to 20"]);
    f.answer("5, 5, 3");
    assert!(
        f.rows()
            .contains(&"Counter: from 5, step 5, 3 digits".to_owned())
    );
    // A template with a placeholder chosen from the list.
    f.enter("add");
    f.enter("template");
    // The details fields are offered again (lane SF, ruling 8): the one
    // real field, then the engine's generic row.
    let rows = f.rows();
    let taken = rows
        .iter()
        .position(|row| row == "{meta:image.taken_second}: the date and time taken")
        .expect("the date taken is offered");
    assert!(rows[taken + 1].starts_with("{meta:FIELD}: "), "{rows:?}");
    assert_eq!(TAKEN_SECOND.chars().count(), 25);
    assert_eq!(TAKEN_SECOND_WORDS.chars().count(), 23);
    assert!(f.rows().iter().any(|row| row.starts_with("{stem}: ")));
    let said = f.enter("{counter}");
    assert_eq!(said[0], "Template: {counter}");
    f.answer("pic-{counter}");
    f.enter("count");
    assert!(
        f.rows()
            .contains(&"IMG_0001.jpg becomes pic-005.jpg".to_owned()),
        "{:?}",
        f.rows()
    );
}

#[test]
fn escape_on_the_rules_list_renames_nothing() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.add_replace("IMG_", "trip-");
    let effects = f.app.dialog_escape();
    let said = f.settle(effects);
    assert_eq!(said, ["Nothing renamed."]);
    assert_eq!(f.names(), PHOTOS);
}

#[test]
fn rename_one_by_one_keeps_the_stepping_prompt() {
    let mut f = fixture(&PHOTOS, unchanged);
    let said = f.run(ids::RENAME_ONE_BY_ONE);
    assert!(said[0].starts_with("Rename IMG_0001.jpg to"), "{said:?}");
}

/// Question 132: F2 with several marked opens Batch rename; F2 on one
/// entry keeps the name prompt (lane AS).
#[test]
fn f2_on_several_marked_opens_batch_rename_and_on_one_the_prompt() {
    let mut f = fixture(&PHOTOS, unchanged);
    let effects = f.app.handle(AppEvent::Key(Key::parse("f2").unwrap()));
    let said = f.settle(effects);
    assert_eq!(
        said[0],
        "Batch rename, 3 files, Reading the folder first, 1 of 12"
    );
    assert_eq!(f.title(), "Batch rename, 3 files");
    let effects = f.app.dialog_escape();
    f.settle(effects);
    f.run(ids::SELECT_NONE);
    let effects = f.app.handle(AppEvent::Key(Key::parse("f2").unwrap()));
    let said = f.settle(effects);
    assert!(said[0].starts_with("Rename "), "{said:?}");
    assert!(said[0].contains(" to"), "{said:?}");
}

impl Fixture {
    fn escape(&mut self) -> Vec<String> {
        let effects = self.app.dialog_escape();
        self.settle(effects)
    }

    /// The purpose of lane KA's dialog on top, when one is.
    fn top_task(&self) -> Option<&'static str> {
        self.app
            .top_tasks()
            .map(crate::app::tasks::TasksWants::purpose)
    }

    /// The purpose of the batch's dialog on top, when one is.
    fn top_rename(&self) -> Option<&'static str> {
        match self.app.opens.last().map(|open| &open.purpose) {
            Some(Purpose::Organize(wants)) => match wants.as_ref() {
                Wants::Rename(wants) => Some(wants.purpose()),
                _ => None,
            },
            _ => None,
        }
    }

    fn focused(&self) -> Option<String> {
        match self.app.dialogs.last() {
            Some((_, Dialog::Choose { list, .. })) => list.focused().map(|row| row.id.clone()),
            _ => None,
        }
    }
}

#[test]
fn the_rules_list_ends_with_save_as_task_and_save_as_script() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    let rows = f.rows();
    let n = rows.len();
    assert_eq!(rows[n - 3], "Presets: load, save or delete");
    assert_eq!(rows[n - 2], "Save as task");
    assert_eq!(rows[n - 1], "Save as script");
    for row in [SAVE_TASK, SAVE_SCRIPT] {
        for taken in ["apply", "count", "presets", "tidy", "add", "pass"] {
            assert_ne!(row, taken);
        }
        assert!(!row.starts_with("rule-") && !row.starts_with("pass-"));
        assert!(!row.starts_with("preset-") && row.parse::<usize>().is_err());
    }
}

#[test]
fn save_as_task_from_the_rules_list_opens_the_name_field_over_the_batch() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.add_replace("IMG_", "trip-");
    let before = f.app.open_rename_plan().unwrap();
    let said = f.enter(SAVE_TASK);
    assert_eq!(said, ["Task name for this plan, empty"]);
    assert_eq!(f.top_task(), Some("TaskName"));
    let said = f.escape();
    assert!(said.contains(&"No task was saved.".to_owned()), "{said:?}");
    assert_eq!(f.top_rename(), Some("RenameRules"));
    assert_eq!(f.focused().as_deref(), Some(SAVE_TASK));
    assert_eq!(f.app.open_rename_plan(), Some(before.clone()));
    // A finished save leaves the batch open as it was, renaming nothing.
    f.enter(SAVE_TASK);
    f.answer("trip-names");
    assert_eq!(f.top_task(), Some("TaskPlaces"));
    let said = f.enter("these");
    assert!(said.iter().any(|s| s.starts_with("Saved task")), "{said:?}");
    let paths = Paths::new(f.config.clone(), f.state.clone());
    assert!(diroxide_config::task_files::task_path(&paths, "trip-names").is_file());
    assert_eq!(f.top_rename(), Some("RenameRules"));
    assert_eq!(f.app.open_rename_plan(), Some(before));
    assert_eq!(f.names(), PHOTOS);
}

#[test]
fn save_as_script_from_the_rules_list_opens_the_forms_over_the_batch() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.add_replace("IMG_", "trip-");
    let before = f.app.open_rename_plan().unwrap();
    let said = f.enter(SAVE_SCRIPT);
    assert!(
        said[0].starts_with("Save as script: choose a form, "),
        "{said:?}"
    );
    assert_eq!(f.top_task(), Some("ScriptForms"));
    let said = f.escape();
    assert!(
        said.contains(&"No script was saved.".to_owned()),
        "{said:?}"
    );
    assert_eq!(f.top_rename(), Some("RenameRules"));
    assert_eq!(f.focused().as_deref(), Some(SAVE_SCRIPT));
    // A finished save: the script is in this panel's folder, the batch
    // still open and unchanged, nothing renamed.
    f.enter(SAVE_SCRIPT);
    f.enter("diro");
    assert_eq!(f.top_task(), Some("ScriptName"));
    let said = f.answer("trip.txt");
    assert!(
        said.iter().any(|s| s.starts_with("Script saved: trip.txt")),
        "{said:?}"
    );
    assert_eq!(f.top_rename(), Some("RenameRules"));
    assert_eq!(f.app.open_rename_plan(), Some(before));
    let mut names = PHOTOS.map(str::to_owned).to_vec();
    names.push("trip.txt".to_owned());
    names.sort();
    assert_eq!(f.names(), names);
}

#[test]
fn the_save_rows_wait_for_a_ready_plan() {
    let mut f = fixture(&PHOTOS, unchanged);
    // Not settled: the folder's facts have not come back yet.
    let _ = f.app.dispatch(&Command::new(ids::BATCH_RENAME));
    for row in [SAVE_TASK, SAVE_SCRIPT] {
        match f.app.dialogs.last_mut() {
            Some((_, Dialog::Choose { list, .. })) => assert!(list.focus_id(row)),
            _ => panic!("no rules list"),
        }
        let said: Vec<String> = f
            .app
            .dispatch(&Command::new(ids::ACCEPT))
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Announce(message) => Some(message.text),
                _ => None,
            })
            .collect();
        assert_eq!(said, [STILL_READING]);
        assert_eq!(f.top_rename(), Some("RenameRules"));
    }
    let _ = f.settle(Vec::new());
}

#[test]
fn a_rename_that_reads_file_details_is_not_saved_as_a_task() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.enter("add");
    f.enter("template");
    f.enter("type");
    f.answer("{meta:exif.date} {stem}");
    let said = f.enter(SAVE_TASK);
    assert_eq!(said, [crate::tasks_ui::words::RENAME_NEEDS_DETAILS]);
    assert_eq!(
        crate::tasks_ui::words::RENAME_NEEDS_DETAILS.chars().count(),
        39
    );
    assert_eq!(f.top_rename(), Some("RenameRules"));
    // A script holds the finished names, so it is offered.
    let said = f.enter(SAVE_SCRIPT);
    assert!(
        said[0].starts_with("Save as script: choose a form, "),
        "{said:?}"
    );
}

// ----- The plan on a worker (lane SF, commits 62 and 63) -----

impl Fixture {
    /// Enter on a row of the list on top, the runtime not run: the asks
    /// it sends stay with the app.
    fn enter_unsettled(&mut self, row: &str) -> Vec<String> {
        match self.app.dialogs.last_mut() {
            Some((_, Dialog::Choose { list, .. })) => assert!(list.focus_id(row), "no row {row}"),
            other => panic!("not a list: {other:?}"),
        }
        let effects = self.app.dispatch(&Command::new(ids::ACCEPT));
        announced(effects)
    }

    /// The asks the app sent and the runtime has not taken, held back.
    fn hold(&mut self) -> Vec<Request> {
        std::mem::take(&mut self.app.requests)
    }

    /// Lets held asks reach the runtime now, and their answers come back.
    fn release(&mut self, held: Vec<Request>) -> Vec<String> {
        self.app.requests.extend(held);
        self.settle(Vec::new())
    }

    fn batch(&self) -> Batch {
        self.app.open_batch().expect("a batch is open")
    }
}

fn announced(effects: Vec<Effect>) -> Vec<String> {
    effects
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Announce(message) => Some(message.text),
            _ => None,
        })
        .collect()
}

#[test]
fn a_rule_change_sends_one_ask_and_plans_nothing_on_the_app_thread() {
    let names: Vec<String> = (0..10_000).map(|n| format!("f{n:05}.txt")).collect();
    let mut f = fixture(&["x.txt"], unchanged);
    // Ten thousand sources made in the batch itself, from one file's
    // entry: the plan's shape is what is checked, not a time.
    f.run(ids::BATCH_RENAME);
    let mut batch = f.batch();
    let entry = diroxide_core::Entry::new("x.txt", diroxide_core::EntryKind::File);
    let folder = place(&f.folder);
    batch.sources = Arc::new(
        names
            .iter()
            .map(|name| {
                let mut entry = entry.clone();
                entry.name.clone_from(name);
                RenameSource::new(folder.join(name).unwrap(), entry)
            })
            .collect(),
    );
    let round = batch.round;
    let effects = f.app.back_to_rules(batch, "count", None);
    let asks: Vec<&Request> = f.app.requests.iter().collect();
    assert_eq!(asks.len(), 1, "one ask");
    assert!(matches!(
        asks[0],
        Request::RenameBatch(ask) if matches!(ask.as_ref(), RenameAsk::Plan(_))
    ));
    let batch = f.batch();
    assert_eq!(batch.round, round + 1);
    assert_eq!(batch.state, PlanState::Planning);
    assert!(batch.ready_plan().is_none(), "no plan in the handler");
    assert!(batch.count_line().starts_with("Planning names: 10"));
    assert!(
        announced(effects).is_empty(),
        "nothing said before the plan"
    );
    // The plan arrives as a note.
    let said = f.settle(Vec::new());
    assert_eq!(said, ["No file would change."]);
    assert!(f.batch().ready_plan().is_some());
    fits(&planning_line(120));
    assert_eq!(planning_line(120).chars().count(), 25);
}

#[test]
fn a_late_plan_after_a_rule_change_is_never_stored_or_said() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.add_replace("IMG_", "trip-");
    f.enter("rule-0");
    // Remove the rule: its plan is held back.
    f.enter_unsettled("remove");
    let held = f.hold();
    assert_eq!(f.batch().state, PlanState::Planning);
    // A newer change, its plan let through.
    let said = f.add_replace("IMG_", "pic-");
    assert_eq!(said, ["3 of 3 files will change. No problems."]);
    let plan = f.app.open_rename_plan().unwrap();
    // The old answer arrives: dropped, unsaid.
    let said = f.release(held);
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(f.app.open_rename_plan(), Some(plan));
    f.enter("count");
    assert_eq!(f.rows()[0], "IMG_0001.jpg becomes pic-0001.jpg");
}

#[test]
fn a_plan_for_a_closed_batch_is_dropped() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.enter("add");
    f.enter("replace");
    f.answer("IMG_");
    match f.app.dialogs.last_mut() {
        Some((_, Dialog::Edit { field, .. })) => field.set_text("trip-"),
        _ => panic!("no field"),
    }
    let _ = f.app.dispatch(&Command::new(ids::ACCEPT));
    let held = f.hold();
    let said = f.escape();
    assert_eq!(said, ["Nothing renamed."]);
    let said = f.release(held);
    assert!(said.is_empty(), "{said:?}");
    assert!(f.app.dialogs.is_empty());
    assert_eq!(f.names(), PHOTOS);
}

#[test]
fn while_a_plan_is_out_every_row_handler_waits_in_words() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.add_replace("IMG_", "trip-");
    f.enter("count");
    // Space skips the first row; its plan is held back.
    let effects = f.app.handle(AppEvent::Key(Key::parse("space").unwrap()));
    assert!(announced(effects).is_empty());
    let held = f.hold();
    assert_eq!(f.rows()[0], "Planning: IMG_0001.jpg");
    fits("Waiting for details: scan.jpg");
    assert_eq!("Waiting for details: scan.jpg".chars().count(), 29);
    // Every handler that indexes a plan's row says the waiting line.
    assert_eq!(f.key("space"), [STILL_PLANNING]);
    assert_eq!(f.key("f2"), [STILL_PLANNING]);
    assert_eq!(f.enter("0"), [STILL_PLANNING]);
    assert_eq!(f.top_rename(), Some("RenamePreview"));
    assert_eq!(f.run(ids::RENAME_SAY_BOTH), [STILL_PLANNING]);
    assert_eq!(f.run(ids::RENAME_NEXT_PROBLEM), [STILL_PLANNING]);
    assert_eq!(f.run(ids::RENAME_PREVIOUS_PROBLEM), [STILL_PLANNING]);
    assert_eq!(f.run(ids::RENAME_MAKE_UNIQUE), [STILL_PLANNING]);
    // The plan comes: the list filled in place, the row's line once.
    let said = f.release(held);
    assert_eq!(said, ["Skipped by you: IMG_0001.jpg"]);
    assert_eq!(f.focused().as_deref(), Some("0"));
    // Apply from the rules list while a plan is out waits too.
    let effects = f.app.handle(AppEvent::Key(Key::parse("space").unwrap()));
    let _ = effects;
    let held = f.hold();
    f.escape();
    assert_eq!(f.enter("apply"), [STILL_PLANNING]);
    assert_eq!(f.enter(SAVE_TASK), [STILL_PLANNING]);
    f.release(held);
    for line in [STILL_PLANNING, DETAILS_NOT_READ] {
        fits(line);
    }
    assert_eq!(STILL_PLANNING.chars().count(), 36);
    assert_eq!(DETAILS_NOT_READ.chars().count(), 32);
}

/// A JPEG of a few bytes whose Exif block says when it was taken: no
/// real photo, no picture data.
fn taken_jpeg(taken: &str) -> Vec<u8> {
    let mut tiff = b"II*\0\x08\0\0\0".to_vec();
    // IFD0: one entry, the Exif block's place, then no next IFD.
    tiff.extend_from_slice(&1u16.to_le_bytes());
    tiff.extend_from_slice(&0x8769u16.to_le_bytes());
    tiff.extend_from_slice(&4u16.to_le_bytes());
    tiff.extend_from_slice(&1u32.to_le_bytes());
    tiff.extend_from_slice(&26u32.to_le_bytes());
    tiff.extend_from_slice(&0u32.to_le_bytes());
    // The Exif IFD: DateTimeOriginal, its text after the IFD.
    let text = format!("{taken}\0");
    tiff.extend_from_slice(&1u16.to_le_bytes());
    tiff.extend_from_slice(&0x9003u16.to_le_bytes());
    tiff.extend_from_slice(&2u16.to_le_bytes());
    tiff.extend_from_slice(&(text.len() as u32).to_le_bytes());
    tiff.extend_from_slice(&44u32.to_le_bytes());
    tiff.extend_from_slice(&0u32.to_le_bytes());
    tiff.extend_from_slice(text.as_bytes());
    let mut body = b"Exif\0\0".to_vec();
    body.extend_from_slice(&tiff);
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE1];
    jpeg.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
    jpeg.extend_from_slice(&body);
    jpeg.extend_from_slice(&[0xFF, 0xD9]);
    jpeg
}

/// A fixture whose photos say when they were taken.
fn taken_fixture() -> Fixture {
    fixture_with(
        &[
            ("IMG_0001.jpg", taken_jpeg("2026:03:05 14:30:22")),
            ("IMG_0002.jpg", taken_jpeg("2026:03:05 14:30:23")),
        ],
        unchanged,
    )
}

/// Adds a template rule through the prompts.
fn add_template(f: &mut Fixture, template: &str) -> Vec<String> {
    f.enter("add");
    f.enter("template");
    f.enter("type");
    f.answer(template)
}

#[test]
fn the_date_taken_to_the_second_names_a_file_with_periods_in_the_time() {
    let mut f = taken_fixture();
    f.run(ids::BATCH_RENAME);
    let said = add_template(&mut f, "{meta:image.taken_second}");
    assert!(
        said.contains(&"2 of 2 files will change. No problems.".to_owned()),
        "{said:?}"
    );
    // The read was a job on the Jobs line, and it has left it.
    assert!(f.app.jobs.ids().is_empty());
    f.enter("count");
    let rows = f.rows();
    assert!(
        rows.contains(&"IMG_0001.jpg becomes 2026-03-05 14.30.22.jpg".to_owned()),
        "{rows:?}"
    );
    assert_eq!("2026-03-05 14.30.22.jpg".chars().count(), 23);
    // Yes reads the details again, then renames in one job.
    f.escape();
    f.enter("apply");
    f.yes();
    assert_eq!(
        f.names(),
        ["2026-03-05 14.30.22.jpg", "2026-03-05 14.30.23.jpg"]
    );
}

#[test]
fn a_value_that_changes_before_the_yes_renames_nothing() {
    let mut f = taken_fixture();
    f.run(ids::BATCH_RENAME);
    add_template(&mut f, "{meta:image.taken_second}");
    f.enter("apply");
    std::fs::write(
        f.folder.join("IMG_0001.jpg"),
        taken_jpeg("2026:04:01 09:00:00"),
    )
    .unwrap();
    let said = f.yes();
    assert!(
        said.contains(&"The names changed since the preview. Preview again.".to_owned()),
        "{said:?}"
    );
    assert_eq!(f.names(), ["IMG_0001.jpg", "IMG_0002.jpg"]);
}

#[test]
fn the_date_taken_is_chosen_from_the_placeholder_list() {
    let mut f = taken_fixture();
    f.run(ids::BATCH_RENAME);
    f.enter("add");
    f.enter("template");
    let said = f.enter(TAKEN_SECOND);
    assert_eq!(said[0], "Template: {meta:image.taken_second}");
    let said = f.answer("{meta:image.taken_second}");
    assert!(
        said.contains(&"2 of 2 files will change. No problems.".to_owned()),
        "{said:?}"
    );
}

#[test]
fn the_made_up_field_plans_a_problem_row_never_a_rename() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    let said = add_template(&mut f, "{meta:FIELD}");
    assert!(
        said.contains(&"3 problems. 0 of 3 files will change.".to_owned()),
        "{said:?}"
    );
    let said = f.enter("apply");
    assert!(
        said[0].starts_with("Cannot rename: 3 problems."),
        "{said:?}"
    );
    assert_eq!(f.names(), PHOTOS);
}

#[test]
fn a_cancelled_read_makes_no_plan_and_enter_on_the_count_row_asks_again() {
    let mut f = taken_fixture();
    f.run(ids::BATCH_RENAME);
    f.enter("add");
    f.enter("template");
    f.enter("type");
    match f.app.dialogs.last_mut() {
        Some((_, Dialog::Edit { field, .. })) => field.set_text("{meta:image.taken_second}"),
        _ => panic!("no field"),
    }
    let effects = f.app.dispatch(&Command::new(ids::ACCEPT));
    assert_eq!(
        announced(effects),
        ["Reading details: 0 of 2 files"],
        "the read says it started"
    );
    let held = f.hold();
    let batch = f.batch();
    let job = batch.details_job.expect("the read is a job");
    assert!(f.app.jobs.ids().contains(&job), "on the Jobs line");
    // The worker's answer to a cancel: no plan at all.
    let effects = f.app.rename_note(RenameNote::Planned {
        batch: batch.id,
        round: batch.round,
        job: Some(job),
        recheck: false,
        outcome: RenamePlanOutcome::Cancelled,
    });
    assert_eq!(announced(effects), [READ_CANCELLED]);
    assert!(f.app.jobs.ids().is_empty(), "off the Jobs line");
    assert_eq!(f.rows()[0], READ_CANCELLED);
    assert!(f.app.open_rename_plan().is_none());
    assert_eq!(f.enter("apply"), [READ_CANCELLED]);
    drop(held);
    // Enter on the count row asks again, and this time it is read.
    let said = f.enter("count");
    assert!(
        said.contains(&"2 of 2 files will change. No problems.".to_owned()),
        "{said:?}"
    );
    assert_eq!(f.names(), ["IMG_0001.jpg", "IMG_0002.jpg"]);
    assert_eq!(READ_CANCELLED.chars().count(), 38);
    assert_eq!(DETAILS_FAILED.chars().count(), 37);
    assert_eq!(details_line(40, 120), "Reading details: 40 of 120 files");
    assert_eq!(details_line(40, 120).chars().count(), 32);
}

#[test]
fn escape_on_the_rules_list_cancels_a_read_still_running() {
    let mut f = taken_fixture();
    f.run(ids::BATCH_RENAME);
    f.enter("add");
    f.enter("template");
    f.enter("type");
    match f.app.dialogs.last_mut() {
        Some((_, Dialog::Edit { field, .. })) => field.set_text("{meta:image.taken_second}"),
        _ => panic!("no field"),
    }
    let _ = f.app.dispatch(&Command::new(ids::ACCEPT));
    let held = f.hold();
    let job = f.batch().details_job.expect("the read is a job");
    let effects = f.app.dialog_escape();
    assert!(
        effects
            .iter()
            .any(|effect| matches!(effect, Effect::CancelJob(j) if *j == job)),
        "the read's control is tripped"
    );
    assert!(f.app.jobs.ids().is_empty(), "the Jobs line is empty");
    assert!(announced(effects).contains(&"Nothing renamed.".to_owned()));
    let said = f.release(held);
    assert!(said.is_empty(), "{said:?}");
    assert!(f.app.jobs.ids().is_empty());
}

#[test]
fn a_late_answer_to_the_yes_clears_the_wait_and_says_so() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.add_replace("IMG_", "trip-");
    f.enter("apply");
    let effects = f.app.handle(AppEvent::Key(Key::parse("y").unwrap()));
    assert!(announced(effects).contains(&"Checking the folder again.".to_owned()));
    let held = f.hold();
    assert!(f.batch().rechecking);
    // The owner changes a rule after the Yes.
    f.add_replace("trip-", "pic-");
    let said = f.release(held);
    assert_eq!(said, [RULES_CHANGED]);
    assert_eq!(RULES_CHANGED.chars().count(), 39);
    assert!(!f.batch().rechecking);
    assert_eq!(f.names(), PHOTOS);
}

#[test]
fn a_cancelled_read_at_the_yes_renames_nothing_and_shows_the_preview() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.add_replace("IMG_", "trip-");
    f.enter("apply");
    let _ = f.app.handle(AppEvent::Key(Key::parse("y").unwrap()));
    let held = f.hold();
    let batch = f.batch();
    let effects = f.app.rename_note(RenameNote::Planned {
        batch: batch.id,
        round: batch.round,
        job: None,
        recheck: true,
        outcome: RenamePlanOutcome::Cancelled,
    });
    let said = f.settle(effects);
    assert!(said.contains(&READ_CANCELLED.to_owned()), "{said:?}");
    assert!(!f.batch().rechecking);
    assert_eq!(f.top_rename(), Some("RenamePreview"));
    drop(held);
    assert_eq!(f.names(), PHOTOS);
}

/// Ruling 2: a batch rename's job goes through the queue already. Over a
/// made-up host served by the fake, with the queue paused, the job waits
/// after the Yes, nothing is renamed, and it runs when the queue goes on;
/// one Undo brings every name back.
#[test]
fn a_batch_rename_waits_in_the_queue_and_runs_when_it_goes_on() {
    use diroxide_ops::FakeProvider;
    use diroxide_vfs::Registry;
    let remote = |path: &str| Place::parse(&format!("sftp://build{path}")).unwrap();
    let fake = FakeProvider::new();
    fake.add_folder(&remote("/photos"));
    for name in PHOTOS {
        fake.add_file(&remote(&format!("/photos/{name}")), name.as_bytes());
    }
    let mut registry = Registry::new();
    registry.set_local(Arc::new(FakeProvider::new()));
    registry.register("sftp", Arc::new(fake.clone()));
    let mut options = AppOptions::new(remote("/photos"), remote("/"));
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    app.set_tool_runner(Arc::new(diroxide_vfs::NoTools));
    let mut runtime =
        crate::test_doors::runtime(Arc::new(registry)).with_trash_bin(Arc::new(fake.trash_list()));
    let start = app.start();
    runtime.run_until_idle(&mut app, start);
    let run = |app: &mut App, runtime: &mut Runtime, id: CommandId| {
        let effects = app.dispatch(&Command::new(id));
        announced(runtime.run_until_idle(app, effects))
    };
    run(&mut app, &mut runtime, ids::SELECT_ALL);
    run(&mut app, &mut runtime, ids::JOBS_PAUSE_QUEUE);
    run(&mut app, &mut runtime, ids::BATCH_RENAME);
    let enter = |app: &mut App, runtime: &mut Runtime, row: &str| {
        match app.dialogs.last_mut() {
            Some((_, Dialog::Choose { list, .. })) => assert!(list.focus_id(row)),
            _ => panic!("no list"),
        }
        let effects = app.dispatch(&Command::new(ids::ACCEPT));
        announced(runtime.run_until_idle(app, effects))
    };
    let answer = |app: &mut App, runtime: &mut Runtime, text: &str| {
        match app.dialogs.last_mut() {
            Some((_, Dialog::Edit { field, .. })) => field.set_text(text),
            _ => panic!("no field"),
        }
        let effects = app.dispatch(&Command::new(ids::ACCEPT));
        announced(runtime.run_until_idle(app, effects))
    };
    enter(&mut app, &mut runtime, "add");
    enter(&mut app, &mut runtime, "replace");
    answer(&mut app, &mut runtime, "IMG_");
    answer(&mut app, &mut runtime, "trip-");
    enter(&mut app, &mut runtime, "apply");
    let effects = app.handle(AppEvent::Key(Key::parse("y").unwrap()));
    runtime.run_until_idle(&mut app, effects);
    // It waits: on the Jobs list, nothing renamed.
    let job = app.jobs.ids()[0];
    assert!(app.jobs.waits(job), "the job waits in the queue");
    let row = app.jobs.row_of(job).unwrap();
    assert_eq!(row, "Waiting 1 of 1: rename 3 items");
    assert_eq!(row.chars().count(), 30);
    assert!(fake.exists(&remote("/photos/IMG_0001.jpg")));
    // One source changes while the job waits: the engine's own check of
    // that entry decides, and it is not renamed.
    fake.vanish(&remote("/photos/IMG_0002.jpg"));
    fake.add_file(&remote("/photos/IMG_0002.jpg"), b"changed while it waited");
    // The queue goes on: it runs, one job, one undo.
    let said = run(&mut app, &mut runtime, ids::JOBS_RESUME_QUEUE);
    assert!(
        said.contains(&"Rename started: 3 items".to_owned()),
        "{said:?}"
    );
    // The changed source is not renamed, and the line says so once, the
    // counts first, then the engine's reason.
    let line = "2 renamed, 1 not: it changed since the plan: another entry has its name";
    assert_eq!(said.iter().filter(|s| *s == line).count(), 1, "{said:?}");
    assert!(!said.iter().any(|s| s.starts_with("Renamed ")), "{said:?}");
    assert!(diroxide_core::format::within_cells(
        line,
        "2 renamed, 1 not"
    ));
    assert_eq!(
        fake.contents(&remote("/photos/IMG_0002.jpg")).unwrap(),
        b"changed while it waited"
    );
    assert!(!fake.exists(&remote("/photos/trip-0002.jpg")));
    assert!(fake.exists(&remote("/photos/trip-0001.jpg")));
    assert!(!fake.exists(&remote("/photos/IMG_0001.jpg")));
    run(&mut app, &mut runtime, ids::UNDO);
    assert!(fake.exists(&remote("/photos/IMG_0001.jpg")));
    assert!(fake.exists(&remote("/photos/IMG_0003.jpg")));
}

/// The keys free in every built-in preset, both columns and systems, in
/// the layers the preview list hears: no key line is added (ruling 3);
/// this names the ones a later wave could give the batch's commands.
fn rename_free_keys() -> Vec<String> {
    use crate::keymap::Platform;
    use crate::keymap::presets::presets;
    use diroxide_core::KeyColumn;
    let mut candidates = Vec::new();
    for m in ["ctrl+", "alt+", "ctrl+shift+", "alt+shift+"] {
        for c in 'a'..='z' {
            candidates.push(format!("{m}{c}"));
        }
    }
    for m in ["", "shift+", "ctrl+", "alt+", "ctrl+shift+"] {
        for n in 1..=12 {
            candidates.push(format!("{m}f{n}"));
        }
    }
    let maps: Vec<_> = presets()
        .iter()
        .flat_map(|preset| {
            [KeyColumn::Gui, KeyColumn::Terminal]
                .into_iter()
                .flat_map(move |column| {
                    [Platform::Windows, Platform::MacOs, Platform::Other]
                        .into_iter()
                        .map(move |platform| preset.keymap(column, platform))
                })
        })
        .collect();
    let screen_readers: Vec<&str> = crate::keymap::SCREEN_READER_KEYS
        .iter()
        .map(|(key, _)| *key)
        .collect();
    candidates
        .into_iter()
        .filter(|text| !screen_readers.contains(&text.as_str()))
        .filter(|text| {
            let Ok(key) = Key::parse(text) else {
                return false;
            };
            maps.iter().all(|map| {
                matches!(
                    map.lookup(&[Layer::List, Layer::Panel, Layer::Global], &key),
                    Lookup::NoMatch
                )
            })
        })
        .collect()
}

#[test]
fn the_keys_free_in_every_preset_for_the_preview_are_listed() {
    let free = rename_free_keys();
    // The keys this lane proposes for the batch's list commands, for a
    // later wave; none is bound here.
    for key in [
        "alt+shift+n",
        "alt+shift+p",
        "ctrl+shift+b",
        "ctrl+shift+u",
        "ctrl+shift+k",
        "ctrl+shift+i",
        "ctrl+shift+t",
    ] {
        assert!(free.contains(&key.to_owned()), "{key} is taken: {free:?}");
    }
}

// ----- The two new rules in the Tidy list (lane SF, ruling 11) -----

#[test]
fn the_tidy_list_offers_plain_letters_and_the_unicode_forms() {
    let mut f = fixture(&PHOTOS, unchanged);
    f.run(ids::BATCH_RENAME);
    f.enter("add");
    f.enter("tidy");
    let rows = f.rows();
    assert_eq!(rows.len(), 11, "{rows:?}");
    for (label, cells) in [
        ("Plain letters for accented ones", 31),
        ("Unicode form: composed (NFC)", 28),
        ("Unicode form: decomposed (NFD)", 30),
    ] {
        assert!(rows.contains(&label.to_owned()), "{label}: {rows:?}");
        assert_eq!(label.chars().count(), cells);
    }
    // Each row makes its rule, in the engine's sentence; the Unicode form
    // edits the whole name.
    f.enter("plain-letters");
    assert!(
        f.rows()
            .contains(&"Plain letters for accented ones, in the name".to_owned()),
        "{:?}",
        f.rows()
    );
    f.enter("add");
    f.enter("tidy");
    f.enter("unicode-composed");
    let sentence = "Unicode form: composed (NFC), in the whole name";
    assert!(f.rows().contains(&sentence.to_owned()), "{:?}", f.rows());
    assert_eq!(sentence.chars().count(), 47);
    // Changing a rule to the form sets the whole name too.
    f.enter("rule-0");
    f.enter("change");
    f.enter("unicode-decomposed");
    assert!(
        f.rows()
            .contains(&"Unicode form: decomposed (NFD), in the whole name".to_owned()),
        "{:?}",
        f.rows()
    );
}

#[test]
fn a_change_of_form_only_is_a_care_row() {
    let decomposed = "Cafe\u{301}.txt";
    let mut f = fixture(&[decomposed, "plain.txt"], unchanged);
    f.run(ids::BATCH_RENAME);
    f.enter("add");
    f.enter("tidy");
    let said = f.enter("unicode-composed");
    let count = "1 needs care. 1 of 2 will change.";
    assert_eq!(count.chars().count(), 33);
    assert!(said.iter().any(|s| s.starts_with(count)), "{said:?}");
    f.enter("count");
    let rows = f.rows();
    assert!(
        rows.iter()
            .any(|row| row.starts_with("Care, form only, to NFC: ")),
        "{rows:?}"
    );
    assert_eq!("Care, form only, to NFC: ".chars().count(), 25);
    // Rename now names the care in its question, which starts on No.
    f.escape();
    let said = f.enter("apply");
    assert_eq!(
        said,
        ["Rename 1 file in photos, 1 needs care? No is the default. y or n"]
    );
    let effects = f.app.handle(AppEvent::Key(Key::parse("n").unwrap()));
    f.settle(effects);
    assert!(f.folder.join(decomposed).is_file(), "nothing renamed on No");
}

#[test]
fn the_words_fit_forty_cells() {
    for line in [READING, NO_BATCH, DONE_EDITING, NO_PROBLEMS, STILL_READING] {
        fits(line);
    }
    fits(&counter_words(&Counter::default()));
    for (_, words) in KINDS {
        fits(words);
    }
}
