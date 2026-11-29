//! From a plan to the acts a shell script does (plan commits 25 and 26),
//! or the refusal in words.
//!
//! The rules that decide what a shell or PowerShell script may hold:
//!
//! - **Ruling R10.** A step that sends something to the trash is never
//!   written as a shell's own remove: such a plan is the `diro` form's
//!   only ("Diro form only: removals go to the trash"). A synchronize that
//!   replaces a file sends the old one to the trash first, so it is the
//!   `diro` form's only too. Only a delete for good writes a remove, and
//!   the script's first comment line then says "Deletes for good."
//! - **No overwrite.** A script never writes over a name: a copy, move or
//!   new folder whose name is taken when the script runs stops it there,
//!   in words.
//! - **What a script cannot do** is refused whole, never skipped: links,
//!   attributes, extended items, splits and joins, the trash's own
//!   restore and purge. The engine's steps are matched exhaustively in
//!   [`act_of`], so a step added to the engine is refused here until it
//!   is given an arm (lane XL's `Step::Deduplicate` goes there, refused
//!   for both shell forms: a script cannot compare the bytes and keep the
//!   safe order).

use diroxide_core::Side;
use diroxide_core::format::count;

use crate::plan::{Plan, Step};
use crate::rename_rules::{Note, RenamePlan};
use crate::sync::{SyncAction, SyncPlan};

use super::quote::{Need, Problems, Style, check_place, local_text};
use super::{ScriptForm, ScriptRefusal, ScriptSource};
use diroxide_core::Place;

/// One thing a shell script does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Act {
    /// Copy one entry: a folder is made (or merged into) at its target, a
    /// file or link copied as itself.
    Copy { from: Place, to: Place },
    /// Move or rename one entry. `case_only` when the names differ only
    /// by case, where the taken check would find the entry itself.
    Move {
        from: Place,
        to: Place,
        case_only: bool,
    },
    /// A rename through a temporary name.
    Hop { from: Place, via: Place, to: Place },
    /// Make one folder; one already there is used as it is.
    MakeFolder { place: Place },
    /// Delete one entry for good: a file or link, or an empty folder.
    Remove { place: Place },
    /// Remove a folder if it is empty.
    RemoveEmpty { place: Place },
}

impl Act {
    /// Every place the act names.
    pub(crate) fn places(&self) -> Vec<&Place> {
        match self {
            Act::Copy { from, to } | Act::Move { from, to, .. } => vec![from, to],
            Act::Hop { from, via, to } => vec![from, via, to],
            Act::MakeFolder { place } | Act::Remove { place } | Act::RemoveEmpty { place } => {
                vec![place]
            }
        }
    }

    /// Whether the act takes something away for good.
    pub(crate) fn deletes(&self) -> bool {
        matches!(self, Act::Remove { .. } | Act::RemoveEmpty { .. })
    }
}

/// What a shell script holds: its acts, each with its line in words, and
/// the plan's own line for the header.
#[derive(Clone, Debug)]
pub(crate) struct Body {
    /// The acts, in the plan's order, each with its line.
    pub(crate) acts: Vec<(Act, String)>,
    /// The plan in one line: the synchronize summary, the rename count
    /// line, the plan's note.
    pub(crate) from: String,
}

impl Body {
    /// Whether any act deletes for good: the first comment line says so.
    pub(crate) fn deletes_for_good(&self) -> bool {
        self.acts.iter().any(|(act, _)| act.deletes())
    }

    /// What the script does, with its counts: "3 steps: copy 2, make 1
    /// folder."
    pub(crate) fn what(&self) -> String {
        let mut tally = [0u64; 6];
        for (act, _) in &self.acts {
            let at = match act {
                Act::Copy { .. } => 0,
                Act::Move { .. } | Act::Hop { .. } => 1,
                Act::MakeFolder { .. } => 2,
                Act::Remove { .. } => 3,
                Act::RemoveEmpty { .. } => 4,
            };
            tally[at] += 1;
        }
        let mut parts = Vec::new();
        if tally[0] > 0 {
            parts.push(format!("copy {}", tally[0]));
        }
        if tally[1] > 0 {
            parts.push(format!("move or rename {}", tally[1]));
        }
        if tally[2] > 0 {
            parts.push(format!("make {}", count(tally[2], "folder", "folders")));
        }
        if tally[3] > 0 {
            parts.push(format!("delete {} for good", tally[3]));
        }
        if tally[4] > 0 {
            parts.push(format!(
                "remove {}",
                count(tally[4], "empty folder", "empty folders")
            ));
        }
        format!(
            "{}: {}.",
            count(self.acts.len() as u64, "step", "steps"),
            parts.join(", ")
        )
    }
}

/// The words a form's refusals start with.
pub(crate) fn prefix(form: ScriptForm) -> &'static str {
    match form {
        ScriptForm::Diro => "No diro form",
        ScriptForm::Posix => "No shell script",
        ScriptForm::PowerShell => "No PowerShell script",
    }
}

/// The refusal of a trash plan in every form (ruling R10): no `diro`
/// command trashes yet, and a script never deletes what was meant for the
/// trash.
pub(crate) fn no_trash_form() -> ScriptRefusal {
    ScriptRefusal::new(
        "No script: no diro command trashes yet".to_owned(),
        vec!["A trash plan is never saved as a delete.".to_owned()],
    )
}

fn diro_only(line: String) -> ScriptRefusal {
    ScriptRefusal::new(line, vec!["Choose A diro command line instead.".to_owned()])
}

/// The acts of a shell or PowerShell script for a source, checked, or the
/// refusal in words.
pub(crate) fn shell_body(
    source: &ScriptSource<'_>,
    form: ScriptForm,
) -> Result<Body, ScriptRefusal> {
    let (acts, from) = match source {
        ScriptSource::Task(_) => {
            return Err(ScriptRefusal::new(
                "Diro form only: a task runs in diro".to_owned(),
                vec!["Choose A diro command line.".to_owned()],
            ));
        }
        ScriptSource::Sync(plan) => (sync_acts(plan, form)?, plan.summary()),
        ScriptSource::Rename(plan) => (rename_acts(plan)?, plan.count_line()),
        ScriptSource::Plan(plan) => (plan_acts(plan, form)?, plan_line(plan)),
    };
    if acts.is_empty() {
        return Err(ScriptRefusal::new(
            "No script: the plan has no steps".to_owned(),
            Vec::new(),
        ));
    }
    let style = one_style(acts.iter().flat_map(|(act, _)| act.places()))?;
    let need = match (form, style) {
        (ScriptForm::Posix, Style::Posix) => Need::Shell,
        (ScriptForm::PowerShell, Style::Windows) => Need::PowerShell,
        (ScriptForm::Posix, Style::Windows) => {
            return Err(ScriptRefusal::new(
                "No shell script: these are Windows paths".to_owned(),
                vec!["Choose A PowerShell script.".to_owned()],
            ));
        }
        (ScriptForm::PowerShell, Style::Posix) => {
            return Err(ScriptRefusal::new(
                "No PowerShell script: not Windows paths".to_owned(),
                vec!["Choose A shell script, for sh and bash.".to_owned()],
            ));
        }
        (ScriptForm::Diro, _) => Need::Shell,
    };
    let mut problems = Problems::default();
    for (act, _) in &acts {
        for place in act.places() {
            check_place(place, need, &mut problems);
        }
    }
    if !problems.is_empty() {
        return Err(problems.refusal());
    }
    Ok(Body { acts, from })
}

/// The style every place shares, or the refusal for places off this
/// computer or of two styles.
pub(crate) fn one_style<'a>(
    places: impl IntoIterator<Item = &'a Place>,
) -> Result<Style, ScriptRefusal> {
    let mut style = None;
    for place in places {
        let (_, this) = local_text(place)?;
        match style {
            None => style = Some(this),
            Some(seen) if seen != this => {
                return Err(ScriptRefusal::new(
                    "No script: Windows and other paths mixed".to_owned(),
                    Vec::new(),
                ));
            }
            Some(_) => {}
        }
    }
    Ok(style.unwrap_or(Style::Posix))
}

/// The plan's own line for the header: its note, else its kind.
fn plan_line(plan: &Plan) -> String {
    plan.note.clone().unwrap_or_else(|| {
        format!(
            "A {} plan of {}.",
            plan.kind.verb(),
            count(plan.steps.len() as u64, "step", "steps")
        )
    })
}

fn sync_acts(plan: &SyncPlan, form: ScriptForm) -> Result<Vec<(Act, String)>, ScriptRefusal> {
    let steps = plan
        .steps()
        .map_err(|error| ScriptRefusal::new(error.to_string(), Vec::new()))?;
    if steps
        .iter()
        .any(|(_, step)| matches!(step, Step::Trash { .. }))
    {
        return Err(diro_only(
            "Diro form only: removals go to the trash".to_owned(),
        ));
    }
    let replaces = steps
        .iter()
        .filter(|(index, _)| {
            let row = &plan.rows[*index];
            match row.action {
                SyncAction::CopyTo(to) => replaces_in(row, to),
                _ => false,
            }
        })
        .count();
    if replaces > 0 {
        let what = count(replaces as u64, "file is", "files are");
        return Err(ScriptRefusal::new(
            format!("Diro form only: {what} replaced"),
            vec![
                "A script never writes over a file.".to_owned(),
                "Choose A diro command line instead.".to_owned(),
            ],
        ));
    }
    steps.iter().map(|(_, step)| act_of(step, form)).collect()
}

fn replaces_in(row: &crate::sync::SyncRow, to: Side) -> bool {
    row.row.entry(to).is_some() && !row.row.is_folder()
}

fn rename_acts(plan: &RenamePlan) -> Result<Vec<(Act, String)>, ScriptRefusal> {
    rename_ready(plan)?;
    let mut acts = Vec::new();
    for (place, new) in plan.pairs() {
        let Some(folder) = place.parent() else {
            continue;
        };
        let to = folder.join(&new).map_err(|_| {
            ScriptRefusal::new(
                "No script: 1 name is empty or a dot".to_owned(),
                vec![diroxide_core::names::spell_out(&new).into_owned()],
            )
        })?;
        let case_only = place
            .name()
            .is_some_and(|old| old != new && old.to_lowercase() == new.to_lowercase());
        let step = Step::Rename {
            from: place.clone(),
            to: to.clone(),
        };
        acts.push((
            Act::Move {
                from: place,
                to,
                case_only,
            },
            step.describe(),
        ));
    }
    Ok(acts)
}

/// Refuses a rename plan no script can carry: problems, nothing to
/// change, or names that swap or form a ring (the engine's temporary
/// names are chosen when it runs).
pub(crate) fn rename_ready(plan: &RenamePlan) -> Result<(), ScriptRefusal> {
    let problems = plan.problems();
    if problems > 0 {
        return Err(ScriptRefusal::new(
            format!(
                "No script: the rename has {}",
                count(problems as u64, "problem", "problems")
            ),
            plan.refusal_line().into_iter().collect(),
        ));
    }
    if plan.renaming() == 0 {
        return Err(ScriptRefusal::new(
            "No script: no name would change".to_owned(),
            Vec::new(),
        ));
    }
    if plan.rows().iter().any(|row| {
        row.state.renames() && matches!(row.note, Some(Note::Swap { .. } | Note::Cycle { .. }))
    }) {
        return Err(ScriptRefusal::new(
            "No script: names swap or form a ring".to_owned(),
            vec!["Rename them in diroxide instead.".to_owned()],
        ));
    }
    Ok(())
}

fn plan_acts(plan: &Plan, form: ScriptForm) -> Result<Vec<(Act, String)>, ScriptRefusal> {
    if plan
        .steps
        .iter()
        .any(|step| matches!(step, Step::Trash { .. }))
    {
        return Err(no_trash_form());
    }
    plan.steps.iter().map(|step| act_of(step, form)).collect()
}

/// One engine step as a script's act, or the refusal of a step no script
/// does. Exhaustive on purpose: a new step is refused here until it has
/// an arm.
pub(crate) fn act_of(step: &Step, form: ScriptForm) -> Result<(Act, String), ScriptRefusal> {
    let act = match step {
        Step::Copy { from, to } => Act::Copy {
            from: from.clone(),
            to: to.clone(),
        },
        Step::Move { from, to } => Act::Move {
            from: from.clone(),
            to: to.clone(),
            case_only: false,
        },
        Step::Rename { from, to } => Act::Move {
            from: from.clone(),
            to: to.clone(),
            case_only: match (from.name(), to.name()) {
                (Some(old), Some(new)) => old != new && old.to_lowercase() == new.to_lowercase(),
                _ => false,
            },
        },
        Step::RenameHop { from, via, to } => Act::Hop {
            from: from.clone(),
            via: via.clone(),
            to: to.clone(),
        },
        Step::MakeFolder { place } => Act::MakeFolder {
            place: place.clone(),
        },
        Step::Remove { place } => Act::Remove {
            place: place.clone(),
        },
        Step::RemoveEmptyFolder { place } => Act::RemoveEmpty {
            place: place.clone(),
        },
        Step::Trash { .. } => return Err(no_trash_form()),
        Step::Link { .. } | Step::Relink { .. } => return Err(cannot(form, "makes links")),
        Step::SetAttributes { .. } => return Err(cannot(form, "sets attributes")),
        Step::SetExtended { .. } => return Err(cannot(form, "edits metadata")),
        Step::SplitPart { .. } | Step::WriteChecksum { .. } => {
            return Err(cannot(form, "splits files"));
        }
        Step::JoinPart { .. } => return Err(cannot(form, "joins files")),
        Step::Restore { .. } | Step::RestoreItem { .. } => {
            return Err(cannot(form, "restores items"));
        }
        Step::Purge { .. } => return Err(cannot(form, "purges items")),
        // A deduplicate step compares bytes, links and only then removes,
        // in that order; a script cannot do that safely (ruling R20).
        Step::Deduplicate { .. } => return Err(cannot(form, "replaces copies")),
    };
    Ok((act, step.describe()))
}

/// "No PowerShell script: it makes links" and the next step.
fn cannot(form: ScriptForm, what: &str) -> ScriptRefusal {
    ScriptRefusal::new(
        format!("{}: it {what}", prefix(form)),
        vec!["Run the plan in diroxide instead.".to_owned()],
    )
}
