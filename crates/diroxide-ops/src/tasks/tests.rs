//! The saved tasks' tests: the checks over task files as the config crate
//! writes them, the approval key, plans and runs over the fake provider
//! (which never touches a disk, a trash or a network), ruling R11's
//! refusals, the run ledger in a scratch folder under the build's own
//! folder, and the schedule lines. Every quoted line is checked with its
//! cell count.

use std::fs;

use diroxide_core::format::within_cells;
use diroxide_core::place::PathStyle;
use diroxide_core::{Clock, FixedClock, JobId, JobOrigin, Timestamp, UtcOffset};

use super::*;
use crate::engine::{Engine, JobControl};
use crate::fake::FakeProvider;
use crate::hot::Approval;
use crate::rename_rules::{Recipe, Rule};
use crate::sync::SyncMode;
use crate::testing::{Script, engine, p};

/// The first 40 cells hold `meaning`, and the line has `cells` in all.
fn cells(line: &str, meaning: &str, cells: usize) {
    assert!(within_cells(line, meaning), "{line}");
    assert_eq!(line.chars().count(), cells, "{line}");
}

/// A scratch folder under the build's folder, removed when dropped.
fn scratch() -> tempfile::TempDir {
    let exe = std::env::current_exe().unwrap();
    let base = exe
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("saved-tasks-unit-tmp");
    fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix("tasks-")
        .tempdir_in(&base)
        .unwrap()
}

fn around() -> Surroundings {
    Surroundings::none(PathStyle::native())
}

/// A path for a TOML literal string.
fn lit(path: &str) -> String {
    format!("'{}'", p(path))
}

/// The tables the config crate writes for every task, at their defaults.
const DEFAULT_TABLES: &str = "\n[trigger]\nkind = \"manual\"\nhome = \"\"\nmatch = []\nsettle = \"2s\"\ncatch-up = \"ask\"\n\n[run]\nafter = \"move\"\nconflicts = \"keep-both\"\nparallel = 1\nretries = 3\nonline-only = \"skip\"\n\n[say]\nannounce = \"summary\"\n";

fn sync_text(name: &str, mode: &str) -> String {
    format!(
        "name = \"{name}\"\nabout = \"Kept in step.\"\nkind = \"synchronize\"\nhere = {}\nthere = {}\nmode = \"{mode}\"\non-question = \"stop\"\n{DEFAULT_TABLES}",
        lit("/left"),
        lit("/right")
    )
}

fn checked(text: &str) -> CheckedTask {
    CheckedTask::from_toml(text, "tasks/t.toml", &around()).unwrap()
}

fn problems(text: &str) -> Vec<String> {
    CheckedTask::from_toml(text, "tasks/t.toml", &around())
        .unwrap_err()
        .into_iter()
        .map(|p| p.line())
        .collect()
}

struct Bench {
    fake: FakeProvider,
    engine: Engine,
    control: JobControl,
    clock: FixedClock,
    around: Surroundings,
    dir: tempfile::TempDir,
}

impl Bench {
    fn new(fake: FakeProvider) -> Self {
        let engine = engine(&fake);
        Self {
            fake,
            engine,
            control: JobControl::new(),
            // Saturday, November 28, 2026, 10:02 AM in UTC.
            clock: FixedClock::new(Timestamp::from_unix(1_795_860_120, 0), UtcOffset::UTC),
            around: around(),
            dir: scratch(),
        }
    }

    fn inputs<'a>(&'a self, preset: Option<&'a Recipe>) -> TaskInputs<'a> {
        TaskInputs {
            engine: &self.engine,
            job: JobId::new(7),
            control: &self.control,
            clock: &self.clock,
            around: &self.around,
            preset,
            lookup: None,
            filter: None,
        }
    }

    fn record(&self, task: &CheckedTask) -> TaskRecord {
        TaskRecord::new(self.dir.path(), &task.name).unwrap()
    }

    fn plan(&self, task: &CheckedTask) -> TaskPlan {
        let places = task_places(task, None).unwrap();
        plan_task(task, &places, &self.inputs(None)).unwrap()
    }

    fn run(&self, task: &CheckedTask, unattended: bool, sink: &Script) -> TaskRun {
        run_saved_task(
            task,
            None,
            unattended,
            &self.inputs(None),
            sink,
            &self.record(task),
            RUNS_KEPT,
        )
    }
}

fn two_sides() -> FakeProvider {
    let fake = FakeProvider::new();
    fake.add_folder(&p("/left"));
    fake.add_folder(&p("/right"));
    fake
}

// The checked value.

#[test]
fn a_synchronize_task_reads_as_the_config_crate_writes_it() {
    let task = checked(&sync_text("photos-to-nas", "update-there"));
    assert_eq!(task.name, "photos-to-nas");
    assert_eq!(task.title(), "Photos to nas");
    assert_eq!(
        task.action,
        TaskAction::Synchronize {
            mode: SyncMode::UpdateThere
        }
    );
    let places = task.written_places().unwrap();
    assert_eq!(places.here, p("/left"));
    assert_eq!(places.there, Some(p("/right")));
    assert!(task.needs_approval());
    assert!(!task.removes());
    assert!(checked(&sync_text("m", "mirror-there")).removes());
    // With no trigger table at all, as a hand-written file may be.
    let bare = "name = \"tidy\"\nkind = \"trash\"\nplaces = \"panels\"\nfilter = \"*.tmp\"\n";
    let tidy = checked(bare);
    assert_eq!(tidy.places, TaskPlaces::Panels);
    assert_eq!(tidy.action, TaskAction::Trash);
    assert_eq!(
        task_places(&tidy, None).unwrap_err().to_string(),
        words::USES_PANELS
    );
}

#[test]
fn every_problem_is_said_with_the_task_first_and_nothing_is_ignored() {
    let say = problems(&sync_text("photos-to-nas", "sideways"));
    assert_eq!(
        say,
        [
            "Task photos-to-nas: mode cannot be sideways; use update-there, update-here, both-ways, mirror-there or mirror-here."
        ]
    );
    let say = problems(&sync_text("p", "update-there").replace("there = ", "#"));
    assert!(
        say.contains(&"Task p: there is missing; a synchronize needs two.".to_owned()),
        "{say:?}"
    );
    // A watched folder's value that is not its default is refused.
    let say = problems(&sync_text("p", "update-there").replace("retries = 3", "retries = 5"));
    assert_eq!(
        say,
        ["Task p: run retries is not used by a synchronize task."]
    );
    let say = problems("name = \"scans\"\nkind = \"convert\"\nrecipe = \"x\"\nhere = '/a'\n");
    assert!(
        say[0].starts_with("Task scans: a convert task is a watched folder"),
        "{say:?}"
    );
    let say = problems(&format!(
        "name = \"t\"\nkind = \"trash\"\nhere = {}\n",
        lit("/left")
    ));
    assert_eq!(say, ["Task t: a trash task needs a filter."]);
    let say = problems(&format!(
        "name = \"t\"\nkind = \"synchronize\"\nhere = {}\nthere = {}\n",
        lit("/left"),
        lit("/left/inner")
    ));
    assert_eq!(say, ["Task t: here and there are one inside the other."]);
    let say = problems(
        "name = \"t\"\nkind = \"trash\"\nplaces = \"panels\"\nhere = '/a'\nfilter = \"x\"\n",
    );
    assert_eq!(say, ["Task t: here is not used with places = panels."]);
    let say = problems(&format!(
        "name = \"t\"\nkind = \"trash\"\nhere = {}\nfilter = \"size over 3 k\"\n",
        lit("/left")
    ));
    assert!(say[0].starts_with("Task t: filter needs care:"), "{say:?}");
    // The literal rules are the watched folders' own.
    let say = problems("name = \"t\"\nkind = \"trash\"\nhere = '~/x'\nfilter = \"x\"\n");
    assert_eq!(say, ["Task t: here has a ~, which is never expanded."]);
    let say = problems("name = \"t\"\nkind = \"trash\"\nfilter = \"x\"\ncolour = \"red\"\n");
    assert!(say[0].contains("colour"), "{say:?}");
}

/// The config crate's first spelling of a rename recipe (`passes`,
/// `rules`) is refused, never read as a recipe with no rules: the two
/// crates cannot drift apart unseen.
#[test]
fn a_rename_recipe_in_another_spelling_is_refused_in_words() {
    let wrong = format!(
        "name = \"tidy-names\"\nkind = \"rename\"\nhere = {}\n\n[[rename.passes]]\n[[rename.passes.rules]]\nkind = \"replace\"\nfind = \" \"\nwith = \"-\"\n",
        lit("/left")
    );
    let say = CheckedTask::from_toml(&wrong, "tasks/tidy-names.toml", &around()).unwrap_err();
    assert_eq!(say.len(), 1);
    cells(&say[0].words, "rename.passes: not a key", 40);
    assert_eq!(say[0].words, "rename.passes: not a key. Use pass, rule");
    let empty = format!(
        "name = \"tidy-names\"\nkind = \"rename\"\nhere = {}\n[rename]\n",
        lit("/left")
    );
    let say = CheckedTask::from_toml(&empty, "tasks/tidy-names.toml", &around()).unwrap_err();
    cells(&say[0].words, "rename has no rules", 19);
    // The presets file's spelling reads.
    let right = format!(
        "name = \"tidy-names\"\nkind = \"rename\"\nhere = {}\n\n[[rename.pass]]\n[[rename.pass.rule]]\nkind = \"replace\"\nfind = \" \"\nwith = \"-\"\nall = true\n",
        lit("/left")
    );
    let task = checked(&right);
    let TaskAction::Rename {
        recipe: Some(recipe),
        preset: None,
    } = &task.action
    else {
        panic!("{:?}", task.action);
    };
    assert_eq!(recipe.rule_count(), 1);
    assert!(!task.needs_approval());
}

#[test]
fn the_approval_key_follows_what_the_task_does() {
    let task = checked(&sync_text("photos-to-nas", "update-there"));
    let key = task.approval_key(None);
    assert_eq!(key.len(), 64);
    let described =
        sync_text("photos-to-nas", "update-there").replace("Kept in step.", "Something else.");
    let commented = format!("# Mine.\n\n{described}");
    assert_eq!(checked(&commented).approval_key(None), key);
    assert_ne!(
        checked(&sync_text("photos-to-nas", "both-ways")).approval_key(None),
        key
    );
    // A preset edited underneath a rename task changes its key.
    let renamer = checked(&format!(
        "name = \"r\"\nkind = \"rename\"\nhere = {}\npreset = \"tidy\"\n",
        lit("/left")
    ));
    let one = Recipe::of(vec![Rule::replace(" ", "-")]);
    let two = Recipe::of(vec![Rule::replace(" ", "_")]);
    assert_ne!(
        renamer.approval_key(Some(&one)),
        renamer.approval_key(Some(&two))
    );
}

// The words.

#[test]
fn every_line_fits_the_display_with_its_meaning_first() {
    let title = "Photos to nas";
    cells(words::NOTHING_CHANGED, "Nothing was changed.", 20);
    cells(words::USES_PANELS, "Refused: this task uses the panels", 34);
    cells(words::NOT_APPROVED, "Refused: not approved yet", 25);
    cells(words::CHANGED, "Refused: task changed", 36);
    cells(words::SOURCE_MISSING, "Refused: source missing", 23);
    cells(words::NOTHING_SCHEDULED, "Nothing is scheduled", 33);
    cells(
        &words::source_empty(812),
        "Refused: source empty, 812 removals",
        35,
    );
    cells(&words::new_removals(3), "Refused: 3 new removals", 38);
    cells(&words::new_removals(1), "Refused: 1 new removal", 37);
    cells(&words::no_trash_removals(3), "Refused: no trash there", 35);
    cells(&words::no_trash_replaces(2), "Refused: no trash there", 37);
    cells(&words::stopped(title), "Stopped: Photos to nas", 38);
    cells(&words::busy(title), "Task busy: Photos to nas", 24);
    cells(&words::approve_question(title, true), "Removes files.", 37);
    cells(
        &words::approve_question(title, false),
        "Replaces files.",
        38,
    );
    cells(
        &words::approve_again_question(title),
        "Changed. Approve",
        37,
    );
    // Big counts stay inside the display, or keep their meaning there.
    assert!(words::new_removals(999).chars().count() <= 40);
    assert!(within_cells(
        &words::new_removals(1_000),
        "Refused: 1,000 new removals; approve"
    ));
    assert!(words::source_empty(10_000).chars().count() <= 40);
}

// Plans and runs.

#[test]
fn a_task_that_replaces_runs_only_after_its_approval_and_loses_it_on_a_change() {
    let fake = two_sides();
    fake.add_file(&p("/left/a.txt"), b"a");
    let bench = Bench::new(fake);
    let task = checked(&sync_text("photos-to-nas", "update-there"));
    let record = bench.record(&task);
    let plan = bench.plan(&task);
    assert_eq!(plan.changes, 1);
    assert_eq!(
        plan.request.origin,
        JobOrigin::Task("photos-to-nas".to_owned())
    );
    assert!(matches!(plan.body, TaskBody::Synchronize(_)));
    let dry = plan.dry_run_lines();
    cells(&dry[0], "Task Photos to nas: dry run, 1 change", 37);
    assert_eq!(dry.last().map(String::as_str), Some(words::NOTHING_CHANGED));
    let question = record.question(&plan).unwrap();
    cells(&question, "Replaces files. Approve Photos to nas?", 38);

    let sink = Script::default();
    for unattended in [true, false] {
        let run = bench.run(&task, unattended, &sink);
        assert_eq!(run.outcome, RunOutcome::Refused);
        assert_eq!(run.stopped.as_deref(), Some(words::NOT_APPROVED));
        assert_eq!(run.unattended, unattended);
        assert!(
            !bench.fake.exists(&p("/right/a.txt")),
            "a refusal changes nothing"
        );
    }
    record.approve(&plan, bench.clock.now()).unwrap();
    assert_eq!(record.approval(&plan.key), Approval::Approved);
    let run = bench.run(&task, true, &sink);
    assert_eq!(run.outcome, RunOutcome::Finished, "{run:?}");
    assert_eq!(run.done, 1);
    assert!(bench.fake.exists(&p("/right/a.txt")));
    assert!(
        sink.asked.lock().unwrap().is_empty(),
        "unattended never asks"
    );

    // Any change to the task needs a new yes.
    let changed = checked(&sync_text("photos-to-nas", "both-ways"));
    let run = bench.run(&changed, true, &sink);
    assert_eq!(run.stopped.as_deref(), Some(words::CHANGED));
    let plan = bench.plan(&changed);
    cells(
        &record.question(&plan).unwrap(),
        "Changed. Approve Photos to nas again?",
        37,
    );

    // Every run is in the ledger, newest first.
    let runs = record.ledger().newest(10).unwrap();
    assert_eq!(runs.len(), 4);
    assert_eq!(runs[0].outcome, RunOutcome::Refused);
    assert_eq!(runs[1].outcome, RunOutcome::Finished);
    cells(&runs[1].text(&bench.clock), "Today, 10:02 AM, 1 done", 33);
    cells(
        &runs[0].text(&bench.clock),
        "Refused: task changed; approve again",
        53,
    );
    assert!(runs[0].unattended);
    let log = record.log().newest(10);
    assert_eq!(log.len(), 4);
    assert!(
        log[0].starts_with("refused  photos-to-nas  Refused: task changed"),
        "{log:?}"
    );
}

#[test]
fn an_unattended_mirror_runs_only_the_removals_the_owner_approved() {
    let fake = two_sides();
    fake.add_file(&p("/left/keep.txt"), b"k");
    fake.add_file(&p("/right/keep.txt"), b"k");
    for side in ["/left/keep.txt", "/right/keep.txt"] {
        fake.set_modified(&p(side), Timestamp::from_unix(1_790_000_000, 0));
    }
    fake.add_file(&p("/right/old.txt"), b"o");
    let bench = Bench::new(fake);
    let task = checked(&sync_text("mirror", "mirror-there"));
    let record = bench.record(&task);
    let plan = bench.plan(&task);
    assert_eq!(plan.removals, ["old.txt"]);
    assert_eq!(plan.mirror_source(), Some(diroxide_core::Side::Left));
    cells(
        &record.question(&plan).unwrap(),
        "Removes files. Approve Mirror?",
        30,
    );
    record.approve(&plan, bench.clock.now()).unwrap();
    assert_eq!(
        record
            .approved_removals(&plan.key)
            .into_iter()
            .collect::<Vec<_>>(),
        ["old.txt"]
    );

    // A removal the owner did not approve refuses the whole run.
    bench.fake.add_file(&p("/right/new.txt"), b"n");
    let sink = Script::default();
    let run = bench.run(&task, true, &sink);
    assert_eq!(run.outcome, RunOutcome::Refused);
    let line = run.stopped.clone().unwrap();
    cells(&line, "Refused: 1 new removal; approve again", 37);
    assert!(
        bench.fake.exists(&p("/right/old.txt")),
        "a refusal changes nothing"
    );
    assert!(bench.fake.exists(&p("/right/new.txt")));

    // By hand too (ruling R22): the engine refuses a removal nobody
    // approved, even when a caller forgets to ask.
    let run = bench.run(&task, false, &sink);
    assert_eq!(run.outcome, RunOutcome::Refused, "{run:?}");
    assert_eq!(run.stopped.as_deref(), Some(line.as_str()));
    assert!(bench.fake.exists(&p("/right/old.txt")));
    assert!(bench.fake.exists(&p("/right/new.txt")));

    // The question names the new removals; a yes lists them, and the
    // plan the owner read runs, to the trash.
    let plan = bench.plan(&task);
    assert_eq!(record.unapproved_removals(&plan), 1);
    cells(
        &record.question(&plan).unwrap(),
        "1 new removal. Approve Mirror?",
        30,
    );
    record.approve(&plan, bench.clock.now()).unwrap();
    assert_eq!(record.question(&plan), None);
    let run = run_task(&plan, false, &bench.inputs(None), &sink, &record, RUNS_KEPT);
    assert_eq!(run.outcome, RunOutcome::Finished, "{run:?}");
    assert!(!bench.fake.exists(&p("/right/old.txt")));
    assert!(bench.fake.in_trash(&p("/right/old.txt")));
    assert!(bench.fake.in_trash(&p("/right/new.txt")));
    assert!(bench.fake.exists(&p("/right/keep.txt")));
}

#[test]
fn an_approved_mirror_asks_again_before_new_or_empty_source_removals() {
    let title = "Photos to nas";
    cells(
        &words::source_empty_question(title),
        "Source empty. Approve Photos to nas?",
        36,
    );
    cells(
        &words::new_removals_question(title, 3),
        "3 new removals. Approve Photos to nas?",
        38,
    );
    cells(
        &words::new_removals_question(title, 1),
        "1 new removal. Approve Photos to nas?",
        37,
    );
    assert!(within_cells(
        &words::new_removals_question(title, 1_000),
        "1,000 new removals. Approve Photos to"
    ));

    let fake = two_sides();
    fake.add_file(&p("/left/keep.txt"), b"k");
    fake.add_file(&p("/right/keep.txt"), b"k");
    for side in ["/left/keep.txt", "/right/keep.txt"] {
        fake.set_modified(&p(side), Timestamp::from_unix(1_790_000_000, 0));
    }
    fake.add_file(&p("/right/a.txt"), b"a");
    let bench = Bench::new(fake);
    let task = checked(&sync_text("photos-to-nas", "mirror-there"));
    let record = bench.record(&task);
    let plan = bench.plan(&task);
    record.approve(&plan, bench.clock.now()).unwrap();
    assert_eq!(record.question(&plan), None, "approved as planned");

    // Three new names on the other side: the approved key still asks.
    for name in ["/right/b.txt", "/right/c.txt", "/right/d.txt"] {
        bench.fake.add_file(&p(name), b"x");
    }
    let plan = bench.plan(&task);
    assert_eq!(record.approval(&plan.key), Approval::Approved);
    cells(
        &record.question(&plan).unwrap(),
        "3 new removals. Approve Photos to nas?",
        38,
    );
    let sink = Script::default();
    let run = run_task(&plan, false, &bench.inputs(None), &sink, &record, RUNS_KEPT);
    cells(
        run.stopped.as_deref().unwrap(),
        "Refused: 3 new removals; approve again",
        38,
    );
    assert!(
        bench.fake.exists(&p("/right/b.txt")),
        "a refusal changes nothing"
    );

    // The source emptied: asked by its own words before the count.
    let fake = two_sides();
    fake.add_file(&p("/right/a.txt"), b"a");
    let bench = Bench::new(fake);
    let record = bench.record(&task);
    let plan = bench.plan(&task);
    record.approve(&plan, bench.clock.now()).unwrap();
    cells(
        &record.question(&plan).unwrap(),
        "Source empty. Approve Photos to nas?",
        36,
    );
    // Attended, an owner who said yes to that listing runs it; unattended
    // it is refused whatever was approved.
    let run = bench.run(&task, true, &sink);
    cells(
        run.stopped.as_deref().unwrap(),
        "Refused: source empty, 1 removal",
        32,
    );
    assert!(bench.fake.exists(&p("/right/a.txt")));
    let run = run_task(&plan, false, &bench.inputs(None), &sink, &record, RUNS_KEPT);
    assert_eq!(run.outcome, RunOutcome::Finished, "{run:?}");
    assert!(bench.fake.in_trash(&p("/right/a.txt")));

    // A task that only replaces never asks the mirror's questions.
    let update = checked(&sync_text("u", "update-there"));
    let plan = bench.plan(&update);
    let record = bench.record(&update);
    record.approve(&plan, bench.clock.now()).unwrap();
    assert_eq!(record.question(&plan), None);
}

#[test]
fn an_unattended_refusal_is_said_once_through_the_mark() {
    let dir = scratch();
    let record = TaskRecord::new(dir.path(), "photos-to-nas").unwrap();
    let ledger = record.ledger();
    assert_eq!(ledger.unsaid_not_run().unwrap(), None, "no runs yet");
    let run = |at: i64, outcome: RunOutcome, unattended: bool| RunLine {
        at: Timestamp::from_unix(at, 0),
        outcome,
        done: 0,
        failed: 0,
        unattended,
        said: "Refused: 3 new removals; approve again".to_owned(),
    };
    // A refusal by hand was said when it happened.
    ledger
        .record(&run(1_795_860_000, RunOutcome::Refused, false), 10)
        .unwrap();
    assert_eq!(ledger.unsaid_not_run().unwrap(), None);
    // An unattended one is said until marked.
    let refused = run(1_795_860_100, RunOutcome::Refused, true);
    ledger.record(&refused, 10).unwrap();
    assert_eq!(ledger.unsaid_not_run().unwrap(), Some(refused.clone()));
    assert_eq!(ledger.unsaid_not_run().unwrap(), Some(refused.clone()));
    ledger.mark_said(&refused).unwrap();
    assert_eq!(ledger.unsaid_not_run().unwrap(), None, "said once");
    assert!(ledger.mark_file().exists());
    assert!(
        !dir.path()
            .join("photos-to-nas")
            .join("said.txt.new")
            .exists()
    );
    // A newer refusal is said again; a finished run after it is not one.
    let later = run(1_795_860_200, RunOutcome::Refused, true);
    ledger.record(&later, 10).unwrap();
    assert_eq!(ledger.unsaid_not_run().unwrap(), Some(later.clone()));
    ledger
        .record(&run(1_795_860_300, RunOutcome::Finished, true), 10)
        .unwrap();
    assert_eq!(ledger.unsaid_not_run().unwrap(), None);
    // A mark that cannot be read says the refusal again, never loses it.
    ledger.record(&later, 10).unwrap();
    ledger.mark_said(&later).unwrap();
    assert_eq!(ledger.unsaid_not_run().unwrap(), None);
    fs::write(ledger.mark_file(), "not a time").unwrap();
    assert_eq!(ledger.unsaid_not_run().unwrap(), Some(later));

    // An unattended run that stopped for a question did not run either:
    // said once too; one by hand was said when it happened.
    let stopped = RunLine {
        said: "Stopped: Photos to nas needs an answer".to_owned(),
        ..run(1_795_860_400, RunOutcome::Stopped, true)
    };
    ledger.record(&stopped, 10).unwrap();
    assert_eq!(ledger.unsaid_not_run().unwrap(), Some(stopped.clone()));
    ledger.mark_said(&stopped).unwrap();
    assert_eq!(ledger.unsaid_not_run().unwrap(), None);
    ledger
        .record(&run(1_795_860_500, RunOutcome::Stopped, false), 10)
        .unwrap();
    assert_eq!(ledger.unsaid_not_run().unwrap(), None);
}

#[test]
fn an_unattended_mirror_from_an_empty_or_missing_source_is_refused() {
    let fake = two_sides();
    fake.add_file(&p("/right/a.txt"), b"a");
    fake.add_file(&p("/right/b.txt"), b"b");
    let bench = Bench::new(fake);
    let task = checked(&sync_text("mirror", "mirror-there"));
    let record = bench.record(&task);
    let plan = bench.plan(&task);
    assert_eq!(plan.source_entries, 0);
    // Even approved with both removals listed.
    record.approve(&plan, bench.clock.now()).unwrap();
    let sink = Script::default();
    let run = bench.run(&task, true, &sink);
    cells(
        run.stopped.as_deref().unwrap(),
        "Refused: source empty, 2 removals",
        33,
    );
    assert!(bench.fake.exists(&p("/right/a.txt")));
    assert!(bench.fake.exists(&p("/right/b.txt")));

    // A source that is not there at all.
    let gone = sync_text("gone", "mirror-there").replace(&lit("/left"), &lit("/unplugged"));
    let task = checked(&gone);
    let run = bench.run(&task, true, &sink);
    assert_eq!(run.stopped.as_deref(), Some(words::SOURCE_MISSING));
    let other = sync_text("gone2", "mirror-here").replace(&lit("/left"), &lit("/unplugged"));
    let run = bench.run(&checked(&other), true, &sink);
    cells(
        run.stopped.as_deref().unwrap(),
        "Refused: here is missing",
        24,
    );
}

#[test]
fn an_unattended_run_where_there_is_no_trash_is_refused() {
    let fake = two_sides();
    fake.switches_mut().no_trash = true;
    fake.add_file(&p("/left/a.txt"), b"new");
    fake.add_file(&p("/right/a.txt"), b"old");
    fake.set_modified(&p("/left/a.txt"), Timestamp::from_unix(1_790_000_100, 0));
    fake.set_modified(&p("/right/a.txt"), Timestamp::from_unix(1_790_000_000, 0));
    fake.add_file(&p("/right/extra.txt"), b"x");
    let bench = Bench::new(fake);
    let sink = Script::default();

    let update = checked(&sync_text("u", "update-there"));
    let plan = bench.plan(&update);
    bench
        .record(&update)
        .approve(&plan, bench.clock.now())
        .unwrap();
    let run = bench.run(&update, true, &sink);
    cells(
        run.stopped.as_deref().unwrap(),
        "Refused: no trash there, 1 to replace",
        37,
    );
    assert_eq!(bench.fake.contents(&p("/right/a.txt")).unwrap(), b"old");

    let mirror = checked(&sync_text("m", "mirror-there"));
    let plan = bench.plan(&mirror);
    bench
        .record(&mirror)
        .approve(&plan, bench.clock.now())
        .unwrap();
    let run = bench.run(&mirror, true, &sink);
    cells(
        run.stopped.as_deref().unwrap(),
        "Refused: no trash there, 1 removal",
        34,
    );
    assert!(bench.fake.exists(&p("/right/extra.txt")));

    // A trash task never deletes for good, by hand either.
    let trash = checked(&format!(
        "name = \"tidy\"\nkind = \"trash\"\nhere = {}\nfilter = \"*.txt\"\n",
        lit("/right")
    ));
    let plan = bench.plan(&trash);
    bench
        .record(&trash)
        .approve(&plan, bench.clock.now())
        .unwrap();
    let run = bench.run(&trash, false, &sink);
    cells(
        run.stopped.as_deref().unwrap(),
        "Refused: no trash there, 2 removals",
        35,
    );
    assert!(bench.fake.exists(&p("/right/extra.txt")));
}

/// A caller's filter that reads labels: an entry passes unless it
/// carries `keep` (the fake gives none, so every file passes).
struct KnowsLabels;

impl TaskFilter for KnowsLabels {
    fn passes(&self, entry: &diroxide_core::Entry) -> bool {
        !entry.labels.iter().any(|label| label == "keep")
    }

    fn knows_labels(&self) -> bool {
        true
    }
}

/// A caller's filter that knows no labels, as the trait's default says.
struct NoLabels;

impl TaskFilter for NoLabels {
    fn passes(&self, _entry: &diroxide_core::Entry) -> bool {
        true
    }
}

#[test]
fn a_task_filter_that_names_a_label_is_refused_unless_the_filter_reads_labels() {
    let fake = two_sides();
    fake.add_file(&p("/left/a.tmp"), b"a");
    fake.add_file(&p("/left/b.tmp"), b"b");
    let bench = Bench::new(fake);
    cells(
        words::FILTER_NAMES_A_LABEL,
        "Refused: the filter names a label",
        33,
    );
    for text in ["not label keep", "name *.tmp and not labeled"] {
        let task = checked(&format!(
            "name = \"tidy\"\nkind = \"trash\"\nhere = {}\nfilter = \"{text}\"\n",
            lit("/left")
        ));
        let places = task_places(&task, None).unwrap();
        // No filter given: refused before anything is listed.
        let error = plan_task(&task, &places, &bench.inputs(None)).unwrap_err();
        assert_eq!(error.to_string(), words::FILTER_NAMES_A_LABEL, "{text}");
        // A filter that says it knows no labels: refused the same.
        let mut inputs = bench.inputs(None);
        inputs.filter = Some(&NoLabels);
        let error = plan_task(&task, &places, &inputs).unwrap_err();
        assert_eq!(error.to_string(), words::FILTER_NAMES_A_LABEL, "{text}");
        // Run in one go, unattended: refused, nothing trashed.
        let record = bench.record(&task);
        record
            .approve(
                &plan_task(&task, &places, &{
                    let mut i = bench.inputs(None);
                    i.filter = Some(&KnowsLabels);
                    i
                })
                .unwrap(),
                bench.clock.now(),
            )
            .unwrap();
        let run = bench.run(&task, true, &Script::default());
        assert_eq!(run.outcome, RunOutcome::Refused);
        assert!(
            run.said.ends_with(words::FILTER_NAMES_A_LABEL),
            "{}",
            run.said
        );
        assert!(bench.fake.exists(&p("/left/a.tmp")));
        assert!(!bench.fake.in_trash(&p("/left/a.tmp")));
    }
    // A filter that reads labels plans as before.
    let task = checked(&format!(
        "name = \"tidy\"\nkind = \"trash\"\nhere = {}\nfilter = \"not label keep\"\n",
        lit("/left")
    ));
    let places = task_places(&task, None).unwrap();
    let mut inputs = bench.inputs(None);
    inputs.filter = Some(&KnowsLabels);
    let plan = plan_task(&task, &places, &inputs).unwrap();
    assert_eq!(plan.changes, 2);
    // A filter with no label term plans with no filter given, as before.
    let plain = checked(&format!(
        "name = \"tidy2\"\nkind = \"trash\"\nhere = {}\nfilter = \"*.tmp\"\n",
        lit("/left")
    ));
    assert_eq!(bench.plan(&plain).changes, 2);
}

#[test]
fn a_planning_refusal_is_said_meaning_first_whatever_the_title() {
    let fake = two_sides();
    fake.add_file(&p("/left/a.tmp"), b"a");
    let bench = Bench::new(fake);
    let task = checked(&format!(
        "name = \"photos-from-the-old-camera-card\"\nkind = \"trash\"\nhere = {}\nfilter = \"not label keep\"\n",
        lit("/left")
    ));
    let run = bench.run(&task, true, &Script::default());
    assert_eq!(run.outcome, RunOutcome::Refused);
    cells(&run.said, "Refused: the filter names a label", 33);
    assert_eq!(run.stopped.as_deref(), Some(words::FILTER_NAMES_A_LABEL));
    // Any other planning error keeps the task's name first.
    let other = checked(&format!(
        "name = \"tidy-names\"\nkind = \"rename\"\nhere = {}\npreset = \"gone\"\n",
        lit("/left")
    ));
    let run = bench.run(&other, true, &Script::default());
    assert!(run.said.starts_with("Task Tidy names: "), "{}", run.said);
}

/// A lookup that knows one details field for every file.
struct Dates;

impl crate::rename_rules::FieldLookup for Dates {
    fn field(&self, _source: &crate::rename_rules::RenameSource, key: &str) -> Option<String> {
        (key == "exif.date").then(|| "2026-11-28".to_owned())
    }
}

#[test]
fn a_rename_that_reads_file_details_is_refused_without_a_lookup() {
    let fake = two_sides();
    fake.add_file(&p("/left/a.jpg"), b"a");
    let bench = Bench::new(fake);
    cells(
        words::RENAME_NEEDS_DETAILS,
        "Refused: this rename needs file details",
        39,
    );
    let task = checked(&format!(
        "name = \"dated\"\nkind = \"rename\"\nhere = {}\n\n[[rename.pass]]\n[[rename.pass.rule]]\nkind = \"template\"\ntext = \"{{meta:exif.date}} {{stem}}\"\n",
        lit("/left")
    ));
    let places = task_places(&task, None).unwrap();
    let error = plan_task(&task, &places, &bench.inputs(None)).unwrap_err();
    assert_eq!(error.to_string(), words::RENAME_NEEDS_DETAILS);
    let run = bench.run(&task, true, &Script::default());
    assert_eq!(run.outcome, RunOutcome::Refused);
    assert!(
        run.said.ends_with(words::RENAME_NEEDS_DETAILS),
        "{}",
        run.said
    );
    assert!(bench.fake.exists(&p("/left/a.jpg")));
    // With a lookup it plans, the name from the value.
    let mut inputs = bench.inputs(None);
    inputs.lookup = Some(&Dates);
    let plan = plan_task(&task, &places, &inputs).unwrap();
    assert_eq!(plan.changes, 1);
}

#[test]
fn a_trash_task_trashes_only_the_files_that_pass_its_filter() {
    let fake = two_sides();
    fake.add_file(&p("/left/a.tmp"), b"a");
    fake.add_file(&p("/left/b.tmp"), b"b");
    fake.add_file(&p("/left/keep.txt"), b"k");
    fake.add_folder(&p("/left/c.tmp"));
    let bench = Bench::new(fake);
    let task = checked(&format!(
        "name = \"tidy\"\nkind = \"trash\"\nhere = {}\nfilter = \"*.tmp\"\n{DEFAULT_TABLES}",
        lit("/left")
    ));
    let plan = bench.plan(&task);
    assert_eq!(plan.changes, 2);
    cells(&plan.lines[0], "Trash 2 files in left", 21);
    assert!(matches!(plan.body, TaskBody::Trash(_)));
    let record = bench.record(&task);
    record.approve(&plan, bench.clock.now()).unwrap();
    let sink = Script::default();
    let run = bench.run(&task, true, &sink);
    assert_eq!(run.outcome, RunOutcome::Finished, "{run:?}");
    assert_eq!(run.done, 2);
    assert!(bench.fake.in_trash(&p("/left/a.tmp")));
    assert!(bench.fake.exists(&p("/left/keep.txt")));
    assert!(
        bench.fake.exists(&p("/left/c.tmp")),
        "folders are never trashed"
    );
    let undo = &run.report.as_ref().unwrap().undo;
    assert_eq!(undo.origin, JobOrigin::Task("tidy".to_owned()));

    // Nothing left to do is said, and changes nothing.
    let run = bench.run(&task, true, &sink);
    assert_eq!(run.outcome, RunOutcome::NothingToDo);
    cells(&run.said, "Task Tidy: nothing to do", 24);
}

#[test]
fn a_rename_task_needs_no_approval_and_stops_unattended_on_a_question() {
    let fake = two_sides();
    fake.add_file(&p("/left/a b.txt"), b"a");
    fake.add_file(&p("/left/c d.txt"), b"c");
    let bench = Bench::new(fake);
    let text = format!(
        "name = \"tidy-names\"\nkind = \"rename\"\nhere = {}\n\n[[rename.pass]]\n[[rename.pass.rule]]\nkind = \"replace\"\nfind = \" \"\nwith = \"-\"\n",
        lit("/left")
    );
    let task = checked(&text);
    let plan = bench.plan(&task);
    assert_eq!(plan.changes, 2);
    assert!(matches!(plan.body, TaskBody::Rename(_)));
    assert_eq!(bench.record(&task).question(&plan), None);
    let sink = Script::default();
    let run = bench.run(&task, true, &sink);
    assert_eq!(run.outcome, RunOutcome::Finished, "{run:?}");
    assert!(bench.fake.exists(&p("/left/a-b.txt")));

    // A name already taken is a problem row: unattended, it stops.
    bench.fake.add_file(&p("/left/e f.txt"), b"e");
    bench.fake.add_file(&p("/left/e-f.txt"), b"taken");
    let run = bench.run(&task, true, &sink);
    assert_eq!(run.outcome, RunOutcome::Stopped);
    cells(
        run.stopped.as_deref().unwrap(),
        "Stopped: Tidy names needs an answer",
        35,
    );
    assert!(bench.fake.exists(&p("/left/e f.txt")));
    assert_eq!(bench.fake.contents(&p("/left/e-f.txt")).unwrap(), b"taken");
    assert!(sink.asked.lock().unwrap().is_empty());
}

#[test]
fn a_second_run_of_a_task_finds_it_busy() {
    let fake = two_sides();
    fake.add_file(&p("/left/a.txt"), b"a");
    let bench = Bench::new(fake);
    let task = checked(&sync_text("photos-to-nas", "update-there"));
    let record = bench.record(&task);
    let held = record.lock().unwrap();
    assert!(held.is_some());
    let run = bench.run(&task, true, &Script::default());
    cells(
        run.stopped.as_deref().unwrap(),
        "Task busy: Photos to nas",
        24,
    );
    drop(held);
    assert_eq!(
        record.ledger().newest(1).unwrap()[0].outcome,
        RunOutcome::Refused
    );
}

#[test]
fn the_ledger_keeps_its_length_and_reads_newest_first() {
    let dir = scratch();
    let record = TaskRecord::new(dir.path(), "scans").unwrap();
    let ledger = record.ledger();
    assert_eq!(ledger.newest(5).unwrap(), Vec::new());
    let clock = FixedClock::new(Timestamp::from_unix(1_795_860_120, 0), UtcOffset::UTC);
    for n in 0..6u64 {
        let line = RunLine {
            at: Timestamp::from_unix(1_795_860_000 + n as i64, 0),
            outcome: RunOutcome::Finished,
            done: n,
            failed: u64::from(n == 5),
            unattended: false,
            said: format!("run {n}\twith a tab"),
        };
        ledger.record(&line, 4).unwrap();
    }
    let runs = ledger.newest(10).unwrap();
    assert_eq!(runs.len(), 4);
    assert_eq!(runs[0].done, 5);
    assert_eq!(runs[3].done, 2);
    cells(
        &runs[0].text(&clock),
        "Today, 10:00 AM, 1 failed, 5 done",
        33,
    );
    cells(
        &runs[1].text(&clock),
        "Today, 10:00 AM, 4 done, 0 failed",
        33,
    );
    // A hidden character is spelled out, so the line never breaks.
    assert_eq!(runs[0].said, "run 5[U+0009]with a tab");
    assert_eq!(ledger.latest().unwrap().unwrap().done, 5);
    // A line that is not a run is left out, never a failure.
    let mut text = fs::read_to_string(&ledger.file).unwrap();
    text.push_str("not a run\n");
    fs::write(&ledger.file, text).unwrap();
    assert_eq!(ledger.newest(10).unwrap().len(), 4);
    assert!(!dir.path().join("scans").join("runs.txt.new").exists());
}

// The schedule lines.

#[test]
fn the_schedule_lines_are_text_and_refuse_what_needs_an_escape() {
    let lines = schedule_lines("photos-to-nas", &["/usr/local/bin/diro".to_owned()]).unwrap();
    assert!(
        lines
            .cron
            .ends_with("\n0 3 * * * /usr/local/bin/diro task run photos-to-nas --unattended"),
        "{}",
        lines.cron
    );
    assert!(
        lines
            .systemd
            .contains("ExecStart=/usr/local/bin/diro task run photos-to-nas --unattended")
    );
    assert!(lines.systemd.contains("OnCalendar=*-*-* 03:00:00"));
    let windows = schedule_lines(
        "photos-to-nas",
        &["C:\\Program Files\\diroxide\\diro.exe".to_owned()],
    )
    .unwrap();
    assert_eq!(
        windows.task_scheduler,
        "schtasks /Create /TN \"diroxide photos-to-nas\" /SC DAILY /ST 03:00 /TR \"\\\"C:\\Program Files\\diroxide\\diro.exe\\\" task run photos-to-nas --unattended\""
    );
    assert!(
        windows
            .cron
            .contains("'C:\\Program Files\\diroxide\\diro.exe' task run")
    );
    let refused = schedule_lines("p", &["/opt/it's/diro".to_owned()])
        .unwrap_err()
        .to_string();
    cells(&refused, "No schedule line: path has '", 37);
    assert!(schedule_lines("p", &["/opt/$HOME/diro".to_owned()]).is_err());
    assert!(schedule_lines("not plain", &["/bin/diro".to_owned()]).is_err());
    assert!(schedule_lines("p", &[]).is_err());
}
