//! Tag editing and labels as text in the app (alpha 6, lane GA): Edit
//! tags from the File menu, and Edit labels as text from the Labels menu,
//! which uses batch rename's "Done editing?" path as built.
//!
//! Reserved by the contract step (lane P6): the command ids, their
//! catalog rows and menu items, this dispatch, the dialogs' [`TagsWants`]
//! hosted under `Wants::Tags`, [`crate::tags_ui::TagsNote`] (an
//! [`AppEvent`](crate::AppEvent) variant) and [`crate::tags_ui::TagsAsk`]
//! (a [`Request`](crate::Request) variant). Every function below says
//! "Not built yet: NAME." until lane GA fills it; GA works in this file,
//! `crate::tags_ui` and `runtime/tags.rs`.
//!
//! [`TagsWants`] has no purpose function yet, on purpose (see
//! `app/tasks.rs`): lane GA writes it with its first variant.

use diroxide_core::{Command, CommandId};

use super::{App, Effect};
use crate::commands::ids;
use crate::tags_ui::TagsNote;

/// What a dialog of tags or labels as text is for, hosted under
/// `Wants::Tags` (the tag form, a field's value, the write question, the
/// labels read back). Lane GA adds the variants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum TagsWants {}

/// A tag or labels-as-text command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    EditTags,
    LabelsAsText,
}

const ROUTES: [(CommandId, Do); 2] = [
    (ids::EDIT_TAGS, Do::EditTags),
    (ids::LABELS_AS_TEXT, Do::LabelsAsText),
];

fn route(id: &CommandId) -> Option<Do> {
    ROUTES
        .iter()
        .find(|(route, _)| route == id)
        .map(|(_, action)| *action)
}

impl App {
    /// The tag and labels-as-text commands; `None` for any other.
    pub(super) fn tags_dispatch(&mut self, command: &Command) -> Option<Vec<Effect>> {
        let action = route(&command.id)?;
        Some(match action {
            Do::EditTags => self.edit_tags(command),
            Do::LabelsAsText => self.labels_as_text(command),
        })
    }

    /// Edit tags: the tag form of the focused or marked files.
    fn edit_tags(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// Edit labels as text: one line a file in the text editor.
    fn labels_as_text(&mut self, command: &Command) -> Vec<Effect> {
        self.not_built(&command.id)
    }

    /// The result lines of a job of this lane's that just ended, said in
    /// place of the report's summary (called from the shared
    /// `job_finished`, ruling R29); `None` for any other job, and until
    /// lane GA fills it. A job that failed or was cancelled says so here
    /// or returns `None` for the report's own words.
    pub(super) fn tags_job_lines(
        &mut self,
        report: &diroxide_ops::JobReport,
    ) -> Option<Vec<String>> {
        let _ = report;
        None
    }

    /// Undo of a tag write by its own plan, while this session still
    /// holds the swap (called from the shared `undo`, ruling R33); `None`
    /// passes the record on to the engine's undo, and is the answer until
    /// lane GA fills it.
    pub(super) fn tags_undo(&mut self, record: &diroxide_ops::UndoRecord) -> Option<Vec<Effect>> {
        let _ = record;
        None
    }

    /// The purpose's name of one of these dialogs, for the window's test
    /// of every purpose; lane GA replaces this with its purpose function.
    pub(super) fn tags_purpose(wants: &TagsWants) -> &'static str {
        match *wants {}
    }

    /// Enter or a typed answer in one of these dialogs.
    pub(super) fn tags_accept(
        &mut self,
        wants: TagsWants,
        _row: Option<String>,
        _text: &str,
    ) -> Vec<Effect> {
        match wants {}
    }

    /// Yes to one of these questions (the write).
    pub(super) fn tags_yes(&mut self, wants: TagsWants) -> Vec<Effect> {
        match wants {}
    }

    /// Escape on one of these dialogs, after it closed.
    pub(super) fn tags_escape(&mut self, wants: TagsWants) -> Vec<Effect> {
        match wants {}
    }

    /// What the runtime answered a [`crate::tags_ui::TagsAsk`].
    pub(super) fn tags_note(&mut self, note: TagsNote) -> Vec<Effect> {
        match note {}
    }
}
