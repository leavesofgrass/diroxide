//! Tag editing and labels as text in the app (alpha 6, lane GA): Edit
//! tags from the File menu, and Edit labels as text from the Labels menu.
//!
//! Reserved by the contract step (lane P6): the command ids, their
//! catalog rows and menu items, this dispatch, the dialogs' [`TagsWants`]
//! hosted under `Wants::Tags`, [`crate::tags_ui::TagsNote`] (an
//! [`AppEvent`](crate::AppEvent) variant) and [`crate::tags_ui::TagsAsk`]
//! (a [`Request`](crate::Request) variant).
//!
//! **Edit tags**, every list and field a dialog under the contract:
//!
//! - The marked files, or the focused one, are read off the input thread
//!   as a job Cancel stops. What an interrupted tag write left beside a
//!   file is said first, by name, and that file takes no new write until
//!   it is gone (ruling R36). A file that is refused says why, its name
//!   first.
//! - **The form** is named "Tags of song.mp3: 5 filled, ID3 version 2". Its rows
//!   are the fields, the label first ("Title: Ada Example", "Artist:
//!   empty"); with several files a field that differs says "several
//!   values". Enter on a field types its value; a value the field cannot
//!   take says the field's rule alone ("Track takes a number, or 3 of
//!   12"). The last row writes.
//! - **Write** lists every value that will be written, one row a field a
//!   file ("Title: Ada Example, was Untitled"), and asks "Write 3 tags
//!   to 2 files?", starting on No. Nothing is staged before the Yes
//!   (ruling R34). Then every file is staged off the input thread, a job
//!   Cancel stops; a refusal or a cancel swaps nothing and the staged
//!   copies go to the trash as one plan, or stay, each named. When every
//!   file is staged, the swaps are one engine job with one undo: "Wrote 3
//!   tags to 2 files." then "The old files are in the trash."
//! - **Undo** of a write this session holds runs the library's own undo
//!   of each swap, the last file first (ruling R33); after a restart the
//!   engine's undo puts the old file back and keeps the newer copy beside
//!   it, and says so. Undo of the trash job that sent a refused write's
//!   staged copies away restores none: "Nothing undone: tag copies stay
//!   in trash", and the next Undo reaches the job before it.
//!
//! **Edit labels as text** (ruling R35), the second half of this file:
//! the marked files, one line a file ("report.pdf: Work, Urgent"), in a
//! buffer `labels-NUMBER.txt` in the state folder, opened in the editor
//! with the question "Done editing?", as batch rename's editor door does.
//! Read back, every file exactly once or the whole text refused with the
//! line that is wrong; then the files that change listed ("Labels read. 2
//! of 5 files will change."), one question starting on No, and one change
//! of the app's own label store with one undo. It is not an engine job.

#[cfg(test)]
use std::collections::HashMap;

use diroxide_core::format::count;
use diroxide_core::names::display_name;
use diroxide_core::{
    Command, CommandId, ConflictPolicy, JobId, JobKind, JobOrigin, ListModel, ListRow, Message,
    Move, Place, Redraw, Side,
};
use diroxide_meta::tags::{TagField, TagSwap, Tags, tag_leftover, tag_swap_undo_plan};
use diroxide_ops::{JobReport, Plan, Step, UndoRecord};

use super::organize::Wants;
use super::{App, Effect, Flow, Purpose, Then};
use crate::commands::ids;
use crate::dialog::{Dialog, with_default_no};
use crate::entry::{CompletionSource, EntryField};
use crate::jobs::FinishedJob;
use crate::labels::LabelChange;
use crate::request::{Request, SpawnKind};
use crate::tags_ui::{
    LabelsBuffer, TagChanges, TagStaging, TagWrite, TagsAsk, TagsNote, TagsRead, labels_text,
    read_labels_text,
};

/// The form's help.
const FORM_HELP: &str = "Enter on a field changes it. The last row writes. Escape closes; nothing is written until you say yes. Cancel stops a write between files, never inside one.";

/// Edit tags on a place that is not of this computer (38 cells).
pub(super) const NOT_HERE: &str = "Edit tags: files on this computer only";

/// No file of those asked can take tags (31 cells).
pub(super) const NO_FILE: &str = "No file here takes tags this way.";

/// A row's word when the files differ (14 cells).
pub(super) const SEVERAL: &str = "several values";

/// A file with a leftover beside it (38 cells for `song.mp3`).
fn waits_line(name: &str) -> String {
    format!("{name}: no write until that is gone.")
}

/// One file in the form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct FormFile {
    /// The file.
    pub(super) place: Place,
    /// Its name as said.
    pub(super) name: String,
    /// Its tags as read.
    pub(super) tags: Tags,
    /// Its names (hard links); `None` when the count is not known.
    pub(super) hard_links: Option<u64>,
    /// The streams it carries that the write's copy would not keep.
    pub(super) streams: usize,
}

/// A file whose count of names could not be read (30 cells for
/// `song.mp3`): the write's copy would leave any other name with the old
/// tags.
pub(super) fn may_have_other_names_line(name: &str) -> String {
    format!("{name} may have other names.")
}

/// A file's streams the write's copy does not keep: "song.mp3: 1 stream
/// is not kept." (31 cells), "song.mp3: 2 streams are not kept." (33).
pub(super) fn streams_not_kept_line(name: &str, streams: usize) -> String {
    match streams {
        1 => format!("{name}: 1 stream is not kept."),
        n => format!("{name}: {n} streams are not kept."),
    }
}

impl FormFile {
    /// What the write's copy of this file would not keep, said before the
    /// write's rows: an unknown count of names, then its streams.
    fn not_kept_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.hard_links.is_none() {
            lines.push(may_have_other_names_line(&self.name));
        }
        if self.streams > 0 {
            lines.push(streams_not_kept_line(&self.name, self.streams));
        }
        lines
    }
}

impl FormFile {
    /// The file's value of a field as read.
    fn value(&self, field: TagField) -> Option<&str> {
        self.tags
            .fields
            .iter()
            .find(|(f, _)| *f == field)
            .and_then(|(_, v)| v.as_deref())
    }
}

/// The tag form: the files, and the values typed so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct TagForm {
    /// The form's number, to match the runtime's answers.
    pub(super) id: u64,
    /// The panel it started from.
    pub(super) side: Side,
    /// The files, in the panel's order.
    pub(super) files: Vec<FormFile>,
    /// Each field typed, with its new value (`None` empties it).
    pub(super) edits: Vec<(TagField, Option<String>)>,
}

/// What a field shows in the form.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Shown {
    /// A value typed, not yet written.
    Typed(Option<String>),
    /// Every file holds this.
    Same(Option<String>),
    /// The files differ.
    Several,
}

/// One value that will be written: a field of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct WriteRow {
    /// The file's index in the form.
    pub(super) file: usize,
    /// The field.
    pub(super) field: TagField,
    /// The new value.
    pub(super) new: Option<String>,
    /// The value it replaces.
    pub(super) old: Option<String>,
}

/// A field's label inside a sentence: "title", "album artist".
fn field_word(field: TagField) -> String {
    field.label().to_lowercase()
}

/// A value as said: the text, or "empty".
fn said(value: Option<&str>) -> &str {
    value.unwrap_or("empty")
}

impl TagForm {
    /// What a field shows.
    fn shown(&self, field: TagField) -> Shown {
        if let Some((_, value)) = self.edits.iter().find(|(f, _)| *f == field) {
            return Shown::Typed(value.clone());
        }
        let mut values = self.files.iter().map(|file| file.value(field));
        let first = values.next().flatten();
        if values.all(|v| v == first) {
            Shown::Same(first.map(str::to_owned))
        } else {
            Shown::Several
        }
    }

    /// The field's row: "Title: Ada Example", "Album: several values",
    /// "Title: New name, changed".
    fn field_row(&self, field: TagField) -> String {
        match self.shown(field) {
            Shown::Typed(value) => format!("{}, changed", field.tag_row(value.as_deref())),
            Shown::Same(value) => field.tag_row(value.as_deref()),
            Shown::Several => field.tag_row(Some(SEVERAL)),
        }
    }

    /// Every value that will be written, file by file, the fields in the
    /// form's order: only the values that change.
    pub(super) fn write_rows(&self) -> Vec<WriteRow> {
        let mut rows = Vec::new();
        for (at, file) in self.files.iter().enumerate() {
            for field in TagField::ALL {
                let Some((_, new)) = self.edits.iter().find(|(f, _)| *f == field) else {
                    continue;
                };
                let old = file.value(field);
                if old != new.as_deref() {
                    rows.push(WriteRow {
                        file: at,
                        field,
                        new: new.clone(),
                        old: old.map(str::to_owned),
                    });
                }
            }
        }
        rows
    }

    /// A write row's words, one shape: the field, the new value, the old
    /// one. "Title: Ada Example, was Untitled" for one file, the field's
    /// label as the form's own row has it; with several, the file's name
    /// first: "song.mp3, title: Ada Example, was Untitled".
    pub(super) fn write_row_words(&self, row: &WriteRow) -> String {
        let new = said(row.new.as_deref());
        let old = said(row.old.as_deref());
        if self.files.len() == 1 {
            format!("{}: {new}, was {old}", row.field.label())
        } else {
            let name = self.files.get(row.file).map_or("", |f| f.name.as_str());
            format!("{name}, {}: {new}, was {old}", field_word(row.field))
        }
    }

    /// The count of tags and of files a write changes.
    fn write_counts(&self) -> (usize, usize) {
        let rows = self.write_rows();
        let mut files: Vec<usize> = rows.iter().map(|r| r.file).collect();
        files.dedup();
        (rows.len(), files.len())
    }

    /// The question's words, and the write row's: "Write 3 tags to 2
    /// files".
    fn write_words(&self) -> String {
        let (tags, files) = self.write_counts();
        write_words(tags, files)
    }

    /// Each file and its changed fields, for the stage.
    fn changes(&self) -> Vec<(Place, TagChanges)> {
        let rows = self.write_rows();
        self.files
            .iter()
            .enumerate()
            .filter_map(|(at, file)| {
                let changes: TagChanges = rows
                    .iter()
                    .filter(|r| r.file == at)
                    .map(|r| (r.field, r.new.clone()))
                    .collect();
                (!changes.is_empty()).then(|| (file.place.clone(), changes))
            })
            .collect()
    }

    /// The form's name: "Tags of song.mp3: 5 filled, ID3 version 2"; with
    /// several files "Tags of 3 files: ID3 version 2", the kind left out
    /// when they differ.
    pub(super) fn title(&self) -> String {
        match self.files.as_slice() {
            [one] => format!(
                "Tags of {}: {} filled, {}",
                one.name,
                one.tags.filled(),
                one.tags.kind
            ),
            many => {
                let files = count(many.len() as u64, "file", "files");
                let kind = many.first().map(|f| f.tags.kind.as_str());
                if many.iter().all(|f| Some(f.tags.kind.as_str()) == kind)
                    && let Some(kind) = kind
                {
                    format!("Tags of {files}: {kind}")
                } else {
                    format!("Tags of {files}")
                }
            }
        }
    }

    /// The fields' subject in a field's label: "song.mp3", "3 files".
    fn subject(&self) -> String {
        match self.files.as_slice() {
            [one] => one.name.clone(),
            many => count(many.len() as u64, "file", "files"),
        }
    }
}

/// "Write 3 tags to 2 files" (23 cells).
pub(super) fn write_words(tags: usize, files: usize) -> String {
    format!(
        "Write {} to {}",
        count(tags as u64, "tag", "tags"),
        count(files as u64, "file", "files")
    )
}

/// "Wrote 3 tags to 2 files." (24 cells).
pub(super) fn wrote_line(tags: usize, files: usize) -> String {
    format!(
        "Wrote {} to {}.",
        count(tags as u64, "tag", "tags"),
        count(files as u64, "file", "files")
    )
}

/// The old files' line after a write (ruling R34): one file's own swap
/// line ("Old file to the trash: song.mp3"), "The old files are in the
/// trash." (31) for several, or each kept file's line where there is no
/// trash.
pub(super) fn old_files_lines(swaps: &[TagSwap]) -> Vec<String> {
    match swaps {
        [one] => vec![one.tag_swap_line()],
        many if many.iter().all(|s| s.trashed) => {
            vec!["The old files are in the trash.".to_owned()]
        }
        many => many.iter().map(TagSwap::tag_swap_line).collect(),
    }
}

/// The swaps joined into one plan of kind `EditTags` that stops at the
/// first error (ruling R34): one job, one undo.
pub(super) fn joined_swap_plan(job: JobId, swaps: &[TagSwap]) -> Plan {
    let steps: Vec<Step> = swaps
        .iter()
        .flat_map(|swap| swap.plan.steps.iter().cloned())
        .collect();
    let mut plan = Plan::new(job, JobKind::EditTags, steps, ConflictPolicy::Skip);
    plan.facts.error_policy = diroxide_core::job::ErrorPolicy::StopAtFirst;
    plan
}

/// The undos of the swaps joined, the last file first (ruling R33).
pub(super) fn joined_undo_plan(job: JobId, swaps: &[TagSwap]) -> Plan {
    let steps: Vec<Step> = swaps
        .iter()
        .rev()
        .flat_map(|swap| tag_swap_undo_plan(job, swap).steps)
        .collect();
    let mut plan = Plan::new(job, JobKind::Undo, steps, ConflictPolicy::Skip);
    plan.facts.origin = JobOrigin::Undo;
    plan.facts.error_policy = diroxide_core::job::ErrorPolicy::StopAtFirst;
    plan
}

/// The name a place ends in, as said.
fn name_of(place: &Place) -> String {
    place
        .name()
        .map(display_name)
        .unwrap_or_default()
        .into_owned()
}

/// What a leftover's line is for a name: "song.mp3.diro-tags.tmp: left
/// by a tag write".
fn leftover_line(place: &Place) -> String {
    let name = place.name().unwrap_or_default();
    match tag_leftover(name) {
        Some(left) => left.tag_leftover_line(name),
        None => format!("{}: left by a tag write", display_name(name)),
    }
}

/// A swap job that stopped: which file, and what is left beside it and
/// beside every file after it (ruling R34). Gives the lines and the
/// swaps that were done whole.
pub(super) fn stopped_lines(swaps: &[TagSwap], report: &JobReport) -> (Vec<String>, Vec<TagSwap>) {
    let done = |place: &Place| report.done.contains(place);
    let whole: Vec<TagSwap> = swaps
        .iter()
        .take_while(|swap| done(&swap.staged))
        .cloned()
        .collect();
    let mut lines = Vec::new();
    let rest = &swaps[whole.len()..];
    if let Some(first) = rest.first() {
        let verb = if report.cancelled {
            "cancelled"
        } else {
            "stopped"
        };
        lines.push(format!(
            "Tag write {verb} at {}.",
            display_name(&first.name)
        ));
        if done(&first.original) {
            lines.push(leftover_line(&first.aside));
        }
    }
    for swap in rest {
        lines.push(leftover_line(&swap.staged));
    }
    (lines, whole)
}

/// Undo of the trash job that sent a refused or cancelled write's staged
/// copies away (40 cells).
pub(super) const CLEANUP_NOT_UNDONE: &str = "Nothing undone: tag copies stay in trash";

/// Whether an undo record is the cleanup of a tag write: a trash job that
/// trashed at least one place, moved and made nothing, and every place it
/// trashed is a staged copy's by name. By the names, so it holds for a
/// record read back from the journal after a restart; a staged copy sent
/// to the trash by hand is the same record, and stays in the trash too.
pub(super) fn is_tag_cleanup(record: &UndoRecord) -> bool {
    record.kind == Some(JobKind::Trash)
        && !record.trashed.is_empty()
        && record.moves.is_empty()
        && record.created.is_empty()
        && record.trashed.iter().all(|place| {
            place.name().is_some_and(|name| {
                matches!(
                    tag_leftover(name),
                    Some(diroxide_meta::tags::TagLeftover::Copy { .. })
                )
            })
        })
}

/// The newer copies an engine undo of a tag write leaves beside the old
/// files: each move from a staged copy's name into a file's place.
pub(super) fn newer_copies(record: &UndoRecord) -> Vec<String> {
    record
        .moves
        .iter()
        .filter_map(|(from, _)| {
            let name = from.name()?;
            matches!(
                tag_leftover(name),
                Some(diroxide_meta::tags::TagLeftover::Copy { .. })
            )
            .then(|| name.to_owned())
        })
        .collect()
}

/// The line of a newer copy the engine's undo kept: "Newer copy kept:
/// song.mp3.diro-tags.tmp" (39 cells).
pub(super) fn newer_copy_line(name: &str) -> String {
    format!("Newer copy kept: {}", display_name(name))
}

/// What a dialog of tags or labels as text is for, hosted under
/// `Wants::Tags`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum TagsWants {
    /// The tag form.
    Form(Box<TagForm>),
    /// A field's value, typed.
    Field { form: Box<TagForm>, field: TagField },
    /// The question before the write, its rows listed first.
    Write(Box<TagForm>),
    /// Edit labels as text: the question after the editor opened.
    LabelsDone(Box<LabelsBuffer>),
    /// Edit labels as text: the files that change listed, then the
    /// question.
    LabelsChange(Box<LabelsChange>),
}

impl TagsWants {
    /// The purpose's name for the window's test of every purpose: one per
    /// variant.
    pub(super) fn purpose(&self) -> &'static str {
        match self {
            TagsWants::Form(_) => "TagForm",
            TagsWants::Field { .. } => "TagField",
            TagsWants::Write(_) => "TagWrite",
            TagsWants::LabelsDone(_) => "LabelsEditorDone",
            TagsWants::LabelsChange(_) => "LabelsChange",
        }
    }
}

/// The labels read back that will change: each file's new set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LabelsChange {
    /// The buffer read.
    pub(super) buffer: LabelsBuffer,
    /// Each file that changes, with its new labels.
    pub(super) sets: Vec<(Place, Vec<String>)>,
    /// The one file's name, when one changes.
    pub(super) one: Option<String>,
}

/// A file left out of the buffer for a comma in one of its labels.
pub(super) const LEFT_COMMA: &str = "Left out for a comma in a label";

/// A file left out of the buffer for a line break in its name.
pub(super) const LEFT_BREAK: &str = "Left out for a line break";

/// "Left out for a comma in a label: 2 files" (40 cells).
pub(super) fn left_out_line(why: &str, files: usize) -> String {
    format!("{why}: {}", count(files as u64, "file", "files"))
}

/// The editor question (12 cells before the default's words).
pub(super) const DONE_EDITING: &str = "Done editing";

/// Escape on a labels question: nothing changed, the edits kept (37).
pub(super) const LABELS_KEPT: &str = "Nothing changed; your edits are kept.";

/// A file's row in the change's listing, its name first: "report.pdf:
/// adds Work; removes Urgent".
pub(super) fn labels_change_row(name: &str, now: &[String], new: &[String]) -> String {
    let has = |set: &[String], l: &String| set.iter().any(|o| o.eq_ignore_ascii_case(l));
    let added: Vec<&str> = new
        .iter()
        .filter(|l| !has(now, l))
        .map(String::as_str)
        .collect();
    let removed: Vec<&str> = now
        .iter()
        .filter(|l| !has(new, l))
        .map(String::as_str)
        .collect();
    let mut parts = Vec::new();
    if !added.is_empty() {
        parts.push(format!("adds {}", added.join(", ")));
    }
    if !removed.is_empty() {
        parts.push(format!("removes {}", removed.join(", ")));
    }
    format!("{}: {}", display_name(name), parts.join("; "))
}

/// The count line after the buffer is read: "Labels read. 2 of 5 files
/// will change." (38 cells).
pub(super) fn labels_read_line(changing: usize, files: usize) -> String {
    if changing == 0 {
        return "Labels read. No file will change.".to_owned();
    }
    format!(
        "Labels read. {changing} of {} will change.",
        count(files as u64, "file", "files")
    )
}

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
        if !self.dialogs.is_empty() {
            return Some(vec![self.say(Message::status("Close this dialog first."))]);
        }
        Some(match action {
            Do::EditTags => self.edit_tags(command),
            Do::LabelsAsText => self.labels_as_text(command),
        })
    }

    /// Edit tags: the marked files, or the focused one, read for the
    /// form off the input thread.
    fn edit_tags(&mut self, _command: &Command) -> Vec<Effect> {
        let side = self.active;
        let Some((places, _)) = self.frozen(side) else {
            let empty = self.panel(side).list().empty_text().to_owned();
            return vec![self.say(Message::status(empty))];
        };
        if places.iter().any(|p| p.local_path().is_none()) {
            return vec![self.say(Message::status(NOT_HERE))];
        }
        let job = self.next_job_id();
        let form = job.get();
        let line = match places.as_slice() {
            [one] => format!("Reading tags of {}", name_of(one)),
            many => format!(
                "Reading tags of {}",
                count(many.len() as u64, "file", "files")
            ),
        };
        let now = self.now();
        self.jobs.begin(job, JobKind::EditTags, line.clone(), now);
        self.tags.reads.insert(job, form);
        self.request(Request::Tags(Box::new(TagsAsk::Read { job, form, places })));
        vec![
            Effect::Redraw(Redraw::JobsLine),
            self.say(Message::status(line)),
        ]
    }

    /// The files read: what interrupted writes left said first, then each
    /// refusal, then the form on the files that can take tags.
    fn tags_read(
        &mut self,
        job: JobId,
        form: u64,
        files: Vec<TagsRead>,
        cancelled: bool,
    ) -> Vec<Effect> {
        self.tags.reads.remove(&job);
        let side = self.active;
        let mut effects = Vec::new();
        let mut lines = Vec::new();
        let mut refused = Vec::new();
        let mut form_files = Vec::new();
        for file in files {
            let name = name_of(&file.place);
            if !file.leftovers.is_empty() {
                lines.extend(file.leftovers.iter().cloned());
                lines.push(waits_line(&name));
                continue;
            }
            match file.result {
                Ok(tags) => form_files.push(FormFile {
                    place: file.place,
                    name,
                    tags,
                    hard_links: file.hard_links,
                    streams: file.streams,
                }),
                Err(line) => refused.push(line),
            }
        }
        lines.extend(refused.iter().cloned());
        let summary = if cancelled {
            "Tag reading cancelled.".to_owned()
        } else {
            format!(
                "Read tags of {}",
                count(form_files.len() as u64, "file", "files")
            )
        };
        self.jobs.finished(FinishedJob {
            job,
            kind: JobKind::EditTags,
            summary: summary.clone(),
            failed: refused,
            done: form_files.len() as u64,
            cancelled,
            ..FinishedJob::default()
        });
        effects.push(Effect::Redraw(Redraw::JobsLine));
        // The leftovers first, then the refusals (ruling R36).
        for line in lines {
            effects.push(self.say(Message::warning(line)));
        }
        if cancelled {
            effects.push(self.say(Message::info(summary)));
            return effects;
        }
        if form_files.is_empty() {
            effects.push(self.say(Message::info(NO_FILE)));
            return effects;
        }
        let form = TagForm {
            id: form,
            side,
            files: form_files,
            edits: Vec::new(),
        };
        effects.extend(self.show_tag_form(form, None));
        effects
    }

    /// The form's list.
    fn tag_form_list(form: &TagForm) -> ListModel {
        let mut rows: Vec<ListRow> = TagField::ALL
            .iter()
            .enumerate()
            .map(|(at, field)| ListRow::new(format!("field-{at}"), form.field_row(*field)))
            .collect();
        let (tags, _) = form.write_counts();
        let write = if tags == 0 {
            "Write: no tag changed yet".to_owned()
        } else {
            form.write_words()
        };
        rows.push(ListRow::new("write", write));
        let mut list = ListModel::new(form.title()).with_rows(rows);
        list.set_help(FORM_HELP);
        list
    }

    /// Opens the form, the focus on a row or the first.
    fn show_tag_form(&mut self, form: TagForm, focus: Option<&str>) -> Vec<Effect> {
        let mut list = Self::tag_form_list(&form);
        if let Some(focus) = focus {
            list.focus_id(focus);
        }
        self.open_organize(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::ACCEPT),
            },
            Wants::Tags(TagsWants::Form(Box::new(form))),
        )
    }

    /// Where the form's dialog is in the stack.
    fn tag_form_at(&self, id: u64) -> Option<usize> {
        self.opens.iter().rposition(|open| match &open.purpose {
            Purpose::Organize(wants) => {
                matches!(wants.as_ref(), Wants::Tags(TagsWants::Form(f)) if f.id == id)
            }
            _ => false,
        })
    }

    /// Back to the form with a new state: the dialogs above it closed,
    /// its list built again, the focus on a row.
    fn back_to_tag_form(&mut self, form: TagForm, focus: &str) -> Vec<Effect> {
        let Some(at) = self.tag_form_at(form.id) else {
            return self.show_tag_form(form, Some(focus));
        };
        let mut effects = Vec::new();
        while self.dialogs.len() > at + 1 {
            effects.extend(self.close_top());
        }
        let list = Self::tag_form_list(&form);
        if let Some(open) = self.opens.get_mut(at) {
            open.purpose =
                Purpose::Organize(Box::new(Wants::Tags(TagsWants::Form(Box::new(form)))));
        }
        if let Some((_, Dialog::Choose { list: shown, .. })) = self.dialogs.get_mut(at) {
            let position = shown.focus_index();
            *shown = list;
            if !shown.focus_id(focus)
                && let Some(position) = position
            {
                let last = shown.len().saturating_sub(1);
                shown.move_focus(Move::To(position.min(last)));
            }
        }
        effects.push(Effect::Redraw(Redraw::All));
        effects
    }

    /// Enter on a row of the form: a field's value to type, or the write.
    fn tag_form_row(&mut self, form: TagForm, row: &str) -> Vec<Effect> {
        if row == "write" {
            return self.ask_tag_write(form);
        }
        let Some(field) = row
            .strip_prefix("field-")
            .and_then(|n| n.parse::<usize>().ok())
            .and_then(|n| TagField::ALL.get(n).copied())
        else {
            return Vec::new();
        };
        let text = match form.shown(field) {
            Shown::Typed(value) | Shown::Same(value) => value.unwrap_or_default(),
            Shown::Several => String::new(),
        };
        let label = format!("{} for {}", field.label(), form.subject());
        let entry = EntryField::new(label, CompletionSource::None).with_text(text);
        self.open_organize(
            Dialog::edit(entry),
            Wants::Tags(TagsWants::Field {
                form: Box::new(form),
                field,
            }),
        )
    }

    /// A field's value typed: checked by the field's own rule (said
    /// alone, the field kept open), then kept for the write.
    fn tag_field_typed(&mut self, mut form: TagForm, field: TagField, text: &str) -> Vec<Effect> {
        let text = text.trim_matches(['\r', '\n']);
        let value = match field.check_tag_value(Some(text)) {
            Ok(value) => value,
            Err(rule) => return vec![self.say(Message::error(rule))],
        };
        form.edits.retain(|(f, _)| *f != field);
        let unchanged = form
            .files
            .iter()
            .all(|file| file.value(field) == value.as_deref());
        if !unchanged {
            form.edits.push((field, value.clone()));
        }
        let row = form.field_row(field);
        let notes: Vec<String> = value
            .as_deref()
            .map(|v| {
                form.files
                    .iter()
                    .filter_map(|file| file.tags.tag_cut_note(field, v))
                    .take(1)
                    .collect()
            })
            .unwrap_or_default();
        let at = TagField::ALL.iter().position(|f| *f == field).unwrap_or(0);
        let mut effects = self.back_to_tag_form(form, &format!("field-{at}"));
        effects.push(self.say(Message::info(row)));
        for note in notes {
            effects.push(self.say(Message::info(note)));
        }
        effects
    }

    /// The write row: what a file's copy would not keep, one line a file
    /// in the files' order; then every value; then the question, starting
    /// on No (ruling R34). Nothing is staged before the Yes.
    fn ask_tag_write(&mut self, form: TagForm) -> Vec<Effect> {
        let rows = form.write_rows();
        if rows.is_empty() {
            return vec![self.say(Message::info("No tag changed."))];
        }
        let mut listing: Vec<String> = form
            .files
            .iter()
            .enumerate()
            .filter(|(at, _)| rows.iter().any(|row| row.file == *at))
            .flat_map(|(_, file)| file.not_kept_lines())
            .collect();
        listing.extend(rows.iter().map(|row| form.write_row_words(row)));
        let question = with_default_no(Message::question(&form.write_words()));
        self.open_organize(
            Dialog::Confirm {
                question,
                listing,
                on_yes: Command::new(ids::YES),
            },
            Wants::Tags(TagsWants::Write(Box::new(form))),
        )
    }

    /// Yes: the form closes, and every file is staged off the input
    /// thread as one job Cancel stops.
    fn tag_write_confirmed(&mut self, form: TagForm) -> Vec<Effect> {
        let mut effects = Vec::new();
        if let Some(at) = self.tag_form_at(form.id) {
            while self.dialogs.len() > at {
                effects.extend(self.close_top());
            }
        }
        let (tags, files) = form.write_counts();
        let job = self.next_job_id();
        let swap_job = self.next_job_id();
        let line = match form.files.as_slice() {
            [one] => format!("Writing tags to {}", one.name),
            _ => format!("Writing tags to {}", count(files as u64, "file", "files")),
        };
        let now = self.now();
        self.jobs.begin(job, JobKind::EditTags, line.clone(), now);
        self.tags.staging.insert(job, TagStaging { tags, files });
        let trash_allowed = !self.tags.no_trash;
        self.request(Request::Tags(Box::new(TagsAsk::Stage {
            job,
            swap_job,
            files: form.changes(),
            trash_allowed,
        })));
        effects.push(Effect::Redraw(Redraw::JobsLine));
        effects.push(self.say(Message::status(line)));
        effects
    }

    /// Every file staged, or not: one swap job, or nothing swapped and
    /// the staged copies sent to the trash as one plan or named.
    #[allow(
        clippy::too_many_arguments,
        reason = "the note's fields, taken apart once"
    )]
    fn tags_staged(
        &mut self,
        job: JobId,
        swap_job: JobId,
        swaps: Vec<TagSwap>,
        refused: Vec<String>,
        copies: Vec<Place>,
        trash: bool,
        cancelled: bool,
    ) -> Vec<Effect> {
        let staging = self.tags.staging.remove(&job);
        let ok = refused.is_empty() && !cancelled && !swaps.is_empty();
        let summary = if ok {
            "Tags written and checked.".to_owned()
        } else if cancelled {
            "Tag write cancelled; nothing swapped.".to_owned()
        } else {
            format!(
                "Tags not written: {} refused.",
                count(refused.len() as u64, "file", "files")
            )
        };
        self.jobs.finished(FinishedJob {
            job,
            kind: JobKind::EditTags,
            summary: summary.clone(),
            failed: refused.clone(),
            done: if ok { swaps.len() as u64 } else { 0 },
            cancelled,
            ..FinishedJob::default()
        });
        let mut effects = vec![Effect::Redraw(Redraw::JobsLine)];
        if ok {
            let tags = staging.map_or(swaps.len(), |s| s.tags);
            let plan = joined_swap_plan(swap_job, &swaps);
            self.tags.writes.insert(
                swap_job,
                TagWrite {
                    swaps,
                    tags,
                    ended: false,
                },
            );
            effects.extend(self.run_plan(plan));
            return effects;
        }
        effects.push(self.say(Message::warning(summary)));
        for line in refused {
            effects.push(self.say(Message::warning(line)));
        }
        if copies.is_empty() {
            return effects;
        }
        if trash {
            let line = match copies.len() {
                1 => "The staged copy goes to the trash.".to_owned(),
                n => format!("{n} staged copies go to the trash."),
            };
            effects.push(self.say(Message::info(line)));
            let cleanup = self.next_job_id();
            let steps = copies
                .iter()
                .map(|place| Step::Trash {
                    place: place.clone(),
                })
                .collect();
            let plan = Plan::new(cleanup, JobKind::Trash, steps, ConflictPolicy::Skip);
            self.tags.cleanups.insert(cleanup, copies.len());
            effects.extend(self.run_plan(plan));
        } else {
            for copy in &copies {
                effects.push(self.say(Message::info(leftover_line(copy))));
            }
        }
        effects
    }

    /// The result lines of a job of this lane's that just ended, said in
    /// place of the report's summary (called from the shared
    /// `job_finished`, ruling R29); `None` for any other job.
    pub(super) fn tags_job_lines(&mut self, report: &JobReport) -> Option<Vec<String>> {
        if let Some(write) = self.tags.writes.get_mut(&report.job) {
            write.ended = true;
            let clean = report.failed.is_empty() && !report.cancelled && !report.stopped;
            if clean {
                let mut lines = vec![wrote_line(write.tags, write.swaps.len())];
                lines.extend(old_files_lines(&write.swaps));
                return Some(lines);
            }
            let (lines, whole) = stopped_lines(&write.swaps, report);
            if whole.is_empty() {
                self.tags.writes.remove(&report.job);
            } else {
                write.swaps = whole;
            }
            return Some(lines);
        }
        if let Some(swaps) = self.tags.undoing.remove(&report.job) {
            let refused: Vec<String> = swaps
                .iter()
                .filter_map(|swap| swap.tag_undo_refused(report))
                .collect();
            return (!refused.is_empty()).then_some(refused);
        }
        if let Some(copies) = self.tags.engine_undos.remove(&report.job) {
            let clean = report.failed.is_empty() && !report.cancelled;
            if !clean {
                return None;
            }
            let done = report.done.len() as u64;
            let mut lines = vec![format!(
                "Undid tag write: {}",
                count(done, "item is back", "items are back")
            )];
            lines.extend(copies.iter().map(|name| newer_copy_line(name)));
            return Some(lines);
        }
        self.tags.cleanups.remove(&report.job);
        None
    }

    /// Undo of a tag write (called from the shared `undo`, ruling R33):
    /// by the library's own undo of each swap while this session holds
    /// them, the last file first; after a restart by the engine's undo,
    /// which keeps the newer copy beside the old file and says so. `None`
    /// for any other record.
    pub(super) fn tags_undo(&mut self, record: &UndoRecord) -> Option<Vec<Effect>> {
        if is_tag_cleanup(record) {
            // The staged copies of a refused or cancelled write stay in
            // the trash: the record is dropped and nothing starts.
            self.undo.pop();
            return Some(vec![self.say(Message::info(CLEANUP_NOT_UNDONE))]);
        }
        if record.kind != Some(JobKind::EditTags) {
            return None;
        }
        let side = self.active;
        let held = record.job.and_then(|job| self.tags.writes.remove(&job));
        let job = self.next_job_id();
        match held {
            Some(write) => {
                self.undo.pop();
                let plan = joined_undo_plan(job, &write.swaps);
                self.flows.insert(
                    job,
                    Flow {
                        side,
                        note: None,
                        then: Then::Undid(Some(JobKind::EditTags)),
                        confirm: false,
                        kind: JobKind::Undo,
                    },
                );
                self.tags.undoing.insert(job, write.swaps);
                Some(self.run_plan(plan))
            }
            None => {
                // The engine's own undo (lane P6B's fix): the old file
                // back under its name, the newer copy kept beside it.
                self.flows.insert(
                    job,
                    Flow {
                        side,
                        note: None,
                        then: Then::Report,
                        confirm: false,
                        kind: JobKind::Undo,
                    },
                );
                self.tags.engine_undos.insert(job, newer_copies(record));
                self.request(Request::PlanUndo {
                    job,
                    record: Box::new(record.clone()),
                });
                Some(Vec::new())
            }
        }
    }

    /// The purpose's name of one of these dialogs, for the window's test
    /// of every purpose.
    pub(super) fn tags_purpose(wants: &TagsWants) -> &'static str {
        wants.purpose()
    }

    /// Enter or a typed answer in one of these dialogs.
    pub(super) fn tags_accept(
        &mut self,
        wants: TagsWants,
        row: Option<String>,
        text: &str,
    ) -> Vec<Effect> {
        match wants {
            TagsWants::Form(form) => match row {
                Some(row) => self.tag_form_row(*form, &row),
                None => Vec::new(),
            },
            TagsWants::Field { form, field } => self.tag_field_typed(*form, field, text),
            TagsWants::Write(_) | TagsWants::LabelsDone(_) | TagsWants::LabelsChange(_) => {
                self.dialog_escape()
            }
        }
    }

    /// Yes to one of these questions (the write).
    pub(super) fn tags_yes(&mut self, wants: TagsWants) -> Vec<Effect> {
        match wants {
            TagsWants::Write(form) => self.tag_write_confirmed(*form),
            TagsWants::LabelsDone(buffer) => match buffer.place.clone() {
                Some(place) => {
                    self.request(Request::Tags(Box::new(TagsAsk::ReadLabelsBuffer {
                        id: buffer.id,
                        place,
                    })));
                    Vec::new()
                }
                None => Vec::new(),
            },
            TagsWants::LabelsChange(change) => self.labels_change_confirmed(*change),
            TagsWants::Form(_) | TagsWants::Field { .. } => Vec::new(),
        }
    }

    /// Escape on one of these dialogs, after it closed.
    pub(super) fn tags_escape(&mut self, wants: TagsWants) -> Vec<Effect> {
        match wants {
            TagsWants::Form(_) => vec![self.say(Message::info("Nothing written."))],
            TagsWants::Write(_) => vec![self.say(Message::info("Nothing written yet."))],
            TagsWants::Field { .. } => Vec::new(),
            TagsWants::LabelsDone(_) | TagsWants::LabelsChange(_) => {
                vec![self.say(Message::info(LABELS_KEPT))]
            }
        }
    }

    /// What the runtime answered a [`crate::tags_ui::TagsAsk`].
    pub(super) fn tags_note(&mut self, note: TagsNote) -> Vec<Effect> {
        match note {
            TagsNote::Read {
                job,
                form,
                files,
                cancelled,
            } => self.tags_read(job, form, files, cancelled),
            TagsNote::Staged {
                job,
                swap_job,
                swaps,
                refused,
                copies,
                trash,
                cancelled,
            } => self.tags_staged(job, swap_job, swaps, refused, copies, trash, cancelled),
            TagsNote::LabelsBufferWritten { id, result } => self.labels_buffer_written(id, result),
            TagsNote::LabelsBufferRead { id, result } => self.labels_buffer_read(id, result),
        }
    }

    // ----- Edit labels as text (ruling R35) -----

    /// Edit labels as text: one line a file in the text editor, through
    /// a buffer in the state folder, then the "Done editing?" question.
    /// The same files again open the buffer not yet read, edits kept.
    fn labels_as_text(&mut self, _command: &Command) -> Vec<Effect> {
        let side = self.active;
        let Some((places, _)) = self.frozen(side) else {
            let empty = self.panel(side).list().empty_text().to_owned();
            return vec![self.say(Message::status(empty))];
        };
        let mut effects = Vec::new();
        let mut files = Vec::new();
        let mut comma = 0;
        let mut odd_name = 0;
        for place in places {
            let Some(name) = place.name().map(str::to_owned) else {
                continue;
            };
            if name.chars().any(char::is_control) {
                odd_name += 1;
                continue;
            }
            if self
                .organize
                .labels
                .labels_of(&place)
                .iter()
                .any(|l| l.contains(','))
            {
                comma += 1;
                continue;
            }
            files.push((place, name));
        }
        if comma > 0 {
            effects.push(self.say(Message::warning(left_out_line(LEFT_COMMA, comma))));
        }
        if odd_name > 0 {
            effects.push(self.say(Message::warning(left_out_line(LEFT_BREAK, odd_name))));
        }
        if files.is_empty() {
            effects.push(self.say(Message::info("No file to list as text.")));
            return effects;
        }
        let kept = self
            .tags
            .labels
            .values()
            .find(|buffer| buffer.files == files && buffer.place.is_some())
            .cloned();
        if let Some(buffer) = kept {
            effects.extend(self.open_labels_editor(buffer));
            return effects;
        }
        let id = self.next_job_id().get();
        let lines: Vec<(String, Vec<String>)> = files
            .iter()
            .map(|(place, name)| (name.clone(), self.organize.labels.labels_of(place).to_vec()))
            .collect();
        let text = labels_text(&lines);
        self.tags.labels.insert(
            id,
            LabelsBuffer {
                id,
                side,
                files,
                place: None,
            },
        );
        self.request(Request::Tags(Box::new(TagsAsk::WriteLabelsBuffer {
            id,
            text,
        })));
        effects
    }

    /// The buffer written: the editor on it, and the question.
    fn labels_buffer_written(&mut self, id: u64, result: Result<Place, String>) -> Vec<Effect> {
        let place = match result {
            Ok(place) => place,
            Err(cause) => {
                self.tags.labels.remove(&id);
                let line = format!("Labels not written for the editor: {cause}.");
                return vec![self.say(Message::error(line))];
            }
        };
        let Some(buffer) = self.tags.labels.get_mut(&id) else {
            return Vec::new();
        };
        buffer.place = Some(place);
        let buffer = buffer.clone();
        self.open_labels_editor(buffer)
    }

    /// The editor on the buffer, and the question that waits for it,
    /// whether or not the editor's program waits.
    fn open_labels_editor(&mut self, buffer: LabelsBuffer) -> Vec<Effect> {
        let Some(place) = buffer.place.clone() else {
            return Vec::new();
        };
        let mut spawn = self.spawn_for(buffer.side, SpawnKind::Editor(place.clone()));
        spawn.cursor = Some(place.clone());
        spawn.selection = vec![place];
        self.request(Request::Spawn(Box::new(spawn)));
        let question = with_default_no(Message::question(DONE_EDITING));
        self.open_organize(
            Dialog::Confirm {
                question,
                listing: Vec::new(),
                on_yes: Command::new(ids::YES),
            },
            Wants::Tags(TagsWants::LabelsDone(Box::new(buffer))),
        )
    }

    /// The buffer read back: refused whole with the line that is wrong,
    /// the edits kept; or the files that change listed and asked.
    fn labels_buffer_read(&mut self, id: u64, result: Result<String, String>) -> Vec<Effect> {
        let Some(buffer) = self.tags.labels.get(&id).cloned() else {
            return Vec::new();
        };
        let text = match result {
            Ok(text) => text,
            Err(cause) => {
                let line = format!("Labels not read: {cause}.");
                return vec![self.say(Message::error(line))];
            }
        };
        let names: Vec<String> = buffer.files.iter().map(|(_, name)| name.clone()).collect();
        let read = match read_labels_text(&names, &text) {
            Ok(read) => read,
            Err(line) => {
                return vec![
                    self.say(Message::error(line)),
                    self.say(Message::info(LABELS_KEPT)),
                ];
            }
        };
        let mut sets = Vec::new();
        let mut rows = Vec::new();
        for ((place, name), new) in buffer.files.iter().zip(read) {
            let now = self.organize.labels.labels_of(place).to_vec();
            let same = now.len() == new.len()
                && now
                    .iter()
                    .all(|l| new.iter().any(|n| n.eq_ignore_ascii_case(l)));
            if !same {
                rows.push(labels_change_row(name, &now, &new));
                sets.push((place.clone(), new));
            }
        }
        let line = labels_read_line(sets.len(), buffer.files.len());
        if sets.is_empty() {
            self.labels_buffer_done(id);
            return vec![self.say(Message::info(line))];
        }
        let one = match sets.as_slice() {
            [(place, _)] => Some(name_of(place)),
            _ => None,
        };
        let question = format!(
            "Change labels on {}",
            count(sets.len() as u64, "file", "files")
        );
        let question = with_default_no(Message::question(&question));
        let mut effects = vec![self.say(Message::info(line))];
        effects.extend(self.open_organize(
            Dialog::Confirm {
                question,
                listing: rows,
                on_yes: Command::new(ids::YES),
            },
            Wants::Tags(TagsWants::LabelsChange(Box::new(LabelsChange {
                buffer,
                sets,
                one,
            }))),
        ));
        effects
    }

    /// A buffer read and used, or found to change nothing: forgotten, and
    /// its file removed from the state folder.
    fn labels_buffer_done(&mut self, id: u64) {
        if let Some(buffer) = self.tags.labels.remove(&id)
            && let Some(place) = buffer.place
        {
            self.request(Request::Tags(Box::new(TagsAsk::DropLabelsBuffer { place })));
        }
    }

    /// Yes: every file's labels set as read, as one change with one undo.
    fn labels_change_confirmed(&mut self, change: LabelsChange) -> Vec<Effect> {
        self.labels_buffer_done(change.buffer.id);
        let places = change.sets.iter().map(|(place, _)| place.clone()).collect();
        self.change_labels(
            change.buffer.side,
            LabelChange::Exact(change.sets),
            places,
            change.one,
        )
    }
}

/// The swaps of every write this session holds, by job: for tests.
#[cfg(test)]
pub(super) fn held_writes(app: &App) -> HashMap<JobId, usize> {
    app.tags
        .writes
        .iter()
        .map(|(job, write)| (*job, write.swaps.len()))
        .collect()
}

#[cfg(test)]
mod tests;
