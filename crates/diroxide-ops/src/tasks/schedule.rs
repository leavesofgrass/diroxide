//! The schedule lines (lane TK, commit 21): a cron line, a systemd service
//! and timer pair, and a Task Scheduler command, each running `diro task
//! run NAME --unattended` every day at 3:00 AM, as text for the owner to
//! change and register himself. Nothing is ever registered (plan question
//! 53); every caller says "Nothing is scheduled by diroxide." under them.
//!
//! **Quoting.** Lane SW's quoting module is the one door for a path in a
//! shell; until the merge joins the two, this module takes the program's
//! path as an argument list and writes only what needs no escape: letters,
//! digits and `- _ . / \ :`, and spaces inside double quotes (single
//! quotes for cron). Anything else is refused in words, the character
//! spelled out, and no line is made.

use diroxide_core::names::spell_out;

use crate::error::OpsError;

/// The lines that would run a task on a schedule, printed for the owner
/// and never registered (plan question 53).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScheduleLines {
    /// A crontab line, after a comment line.
    pub cron: String,
    /// A systemd service and timer pair, each file headed by its name.
    pub systemd: String,
    /// A Task Scheduler command for Windows.
    pub task_scheduler: String,
}

/// Whether a character may stand in a schedule line as itself.
fn plain(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | '\\' | ':' | ' ')
}

/// One argument for a line, quoted with `quote` when it holds a space.
fn arg(text: &str, quote: char) -> String {
    if text.contains(' ') {
        format!("{quote}{text}{quote}")
    } else {
        text.to_owned()
    }
}

/// The schedule lines for `diro task run NAME --unattended`, `program` the
/// path of `diro` as a list of arguments (usually one).
///
/// Refused in words when the task's name is not plain, when `program` is
/// empty, and when an argument holds a character this module cannot
/// write without an escape: "No schedule line: path has ' (U+0027)".
pub fn schedule_lines(task: &str, program: &[String]) -> Result<ScheduleLines, OpsError> {
    if !crate::convert::recipe::is_plain_id(task) {
        return Err(OpsError::Refused(format!(
            "No schedule line: {} is not a plain name",
            spell_out(task)
        )));
    }
    if program.is_empty() || program.iter().any(String::is_empty) {
        return Err(OpsError::Refused(
            "No schedule line: the program's path is empty".to_owned(),
        ));
    }
    for part in program {
        if let Some(c) = part.chars().find(|c| !plain(*c)) {
            let shown = if c.is_ascii_graphic() {
                format!("{c} (U+{:04X})", u32::from(c))
            } else {
                format!("U+{:04X}", u32::from(c))
            };
            return Err(OpsError::Refused(format!(
                "No schedule line: path has {shown}"
            )));
        }
        if part.starts_with(' ') || part.ends_with(' ') {
            return Err(OpsError::Refused(
                "No schedule line: a space ends the path".to_owned(),
            ));
        }
    }
    let run = format!("task run {task} --unattended");
    // A backslash is kept by single quotes in a shell; in a systemd line
    // it is written twice.
    let shell: Vec<String> = program
        .iter()
        .map(|p| {
            if p.contains('\\') {
                format!("'{p}'")
            } else {
                arg(p, '\'')
            }
        })
        .collect();
    let cron = format!(
        "# diroxide task {task}: every day at 3:00 AM; change the times to suit.\n0 3 * * * {} {run}",
        shell.join(" ")
    );
    let exec: Vec<String> = program
        .iter()
        .map(|p| arg(&p.replace('\\', "\\\\"), '"'))
        .collect();
    let systemd = format!(
        "# diroxide-task-{task}.service\n[Unit]\nDescription=diroxide task {task}\n\n[Service]\nType=oneshot\nExecStart={} {run}\n\n# diroxide-task-{task}.timer\n[Unit]\nDescription=diroxide task {task}, every day at 3:00 AM\n\n[Timer]\nOnCalendar=*-*-* 03:00:00\nPersistent=true\n\n[Install]\nWantedBy=timers.target",
        exec.join(" ")
    );
    // Inside /TR the program's quotes are written \" so the command keeps
    // them; a path with no space needs none.
    let inner: Vec<String> = program
        .iter()
        .map(|p| {
            if p.contains(' ') {
                format!("\\\"{p}\\\"")
            } else {
                p.clone()
            }
        })
        .collect();
    let task_scheduler = format!(
        "schtasks /Create /TN \"diroxide {task}\" /SC DAILY /ST 03:00 /TR \"{} {run}\"",
        inner.join(" ")
    );
    Ok(ScheduleLines {
        cron,
        systemd,
        task_scheduler,
    })
}
