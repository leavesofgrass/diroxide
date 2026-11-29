//! `diro task`: saved tasks from a shell (alpha 6, lane CL, over lane TK's
//! engine in `diroxide_ops::tasks`).
//!
//! - `diro task list` says one line a task, the name first; `-0` (also
//!   `--null` and `--print0`) prints the names alone, NUL-separated.
//! - `diro task show NAME` says what the task does, its places, whether it
//!   removes or replaces, whether it is approved, and its newest run.
//! - `diro task run NAME` plans the task, prints the listing (rulings R22
//!   and R38), asks, and runs exactly the plan it showed. `--dry-run`
//!   prints the listing and "Nothing was changed.". `--unattended`, or
//!   nobody to ask, never asks, never approves and never overwrites: what
//!   would need a yes is refused in the engine's words. `--yes` skips only
//!   the plain run question and never approves. `--report FILE` also
//!   writes the run's lines into FILE, a new file, never over one.
//! - `diro task schedule NAME` prints the lines that would run the task
//!   every day, and "Nothing is scheduled by diroxide.": nothing is
//!   registered anywhere.
//!
//! `list`, `show`, `schedule` and `--dry-run` change nothing and claim no
//! journal id; a real run claims its id before planning (ruling R41).
//!
//! Exit codes, the watch family's (`diroxide_ops::hot::EXIT_*`): 0 done,
//! nothing to do, or a dry run; 1 refused, stopped, cancelled, a No, an
//! unknown task or one with problems; 2 wrong use; 3 finished with items
//! failed or skipped.

use std::io::{IsTerminal, Write};
use std::sync::Arc;

use diroxide_config::Paths;
use diroxide_config::task_files::{TaskFile, load_tasks};
use diroxide_core::filter::{Filter, FilterOptions, Lookup, Unknown};
use diroxide_core::names::display_name;
use diroxide_core::{Entry, JobId};
use diroxide_filetype::TypeRegistry;
use diroxide_ops::hot::{Approval, EXIT_COULD_NOT_RUN, EXIT_DONE, EXIT_PARTLY, Surroundings};
use diroxide_ops::rename_rules::{Presets, Recipe};
use diroxide_ops::sync::SyncMode;
use diroxide_ops::tasks::{
    CheckedTask, RUNS_KEPT, RunOutcome, TaskAction, TaskFilter, TaskInputs, TaskPlaces, TaskPlan,
    TaskRecord, TaskRun, plan_task, run_saved_task, run_task, schedule_lines, task_places,
    words as engine_words,
};
use diroxide_ops::{Engine, JobControl, Journal, OpsError};

use diroxide_app::tasks_ui::words as app_words;

use crate::CliError;
use crate::cmd::archive::{Relay, Session, Unanswered, failure_lines, line, lines, with_terminal};

/// The last line when nothing was changed (20 cells): the engine's own.
pub const NOTHING_CHANGED: &str = engine_words::NOTHING_CHANGED;

/// `--yes` met a task that needs approval (36 cells).
pub const YES_NEVER_APPROVES: &str = "Refused: --yes never approves a task";

/// How to approve, after [`YES_NEVER_APPROVES`]; its meaning is in its
/// first 40 cells.
pub const HOW_TO_APPROVE: &str = "To approve, run it without --yes in a terminal, or in the app.";

/// The report file is there already (31 cells); its path follows.
pub const REPORT_EXISTS: &str = "Not run: the report file exists";

/// After a task's name that is not saved (37 cells).
pub const LIST_HINT: &str = "diro task list lists the saved tasks.";

/// The config folder cannot be found (39 cells).
pub const NO_CONFIG: &str = "Not run: the config folder is not found";

/// Where a task's places come from when it uses the panels (37 cells).
pub const PANELS_PLACES: &str = "Places: the panels; run it in the app";

/// The heading over the systemd pair (25 cells).
pub const SYSTEMD_HEADING: &str = "Schedule: a systemd timer";

/// What `diro task` was asked to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskWhat {
    /// List the saved tasks.
    List,
    /// Say one task.
    Show(String),
    /// Run one task.
    Run(String),
    /// Print one task's schedule lines.
    Schedule(String),
    /// Print the help.
    Help,
}

/// `diro task`'s arguments.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskArgs {
    /// What to do.
    pub what: TaskWhat,
    /// `--dry-run`: the listing, and nothing changed.
    pub dry_run: bool,
    /// `--unattended`: never ask.
    pub unattended: bool,
    /// `--yes`: skip the plain run question; never approves.
    pub yes: bool,
    /// `--report FILE`: the run's lines also into this new file.
    pub report: Option<String>,
    /// `-0`: with `list`, the names alone, NUL-separated.
    pub null: bool,
    /// `--portable`: the tasks beside the program.
    pub portable: bool,
}

/// The help for `diro task`, one usage a line, meaning first.
pub fn help_text() -> String {
    [
        "diro task: run a saved task by hand, or print its schedule line.",
        "",
        "Usage:",
        "diro task list            list the saved tasks, the name first",
        "diro task show NAME       say what a task does, its places and its newest run",
        "diro task run NAME        plan the task, show the plan, ask, then run it",
        "diro task schedule NAME   print lines that would run it daily; nothing is registered",
        "",
        "Options:",
        "--dry-run, -n             with run, print the plan and change nothing",
        "--unattended              with run, never ask: what needs a yes is refused",
        "--yes, -y                 with run, skip the run question; it never approves",
        "--report FILE             with run, also write its lines to FILE, a new file",
        "-0, --null, --print0      with list, the names alone, NUL-separated",
        "--portable                the tasks beside the program",
        "",
        "A task that removes or replaces runs only once approved: run it in a",
        "terminal without --yes, or in the app. Unattended, a run with no",
        "terminal to ask refuses what would need a yes.",
        "",
        "Exit codes:",
        "0  done, nothing to do, or a dry run",
        "1  refused, stopped, cancelled, answered No, or the task cannot be used",
        "2  wrong use",
        "3  finished, but some items failed or were skipped",
    ]
    .join("\n")
}

/// A usage mistake in words; `main_with` exits 2 for it.
fn wrong(sentence: &str) -> CliError {
    CliError::Failed(sentence.to_owned())
}

/// Reads the arguments after `task`.
pub fn parse(args: &[String]) -> Result<TaskArgs, CliError> {
    let mut parsed = TaskArgs {
        what: TaskWhat::Help,
        dry_run: false,
        unattended: false,
        yes: false,
        report: None,
        null: false,
        portable: false,
    };
    let mut words: Vec<String> = Vec::new();
    let mut help = false;
    let mut only_words = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if only_words {
            words.push(arg.clone());
            continue;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value.to_owned())),
            _ => (arg.as_str(), None),
        };
        match name {
            "--" => only_words = true,
            "--help" | "-h" => help = true,
            "--dry-run" | "-n" => parsed.dry_run = true,
            "--unattended" => parsed.unattended = true,
            "--yes" | "-y" => parsed.yes = true,
            "-0" | "--null" | "--print0" => parsed.null = true,
            "--portable" => parsed.portable = true,
            "--report" => match inline.or_else(|| rest.next().cloned()) {
                Some(file) if !file.is_empty() => parsed.report = Some(file),
                _ => return Err(CliError::Missing("--report".to_owned())),
            },
            option if option.starts_with('-') && option.len() > 1 => {
                return Err(CliError::UnknownOption(option.to_owned()));
            }
            word => words.push(word.to_owned()),
        }
    }
    if help {
        return Ok(parsed);
    }
    let mut words = words.into_iter();
    let verb = words
        .next()
        .ok_or_else(|| CliError::Missing("task".to_owned()))?;
    let name = words.next();
    if let Some(extra) = words.next() {
        return Err(CliError::TooMany(format!("task {verb} {extra}")));
    }
    parsed.what = match (verb.as_str(), name) {
        ("list", None) => TaskWhat::List,
        ("list", Some(_)) => return Err(CliError::TooMany("task list".to_owned())),
        ("show", Some(name)) => TaskWhat::Show(name),
        ("run", Some(name)) => TaskWhat::Run(name),
        ("schedule", Some(name)) => TaskWhat::Schedule(name),
        ("show" | "run" | "schedule", None) => {
            return Err(CliError::Missing(format!("task {verb}")));
        }
        (other, _) => {
            return Err(wrong(&format!(
                "there is no diro task {other}; use list, show, run or schedule"
            )));
        }
    };
    let running = matches!(parsed.what, TaskWhat::Run(_));
    if !running && (parsed.dry_run || parsed.unattended || parsed.yes || parsed.report.is_some()) {
        return Err(wrong(
            "--dry-run, --unattended, --yes and --report go with diro task run",
        ));
    }
    if parsed.null && parsed.what != TaskWhat::List {
        return Err(wrong("-0 goes with diro task list"));
    }
    if parsed.dry_run && parsed.yes {
        return Err(wrong("--yes goes with a run, not with --dry-run"));
    }
    Ok(parsed)
}

/// What a run reads besides the session: the config and state folders,
/// whether standard input is a terminal, and the program's path for the
/// schedule lines. Tests give their own folders.
#[derive(Clone, Debug)]
pub struct TaskHost {
    /// The config and state folders.
    pub paths: Paths,
    /// Whether standard input is a terminal: when it is not, a run is
    /// unattended.
    pub stdin_terminal: bool,
    /// The path of `diro`, for the schedule lines.
    pub program: Option<String>,
}

/// Whether a run is unattended, decided once: asked for, standard input
/// not a terminal, or nobody to answer a question. Unattended never asks,
/// never approves and never overwrites; `--yes` changes nothing then.
pub fn task_run_unattended(asked: bool, stdin_terminal: bool, asker_present: bool) -> bool {
    asked || !stdin_terminal || !asker_present
}

/// Runs `diro task` on this computer's folders and the terminal; Ctrl+C
/// stops a run.
pub fn run(args: &TaskArgs, out: &mut dyn Write) -> Result<i32, CliError> {
    if args.what == TaskWhat::Help {
        line(out, &help_text())?;
        return Ok(EXIT_DONE);
    }
    let Some(paths) = crate::open::paths(args.portable) else {
        line(out, NO_CONFIG)?;
        return Ok(EXIT_COULD_NOT_RUN);
    };
    let host = TaskHost {
        paths,
        stdin_terminal: std::io::stdin().is_terminal(),
        program: std::env::current_exe()
            .ok()
            .map(|exe| exe.to_string_lossy().into_owned()),
    };
    let control = JobControl::new();
    let cancel = control.cancel.clone();
    let _ = ctrlc::set_handler(move || cancel.cancel());
    with_terminal(|session| run_with(args, out, session, &host, &control))
}

/// Runs `diro task` in a session, with the folders and facts of `host`,
/// stopped through `control`. See the module documentation.
pub fn run_with(
    args: &TaskArgs,
    out: &mut dyn Write,
    session: &Session<'_>,
    host: &TaskHost,
    control: &JobControl,
) -> Result<i32, CliError> {
    match &args.what {
        TaskWhat::Help => {
            line(out, &help_text())?;
            Ok(EXIT_DONE)
        }
        TaskWhat::List => list_saved_tasks(args, out, host),
        TaskWhat::Show(name) => show_saved_task(name, out, session, host),
        TaskWhat::Schedule(name) => schedule_saved_task(name, out, host, std::env::consts::OS),
        TaskWhat::Run(name) if args.dry_run || args.report.is_none() => {
            run_saved_task_named(name, args, out, session, host, control)
        }
        TaskWhat::Run(name) => with_task_report(args, out, session, |said| {
            run_saved_task_named(name, args, said, session, host, control)
        }),
    }
}

// ---------------------------------------------------------------------
// Finding a task.

/// The computer's folders a task may never lie in.
fn surroundings(paths: &Paths) -> Surroundings {
    Surroundings::of_this_computer(&paths.config_dir, &paths.state_dir)
}

/// "No task is named photos-to-nas." (31 cells for that name).
pub fn no_task_line(name: &str) -> String {
    format!("No task is named {}.", display_name(name))
}

/// "diro watch --task scans runs it.": after a watched folder's problem.
pub fn watched_hint(name: &str) -> String {
    format!("diro watch --task {} runs it.", display_name(name))
}

/// The task file named `name`, or the lines that say why there is none:
/// its file's problem, or that no task is named so.
fn find_task_file(paths: &Paths, name: &str) -> Result<TaskFile, Vec<String>> {
    let loaded = load_tasks(paths);
    if let Some(file) = loaded.value.into_iter().find(|file| file.task.name == name) {
        return Ok(file);
    }
    let file = format!("{}/{name}.toml", Paths::TASKS);
    let said: Vec<String> = loaded
        .problems
        .iter()
        .filter(|problem| problem.file == file)
        .map(ToString::to_string)
        .collect();
    if said.is_empty() {
        Err(vec![no_task_line(name), LIST_HINT.to_owned()])
    } else {
        Err(said)
    }
}

/// A task file checked as a one-plan task, or its problems, the first
/// first; a watched folder's problem is followed by how it runs.
fn checked_task(file: &TaskFile, around: &Surroundings) -> Result<CheckedTask, Vec<String>> {
    CheckedTask::from_serialized(&file.task, &file.file, around).map_err(|problems| {
        let mut said: Vec<String> = problems.iter().map(|problem| problem.line()).collect();
        if file.task.is_watched_folder() {
            said.push(watched_hint(&file.task.name));
        }
        said
    })
}

/// A rename task's preset, by its name in the presets file of `paths`.
fn task_preset(paths: &Paths, task: &CheckedTask) -> Result<Option<Recipe>, String> {
    let TaskAction::Rename {
        preset: Some(name), ..
    } = &task.action
    else {
        return Ok(None);
    };
    let file = paths.config_file(crate::cmd::rename::PRESETS_FILE);
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(format!(
                "Could not read {}: {error}.",
                crate::cmd::rename::PRESETS_FILE
            ));
        }
    };
    let presets = Presets::from_toml(&text).map_err(|error| error.to_string())?;
    Ok(presets.get(name).map(|preset| preset.recipe.clone()))
}

/// A task's filter read with the file types' groups, as the app reads it,
/// so `group images` is the owner's own group.
struct GroupedTaskFilter {
    evaluator: diroxide_core::filter::Evaluator,
    types: Arc<TypeRegistry>,
}

/// The groups of a file for the filter language.
struct TaskGroups<'a> {
    types: &'a TypeRegistry,
}

impl Lookup for TaskGroups<'_> {
    fn path(&self, _entry: &Entry) -> Option<String> {
        None
    }

    fn group(&self, entry: &Entry) -> Result<Option<std::borrow::Cow<'_, str>>, Unknown> {
        let clock = diroxide_core::SystemClock::utc();
        self.types.groups_of(entry, &clock).map(|groups| {
            groups
                .first()
                .map(|group| std::borrow::Cow::Owned(group.id.clone()))
        })
    }

    fn in_group(&self, entry: &Entry, group: &str) -> Result<bool, Unknown> {
        let clock = diroxide_core::SystemClock::utc();
        self.types
            .groups_of(entry, &clock)
            .map(|groups| groups.iter().any(|g| g.id.eq_ignore_ascii_case(group)))
    }
}

impl TaskFilter for GroupedTaskFilter {
    fn passes(&self, entry: &Entry) -> bool {
        let lookup = TaskGroups { types: &self.types };
        self.evaluator.matches(entry, &lookup)
    }
}

/// The task's filter with the file types of `paths`, when it has one.
fn task_filter(
    paths: &Paths,
    task: &CheckedTask,
    clock: &dyn diroxide_core::Clock,
) -> Result<Option<GroupedTaskFilter>, String> {
    let Some(text) = &task.filter else {
        return Ok(None);
    };
    let config = diroxide_config::load(paths);
    let types = Arc::new(
        TypeRegistry::builtin()
            .with_config(&config.filetypes)
            .with_retro(config.settings.filetypes.retro),
    );
    let groups = types.group_names();
    let filter = Filter::parse_with_groups(text, &FilterOptions::default(), &groups)
        .map_err(|error| format!("Task {}: filter needs care: {error}.", task.name))?;
    Ok(Some(GroupedTaskFilter {
        evaluator: filter.evaluator(clock),
        types,
    }))
}

// ---------------------------------------------------------------------
// list and show: nothing changes.

/// A synchronize mode in words: "mirror there".
fn mode_words(mode: SyncMode) -> &'static str {
    match mode {
        SyncMode::UpdateThere => "update there",
        SyncMode::UpdateHere => "update here",
        SyncMode::BothWays => "both ways",
        SyncMode::MirrorThere => "mirror there",
        _ => "mirror here",
    }
}

/// What a task does, after its title: "synchronize, mirror there",
/// "rename, 2 rules", "rename, preset tidy", "trash, *.tmp".
fn task_action_words(task: &CheckedTask) -> String {
    match &task.action {
        TaskAction::Synchronize { mode } => format!("synchronize, {}", mode_words(*mode)),
        TaskAction::Rename {
            preset: Some(preset),
            ..
        } => format!("rename, preset {preset}"),
        TaskAction::Rename { recipe, .. } => format!(
            "rename, {}",
            app_words::rules(recipe.as_ref().map_or(0, Recipe::rule_count) as u64)
        ),
        TaskAction::Trash => match &task.filter {
            Some(filter) => format!("trash, {filter}"),
            None => "trash".to_owned(),
        },
        _ => task.action.word().to_owned(),
    }
}

/// A task's row, name first: "Photos to nas, synchronize, mirror there";
/// a newest run that was refused says so first: "Photos to nas refused:
/// 3 new removals; approve again".
fn task_row(task: &CheckedTask, newest: Option<&diroxide_ops::tasks::RunLine>) -> String {
    let title = task.title();
    match newest {
        Some(run) if run.outcome == RunOutcome::Refused => {
            app_words::refusal_line(&title, &run.said)
        }
        _ => format!("{title}, {}", task_action_words(task)),
    }
}

/// The newest run of a task, read only.
fn newest_run(paths: &Paths, name: &str) -> Option<diroxide_ops::tasks::RunLine> {
    TaskRecord::new(&paths.hot_dir(), name)
        .ok()
        .and_then(|record| record.ledger().latest().ok().flatten())
}

/// `diro task list`: one row a task, then every file that cannot be used.
fn list_saved_tasks(
    args: &TaskArgs,
    out: &mut dyn Write,
    host: &TaskHost,
) -> Result<i32, CliError> {
    let loaded = load_tasks(&host.paths);
    if args.null {
        for file in &loaded.value {
            write!(out, "{}\0", file.task.name)
                .map_err(|e| CliError::Failed(format!("the output could not be written: {e}")))?;
        }
        out.flush()
            .map_err(|e| CliError::Failed(format!("the output could not be written: {e}")))?;
        return Ok(EXIT_DONE);
    }
    if loaded.value.is_empty() && loaded.problems.is_empty() {
        let folder = host.paths.config_dir.join(Paths::TASKS);
        line(out, &app_words::no_tasks(&folder.display().to_string()))?;
        return Ok(EXIT_DONE);
    }
    let around = surroundings(&host.paths);
    for file in &loaded.value {
        let row = if file.task.is_watched_folder() {
            format!("{}, watched folder", app_words::title_of(&file.task.name))
        } else {
            match checked_task(file, &around) {
                Ok(task) => task_row(&task, newest_run(&host.paths, &task.name).as_ref()),
                Err(said) => said.into_iter().next().unwrap_or_default(),
            }
        };
        line(out, &row)?;
    }
    for problem in &loaded.problems {
        line(out, &problem.to_string())?;
    }
    Ok(EXIT_DONE)
}

/// The approval in words: "Approval: approved" (18 cells), "Approval:
/// not yet" (17), "Approval: changed; approve again" (32), "Approval: not
/// needed" (20).
pub fn approval_line(needed: bool, approval: Approval) -> &'static str {
    if !needed {
        return "Approval: not needed";
    }
    match approval {
        Approval::Approved => "Approval: approved",
        Approval::NotYet => "Approval: not yet",
        Approval::Changed => "Approval: changed; approve again",
    }
}

/// `diro task show NAME`: the task in words, read only.
fn show_saved_task(
    name: &str,
    out: &mut dyn Write,
    session: &Session<'_>,
    host: &TaskHost,
) -> Result<i32, CliError> {
    let around = surroundings(&host.paths);
    let task = match find_task_file(&host.paths, name).and_then(|file| checked_task(&file, &around))
    {
        Ok(task) => task,
        Err(said) => {
            lines(out, &said)?;
            return Ok(EXIT_COULD_NOT_RUN);
        }
    };
    let newest = newest_run(&host.paths, &task.name);
    let mut said = vec![format!("{}, {}", task.title(), task_action_words(&task))];
    if !task.about.is_empty() {
        said.push(format!("About: {}", task.about));
    }
    match &task.places {
        TaskPlaces::Written(places) => {
            said.push(format!("Here: {}", places.here));
            if let Some(there) = &places.there {
                said.push(format!("There: {there}"));
            }
        }
        _ => said.push(PANELS_PLACES.to_owned()),
    }
    said.push(
        if task.removes() {
            "Removes: files, to the trash"
        } else {
            "Removes: nothing"
        }
        .to_owned(),
    );
    said.push(
        if task.replaces() {
            "Replaces: older files, to the trash"
        } else {
            "Replaces: nothing"
        }
        .to_owned(),
    );
    let preset = match task_preset(&host.paths, &task) {
        Ok(preset) => preset,
        Err(why) => {
            said.push(why);
            None
        }
    };
    let approval = TaskRecord::new(&host.paths.hot_dir(), &task.name)
        .map(|record| record.approval(&task.approval_key(preset.as_ref())))
        .unwrap_or(Approval::NotYet);
    said.push(approval_line(task.needs_approval(), approval).to_owned());
    said.push(match &newest {
        Some(run) => format!("Newest run: {}", run.text(session.clock)),
        None => "Runs: none yet".to_owned(),
    });
    lines(out, &said)?;
    Ok(EXIT_DONE)
}

// ---------------------------------------------------------------------
// schedule: text only.

/// The schedule lines as printed on a system (`std::env::consts::OS`):
/// Task Scheduler on Windows; cron, then systemd, on Linux; cron
/// elsewhere. Each under a heading, then "Nothing is scheduled by
/// diroxide.".
pub fn schedule_sections(lines: &diroxide_ops::tasks::ScheduleLines, os: &str) -> Vec<String> {
    let mut said = Vec::new();
    if os == "windows" {
        said.push(app_words::schedule_title(true).to_owned());
        said.push(lines.task_scheduler.clone());
    } else {
        said.push(app_words::schedule_title(false).to_owned());
        said.push(lines.cron.clone());
        if os == "linux" {
            said.push(SYSTEMD_HEADING.to_owned());
            said.push(lines.systemd.clone());
        }
    }
    said.push(engine_words::NOTHING_SCHEDULED.to_owned());
    said
}

/// `diro task schedule NAME`: the lines, never registered; a path the
/// lines cannot hold is refused, and nothing more is said.
fn schedule_saved_task(
    name: &str,
    out: &mut dyn Write,
    host: &TaskHost,
    os: &str,
) -> Result<i32, CliError> {
    if let Err(said) = find_task_file(&host.paths, name) {
        lines(out, &said)?;
        return Ok(EXIT_COULD_NOT_RUN);
    }
    let program = host.program.clone().unwrap_or_else(|| "diro".to_owned());
    match schedule_lines(name, &[program]) {
        Ok(found) => {
            lines(out, &schedule_sections(&found, os))?;
            Ok(EXIT_DONE)
        }
        Err(error) => {
            line(out, &error.to_string())?;
            Ok(EXIT_COULD_NOT_RUN)
        }
    }
}

// ---------------------------------------------------------------------
// run.

/// The listing a dry run prints and a run asks under (rulings R22 and
/// R38): the heading, how many items the plan removes when it removes
/// any, then the plan's rows as built, problems first, every removal
/// among them by name.
pub fn task_listing(plan: &TaskPlan) -> Vec<String> {
    let removes = if plan.task.removes() {
        if plan.removals.is_empty() {
            plan.changes
        } else {
            plan.removals.len() as u64
        }
    } else {
        0
    };
    let mut said = vec![plan.dry_run_heading()];
    if removes > 0 {
        said.push(app_words::removes(removes));
    }
    said.extend(plan.lines.iter().cloned());
    said
}

/// A question as the terminal asks it: "Run task Photos to nas? y or n".
pub fn task_question(question: &str) -> String {
    format!("{question} y or n")
}

/// The exit code of a run: 0 finished whole or nothing to do; 3 finished
/// with items failed or skipped; 1 refused, stopped or cancelled.
pub fn task_run_code(run: &TaskRun) -> i32 {
    match run.outcome {
        RunOutcome::Finished if run.failed > 0 || run.skipped > 0 => EXIT_PARTLY,
        RunOutcome::Finished | RunOutcome::NothingToDo => EXIT_DONE,
        _ => EXIT_COULD_NOT_RUN,
    }
}

/// Says a run: a finished one as "Task Photos to nas finished: 12 done",
/// what was skipped and what failed after; any other by the engine's own
/// line. Then whatever could not be noted.
fn say_task_run(run: &TaskRun, title: &str, out: &mut dyn Write) -> Result<i32, CliError> {
    if run.outcome == RunOutcome::Finished {
        line(out, &app_words::finished(title, run.done, run.failed))?;
        if let Some(report) = &run.report {
            let skipped: Vec<String> = report
                .skipped
                .iter()
                .map(|(place, why)| format!("Skipped: {}, {why}", place.title()))
                .collect();
            lines(out, &skipped)?;
            lines(out, &failure_lines(report))?;
        }
    } else {
        line(out, &run.said)?;
    }
    for warning in &run.warnings {
        line(out, &format!("Warning: {warning}"))?;
    }
    Ok(task_run_code(run))
}

/// A planning error as said: a refusal by its own line, anything else
/// after the task's title.
fn plan_error_line(task: &CheckedTask, error: &OpsError) -> String {
    match error {
        OpsError::Refused(said) => said.clone(),
        other => format!("Task {}: {other}", task.title()),
    }
}

/// What a task's inputs hold besides the engine and the job.
struct InputParts<'a> {
    control: &'a JobControl,
    clock: &'a dyn diroxide_core::Clock,
    around: &'a Surroundings,
    preset: Option<&'a Recipe>,
    filter: Option<&'a GroupedTaskFilter>,
}

impl<'a> InputParts<'a> {
    /// The inputs over this engine, for this job.
    fn inputs(&self, engine: &'a Engine, job: JobId) -> TaskInputs<'a> {
        TaskInputs {
            engine,
            job,
            control: self.control,
            clock: self.clock,
            around: self.around,
            preset: self.preset,
            lookup: None,
            filter: self.filter.map(|f| f as &dyn TaskFilter),
        }
    }
}

/// `diro task run NAME`. See the module documentation.
fn run_saved_task_named(
    name: &str,
    args: &TaskArgs,
    out: &mut dyn Write,
    session: &Session<'_>,
    host: &TaskHost,
    control: &JobControl,
) -> Result<i32, CliError> {
    let paths = &host.paths;
    let around = surroundings(paths);
    let task = match find_task_file(paths, name).and_then(|file| checked_task(&file, &around)) {
        Ok(task) => task,
        Err(said) => {
            lines(out, &said)?;
            return Ok(EXIT_COULD_NOT_RUN);
        }
    };
    let title = task.title();
    let refuse = |out: &mut dyn Write, said: String| -> Result<i32, CliError> {
        line(out, &said)?;
        Ok(EXIT_COULD_NOT_RUN)
    };
    let preset = match task_preset(paths, &task) {
        Ok(preset) => preset,
        Err(why) => return refuse(out, why),
    };
    let filter = match task_filter(paths, &task, session.clock) {
        Ok(filter) => filter,
        Err(why) => return refuse(out, why),
    };
    let record = match TaskRecord::new(&paths.hot_dir(), &task.name) {
        Ok(record) => record,
        Err(error) => return refuse(out, error.to_string()),
    };
    let keep = usize::try_from(diroxide_config::load_settings(paths).value.tasks.keep_runs)
        .unwrap_or(RUNS_KEPT)
        .max(1);
    let parts = InputParts {
        control,
        clock: session.clock,
        around: &around,
        preset: preset.as_ref(),
        filter: filter.as_ref(),
    };

    if args.dry_run {
        // No journal, no id, no ledger line: nothing changes.
        let engine = session.engine();
        let inputs = parts.inputs(&engine, JobId::new(1));
        let plan =
            match task_places(&task, None).and_then(|places| plan_task(&task, &places, &inputs)) {
                Ok(plan) => plan,
                Err(error) => return refuse(out, plan_error_line(&task, &error)),
            };
        lines(out, &task_listing(&plan))?;
        line(out, NOTHING_CHANGED)?;
        return Ok(EXIT_DONE);
    }

    // A real run: its journal id is claimed before planning (ruling R41).
    let journal = Journal::new(paths.state_dir.clone());
    let job = match journal.claim_next_id(JobId::new(0)) {
        Ok(job) => job,
        Err(error) => return refuse(out, format!("Not run: no journal id: {error}")),
    };
    let engine = session.engine().with_journal(journal);
    let relay = Relay::new();
    let mut unanswered = Unanswered::default();
    let unattended = task_run_unattended(
        args.unattended,
        host.stdin_terminal,
        session.asker.present(),
    );

    if unattended {
        let run = session.drive(&relay, &mut unanswered, || {
            run_saved_task(
                &task,
                None,
                true,
                &parts.inputs(&engine, job),
                relay.as_ref(),
                &record,
                keep,
            )
        });
        unanswered.write(out)?;
        return say_task_run(&run, &title, out);
    }

    let inputs = parts.inputs(&engine, job);
    let plan = match task_places(&task, None).and_then(|places| plan_task(&task, &places, &inputs))
    {
        Ok(plan) => plan,
        Err(error) => return refuse(out, plan_error_line(&task, &error)),
    };
    lines(out, &task_listing(&plan))?;
    if plan.removals_for_good + plan.replaces_for_good > 0 {
        // As diro sync: nothing is removed or replaced for good from a
        // shell.
        lines(
            out,
            &[
                crate::cmd::sync::NO_TRASH_THERE.to_owned(),
                NOTHING_CHANGED.to_owned(),
            ],
        )?;
        return Ok(EXIT_COULD_NOT_RUN);
    }
    let approve = match record.question(&plan) {
        Some(question) => {
            if args.yes {
                lines(
                    out,
                    &[
                        YES_NEVER_APPROVES.to_owned(),
                        HOW_TO_APPROVE.to_owned(),
                        NOTHING_CHANGED.to_owned(),
                    ],
                )?;
                return Ok(EXIT_COULD_NOT_RUN);
            }
            if !session.confirm(&task_question(&question), out)? {
                line(out, NOTHING_CHANGED)?;
                return Ok(EXIT_COULD_NOT_RUN);
            }
            true
        }
        None => {
            let ask = plan.changes > 0 && !args.yes;
            if ask && !session.confirm(&task_question(&app_words::run_question(&title)), out)? {
                line(out, NOTHING_CHANGED)?;
                return Ok(EXIT_COULD_NOT_RUN);
            }
            false
        }
    };
    if approve && let Err(error) = record.approve(&plan, session.clock.now()) {
        return refuse(out, error.to_string());
    }
    let run = session.drive(&relay, &mut unanswered, || {
        run_task(
            &plan,
            false,
            &parts.inputs(&engine, job),
            relay.as_ref(),
            &record,
            keep,
        )
    });
    unanswered.write(out)?;
    say_task_run(&run, &title, out)
}

// ---------------------------------------------------------------------
// The report file.

/// What a run prints, kept for the report file as it goes out.
struct KeptLines<'o> {
    out: &'o mut dyn Write,
    kept: Vec<u8>,
}

impl Write for KeptLines<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.out.write_all(buf)?;
        self.kept.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.out.flush()
    }
}

/// Runs `body` with its lines kept, then writes them into the report
/// file, made new before anything is planned: a file that is there is
/// refused, never written over.
fn with_task_report(
    args: &TaskArgs,
    out: &mut dyn Write,
    session: &Session<'_>,
    body: impl FnOnce(&mut dyn Write) -> Result<i32, CliError>,
) -> Result<i32, CliError> {
    let Some(file) = &args.report else {
        return body(out);
    };
    let place = session.resolve("write the report", file)?;
    let Some(path) = place.local_path().map(std::path::PathBuf::from) else {
        line(out, "Not run: the report file is not on this computer")?;
        return Ok(EXIT_COULD_NOT_RUN);
    };
    let mut report = match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
    {
        Ok(report) => report,
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            lines(out, &[REPORT_EXISTS.to_owned(), path.display().to_string()])?;
            return Ok(EXIT_COULD_NOT_RUN);
        }
        Err(error) => {
            line(out, &format!("Not run: report file not made: {error}"))?;
            return Ok(EXIT_COULD_NOT_RUN);
        }
    };
    let mut said = KeptLines {
        out,
        kept: Vec::new(),
    };
    let result = body(&mut said);
    let KeptLines { out, kept } = said;
    if let Err(error) = report.write_all(&kept).and_then(|()| report.sync_all()) {
        line(out, &format!("Report not written: {error}"))?;
    }
    result
}

#[cfg(test)]
mod tests;
