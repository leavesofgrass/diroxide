//! The extended-attribute editor in the app (alpha 6, lane XA): the list
//! from the File menu, Add, Edit value and Remove, a system item read only
//! (question 149), a text value shown and bytes in the hex viewer.
//!
//! Reserved by the contract step (lane P6): the command ids, their
//! catalog rows and the File menu's item, this dispatch, the dialogs'
//! [`ExtendedWants`] hosted under `Wants::Extended`,
//! [`crate::extended_ui::ExtendedNote`] (an [`AppEvent`](crate::AppEvent)
//! variant) and [`crate::extended_ui::ExtendedAsk`] (a
//! [`Request`](crate::Request) variant). Every function below says "Not
//! built yet: NAME." until lane XA fills it; XA works in this file,
//! `crate::extended_ui` and `runtime/extended.rs`.
//!
//! [`ExtendedWants`] has no purpose function yet, on purpose (see
//! `app/tasks.rs`): lane XA writes it with its first variant.

use diroxide_core::{Command, CommandId};

use super::{App, Effect};
use crate::commands::ids;
use crate::extended_ui::ExtendedNote;

/// What a dialog of the extended-attribute editor is for, hosted under
/// `Wants::Extended` (the list, a new item's name, a value, the Remove
/// question). Lane XA adds the variants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ExtendedWants {}

/// An extended-attribute command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    List,
    Add,
    Edit,
    Remove,
}

const ROUTES: [(CommandId, Do); 4] = [
    (ids::FILE_EXTENDED, Do::List),
    (ids::EXTENDED_ADD, Do::Add),
    (ids::EXTENDED_EDIT, Do::Edit),
    (ids::EXTENDED_REMOVE, Do::Remove),
];

fn route(id: &CommandId) -> Option<Do> {
    ROUTES
        .iter()
        .find(|(route, _)| route == id)
        .map(|(_, action)| *action)
}

impl App {
    /// The extended-attribute commands; `None` for any other.
    pub(super) fn extended_dispatch(&mut self, command: &Command) -> Option<Vec<Effect>> {
        let action = route(&command.id)?;
        Some(match action {
            Do::List => self.extended_list(command),
            Do::Add => self.extended_add(command),
            Do::Edit => self.extended_edit(command),
            Do::Remove => self.extended_remove(command),
        })
    }

    /// Extended attributes: the focused entry's items as a list.
    fn extended_list(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Add attribute: a name, then a value.
    fn extended_add(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Edit attribute value: the focused item's value.
    fn extended_edit(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Remove attribute: after its question, No the default.
    fn extended_remove(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// The result lines of a job of this lane's that just ended, said in
    /// place of the report's summary (called from the shared
    /// `job_finished`, ruling R29); `None` for any other job, and until
    /// lane XA fills it. A job that failed or was cancelled says so here
    /// or returns `None` for the report's own words.
    pub(super) fn extended_job_lines(
        &mut self,
        report: &diroxide_ops::JobReport,
    ) -> Option<Vec<String>> {
        let _ = report;
        None
    }

    /// The purpose's name of one of these dialogs, for the window's test
    /// of every purpose; lane XA replaces this with its purpose function.
    pub(super) fn extended_purpose(wants: &ExtendedWants) -> &'static str {
        match *wants {}
    }

    /// Enter or a typed answer in one of these dialogs.
    pub(super) fn extended_accept(
        &mut self,
        wants: ExtendedWants,
        _row: Option<String>,
        _text: &str,
    ) -> Vec<Effect> {
        match wants {}
    }

    /// Yes to one of these questions (Remove).
    pub(super) fn extended_yes(&mut self, wants: ExtendedWants) -> Vec<Effect> {
        match wants {}
    }

    /// Escape on one of these dialogs, after it closed.
    pub(super) fn extended_escape(&mut self, wants: ExtendedWants) -> Vec<Effect> {
        match wants {}
    }

    /// What the runtime answered a [`crate::extended_ui::ExtendedAsk`].
    pub(super) fn extended_note(&mut self, note: ExtendedNote) -> Vec<Effect> {
        match note {}
    }
}
