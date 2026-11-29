//! The runtime half of saved tasks and Save as script (alpha 6, lane KA):
//! a task's plan and run as a job on a worker, the task file written,
//! the run ledger and the script saved, answered as
//! [`crate::tasks_ui::TasksNote`].
//!
//! A run follows the synchronize's pattern (ruling R25): its control is
//! registered, its sink forwards progress and questions to the app, and
//! its report reaches the app as `AppEvent::JobFinished` when the job ran;
//! a refusal, a stop or nothing to do comes back as a note carrying the
//! run's words. Every run's end tells the `after_task` hooks through
//! [`Runtime::task_ran`]. Nothing here registers a schedule or runs a
//! script: a script is written with `create_new` and never started.

use std::io::Write as _;
use std::path::Path;
use std::sync::Arc;

use diroxide_vfs::{OpContext, VfsError, WriteMode};

use diroxide_config::{Paths, TaskConfig};
use diroxide_core::filter::{Expr, Field, Filter, FilterOptions, Flag, Lookup, Test, Unknown};
use diroxide_core::{Clock, Entry, Place, PlaceKind};
use diroxide_filetype::TypeRegistry;
use diroxide_ops::Engine;
use diroxide_ops::hot::Surroundings;
use diroxide_ops::rename_rules::{Presets, Recipe};
use diroxide_ops::script_out::{ScriptHeader, ScriptSource, write_script_as};
use diroxide_ops::tasks::{
    CheckedTask, Places, RunLedger, RunOutcome, TaskFilter, TaskInputs, TaskPlaces, TaskRecord,
    TaskRun, plan_task, run_task, schedule_lines, task_places,
};

use super::{Runtime, forward_sink, lock};
use crate::app::AppEvent;
use crate::rename_batch::PRESETS_FILE;
use crate::tasks_ui::words::{self, refusal_line, title_of};
use crate::tasks_ui::{HeldPlan, ScriptFrom, TaskListRow, TasksAsk, TasksNote};

/// How many refusals the start says before "N more in Tasks".
const START_REFUSALS: usize = 3;

/// A note for the app.
fn note(note: TasksNote) -> AppEvent {
    AppEvent::Tasks(Box::new(note))
}

/// The task named `name`, as written, with its file.
fn find_task(paths: &Paths, name: &str) -> Result<(TaskConfig, String), String> {
    diroxide_config::task_files::load_tasks(paths)
        .value
        .into_iter()
        .find(|file| file.task.name == name)
        .map(|file| (file.task, file.file))
        .ok_or_else(|| format!("Task {} is not saved any more", title_of(name)))
}

/// The task checked, every problem said, the first first.
fn checked(task: &TaskConfig, file: &str, around: &Surroundings) -> Result<CheckedTask, String> {
    CheckedTask::from_serialized(task, file, around).map_err(|problems| {
        problems
            .iter()
            .map(|problem| problem.line())
            .collect::<Vec<_>>()
            .join(" ")
    })
}

/// A rename task's preset, by its name in the presets file.
fn preset_of(paths: &Paths, name: &str) -> Result<Option<Recipe>, String> {
    let text = match std::fs::read_to_string(paths.config_dir.join(PRESETS_FILE)) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Rename presets not read: {error}")),
    };
    let presets = Presets::from_toml(&text).map_err(|error| error.to_string())?;
    Ok(presets.get(name).map(|preset| preset.recipe.clone()))
}

/// The app's reading of a task's filter: the filter language with the
/// type registry's groups, so `group images` is the owner's own group.
struct AppTaskFilter {
    evaluator: diroxide_core::filter::Evaluator,
    types: Arc<TypeRegistry>,
}

/// The groups of a file for the filter language, from the type registry.
struct GroupLookup<'a> {
    types: &'a TypeRegistry,
}

impl Lookup for GroupLookup<'_> {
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

impl TaskFilter for AppTaskFilter {
    fn passes(&self, entry: &Entry) -> bool {
        let lookup = GroupLookup { types: &self.types };
        self.evaluator.matches(entry, &lookup)
    }
}

impl AppTaskFilter {
    /// The filter text read with the registry's groups, or why it cannot
    /// be: "Task tidy: filter needs care: ...".
    fn new(
        name: &str,
        text: &str,
        types: Arc<TypeRegistry>,
        clock: &dyn Clock,
    ) -> Result<Self, String> {
        let groups = types.group_names();
        let filter = Filter::parse_with_groups(text, &FilterOptions::default(), &groups)
            .map_err(|error| format!("Task {name}: filter needs care: {error}."))?;
        // The entries a task lists carry no labels, so a label term would
        // read as "no label" and `not label keep` would take every file:
        // never planned as if the term were not there.
        if names_a_label(filter.expr()) {
            return Err(words::FILTER_NAMES_A_LABEL.to_owned());
        }
        Ok(Self {
            evaluator: filter.evaluator(clock),
            types,
        })
    }
}

/// Whether a filter tests a label anywhere: `label NAME` or `labeled`.
fn names_a_label(expr: &Expr) -> bool {
    match expr {
        Expr::Test { test, .. } => {
            test.field() == Some(Field::Label) || matches!(test, Test::Flag(Flag::Labeled))
        }
        Expr::Not(inner) => names_a_label(inner),
        Expr::And(parts) | Expr::Or(parts) => parts.iter().any(names_a_label),
        // A shape this lane does not know is taken to name one.
        _ => true,
    }
}

/// The task's record under the state folder's `hot`.
fn record_of(paths: &Paths, name: &str) -> Result<TaskRecord, String> {
    TaskRecord::new(&paths.hot_dir(), name).map_err(|error| error.to_string())
}

/// A file's modified time in seconds; 0 when it cannot be read.
fn modified(file: &Path) -> i64 {
    std::fs::metadata(file)
        .and_then(|meta| meta.modified())
        .ok()
        .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |at| i64::try_from(at.as_secs()).unwrap_or(i64::MAX))
}

/// Marks a ledger's unsaid refusal as said; a mark that cannot be written
/// is a warning, and the refusal is said again next time (ruling R23).
fn mark(ledger: &RunLedger, warnings: &mut Vec<String>) -> Option<String> {
    let line = ledger.unsaid_not_run().ok().flatten()?;
    if let Err(error) = ledger.mark_said(&line) {
        warnings.push(error.to_string());
    }
    Some(line.said)
}

/// The Tasks list's rows, every unsaid refusal marked as said.
fn list(paths: &Paths) -> TasksNote {
    let loaded = diroxide_config::task_files::load_tasks(paths);
    let problems = loaded.problems.iter().map(ToString::to_string).collect();
    let mut warnings = Vec::new();
    let rows = loaded
        .value
        .into_iter()
        .map(|file| {
            let name = file.task.name.clone();
            let path = diroxide_config::task_files::task_path(paths, &name);
            let watched_on = file.task.is_watched_folder().then(|| {
                crate::watched::store_of(paths, &name)
                    .map(|store| store.state().on)
                    .unwrap_or(false)
            });
            let refused = record_of(paths, &name).ok().and_then(|record| {
                let ledger = record.ledger();
                mark(&ledger, &mut warnings);
                ledger
                    .latest()
                    .ok()
                    .flatten()
                    .filter(|line| {
                        matches!(line.outcome, RunOutcome::Refused | RunOutcome::Stopped)
                    })
                    .map(|line| line.said)
            });
            TaskListRow {
                name,
                modified: modified(&path),
                file: path,
                task: file.task,
                watched_on,
                refused,
            }
        })
        .collect();
    TasksNote::Listed {
        rows,
        problems,
        folder: paths.config_dir.join(Paths::TASKS),
        warnings,
    }
}

/// The unattended refusals not yet said, at most three lines, each
/// marked as said.
fn start_refusals(paths: &Paths) -> TasksNote {
    let mut warnings = Vec::new();
    let mut lines = Vec::new();
    for file in diroxide_config::task_files::load_tasks(paths).value {
        if file.task.is_watched_folder() {
            continue;
        }
        let name = &file.task.name;
        let Ok(record) = record_of(paths, name) else {
            continue;
        };
        if let Some(said) = mark(&record.ledger(), &mut warnings) {
            lines.push(refusal_line(&title_of(name), &said));
        }
    }
    let more = lines.len().saturating_sub(START_REFUSALS);
    lines.truncate(START_REFUSALS);
    TasksNote::Refusals {
        lines,
        more,
        warnings,
    }
}

/// Writes a script's bytes into `folder` as a new file (ruling R24),
/// through the folder's provider with `WriteMode::CreateNew`, so a file is
/// never written over: the lines said back, or every line of why not.
fn save_script(
    engine: &Engine,
    from: &ScriptFrom,
    form: diroxide_ops::script_out::ScriptForm,
    file_name: &str,
    folder: &Place,
    clock: &dyn Clock,
) -> Result<Vec<String>, Vec<String>> {
    if folder.kind() != PlaceKind::Local {
        return Err(vec![words::SCRIPT_NOT_HERE.to_owned()]);
    }
    let source = match from {
        ScriptFrom::Sync(plan) => ScriptSource::Sync(plan),
        ScriptFrom::Rename(plan) => ScriptSource::Rename(plan),
        ScriptFrom::Task(name) => ScriptSource::Task(name),
    };
    let header = ScriptHeader { file_name, clock };
    let script = write_script_as(&source, form, &header).map_err(|refusal| refusal.lines())?;
    let failed = |error: VfsError| match error {
        VfsError::AlreadyExists => vec![words::script_exists(file_name)],
        other => vec![words::SCRIPT_NOT_SAVED.to_owned(), other.to_string()],
    };
    let target = folder
        .join(file_name)
        .map_err(|error| failed(error.into()))?;
    let ctx = OpContext::new();
    let provider = engine.registry().resolve(&target).map_err(failed)?;
    if provider.stat(&target, &ctx).is_ok() {
        return Err(failed(VfsError::AlreadyExists));
    }
    let mut writer = provider
        .write(&target, WriteMode::CreateNew, &ctx)
        .map_err(failed)?;
    writer
        .write_all(script.bytes())
        .map_err(|error| failed(VfsError::from(error)))?;
    writer.commit(true).map_err(failed)?;
    Ok(vec![
        script.saved_line(file_name),
        format!(
            "In {}",
            diroxide_core::names::spell_out(&folder.to_string())
        ),
    ])
}

impl Runtime {
    /// Carries out one ask of lane KA.
    pub(super) fn tasks_request(&mut self, ask: TasksAsk) {
        if let TasksAsk::Ran(run) = &ask {
            self.task_ran(run);
            return;
        }
        let Some(paths) = self.paths.clone() else {
            if ask != TasksAsk::StartRefusals {
                self.queue.push_back(note(TasksNote::Saved {
                    name: String::new(),
                    result: Err(words::NO_FOLDER.to_owned()),
                }));
            }
            return;
        };
        match ask {
            TasksAsk::List => self.worker(move |shared| shared.send(note(list(&paths)))),
            TasksAsk::StartRefusals => {
                self.worker(move |shared| shared.send(note(start_refusals(&paths))));
            }
            TasksAsk::Plan {
                job,
                name,
                panels,
                purpose,
                clock,
                types,
            } => {
                let control = self.register(job);
                let engine = self.engine.clone();
                let jobs = Arc::clone(&self.jobs);
                self.worker(move |shared| {
                    let planned =
                        plan_one(&paths, &engine, job, &control, &name, panels, &clock, types);
                    lock(&jobs).remove(&job);
                    let (result, question) = match planned {
                        Ok((plan, question)) => (Ok(HeldPlan(Arc::new(plan))), question),
                        Err(line) => (Err(line), None),
                    };
                    shared.send(note(TasksNote::Planned {
                        job,
                        purpose,
                        result,
                        question,
                    }));
                });
            }
            TasksAsk::Run {
                plan,
                approve,
                clock,
                keep,
            } => {
                let job = plan.0.request.id;
                let control = self.register(job);
                let engine = self.engine.clone();
                let jobs = Arc::clone(&self.jobs);
                self.worker(move |shared| {
                    let plan = &plan.0;
                    let sink = forward_sink(job, shared, &engine, &control);
                    let around =
                        Surroundings::of_this_computer(&paths.config_dir, &paths.state_dir);
                    let preset = match &plan.task.action {
                        diroxide_ops::tasks::TaskAction::Rename {
                            preset: Some(name), ..
                        } => preset_of(&paths, name).ok().flatten(),
                        _ => None,
                    };
                    let inputs = TaskInputs {
                        engine: &engine,
                        job,
                        control: &control,
                        clock: clock.0.as_ref(),
                        around: &around,
                        preset: preset.as_ref(),
                        lookup: None,
                        filter: None,
                    };
                    let record = record_of(&paths, &plan.task.name).and_then(|record| {
                        if approve {
                            record
                                .approve(plan, clock.0.now())
                                .map_err(|error| error.to_string())?;
                        }
                        Ok(record)
                    });
                    let record = match record {
                        Ok(record) => record,
                        Err(line) => {
                            lock(&jobs).remove(&job);
                            shared.send(note(TasksNote::NotRun {
                                job,
                                kind: plan.request.kind,
                                line,
                            }));
                            return;
                        }
                    };
                    let mut run = run_task(plan, false, &inputs, &sink, &record, keep);
                    lock(&jobs).remove(&job);
                    let report = run.report.take();
                    let reported = report.is_some();
                    if let Some(report) = report {
                        shared.send(AppEvent::JobFinished(Box::new(report)));
                    }
                    shared.send(note(TasksNote::Ran {
                        run: Box::new(run),
                        reported,
                        job,
                        kind: plan.request.kind,
                    }));
                });
            }
            TasksAsk::Runs { name, clock, keep } => {
                self.worker(move |shared| {
                    let result = record_of(&paths, &name).and_then(|record| {
                        record
                            .ledger()
                            .newest(keep)
                            .map(|runs| runs.iter().map(|run| run.text(clock.0.as_ref())).collect())
                            .map_err(|error| error.to_string())
                    });
                    shared.send(note(TasksNote::Runs { name, result }));
                });
            }
            TasksAsk::Schedule { name } => {
                let program = std::env::current_exe()
                    .ok()
                    .map(|exe| exe.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "diro".to_owned());
                let result = schedule_lines(&name, &[program]).map_err(|error| error.to_string());
                self.queue
                    .push_back(note(TasksNote::Schedule { name, result }));
            }
            TasksAsk::Save(task) => self.worker(move |shared| {
                let result = diroxide_config::task_files::save_task(&paths, &task, None);
                shared.send(note(TasksNote::Saved {
                    name: task.name.clone(),
                    result,
                }));
            }),
            TasksAsk::SaveForm { task, was } => self.worker(move |shared| {
                let around = Surroundings::of_this_computer(&paths.config_dir, &paths.state_dir);
                let file = TaskConfig::file_name(&task.name);
                let checked = if task.kind.runs_per_file() {
                    let written = [(file.clone(), (*task).clone())];
                    let problems = diroxide_ops::hot::check_tasks(&written, &around).problems;
                    if problems.is_empty() {
                        Ok(())
                    } else {
                        Err(problems
                            .iter()
                            .map(|problem| problem.line())
                            .collect::<Vec<_>>()
                            .join(" "))
                    }
                } else {
                    checked(&task, &file, &around).map(|_| ())
                };
                let result = checked.and_then(|()| {
                    diroxide_config::task_files::save_task(&paths, &task, was.as_deref())
                });
                shared.send(note(TasksNote::Saved {
                    name: task.name.clone(),
                    result,
                }));
            }),
            TasksAsk::Script {
                from,
                form,
                file_name,
                folder,
                clock,
            } => {
                let engine = self.engine.clone();
                self.worker(move |shared| {
                    let result =
                        save_script(&engine, &from, form, &file_name, &folder, clock.0.as_ref());
                    shared.send(note(TasksNote::ScriptSaved(result)));
                });
            }
            TasksAsk::Ran(_) => {}
        }
    }

    /// A task's run ended: tells the plugins' `after_task` hooks, through
    /// the hook runner's slot (lane HK sends it).
    pub(super) fn task_ran(&self, run: &TaskRun) {
        self.hooks.task_ran(run);
    }
}

/// Plans one task by name over its places, touching nothing, with the
/// question `TaskRecord::question` gives for it.
#[allow(clippy::too_many_arguments, reason = "the plan's inputs, each once")]
fn plan_one(
    paths: &Paths,
    engine: &Engine,
    job: diroxide_core::JobId,
    control: &diroxide_ops::JobControl,
    name: &str,
    panels: (Place, Place),
    clock: &crate::request::SharedClock,
    types: crate::conversions::SharedTypes,
) -> Result<(diroxide_ops::tasks::TaskPlan, Option<String>), String> {
    let around = Surroundings::of_this_computer(&paths.config_dir, &paths.state_dir);
    let (task, file) = find_task(paths, name)?;
    let checked = checked(&task, &file, &around)?;
    let panels = Places {
        here: panels.0,
        there: Some(panels.1),
    };
    let places = match checked.places {
        TaskPlaces::Panels => task_places(&checked, Some(&panels)),
        _ => task_places(&checked, None),
    }
    .map_err(|error| error.to_string())?;
    let preset = match &task.preset {
        Some(preset) => preset_of(paths, preset)?,
        None => None,
    };
    // A `{meta:FIELD}` placeholder needs the file's details, which a task
    // does not read yet: refused before anything is planned, so no name
    // is ever made from a value that is not there.
    if let diroxide_ops::tasks::TaskAction::Rename { recipe, .. } = &checked.action {
        let reads_details = [preset.as_ref(), recipe.as_ref()]
            .into_iter()
            .flatten()
            .any(|recipe| !recipe.meta_field_keys().is_empty());
        if reads_details {
            return Err(words::RENAME_NEEDS_DETAILS.to_owned());
        }
    }
    let filter = match &checked.filter {
        Some(text) => Some(AppTaskFilter::new(
            &checked.name,
            text,
            types.0,
            clock.0.as_ref(),
        )?),
        None => None,
    };
    let inputs = TaskInputs {
        engine,
        job,
        control,
        clock: clock.0.as_ref(),
        around: &around,
        preset: preset.as_ref(),
        lookup: None,
        filter: filter.as_ref().map(|filter| filter as &dyn TaskFilter),
    };
    let planned = plan_task(&checked, &places, &inputs);
    // A cancel during the compare can leave a partial plan: never shown.
    if let Some(line) = cancelled(control) {
        return Err(line);
    }
    let plan = planned.map_err(|error| error.to_string())?;
    let question = record_of(paths, name)?.question(&plan);
    Ok((plan, question))
}

/// The line for a planning the owner cancelled, when it was: "Planning
/// cancelled; nothing was changed" (39 cells).
fn cancelled(control: &diroxide_ops::JobControl) -> Option<String> {
    control
        .cancel
        .is_cancelled()
        .then(|| words::PLANNING_CANCELLED.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancelled_planning_says_so_and_shows_no_plan() {
        let control = diroxide_ops::JobControl::new();
        assert_eq!(cancelled(&control), None);
        control.cancel.cancel();
        assert_eq!(
            cancelled(&control).as_deref(),
            Some("Planning cancelled; nothing was changed")
        );
        assert_eq!(words::PLANNING_CANCELLED.chars().count(), 39);
    }
}
