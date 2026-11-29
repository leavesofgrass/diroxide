//! Planning a saved task (lane TK, commit 18): one plan in its own kind,
//! touching nothing.
//!
//! - **Synchronize:** the two places compared by size and time, then the
//!   plan in the task's mode ([`crate::sync`]).
//! - **Rename:** the task's preset and recipe over the files of its place
//!   that pass its filter ([`crate::rename_rules`]). Folders are never
//!   renamed by a task.
//! - **Trash:** the files of its place that pass its filter, every one
//!   listed. Folders are never trashed by a task.
//!
//! The plan keeps its own kind ([`TaskBody`]), so a mirror's dry run and
//! Save as script see the synchronize plan itself, and its lines, problems
//! first. A dry run is those lines and then "Nothing was changed.".

use diroxide_core::filter::{Filter, NoLookup};
use diroxide_core::format::count;
use diroxide_core::{
    Clock, Entry, EntryKind, JobId, JobKind, JobOrigin, JobRequest, Place, PlaceKind, Side,
    UtcOffset,
};
use diroxide_vfs::VfsError;

use super::check::{CheckedTask, Places, TaskAction, TaskPlaces};
use super::words;
use crate::engine::{Engine, JobControl, Quiet};
use crate::error::OpsError;
use crate::hot::refuse::{Surroundings, refused};
use crate::plan::Plan;
use crate::rename_rules::{
    FieldLookup, Pass, Recipe, RenamePlan, RenameSource, plan_rename, read_context,
};
use crate::sync::{
    CompareCriteria, CompareProgress, SyncAction, SyncPlan, compare_dirs, plan_sync,
};

/// Whether an entry passes a rename or trash task's filter. The app gives
/// its own, which knows the owner's groups and labels; without one, the
/// task's filter text is read by the core's filter language alone, and an
/// entry it cannot decide on does not pass.
pub trait TaskFilter: Send + Sync {
    /// Whether the entry passes.
    fn passes(&self, entry: &Entry) -> bool;

    /// Whether this filter reads the owner's labels for the entries it
    /// is given. A task's entries come from the provider and carry no
    /// labels, so a filter that tests a label is refused unless the
    /// caller's filter says yes here. The default says no.
    fn knows_labels(&self) -> bool {
        false
    }

    /// The filter as this caller read it (with the owner's own groups),
    /// so the label check reads the same filter the entries are tested
    /// by. The default gives none, and the task's text is read plainly.
    fn parsed(&self) -> Option<&Filter> {
        None
    }
}

/// Whether a filter tests a label anywhere: `label NAME` or `labeled`.
fn names_a_label(expr: &diroxide_core::filter::Expr) -> bool {
    use diroxide_core::filter::{Expr, Field, Flag, Test};
    match expr {
        Expr::Test { test, .. } => {
            test.field() == Some(Field::Label) || matches!(test, Test::Flag(Flag::Labeled))
        }
        Expr::Not(inner) => names_a_label(inner),
        Expr::And(parts) | Expr::Or(parts) => parts.iter().any(names_a_label),
        // A shape this check does not know is taken to name one.
        _ => true,
    }
}

/// The refusal for a rename or trash task whose filter tests a label
/// that the caller's filter cannot see: a task's entries carry no
/// labels, so `not label keep` would take every file. A text no reader
/// can parse is left to the listing's own refusal when no caller filter
/// is given, and taken to name a label when one is.
fn label_refusal(task: &CheckedTask, inputs: &TaskInputs<'_>) -> Option<OpsError> {
    let text = task.filter.as_ref()?;
    if !matches!(task.action, TaskAction::Rename { .. } | TaskAction::Trash) {
        return None;
    }
    let caller = inputs.filter;
    if caller.is_some_and(|filter| filter.knows_labels()) {
        return None;
    }
    let names = match caller.and_then(|filter| filter.parsed()) {
        Some(filter) => names_a_label(filter.expr()),
        None => match Filter::parse(text) {
            Ok(filter) => names_a_label(filter.expr()),
            Err(_) => caller.is_some(),
        },
    };
    names.then(|| OpsError::Refused(words::FILTER_NAMES_A_LABEL.to_owned()))
}

/// What planning and running a task read besides the task: the engine,
/// the job's number, its control, the clock, and what the caller resolved.
pub struct TaskInputs<'a> {
    /// The engine, with its providers, trash, journal and hooks.
    pub engine: &'a Engine,
    /// The job's number.
    pub job: JobId,
    /// Cancel and pause.
    pub control: &'a JobControl,
    /// The clock: the ledger's time, and the filter's dates.
    pub clock: &'a dyn Clock,
    /// The computer's folders, for the refused folders.
    pub around: &'a Surroundings,
    /// A rename task's preset's recipe, found by the caller by its name.
    pub preset: Option<&'a Recipe>,
    /// The `{meta:FIELD}` values for a rename.
    pub lookup: Option<&'a dyn FieldLookup>,
    /// The app's reading of the task's filter, when it has one.
    pub filter: Option<&'a dyn TaskFilter>,
}

impl std::fmt::Debug for TaskInputs<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskInputs")
            .field("job", &self.job)
            .field("preset", &self.preset.is_some())
            .finish_non_exhaustive()
    }
}

impl TaskInputs<'_> {
    /// The offset dates are written at.
    pub fn offset(&self) -> UtcOffset {
        self.clock.offset()
    }
}

/// A task's plan in its own kind.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum TaskBody {
    /// A synchronize plan, as the compare made it.
    Synchronize(Box<SyncPlan>),
    /// A rename plan, the preview's own.
    Rename(Box<RenamePlan>),
    /// The engine's plan of a trash.
    Trash(Box<Plan>),
}

/// A task's plan, before anything runs. See the module documentation.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct TaskPlan {
    /// The task, as checked.
    pub task: CheckedTask,
    /// The places it planned over.
    pub places: Places,
    /// The job the run hands to the engine, its origin the task.
    pub request: JobRequest,
    /// The plan in its own kind.
    pub body: TaskBody,
    /// The plan as plain lines, problems first: a dry run says these and
    /// then "Nothing was changed.".
    pub lines: Vec<String>,
    /// The approval key of the task as planned, its preset resolved.
    pub key: String,
    /// The removals a mirror's plan makes, each as its names from the
    /// root joined by `/`: what an approval of a mirror lists (ruling
    /// R11). Empty for every other kind.
    pub removals: Vec<String>,
    /// The entries on the side a mirror copies from: none, with entries on
    /// the other side, is refused unattended (ruling R11).
    pub source_entries: u64,
    /// How many changes the plan makes.
    pub changes: u64,
    /// Changes that cannot go to the trash: removals for good.
    pub removals_for_good: u64,
    /// Replacements where the place has no trash.
    pub replaces_for_good: u64,
    /// Rows that need the owner's answer before a run: a synchronize's
    /// problems, a rename's problems and rows that need care.
    pub questions: u64,
}

impl TaskPlan {
    /// The dry run's heading, meaning first: "Task Photos to nas: dry run,
    /// 12 changes".
    pub fn dry_run_heading(&self) -> String {
        format!(
            "Task {}: dry run, {}",
            self.task.title(),
            count(self.changes, "change", "changes")
        )
    }

    /// The dry run: the heading, the plan's lines, then "Nothing was
    /// changed.".
    pub fn dry_run_lines(&self) -> Vec<String> {
        let mut lines = vec![self.dry_run_heading()];
        lines.extend(self.lines.iter().cloned());
        lines.push(words::NOTHING_CHANGED.to_owned());
        lines
    }

    /// The mirror's source side, when the task is a mirror.
    pub fn mirror_source(&self) -> Option<Side> {
        match &self.task.action {
            TaskAction::Synchronize { mode } if mode.removes() => Some(match mode {
                crate::sync::SyncMode::MirrorThere => Side::Left,
                _ => Side::Right,
            }),
            _ => None,
        }
    }
}

/// The places a task runs over: the written ones, or the panels the
/// caller gives. A task that uses the panels, run with none, is refused
/// in words.
pub fn task_places(task: &CheckedTask, panels: Option<&Places>) -> Result<Places, OpsError> {
    match (&task.places, panels) {
        (TaskPlaces::Written(places), _) => Ok((**places).clone()),
        (TaskPlaces::Panels, Some(places)) => Ok(places.clone()),
        (TaskPlaces::Panels, None) => Err(OpsError::Refused(words::USES_PANELS.to_owned())),
    }
}

/// The core filter language's reading of a filter, with no groups or
/// labels known.
struct PlainFilter(diroxide_core::filter::Evaluator);

impl TaskFilter for PlainFilter {
    fn passes(&self, entry: &Entry) -> bool {
        self.0.test(entry, &NoLookup).is_yes()
    }
}

/// The files of a place that pass the task's filter, in name order.
fn matching_files(
    task: &CheckedTask,
    here: &Place,
    inputs: &TaskInputs<'_>,
) -> Result<Vec<(Place, Entry)>, OpsError> {
    let plain;
    let filter: Option<&dyn TaskFilter> = match (inputs.filter, &task.filter) {
        (Some(filter), _) => Some(filter),
        (None, Some(text)) => {
            let parsed = Filter::parse(text).map_err(|error| {
                OpsError::Refused(format!("Task {}: filter needs care: {error}.", task.name))
            })?;
            plain = PlainFilter(parsed.evaluator(inputs.clock));
            Some(&plain)
        }
        (None, None) => None,
    };
    let provider = inputs.engine.registry().resolve(here)?;
    let ctx = inputs.engine.context(&inputs.control.cancel);
    let mut entries = provider.list(here, &ctx)?;
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    let mut out = Vec::new();
    for entry in entries {
        if entry.kind == EntryKind::Folder {
            continue;
        }
        if filter.is_some_and(|filter| !filter.passes(&entry)) {
            continue;
        }
        let place = here.join(&entry.name).map_err(VfsError::from)?;
        out.push((place, entry));
    }
    Ok(out)
}

/// A panel's place checked as a written one is: never a refused folder.
fn check_place(
    task: &CheckedTask,
    key: &str,
    place: &Place,
    around: &Surroundings,
) -> Result<(), OpsError> {
    if place.kind() == PlaceKind::Local
        && let Some(words) = refused(key, place, around)
    {
        return Err(OpsError::Refused(format!("Task {}: {words}.", task.name)));
    }
    Ok(())
}

/// Plans a task over its places ([`task_places`]), touching nothing.
///
/// Refused in words when a place is a refused folder, when a rename's
/// preset is named and not given, and when a place cannot be read; the
/// compare's own refusals pass through.
pub fn plan_task(
    task: &CheckedTask,
    places: &Places,
    inputs: &TaskInputs<'_>,
) -> Result<TaskPlan, OpsError> {
    check_place(task, "here", &places.here, inputs.around)?;
    if let Some(there) = &places.there {
        check_place(task, "there", there, inputs.around)?;
    }
    // Before anything is listed: a label the entries cannot carry.
    if let Some(refused) = label_refusal(task, inputs) {
        return Err(refused);
    }
    let origin = JobOrigin::Task(task.name.clone());
    let key = task.approval_key(inputs.preset);
    let mut plan = TaskPlan {
        task: task.clone(),
        places: places.clone(),
        request: JobRequest::new(inputs.job, JobKind::Trash, Vec::new())
            .from_origin(origin.clone()),
        body: TaskBody::Trash(Box::new(Plan::new(
            inputs.job,
            JobKind::Trash,
            Vec::new(),
            Default::default(),
        ))),
        lines: Vec::new(),
        key,
        removals: Vec::new(),
        source_entries: 0,
        changes: 0,
        removals_for_good: 0,
        replaces_for_good: 0,
        questions: 0,
    };
    match &task.action {
        TaskAction::Synchronize { mode } => {
            let Some(there) = &places.there else {
                return Err(OpsError::Refused(format!(
                    "Task {}: there is missing; a synchronize needs two.",
                    task.name
                )));
            };
            let quiet = |_: &CompareProgress| {};
            let compared = compare_dirs(
                inputs.engine.registry(),
                &places.here,
                there,
                &CompareCriteria::default(),
                inputs.control,
                &quiet,
            )?;
            let sync = plan_sync(&compared, *mode);
            let counts = sync.counts();
            plan.changes = counts.acting();
            plan.removals_for_good = counts.removed_for_good;
            plan.replaces_for_good = counts.for_good - counts.removed_for_good;
            plan.questions = counts.problems;
            if mode.removes() {
                for index in 0..sync.rows.len() {
                    if matches!(sync.rows[index].action, SyncAction::RemoveFrom(_))
                        && sync.acts(index)
                    {
                        plan.removals.push(sync.rows[index].row.names.join("/"));
                    }
                }
                let source = match mode {
                    crate::sync::SyncMode::MirrorThere => Side::Left,
                    _ => Side::Right,
                };
                plan.source_entries = sync
                    .rows
                    .iter()
                    .filter(|row| row.row.entry(source).is_some())
                    .count() as u64;
            }
            plan.lines = sync.lines(false);
            plan.request = JobRequest::new(
                inputs.job,
                JobKind::Synchronize,
                vec![places.here.clone(), there.clone()],
            )
            .from_origin(origin);
            plan.body = TaskBody::Synchronize(Box::new(sync));
        }
        TaskAction::Rename { preset, recipe } => {
            let mut whole = Recipe::default();
            if let Some(name) = preset {
                let Some(found) = inputs.preset else {
                    return Err(OpsError::Refused(format!(
                        "Task {}: preset {name} was not found.",
                        task.name
                    )));
                };
                whole.passes.extend(found.passes.iter().cloned());
                whole.compound_extensions = found.compound_extensions;
            }
            if let Some(own) = recipe {
                whole.passes.extend(own.passes.iter().cloned());
                if preset.is_none() {
                    whole.compound_extensions = own.compound_extensions;
                }
            }
            if whole.passes.is_empty() {
                whole.passes.push(Pass::default());
            }
            // A `{meta:FIELD}` needs the file's details: never a name from
            // a value that is not there, refused before anything is listed.
            if inputs.lookup.is_none() && !whole.meta_field_keys().is_empty() {
                return Err(OpsError::Refused(words::RENAME_NEEDS_DETAILS.to_owned()));
            }
            let sources: Vec<RenameSource> = matching_files(task, &places.here, inputs)?
                .into_iter()
                .map(|(place, entry)| RenameSource::new(place, entry))
                .collect();
            let mut context =
                read_context(inputs.engine, &sources, inputs.control).with_offset(inputs.offset());
            if let Some(lookup) = inputs.lookup {
                context = context.with_lookup(lookup);
            }
            let rename = plan_rename(&sources, &whole, &context).map_err(|error| {
                OpsError::Refused(format!("Task {}: {}", task.name, error.line()))
            })?;
            plan.changes = rename.renaming() as u64;
            plan.questions = (rename.problems() + rename.needs_care()) as u64;
            plan.lines = std::iter::once(rename.count_line())
                .chain(
                    rename
                        .problems_first()
                        .into_iter()
                        .filter(|row| row.state.is_problem() || row.state.renames())
                        .map(|row| row.line()),
                )
                .collect();
            let pairs = rename.pairs();
            let mut request = JobRequest::new(
                inputs.job,
                JobKind::Rename,
                pairs.iter().map(|(place, _)| place.clone()).collect(),
            )
            .renaming(pairs)
            .from_origin(origin);
            request.conflicts = diroxide_core::ConflictPolicy::Skip;
            plan.request = request;
            plan.body = TaskBody::Rename(Box::new(rename));
        }
        TaskAction::Trash => {
            let files = matching_files(task, &places.here, inputs)?;
            let provider = inputs.engine.registry().resolve(&places.here)?;
            let trash = provider.capabilities(&places.here).trash;
            let request = JobRequest::new(
                inputs.job,
                JobKind::Trash,
                files.iter().map(|(place, _)| place.clone()).collect(),
            )
            .from_origin(origin);
            plan.changes = files.len() as u64;
            if !trash {
                plan.removals_for_good = plan.changes;
            }
            if files.is_empty() {
                plan.lines = vec![format!(
                    "Trash in {}: nothing matches",
                    place_name(&places.here)
                )];
                plan.request = request;
            } else {
                let engine_plan = inputs.engine.plan_with(&request, inputs.control, &Quiet)?;
                plan.lines = std::iter::once(format!(
                    "Trash {} in {}",
                    count(plan.changes, "file", "files"),
                    place_name(&places.here)
                ))
                .chain(engine_plan.listing())
                .collect();
                plan.request = request;
                plan.body = TaskBody::Trash(Box::new(engine_plan));
            }
        }
    }
    Ok(plan)
}

/// A place's own name, or the place whole for a root.
fn place_name(place: &Place) -> String {
    match place.name() {
        Some(name) => diroxide_core::names::display_name(name).into_owned(),
        None => place.to_string(),
    }
}
