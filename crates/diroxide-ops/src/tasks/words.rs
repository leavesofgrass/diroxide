//! Every line a saved task says, meaning first and inside 40 cells for a
//! name of 13 characters ("Photos to nas"); each one is in a test with its
//! cell count.

use diroxide_core::format::grouped;

/// The last line of a dry run (20 cells).
pub const NOTHING_CHANGED: &str = "Nothing was changed.";

/// A task that uses the panels, run where there are none (34 cells).
pub const USES_PANELS: &str = "Refused: this task uses the panels";

/// A task that removes or replaces, never approved (25 cells).
pub const NOT_APPROVED: &str = "Refused: not approved yet";

/// A task changed since the owner approved it (36 cells).
pub const CHANGED: &str = "Refused: task changed; approve again";

/// A synchronize whose source place cannot be found (23 cells).
pub const SOURCE_MISSING: &str = "Refused: source missing";

/// A rename or trash task whose filter tests a label, planned by a caller
/// whose filter cannot see labels (33 cells).
pub const FILTER_NAMES_A_LABEL: &str = "Refused: the filter names a label";

/// A rename task whose rules name `{meta:FIELD}`, planned with no lookup
/// for the file's details (39 cells).
pub const RENAME_NEEDS_DETAILS: &str = "Refused: this rename needs file details";

/// The line under every schedule line (33 cells).
pub const NOTHING_SCHEDULED: &str = "Nothing is scheduled by diroxide.";

/// A mirror whose source lists nothing while the other side has entries
/// (ruling R11): "Refused: source empty, 812 removals" (35 cells).
pub fn source_empty(removals: u64) -> String {
    format!(
        "Refused: source empty, {}",
        plural(removals, "removal", "removals")
    )
}

/// An unattended mirror with removals the owner has not approved (ruling
/// R11): "Refused: 3 new removals; approve again" (38 cells).
pub fn new_removals(new: u64) -> String {
    format!(
        "Refused: {}; approve again",
        plural(new, "new removal", "new removals")
    )
}

/// An unattended run whose removals would be for good: "Refused: no trash
/// there, 3 removals" (35 cells).
pub fn no_trash_removals(removals: u64) -> String {
    format!(
        "Refused: no trash there, {}",
        plural(removals, "removal", "removals")
    )
}

/// An unattended run whose replacements could not keep the old file:
/// "Refused: no trash there, 2 to replace" (37 cells).
pub fn no_trash_replaces(replaces: u64) -> String {
    format!("Refused: no trash there, {} to replace", grouped(replaces))
}

/// An unattended run that met a question: "Stopped: Photos to nas needs
/// an answer" (38 cells).
pub fn stopped(title: &str) -> String {
    format!("Stopped: {title} needs an answer")
}

/// A task whose lock another run holds: "Task busy: Photos to nas" (24
/// cells).
pub fn busy(title: &str) -> String {
    format!("Task busy: {title}")
}

/// The approval question of a task never approved, starting on No:
/// "Removes files. Approve Photos to nas?" (37 cells), or for a task
/// that only replaces, "Replaces files. Approve Photos to nas?" (38).
pub fn approve_question(title: &str, removes: bool) -> String {
    let what = if removes { "Removes" } else { "Replaces" };
    format!("{what} files. Approve {title}?")
}

/// The approval question after a change: "Changed. Approve Photos to nas
/// again?" (37 cells).
pub fn approve_again_question(title: &str) -> String {
    format!("Changed. Approve {title} again?")
}

/// The question for an approved mirror whose source lists nothing while
/// the plan removes (ruling R22), starting on No: "Source empty. Approve
/// Photos to nas?" (36 cells).
pub fn source_empty_question(title: &str) -> String {
    format!("Source empty. Approve {title}?")
}

/// The question for an approved mirror whose plan holds removals the
/// approved listing lacks (ruling R22), starting on No: "3 new removals.
/// Approve Photos to nas?" (38 cells).
pub fn new_removals_question(title: &str, new: u64) -> String {
    format!(
        "{}. Approve {title}?",
        plural(new, "new removal", "new removals")
    )
}

/// A count with its noun, `0` written as a number.
pub(crate) fn plural(n: u64, singular: &str, plural: &str) -> String {
    if n == 1 {
        format!("1 {singular}")
    } else {
        format!("{} {plural}", grouped(n))
    }
}
