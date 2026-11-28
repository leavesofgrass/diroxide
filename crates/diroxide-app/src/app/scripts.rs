//! Save as script in the app (alpha 6, lane KA): from an open plan or a
//! saved task, the form list ("A diro command line", "A shell script, for
//! sh and bash", "A PowerShell script"), a file name with the plain-name
//! check, then "Script saved: photos.sh, 14 steps", over the engine half
//! in `diroxide_ops::script_out` (lane SW).
//!
//! Reserved by the contract step (lane P6): the command id, its catalog
//! row and menu item, and this dispatch, whose function says "Not built
//! yet: Save as script." until lane KA fills it. Its dialogs are hosted
//! with the tasks' under `Wants::Tasks` (`app/tasks.rs`).

use diroxide_core::Command;

use super::{App, Effect};
use crate::commands::ids;

impl App {
    /// Save as script; `None` for any other command.
    pub(super) fn scripts_dispatch(&mut self, command: &Command) -> Option<Vec<Effect>> {
        (command.id == ids::SCRIPT_SAVE).then(|| self.save_as_script(command))
    }

    /// Save as script: the form, the name, the script written.
    fn save_as_script(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }
}
