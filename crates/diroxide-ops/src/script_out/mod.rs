//! Save as script (alpha 6, lane SW): a plan written out as a `diro`
//! command line, a POSIX shell script or a PowerShell script, every path
//! quoted for its shell or refused in words before anything is written.
//!
//! Built so far: the quoting, refusal first (`quote.rs`, spike S6's
//! rules). [`posix_word`], [`powershell_word`] and
//! [`powershell_native_word`] quote one checked text. [`write_script`]
//! still returns the engine's [`OpsError::NotBuilt`].
//!
//! Rules that bind this module: a saved script changes nothing unless it
//! is started with its run switch (question 161); never an escape
//! sequence, a variable, a bare drive letter or `..` in what is written;
//! a trash plan is saved in the `diro` form only, or as a script whose
//! removal lines call `diro` to trash, and only a delete-for-good plan may
//! write a shell's own remove, its first comment line "Deletes for good."
//! (ruling R10).

#[cfg(test)]
mod corpus;
#[allow(dead_code)]
mod quote;
#[cfg(test)]
mod quote_tests;
#[cfg(test)]
mod real_shells;

use std::fmt;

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

/// Writes a plan as a script in one form, or refuses in words: "No
/// script: 1 name has a hidden character" (40), the name spelled out
/// after it.
pub fn write_script(source: &ScriptSource<'_>, form: ScriptForm) -> Result<Script, OpsError> {
    let _ = (source, form);
    Err(OpsError::NotBuilt("save as script".to_owned()))
}
