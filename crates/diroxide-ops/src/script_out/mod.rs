//! Save as script (alpha 6, lane SW): a plan written out as a `diro`
//! command line, a POSIX shell script or a PowerShell script, every path
//! quoted for its shell or refused in words before anything is written.
//!
//! The app (lane KA) and the command line (lane CL) call
//! [`write_script_as`] with the owner's clock and the file name; it gives
//! a [`Script`] to save under a new name, or a [`ScriptRefusal`] whose
//! lines are said whole. [`write_script`] is the same with the system
//! clock in UTC and a default name. [`posix_word`], [`powershell_word`]
//! and [`powershell_native_word`] quote one checked text, for a schedule
//! line (lane TK). Nothing here runs a script, reads a file or writes
//! one.
//!
//! - `quote.rs`: the refusal and the quoting, spike S6's rules.
//! - `build.rs`: from a plan to a shell script's acts, ruling R10.
//! - `shell.rs`: the POSIX shell form and the PowerShell form.
//! - `diro.rs`: the `diro` form.
//!
//! Rules that bind this module: a saved script changes nothing unless it
//! is started with its run switch (question 161); never an escape
//! sequence, a variable, a bare drive letter or `..` in what is written;
//! a trash plan is saved in the `diro` form only, or as a script whose
//! removal lines call `diro` to trash, and only a delete-for-good plan may
//! write a shell's own remove, its first comment line "Deletes for good."
//! (ruling R10). As built: a synchronize whose removals or replaces go to
//! the trash is the `diro` form's only; an engine plan with a trash step
//! is refused in every form, since no `diro` command trashes yet.

mod build;
#[cfg(test)]
mod corpus;
mod diro;
mod quote;
#[cfg(test)]
mod quote_tests;
#[cfg(test)]
mod real_shells;
mod shell;
#[cfg(test)]
mod tests;

use std::fmt;

use diroxide_core::{Clock, SystemClock};

pub use quote::{
    posix_word, powershell_native_word, powershell_word, quote_posix, quote_powershell,
};

use crate::error::OpsError;
use crate::plan::Plan;
use crate::rename_rules::RenamePlan;
use crate::sync::SyncPlan;

/// Why no script was written, in words: the first line meaning first and
/// inside 40 cells ("No script: 1 name has a hidden character"), then one
/// line for each name it is about, spelled out, or the next step.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ScriptRefusal {
    /// The first line.
    pub line: String,
    /// The names, spelled out, or what to do instead.
    pub details: Vec<String>,
}

impl ScriptRefusal {
    pub(crate) fn new(line: String, details: Vec<String>) -> Self {
        Self { line, details }
    }

    /// Every line, the first first.
    pub fn lines(&self) -> Vec<String> {
        std::iter::once(self.line.clone())
            .chain(self.details.iter().cloned())
            .collect()
    }
}

impl fmt::Display for ScriptRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.line)
    }
}

impl std::error::Error for ScriptRefusal {}

impl From<ScriptRefusal> for OpsError {
    /// The refusal as the engine's refusal: its lines in one sentence each,
    /// joined by a space, the first line first.
    fn from(refusal: ScriptRefusal) -> Self {
        OpsError::Refused(refusal.lines().join(" "))
    }
}

/// The form a script is written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ScriptForm {
    /// The `diro` command line that reproduces the plan, its dry run
    /// first as a comment.
    #[default]
    Diro,
    /// A script for `sh` and `bash`.
    Posix,
    /// A script for Windows PowerShell.
    PowerShell,
}

impl ScriptForm {
    /// Every form, the default first.
    pub const ALL: [ScriptForm; 3] = [ScriptForm::Diro, ScriptForm::Posix, ScriptForm::PowerShell];

    /// The form as offered in the list: "A diro command line" (19), "A
    /// shell script, for sh and bash" (31), "A PowerShell script" (19).
    pub const fn words(self) -> &'static str {
        match self {
            ScriptForm::Diro => "A diro command line",
            ScriptForm::Posix => "A shell script, for sh and bash",
            ScriptForm::PowerShell => "A PowerShell script",
        }
    }
}

/// What can be saved as a script.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub enum ScriptSource<'a> {
    /// A synchronize plan.
    Sync(&'a SyncPlan),
    /// A batch rename plan.
    Rename(&'a RenamePlan),
    /// A copy, move, trash or delete plan of the engine.
    Plan(&'a Plan),
    /// A saved task by name, as `diro task run NAME`: the `diro` form
    /// only.
    Task(&'a str),
}

/// A written script, not yet on disk: the caller saves it under a plain
/// name it checked.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Script {
    /// The form.
    pub form: ScriptForm,
    /// The script's text.
    pub text: String,
    /// How many steps it holds, for "Script saved: photos.sh, 14 steps".
    pub steps: usize,
}

impl Script {
    /// The text as the bytes to save, UTF-8. A PowerShell text, and the
    /// `diro` form of a Windows plan, begin with a byte order mark, which
    /// Windows PowerShell 5.1 needs to read a name that is not ASCII.
    pub fn bytes(&self) -> &[u8] {
        self.text.as_bytes()
    }

    /// The saved line: "Script saved: photos.sh, 14 steps" (33).
    pub fn saved_line(&self, file_name: &str) -> String {
        format!(
            "Script saved: {file_name}, {}",
            diroxide_core::format::count(self.steps as u64, "step", "steps")
        )
    }
}

/// What a script's header says besides the plan.
#[derive(Clone, Copy, Debug)]
pub struct ScriptHeader<'a> {
    /// The file name the caller saves it under, already checked plain:
    /// the header's "sh photos.sh --run" names it.
    pub file_name: &'a str,
    /// The clock the date is read from, at the owner's offset.
    pub clock: &'a dyn Clock,
}

/// The file name a form is saved under when the caller names none.
pub const fn default_file_name(form: ScriptForm) -> &'static str {
    match form {
        ScriptForm::Diro => "diro-commands.txt",
        ScriptForm::Posix => "script.sh",
        ScriptForm::PowerShell => "script.ps1",
    }
}

/// Writes a plan as a script in one form, or refuses in words: "No
/// script: 1 name has a hidden character" (40), the name spelled out
/// after it. The header's date is read from the system clock in UTC and
/// names [`default_file_name`]; the app and the command line call
/// [`write_script_as`], with the owner's clock and the file name.
pub fn write_script(source: &ScriptSource<'_>, form: ScriptForm) -> Result<Script, OpsError> {
    let clock = SystemClock::utc();
    let header = ScriptHeader {
        file_name: default_file_name(form),
        clock: &clock,
    };
    write_script_as(source, form, &header).map_err(OpsError::from)
}

/// Writes a plan as a script in one form, with the header's file name and
/// date, or refuses in words with every line of the refusal. Nothing is
/// run, read or written: the caller saves [`Script::bytes`] under a new
/// name, never over a file.
pub fn write_script_as(
    source: &ScriptSource<'_>,
    form: ScriptForm,
    header: &ScriptHeader<'_>,
) -> Result<Script, ScriptRefusal> {
    if !diro::plain_name(header.file_name) {
        return Err(ScriptRefusal::new(
            "No script: the file name is not plain".to_owned(),
            vec![diroxide_core::names::spell_out(header.file_name).into_owned()],
        ));
    }
    let now = header.clock.now().to_civil(header.clock.offset());
    let date = now.long_date();
    let words = shell::Header {
        file_name: header.file_name,
        date: &date,
        version: env!("CARGO_PKG_VERSION"),
    };
    let (text, steps) = match form {
        ScriptForm::Diro => diro::diro_script(source, &words)?,
        ScriptForm::Posix => {
            let body = build::shell_body(source, form)?;
            (shell::posix_script(&body, &words), body.acts.len())
        }
        ScriptForm::PowerShell => {
            let body = build::shell_body(source, form)?;
            (shell::powershell_script(&body, &words), body.acts.len())
        }
    };
    Ok(Script { form, text, steps })
}
