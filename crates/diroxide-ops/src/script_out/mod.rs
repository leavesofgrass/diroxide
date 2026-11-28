//! Save as script (alpha 6, lane SW): a plan written out as a `diro`
//! command line, a POSIX shell script or a PowerShell script, every path
//! quoted for its shell or refused in words before anything is written.
//!
//! Reserved by the contract step (lane P6): the shapes the app (lane KA)
//! and the command line (lane CL) call, [`write_script`] returning the
//! engine's own [`OpsError::NotBuilt`] until lane SW fills it. Lane SW owns
//! this folder and may add, rename or reshape anything inside it; the
//! crate's `lib.rs` names only the module.
//!
//! Rules that bind lane SW here: a saved script changes nothing unless it
//! is started with its run switch (question 161); never an escape
//! sequence, a variable, a bare drive letter or `..` in what is written;
//! a trash plan is saved in the `diro` form only, or as a script whose
//! removal lines call `diro` to trash, and only a delete-for-good plan may
//! write a shell's own remove, its first comment line "Deletes for good."
//! (ruling R10).

use crate::error::OpsError;
use crate::plan::Plan;
use crate::rename_rules::RenamePlan;
use crate::sync::SyncPlan;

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

#[cfg(test)]
mod tests {
    use super::*;

    /// The forms' words fit 40 cells, and the stub says it is not built.
    #[test]
    fn the_forms_are_words_and_the_writer_is_reserved() {
        for (form, cells) in ScriptForm::ALL.iter().zip([19, 31, 19]) {
            assert_eq!(form.words().chars().count(), cells, "{}", form.words());
        }
        let error =
            write_script(&ScriptSource::Task("photos-to-nas"), ScriptForm::Diro).unwrap_err();
        assert_eq!(error.to_string(), "save as script jobs are not built yet");
    }
}
