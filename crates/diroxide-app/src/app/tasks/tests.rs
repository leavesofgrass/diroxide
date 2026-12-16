//! Saved tasks and Save as script in the app, over the fake provider
//! serving the local places, so nothing a test does reaches the owner's
//! files or the real trash; the config and state folders are scratch
//! folders under the build's own folder. Every quoted line is checked
//! with its cell count.

use std::fs;
use std::sync::Arc;

use diroxide_config::Paths;
use diroxide_core::format::within_cells;
use diroxide_core::{Command, CommandId, Effect, FixedClock, Place, Timestamp, UtcOffset};
use diroxide_ops::FakeProvider;
use diroxide_ops::tasks::{RunOutcome, TaskRecord};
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

/// A place as a TOML literal string.
fn lit(path: &str) -> String {
    format!("'{}'", local(path))
}

fn time(seconds: i64) -> Timestamp {
    Timestamp::from_unix(1_700_000_000 + seconds, 0)
}

fn file(fake: &FakeProvider, path: &str, data: &[u8], seconds: i64) {
    fake.add_file(&local(path), data);
    fake.set_modified(&local(path), time(seconds));
}

/// Here, photos: a.jpg, same.txt. There, nas: same.txt, old.txt.
fn folders() -> FakeProvider {
    let fake = FakeProvider::new();
    fake.add_folder(&local("/photos"));
    fake.add_folder(&local("/nas"));
    file(&fake, "/photos/a.jpg", b"a", 0);
    file(&fake, "/photos/same.txt", b"same", 0);
    file(&fake, "/nas/same.txt", b"same", 0);
    file(&fake, "/nas/old.txt", b"old", 0);
    fake
}

/// A scratch folder under the build's folder, removed when dropped.
fn scratch() -> tempfile::TempDir {
    let exe = std::env::current_exe().unwrap();
    let base = exe
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("app-tasks-tmp");
    fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix("tasks-")
        .tempdir_in(&base)
        .unwrap()
}

struct Bench {
    app: App,
    runtime: Runtime,
    fake: FakeProvider,
    paths: Paths,
    _dir: tempfile::TempDir,
}

fn started(fake: &FakeProvider) -> Bench {
    let dir = scratch();
    let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    let mut options = AppOptions::new(local("/photos"), local("/nas"));
    options.clock = Arc::new(FixedClock::new(
        Timestamp::from_civil(2026, 11, 28, 10, 2, 0, UtcOffset::UTC).unwrap(),
        UtcOffset::UTC,
    ));
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    let mut runtime = crate::test_doors::runtime(Arc::new(registry))
        .with_trash_bin(Arc::new(fake.trash_list()))
        .with_paths(paths.clone());
    let start = app.start();
    runtime.run_until_idle(&mut app, start);
    Bench {
        app,
        runtime,
        fake: fake.clone(),
        paths,
        _dir: dir,
    }
}

impl Bench {
    fn run(&mut self, id: CommandId) -> Vec<String> {
        let effects = self.app.dispatch(&Command::new(id));
        said(self.runtime.run_until_idle(&mut self.app, effects))
    }

    /// Focuses the top list's row with this id and presses Enter.
    fn enter(&mut self, row: &str) -> Vec<String> {
        match self.app.dialogs.last_mut() {
            Some((_, Dialog::Choose { list, .. })) => {
                assert!(list.focus_id(row), "no row {row}");
            }
            _ => panic!("no list on top"),
        }
        self.run(ids::ACCEPT)
    }

    /// Types `text` into the top field and presses Enter.
    fn type_in(&mut self, text: &str) -> Vec<String> {
        match self.app.dialogs.last_mut() {
            Some((_, Dialog::Edit { field, .. })) => field.set_text(text),
            _ => panic!("no field on top"),
        }
        self.run(ids::ACCEPT)
    }

    /// Answers the dialog on top.
    fn answer(&mut self, answer: crate::dialog::Answer) -> Vec<Effect> {
        let id = self.app.dialogs.last().expect("a dialog").0;
        self.app.answer(id, answer)
    }

    fn top(&self) -> Option<&'static str> {
        self.app.top_tasks().map(TasksWants::purpose)
    }

    fn labels(&self) -> Vec<String> {
        match self.app.dialogs.last() {
            Some((_, Dialog::Choose { list, .. })) => {
                list.rows().iter().map(|row| row.label.clone()).collect()
            }
            _ => Vec::new(),
        }
    }

    fn write_task(&self, name: &str, text: &str) {
        let folder = self.paths.config_dir.join(Paths::TASKS);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{name}.toml")), text).unwrap();
    }

    fn record(&self, name: &str) -> TaskRecord {
        TaskRecord::new(&self.paths.hot_dir(), name).unwrap()
    }

    /// Notes an unattended refusal in a task's ledger, in the ledger's
    /// own stored form, as a scheduled `diro task run` would.
    fn refused_unattended(&self, name: &str, said: &str) {
        self.ended_unattended(name, 1_795_860_000, "refused", said);
    }

    /// Notes an unattended run's end of this outcome word at `at`.
    fn ended_unattended(&self, name: &str, at: i64, outcome: &str, said: &str) {
        let file = self.record(name).ledger().file;
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, format!("1\t{at}\t{outcome}\t0\t0\t1\t{said}\n")).unwrap();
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

/// The first 40 cells hold `meaning`, and the line has `cells` in all.
fn cells(line: &str, meaning: &str, cells: usize) {
    assert!(within_cells(line, meaning), "{line}");
    assert_eq!(line.chars().count(), cells, "{line}");
}

fn mirror_task(name: &str) -> String {
    format!(
        "name = \"{name}\"\nkind = \"synchronize\"\nhere = {}\nthere = {}\nmode = \"mirror-there\"\non-question = \"stop\"\n\n[trigger]\nkind = \"manual\"\n",
        lit("/photos"),
        lit("/nas")
    )
}

#[test]
fn every_line_of_the_app_fits_the_display_with_its_meaning_first() {
    let title = "Photos to nas";
    cells(words::NO_FOLDER, "Tasks need the config folder", 28);
    cells(words::OPEN_A_PLAN, "Save as task: open a plan first", 31);
    cells(words::OPEN_A_SCRIPT_PLAN, "Save as script: open a plan", 33);
    cells(words::CHOOSE_A_TASK, "Choose a task in Tasks first", 28);
    cells(words::NAME_LABEL, "Task name for this plan", 23);
    cells(
        words::SCRIPT_NOT_HERE,
        "No script: not a folder of this computer",
        40,
    );
    cells(words::SCRIPT_NOT_SAVED, "Script not saved.", 17);
    cells(words::NOTHING_RUN, "Nothing was changed.", 20);
    cells(words::NOTHING_SCHEDULED, "Nothing is scheduled", 33);
    cells(&words::run_question(title), "Run task Photos to nas?", 23);
    cells(&words::removes(3), "Removes 3 items", 15);
    cells(
        words::FILTER_NAMES_A_LABEL,
        "Refused: the filter names a label",
        33,
    );
    cells(
        words::RENAME_NEEDS_DETAILS,
        "Refused: this rename needs file details",
        39,
    );
    cells(
        &words::count_line(3, Some(title)),
        "Tasks: 3 saved, newest Photos to nas",
        36,
    );
    cells(
        &words::hyphens("photos-to-nas"),
        "Spaces become hyphens: photos-to-nas",
        36,
    );
    cells(&words::saved(title), "Saved task Photos to nas.", 25);
    cells(
        &words::finished(title, 12, 0),
        "Task Photos to nas finished: 12 done",
        36,
    );
    cells(
        &words::finished(title, 10, 2),
        "Task Photos to nas finished: 2 failed",
        46,
    );
    cells(
        &words::runs_title(title, 3),
        "Photos to nas runs: 3, newest first",
        35,
    );
    cells(&words::no_runs(title), "Photos to nas has no runs yet", 29);
    cells(&words::more_refusals(2), "2 more in Tasks", 15);
    cells(
        &words::script_exists("photos.sh"),
        "Script not saved: photos.sh exists",
        34,
    );
    cells(
        words::schedule_title(true),
        "Schedule: a Task Scheduler command",
        34,
    );
    cells(words::schedule_title(false), "Schedule: a cron line", 21);
    cells(
        &refusal_line(title, "Refused: 3 new removals; approve again"),
        "Photos to nas refused: 3 new removals",
        52,
    );
}

#[test]
fn save_as_task_with_no_plan_open_says_so() {
    let mut bench = started(&folders());
    assert_eq!(bench.run(ids::TASKS_SAVE), [words::OPEN_A_PLAN]);
    assert_eq!(bench.run(ids::SCRIPT_SAVE), [words::OPEN_A_SCRIPT_PLAN]);
    assert_eq!(bench.run(ids::TASKS_RUN), [words::CHOOSE_A_TASK]);
}

#[test]
fn save_as_task_from_a_synchronize_plan_saves_and_never_runs_it() {
    let mut bench = started(&folders());
    bench.run(ids::COMPARE_FOLDERS);
    bench.enter("by-time");
    bench.enter("a:sync");
    bench.enter("m:MirrorThere");
    assert!(bench.app.open_sync_plan().is_some());
    let said = bench.run(ids::TASKS_SAVE);
    assert_eq!(said, ["Task name for this plan, empty"]);
    cells(&said[0], "Task name for this plan, empty", 30);
    assert_eq!(bench.top(), Some("TaskName"));
    // A space comes back as a hyphen, for the owner to accept.
    let said = bench.type_in("photos to nas");
    assert!(said.contains(&words::hyphens("photos-to-nas")), "{said:?}");
    assert_eq!(bench.top(), Some("TaskName"));
    bench.type_in("photos-to-nas");
    assert_eq!(bench.top(), Some("TaskPlaces"));
    assert_eq!(bench.labels(), [words::THESE_FOLDERS, words::THE_PANELS]);
    let said = bench.enter("these");
    assert!(
        said.contains(&"Saved task Photos to nas.".to_owned()),
        "{said:?}"
    );
    let text = fs::read_to_string(diroxide_config::task_files::task_path(
        &bench.paths,
        "photos-to-nas",
    ))
    .unwrap();
    assert!(text.contains("kind = \"synchronize\""), "{text}");
    assert!(text.contains("mode = \"mirror-there\""), "{text}");
    // Saving never runs it.
    assert!(bench.fake.exists(&local("/nas/old.txt")));
    assert!(!bench.fake.exists(&local("/nas/a.jpg")));
    // The plan is still open after the save (lane SF, ruling 13); Escape
    // closes it and the result under it.
    assert!(bench.app.open_sync_plan().is_some());
    while !bench.app.dialogs.is_empty() {
        let effects = bench.app.dialog_escape();
        bench.runtime.run_until_idle(&mut bench.app, effects);
    }

    // A second save of the same name is refused in the writer's words.
    bench.run(ids::COMPARE_FOLDERS);
    bench.enter("by-time");
    bench.enter("a:sync");
    bench.enter("m:MirrorThere");
    bench.run(ids::TASKS_SAVE);
    bench.type_in("photos-to-nas");
    let said = bench.enter("these");
    assert!(
        said.contains(&"Task photos-to-nas exists already; nothing was saved.".to_owned()),
        "{said:?}"
    );
}

#[test]
fn the_tasks_list_names_each_task_first_and_a_refusal_first_of_all() {
    let bench_fake = folders();
    let mut bench = started(&bench_fake);
    bench.write_task("photos-to-nas", &mirror_task("photos-to-nas"));
    bench.write_task(
        "tidy-names",
        &format!(
            "name = \"tidy-names\"\nkind = \"rename\"\nhere = {}\n\n[trigger]\nkind = \"manual\"\n\n[[rename.pass]]\n[[rename.pass.rule]]\nkind = \"replace\"\nfind = \" \"\nwith = \"-\"\n\n[[rename.pass.rule]]\nkind = \"case\"\nform = \"lower\"\n",
            lit("/photos")
        ),
    );
    let said = bench.run(ids::TASKS_LIST);
    assert_eq!(bench.top(), Some("TasksList"));
    assert!(said[0].starts_with("Tasks: 2 saved, newest "), "{said:?}");
    let labels = bench.labels();
    cells(&labels[0], "Photos to nas, synchronize, mirror there", 40);
    cells(&labels[1], "Tidy names, rename, 2 rules", 27);

    // Enter lists the actions.
    bench.enter("photos-to-nas");
    assert_eq!(bench.top(), Some("TaskActions"));
    assert_eq!(
        bench.labels(),
        [
            "Run",
            "Dry run",
            "Edit",
            "Edit file",
            "Save as script",
            "Runs",
            "Schedule line",
            "Remove"
        ]
    );

    // An unattended refusal shows on the row, and is said once.
    bench.app.close_all();
    let record = bench.record("photos-to-nas");
    bench.refused_unattended("photos-to-nas", "Refused: 3 new removals; approve again");
    assert!(record.ledger().unsaid_not_run().unwrap().is_some());
    let said = bench.run(ids::TASKS_LIST);
    assert!(said[0].starts_with("Tasks: 2 saved"), "{said:?}");
    cells(
        &bench.labels()[0],
        "Photos to nas refused: 3 new removals",
        52,
    );
    assert_eq!(record.ledger().unsaid_not_run().unwrap(), None, "marked");
}

#[test]
fn the_start_says_an_unattended_refusal_once() {
    let fake = folders();
    let mut bench = started(&fake);
    bench.write_task("photos-to-nas", &mirror_task("photos-to-nas"));
    bench.refused_unattended("photos-to-nas", "Refused: source empty, 812 removals");
    bench.app.tasks_start();
    let first = said(
        bench
            .runtime
            .run_until_idle(&mut bench.app, vec![Effect::AppRequests]),
    );
    assert_eq!(first, ["Photos to nas refused: source empty, 812 removals"]);
    cells(&first[0], "Photos to nas refused: source empty, 812", 49);
    bench.app.tasks_start();
    let again = said(
        bench
            .runtime
            .run_until_idle(&mut bench.app, vec![Effect::AppRequests]),
    );
    assert!(again.is_empty(), "said once: {again:?}");

    // More than three: three lines, then how many more.
    for name in ["a1", "b2", "c3", "d4", "e5"] {
        bench.write_task(name, &mirror_task(name));
        bench.refused_unattended(name, "Refused: 1 new removal; approve again");
    }
    bench.app.tasks_start();
    let many = said(
        bench
            .runtime
            .run_until_idle(&mut bench.app, vec![Effect::AppRequests]),
    );
    assert_eq!(many.len(), 4, "{many:?}");
    assert_eq!(many[0], "A1 refused: 1 new removal; approve again");
    assert_eq!(many[3], "2 more in Tasks");

    // A scheduled run that stopped for a question did not run: said once,
    // and its row says so.
    bench.ended_unattended(
        "photos-to-nas",
        1_795_860_100,
        "stopped",
        "Stopped: Photos to nas needs an answer",
    );
    bench.app.tasks_start();
    let stopped = said(
        bench
            .runtime
            .run_until_idle(&mut bench.app, vec![Effect::AppRequests]),
    );
    assert_eq!(stopped, ["Photos to nas stopped: needs an answer"]);
    cells(&stopped[0], "Photos to nas stopped: needs an answer", 38);
    bench.app.tasks_start();
    let again = said(
        bench
            .runtime
            .run_until_idle(&mut bench.app, vec![Effect::AppRequests]),
    );
    assert!(again.is_empty(), "said once: {again:?}");
    bench.run(ids::TASKS_LIST);
    assert!(
        bench
            .labels()
            .contains(&"Photos to nas stopped: needs an answer".to_owned()),
        "{:?}",
        bench.labels()
    );
}

#[test]
fn dry_run_and_run_show_the_same_listing_and_run_the_plan_shown() {
    let fake = folders();
    let mut bench = started(&fake);
    bench.write_task("photos-to-nas", &mirror_task("photos-to-nas"));
    bench.run(ids::TASKS_LIST);
    bench.enter("photos-to-nas");
    bench.enter("dry-run");
    let (title, lines) = match bench.app.dialogs.last() {
        Some((_, Dialog::Read { title, lines })) => (title.clone(), lines.clone()),
        other => panic!("no dry run: {other:?}"),
    };
    cells(&title, "Task Photos to nas: dry run, 2 changes", 38);
    cells(&lines[0], "Removes 1 item", 14);
    // Every removed name is shown before any question (ruling R38).
    assert!(
        lines[1..].iter().any(|line| line.contains("old.txt")),
        "{lines:?}"
    );
    assert_eq!(
        lines.last().map(String::as_str),
        Some("Nothing was changed.")
    );
    assert!(
        bench.fake.exists(&local("/nas/old.txt")),
        "a dry run changes nothing"
    );
    bench.app.close_all();

    // Run: the engine's approval question, under the same listing.
    bench.run(ids::TASKS_LIST);
    bench.enter("photos-to-nas");
    bench.enter("run");
    assert_eq!(bench.top(), Some("TaskApprove"));
    let (question, listing) = match bench.app.dialogs.last() {
        Some((
            _,
            Dialog::Confirm {
                question, listing, ..
            },
        )) => (question.text.clone(), listing.clone()),
        other => panic!("no question: {other:?}"),
    };
    assert_eq!(
        question,
        "Removes files. Approve Photos to nas? No is the default. y or n"
    );
    assert_eq!(listing[0], title);
    assert_eq!(&listing[1..], &lines[..lines.len() - 1]);

    // No changes nothing.
    let effects = bench.answer(crate::dialog::Answer::No);
    let no = said(bench.runtime.run_until_idle(&mut bench.app, effects));
    assert!(no.contains(&"Nothing was changed.".to_owned()), "{no:?}");
    assert!(bench.fake.exists(&local("/nas/old.txt")));

    // Yes runs the plan shown, to the trash, and approves it.
    bench.run(ids::TASKS_LIST);
    bench.enter("photos-to-nas");
    bench.enter("run");
    let effects = bench.answer(crate::dialog::Answer::Yes);
    let yes = said(bench.runtime.run_until_idle(&mut bench.app, effects));
    assert!(
        yes.iter()
            .any(|line| line.starts_with("Task Photos to nas finished: 2 done")),
        "{yes:?}"
    );
    assert!(bench.fake.in_trash(&local("/nas/old.txt")));
    assert!(bench.fake.exists(&local("/nas/a.jpg")));
    assert_eq!(
        bench
            .record("photos-to-nas")
            .ledger()
            .latest()
            .unwrap()
            .unwrap()
            .outcome,
        RunOutcome::Finished
    );

    // Now in step: the plain run question, and nothing to do.
    bench.run(ids::TASKS_LIST);
    bench.enter("photos-to-nas");
    let said = bench.enter("run");
    assert_eq!(
        said,
        [
            "Planning task Photos to nas",
            "Task Photos to nas: nothing to do"
        ]
    );
}

#[test]
fn the_planning_is_a_job_on_the_jobs_line_until_its_plan_comes_back() {
    let fake = folders();
    let mut bench = started(&fake);
    bench.write_task("photos-to-nas", &mirror_task("photos-to-nas"));
    bench.run(ids::TASKS_LIST);
    bench.enter("photos-to-nas");
    match bench.app.dialogs.last_mut() {
        Some((_, Dialog::Choose { list, .. })) => assert!(list.focus_id("dry-run")),
        _ => panic!("no actions"),
    }
    let effects = bench.app.dispatch(&Command::new(ids::ACCEPT));
    assert_eq!(bench.app.jobs.len(), 1, "planning shows as a job");
    cells(
        &words::planning("Photos to nas"),
        "Planning task Photos to nas",
        27,
    );
    bench.runtime.run_until_idle(&mut bench.app, effects);
    assert!(bench.app.jobs.is_empty(), "the plan came back");
}

#[test]
fn runs_and_the_schedule_line_read_as_lists() {
    let fake = folders();
    let mut bench = started(&fake);
    bench.write_task("photos-to-nas", &mirror_task("photos-to-nas"));
    bench.run(ids::TASKS_LIST);
    bench.enter("photos-to-nas");
    let said = bench.enter("runs");
    assert_eq!(said, ["Photos to nas has no runs yet"]);

    bench.run(ids::TASKS_LIST);
    bench.enter("photos-to-nas");
    bench.enter("schedule");
    match bench.app.dialogs.last() {
        Some((_, Dialog::Read { title, lines })) => {
            assert_eq!(title, words::schedule_title(cfg!(windows)));
            assert_eq!(
                lines.last().map(String::as_str),
                Some(words::NOTHING_SCHEDULED)
            );
        }
        other => panic!("no schedule: {other:?}"),
    }
}

#[test]
fn save_as_script_writes_a_new_file_in_the_panel_folder_only() {
    let fake = folders();
    let mut bench = started(&fake);
    bench.write_task("photos-to-nas", &mirror_task("photos-to-nas"));
    bench.run(ids::TASKS_LIST);
    bench.enter("photos-to-nas");
    bench.enter("script");
    assert_eq!(bench.top(), Some("ScriptForms"));
    assert_eq!(
        bench.labels(),
        [
            "A diro command line",
            "A shell script, for sh and bash",
            "A PowerShell script"
        ]
    );
    // The fake provider serves the panel's folder, so the script lands
    // there and nowhere on a disk.
    let said = bench.enter("diro");
    assert_eq!(bench.top(), Some("ScriptName"));
    assert!(
        said[0].starts_with("Script name, saved in photos"),
        "{said:?}"
    );
    let said = bench.type_in("photos.txt");
    assert_eq!(said.len(), 2, "{said:?}");
    cells(&said[0], "Script saved: photos.txt, 1 step", 32);
    assert!(said[1].starts_with("In "), "{said:?}");
    let text = bench.fake.contents(&local("/photos/photos.txt")).unwrap();
    assert!(
        String::from_utf8_lossy(&text).contains("diro task run photos-to-nas"),
        "the script names the task"
    );
    assert!(bench.fake.exists(&local("/nas/old.txt")), "nothing ran");

    // A name that exists is refused; the file is not written over.
    bench.run(ids::TASKS_LIST);
    bench.enter("photos-to-nas");
    bench.enter("script");
    bench.enter("diro");
    let said = bench.type_in("photos.txt");
    assert_eq!(said, ["Script not saved: photos.txt exists"]);
    assert_eq!(
        bench.fake.contents(&local("/photos/photos.txt")).unwrap(),
        text
    );
}

#[test]
fn the_task_form_makes_a_task_and_edits_one_keeping_its_comments() {
    let fake = folders();
    let mut bench = started(&fake);
    bench.run(ids::TASKS_NEW);
    assert_eq!(bench.top(), Some("TaskForm"));
    let labels = bench.labels();
    assert_eq!(labels[0], "Name: none");
    cells(&labels[2], "Kind: synchronize", 17);
    cells(&labels[3], "Places: these folders", 21);
    assert!(labels[4].starts_with("Here: "), "{labels:?}");
    cells(&labels[6], "Mode: update there", 18);
    assert_eq!(labels.last().map(String::as_str), Some("Save task"));

    // The name, a space offered back as a hyphen.
    bench.enter("name");
    assert_eq!(bench.top(), Some("TaskFormText"));
    let typed = bench.type_in("photos to nas");
    assert!(
        typed.contains(&words::hyphens("photos-to-nas")),
        "{typed:?}"
    );
    assert_eq!(bench.top(), Some("TaskForm"));
    // The mode, from a list of words.
    bench.enter("mode");
    assert_eq!(bench.top(), Some("TaskFormChoice"));
    bench.enter("m:MirrorThere");
    assert!(bench.labels().contains(&"Mode: mirror there".to_owned()));
    // Escape on a row keeps the form.
    bench.enter("about");
    let effects = bench.answer(crate::dialog::Answer::Cancel);
    said(bench.runtime.run_until_idle(&mut bench.app, effects));
    assert_eq!(bench.top(), Some("TaskForm"));
    let said = bench.enter("save");
    assert!(
        said.contains(&"Saved task Photos to nas.".to_owned()),
        "{said:?}"
    );
    let path = diroxide_config::task_files::task_path(&bench.paths, "photos-to-nas");
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("mode = \"mirror-there\""), "{text}");
    assert!(
        bench.fake.exists(&local("/nas/old.txt")),
        "saving runs nothing"
    );

    // An edit keeps the owner's comments and never renames.
    fs::write(&path, format!("# Kept by the owner.\n{text}")).unwrap();
    bench.run(ids::TASKS_LIST);
    bench.enter("photos-to-nas");
    bench.enter("edit");
    assert_eq!(bench.top(), Some("TaskForm"));
    bench.enter("about");
    bench.type_in("Photos kept on the nas.");
    let said = bench.enter("save");
    assert!(
        said.contains(&"Saved task Photos to nas.".to_owned()),
        "{said:?}"
    );
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("# Kept by the owner."), "{text}");
    assert!(text.contains("Photos kept on the nas."), "{text}");

    // A task the engine cannot run is refused in words, nothing saved.
    bench.run(ids::TASKS_NEW);
    bench.enter("name");
    bench.type_in("tidy");
    bench.enter("kind");
    bench.enter("k:Trash");
    let said = bench.enter("save");
    assert!(
        said.iter().any(|line| line.starts_with("Task tidy")),
        "{said:?}"
    );
    assert!(!diroxide_config::task_files::task_path(&bench.paths, "tidy").exists());
}

#[test]
fn a_trash_task_whose_filter_names_a_label_is_refused_before_any_listing() {
    let fake = folders();
    let mut bench = started(&fake);
    bench.write_task(
        "tidy",
        &format!(
            "name = \"tidy\"\nkind = \"trash\"\nhere = {}\nfilter = \"not label keep\"\n\n[trigger]\nkind = \"manual\"\n",
            lit("/photos")
        ),
    );
    for action in ["dry-run", "run"] {
        bench.run(ids::TASKS_LIST);
        bench.enter("tidy");
        let said = bench.enter(action);
        assert_eq!(
            said,
            [
                words::planning("Tidy").as_str(),
                words::FILTER_NAMES_A_LABEL
            ],
            "{action}"
        );
        assert!(
            bench.app.dialogs.is_empty(),
            "nothing listed, nothing asked"
        );
    }
    assert!(bench.fake.exists(&local("/photos/a.jpg")));
    assert!(!bench.fake.in_trash(&local("/photos/a.jpg")));
}

#[test]
fn a_rename_task_that_reads_file_details_is_refused_before_any_rename() {
    let fake = folders();
    let mut bench = started(&fake);
    bench.write_task(
        "dated",
        &format!(
            "name = \"dated\"\nkind = \"rename\"\nhere = {}\n\n[trigger]\nkind = \"manual\"\n\n[[rename.pass]]\n[[rename.pass.rule]]\nkind = \"template\"\ntext = \"{{meta:exif.date}} {{stem}}\"\n",
            lit("/photos")
        ),
    );
    for action in ["dry-run", "run"] {
        bench.run(ids::TASKS_LIST);
        bench.enter("dated");
        let said = bench.enter(action);
        assert_eq!(
            said,
            [
                words::planning("Dated").as_str(),
                words::RENAME_NEEDS_DETAILS
            ],
            "{action}"
        );
        assert!(
            bench.app.dialogs.is_empty(),
            "nothing listed, nothing asked"
        );
    }
    assert!(bench.fake.exists(&local("/photos/a.jpg")));
}

#[test]
fn save_as_script_works_from_a_batch_rename_plan() {
    let fake = folders();
    let mut bench = started(&fake);
    bench.run(ids::BATCH_RENAME);
    bench.enter("add");
    bench.enter("replace");
    // The batch opens on the focused file, a.jpg.
    bench.type_in("a");
    bench.type_in("b");
    assert!(bench.app.open_rename_plan().is_some(), "the plan is ready");
    bench.run(ids::SCRIPT_SAVE);
    assert_eq!(bench.top(), Some("ScriptForms"));
    bench.enter("diro");
    let said = bench.type_in("rename.txt");
    assert!(
        said[0].starts_with("Script saved: rename.txt, "),
        "{said:?}"
    );
    let text = bench.fake.contents(&local("/photos/rename.txt")).unwrap();
    assert!(
        String::from_utf8_lossy(&text).contains("diro rename"),
        "the script names the rename"
    );
    assert!(
        bench.fake.exists(&local("/photos/a.jpg")),
        "a script renames nothing"
    );
}
