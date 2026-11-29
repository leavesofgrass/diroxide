//! The `diro` form (plan commit 24): the command lines that reproduce a
//! plan, `diro sync`, `diro rename` or `diro task run`, each with its
//! `--dry-run` line first as a comment.
//!
//! - **Quoted for the plan's own shell.** A plan of `/` paths is quoted
//!   for `sh` and `bash`; a plan of Windows paths for PowerShell, where
//!   `diro` is a native program, so a text with a double quote or ending
//!   in a backslash is refused (spike S6: 5.1 does not pass them whole).
//!   A drive's root, `D:\`, ends in a backslash and is refused with it.
//!   The Windows text starts with a byte order mark and has CRLF line
//!   ends, so it can be saved as a `.ps1` file that 5.1 reads right.
//! - **It asks before it changes anything.** No `--yes` is written:
//!   `diro sync` and `diro rename` each ask, starting on No.
//! - **A synchronize compares again** when it runs; the rows changed by
//!   hand are not kept, and the header says so. A plan with a removal or
//!   replace where there is no trash is refused, since `diro sync` never
//!   deletes for good.
//! - **A rename** is one `diro rename` a name, literal text with
//!   `--apply-to name`, so each gives exactly the name the plan showed;
//!   names that swap or form a ring are refused.
//! - **A copy, move, trash or delete plan** has no `diro` command yet: a
//!   copy or move plan is refused here with the shell forms named, and a
//!   trash plan in every form (ruling R10).

use diroxide_core::format::count;

use crate::plan::{Plan, Step};
use crate::rename_rules::RenamePlan;
use crate::sync::{CompareBy, SyncMode, SyncPlan, TOLERANCE};

use super::build::{no_trash_form, one_style, rename_ready};
use super::quote::{Need, Problems, Style, check_name, check_place};
use super::shell::Header;
use super::{ScriptRefusal, ScriptSource};

/// The `diro` form's text and its count of commands.
pub(crate) fn diro_script(
    source: &ScriptSource<'_>,
    header: &Header<'_>,
) -> Result<(String, usize), ScriptRefusal> {
    let (lines, commands, style) = match source {
        ScriptSource::Task(name) => task_lines(name)?,
        ScriptSource::Sync(plan) => sync_lines(plan)?,
        ScriptSource::Rename(plan) => rename_lines(plan)?,
        ScriptSource::Plan(plan) => return Err(plan_refusal(plan)),
    };
    let mut out = vec![format!("# {}", lines.what)];
    out.push(format!(
        "# A diro command line, written {} by diroxide {}.",
        header.date, header.version
    ));
    out.extend(lines.notes.iter().map(|note| format!("# {note}")));
    out.push("# Each command asks before it changes anything.".to_owned());
    out.push("# Dry run first, to read the plan:".to_owned());
    for command in &commands {
        out.push(format!("# {command} --dry-run"));
    }
    out.extend(commands.iter().cloned());
    let text = match style {
        Style::Posix => {
            let mut text = out.join("\n");
            text.push('\n');
            text
        }
        Style::Windows => {
            let mut text = String::from("\u{FEFF}");
            text.push_str(&out.join("\r\n"));
            text.push_str("\r\n");
            text
        }
    };
    Ok((text, commands.len()))
}

struct Lines {
    what: String,
    notes: Vec<String>,
}

/// Whether a task's name is a plain file stem: letters, digits, `-`,
/// `_` and `.`, not starting with a dot or a dash.
pub(crate) fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with(['.', '-'])
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

fn task_lines(name: &str) -> Result<(Lines, Vec<String>, Style), ScriptRefusal> {
    if !plain_name(name) {
        return Err(ScriptRefusal::new(
            "No script: the task name is not plain".to_owned(),
            vec![diroxide_core::names::spell_out(name).into_owned()],
        ));
    }
    // A plain name needs no quoting in either shell.
    let lines = Lines {
        what: format!("Runs the saved task {name} in diro: 1 step."),
        notes: Vec::new(),
    };
    Ok((lines, vec![format!("diro task run {name}")], Style::Posix))
}

/// What a style needs of the text it gives `diro`.
fn need_of(style: Style) -> Need {
    match style {
        Style::Posix => Need::Shell,
        Style::Windows => Need::PowerShellNative,
    }
}

fn sync_lines(plan: &SyncPlan) -> Result<(Lines, Vec<String>, Style), ScriptRefusal> {
    let style = one_style([&plan.left, &plan.right])?;
    let mut problems = Problems::default();
    for place in [&plan.left, &plan.right] {
        check_place(place, need_of(style), &mut problems);
    }
    if !problems.is_empty() {
        return Err(problems.refusal());
    }
    let counts = plan.counts();
    if counts.for_good > 0 {
        return Err(ScriptRefusal::new(
            "No diro form: no trash there".to_owned(),
            vec![
                format!(
                    "{} would be for good, and diro sync never deletes for good.",
                    count(counts.for_good, "change", "changes")
                ),
                "Choose a shell script or a PowerShell script.".to_owned(),
            ],
        ));
    }
    let (here, there, mode) = match plan.mode {
        SyncMode::UpdateThere => (&plan.left, &plan.right, "update"),
        SyncMode::UpdateHere => (&plan.right, &plan.left, "update"),
        SyncMode::BothWays => (&plan.left, &plan.right, "both"),
        SyncMode::MirrorThere => (&plan.left, &plan.right, "mirror"),
        SyncMode::MirrorHere => (&plan.right, &plan.left, "mirror"),
    };
    let mut command = format!("diro sync --mode {mode}{}", by_options(&plan.verified));
    // A place is absolute, so it never starts with a dash, and no `--` is
    // written: Windows PowerShell may not pass one on to a program.
    command.push(' ');
    command.push_str(&style.quote(&here.to_string()));
    command.push(' ');
    command.push_str(&style.quote(&there.to_string()));
    let edited = plan
        .rows
        .iter()
        .any(|row| !row.included || row.action != row.suggested);
    let mut notes = vec!["It compares again when it runs.".to_owned()];
    if edited {
        notes.push("Rows you changed by hand are not kept.".to_owned());
    }
    if plan.partial {
        notes.push("The compare it was saved from was cancelled.".to_owned());
    }
    let lines = Lines {
        what: format!("{} 1 step.", plan.summary()),
        notes,
    };
    Ok((lines, vec![command], style))
}

/// The compare's options from its own line: by content, by size, or by
/// size and time with a tolerance other than the default.
fn by_options(verified: &str) -> String {
    if verified.starts_with("Verified by content") || verified == CompareBy::Content.line(TOLERANCE)
    {
        return " --by content".to_owned();
    }
    if verified == CompareBy::Size.line(TOLERANCE) {
        return " --by size".to_owned();
    }
    if verified == CompareBy::SizeAndTime.line(TOLERANCE) {
        return String::new();
    }
    let seconds = verified
        .split_once("within ")
        .and_then(|(_, rest)| rest.split_once(' '))
        .map(|(number, _)| number)
        .filter(|number| number.parse::<f64>().is_ok());
    match seconds {
        Some(seconds) => format!(" --tolerance {seconds}"),
        None => String::new(),
    }
}

fn rename_lines(plan: &RenamePlan) -> Result<(Lines, Vec<String>, Style), ScriptRefusal> {
    rename_ready(plan)?;
    let pairs = plan.pairs();
    let style = one_style(pairs.iter().map(|(place, _)| place))?;
    let need = need_of(style);
    let mut problems = Problems::default();
    for (place, new) in &pairs {
        check_place(place, need, &mut problems);
        let full = place.to_string();
        if let Some(old) = place.name() {
            check_name(old, &full, need, &mut problems);
        }
        check_name(new, &full, need, &mut problems);
    }
    if !problems.is_empty() {
        return Err(problems.refusal());
    }
    let commands = pairs
        .iter()
        .map(|(place, new)| {
            let old = place.name().unwrap_or_default();
            format!(
                "diro rename --apply-to name {} {} {}",
                style.quote(&format!("--find={old}")),
                style.quote(&format!("--replace={new}")),
                style.quote(&place.to_string())
            )
        })
        .collect::<Vec<_>>();
    let lines = Lines {
        what: format!(
            "{} {}.",
            plan.count_line(),
            count(commands.len() as u64, "step", "steps")
        ),
        notes: Vec::new(),
    };
    Ok((lines, commands, style))
}

fn plan_refusal(plan: &Plan) -> ScriptRefusal {
    if plan
        .steps
        .iter()
        .any(|step| matches!(step, Step::Trash { .. }))
    {
        return no_trash_form();
    }
    // A deduplicate plan has no script in any form (ruling R20), so the
    // advice below, to choose a shell script, would be wrong for it.
    if plan
        .steps
        .iter()
        .any(|step| matches!(step, Step::Deduplicate { .. }))
    {
        return ScriptRefusal::new(
            "No script: the plan replaces copies".to_owned(),
            vec!["Run the plan in diroxide instead.".to_owned()],
        );
    }
    ScriptRefusal::new(
        "No diro form for a copy or move plan".to_owned(),
        vec!["Choose a shell script or a PowerShell script.".to_owned()],
    )
}
