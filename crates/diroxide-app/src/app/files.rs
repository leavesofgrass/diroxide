//! The file operations through the job engine: copy and move to the other
//! panel or a place picked from a list, make folder, rename (several
//! marked entries one after another), duplicate, the trash with its "no
//! trash here" question and a separate permanent delete, permanent delete,
//! undo, the file clipboard, and every job's plan, confirmation, progress,
//! questions and result.
//!
//! The order is always the same: the selection is frozen, the engine plans
//! without touching anything, the plan is shown (every path, hidden
//! characters spelled out, the count in words, the question starting on
//! No), and the very plan that was shown runs on Yes. A refresh while the
//! question is open cannot change what Yes does.

use std::sync::Arc;

use diroxide_core::format::count;
use diroxide_core::{
    Command, ConflictAction, Effect, JobId, JobKind, JobOrigin, JobRequest, ListModel, ListRow,
    Message, Place, Redraw, Side, catalog,
};
use diroxide_ops::{JobProgress, JobReport, OpsError, Plan, Preflight, Step};

use super::plugin_lists::{under_list_row, under_list_words};
use super::{App, Flow, Purpose, Then, capitalized};
use crate::commands::ids;
use crate::dialog::{Dialog, with_default_no};
use crate::entry::{Candidate, CompletionSource, EntryField};
use crate::jobs::{FinishedJob, SIGHTED_INTERVAL_MS};
use crate::panel::{Load, place_leaf};
use crate::request::{AskId, Question, Reply, Request};
use crate::state;

/// The file clipboard of alpha.1: internal only (the owner's answer 74).
/// A cut is pending until it is pasted; a copy stays for the next paste.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clipboard {
    /// What was copied or cut.
    pub places: Vec<Place>,
    /// Whether a paste moves them.
    pub cut: bool,
}

/// The line said when a job starts, the verb first: "Copy started: 3
/// items to Backup".
fn start_line(plan: &Plan) -> String {
    let head = match plan.kind {
        JobKind::Copy => "Copy",
        JobKind::Move => "Move",
        JobKind::Trash => "Trash",
        JobKind::DeletePermanently => "Delete",
        JobKind::Duplicate => "Duplicate",
        JobKind::Rename => "Rename",
        JobKind::MakeFolder => "Make folder",
        JobKind::Undo => "Undo",
        JobKind::Split => "Split",
        JobKind::Join => "Join",
        JobKind::Link => "Link",
        JobKind::SetAttributes => "Change permissions",
        JobKind::SetTimes => "Change times",
        JobKind::Restore => "Restore",
        JobKind::Purge => "Delete for good",
        // Alpha 6's three editors' jobs (lanes XA, GA and FA).
        JobKind::EditExtended => "Attribute edit",
        JobKind::EditTags => "Tag write",
        JobKind::Deduplicate => "Duplicates job",
        _ => "Job",
    };
    let items = count(plan.entries(), "item", "items");
    let to = plan
        .facts
        .destination
        .as_ref()
        .map(|d| format!(" to {}", place_leaf(d)))
        .unwrap_or_default();
    format!("{head} started: {items}{to}")
}

/// The confirmation's lines, in order (W1b's notes): the frozen
/// selection's note first, the summary, the unusual things, each
/// preflight's lines, the listing grouped by folder, and the honest
/// sentence of a permanent delete.
fn confirmation_lines(plan: &Plan) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(note) = &plan.note {
        lines.push(note.clone());
    }
    lines.push(plan.summary());
    if let Some(unusual) = plan.unusual() {
        lines.push(unusual);
    }
    for question in &plan.facts.questions {
        // A remote volume is named by its host: "Not enough room on
        // build:" (R25, 3.4).
        lines.extend(crate::runtime::question_lines(question));
    }
    for (place, reason) in &plan.facts.left_out {
        lines.push(format!(
            "Left out: {}, {reason}",
            diroxide_core::names::spell_out(place.name().unwrap_or_default())
        ));
    }
    for group in plan.groups() {
        lines.push(group.title);
        lines.extend(group.lines);
    }
    if let Some(caution) = plan.caution() {
        lines.push(caution.to_owned());
    }
    // What a split, a join or a change of permissions will do, in its own
    // rows (W2c's notes): "12 parts of 20 MB, the last 3.1 MB".
    if let Some(split) = &plan.facts.split {
        lines.extend(split.rows());
        lines.extend(
            split
                .files
                .iter()
                .map(diroxide_ops::SplitFile::details_line),
        );
    }
    if let Some(join) = &plan.facts.join {
        lines.extend(join.rows());
    }
    if let Some(attributes) = &plan.facts.attributes {
        lines.extend(attributes.rows.iter().cloned());
    }
    lines
}

/// The plan's question with a copy's or a move's destination named by its
/// folder's own name, so the question keeps its fact inside 40 cells
/// ("Copy 3 items to Backup, 312 bytes? y or n"); the listing under it
/// still says the whole path first.
fn short_question(plan: &Plan) -> Message {
    let question = plan.question();
    if !matches!(plan.kind, JobKind::Copy | JobKind::Move) || plan.facts.typed.is_some() {
        return question;
    }
    let destination = plan.facts.destination.clone().or_else(|| {
        plan.steps.iter().find_map(|step| match step {
            Step::Copy { to, .. } | Step::Move { to, .. } => to.parent(),
            _ => None,
        })
    });
    let Some(destination) = destination else {
        return question;
    };
    let Some(leaf) = destination.name() else {
        return question;
    };
    let full = diroxide_core::names::spell_out(&destination.to_string()).into_owned();
    let leaf = diroxide_core::names::spell_out(leaf).into_owned();
    Message {
        text: question
            .text
            .replacen(&format!(" to {full}"), &format!(" to {leaf}"), 1),
        ..question
    }
}

/// The word before the destination's name in a plan's question, or `None`
/// when that question names no destination (Split and Join).
fn word_before_folder(kind: JobKind) -> Option<&'static str> {
    matches!(kind, JobKind::Copy | JobKind::Move | JobKind::Link).then_some("to")
}

/// What a plan is on, when its request was not seen: "12 items to
/// build", "3 items".
fn plan_object(plan: &Plan) -> String {
    let items = count(plan.entries(), "item", "items");
    match &plan.facts.destination {
        Some(to) => format!("{items} to {}", place_leaf(to)),
        None => items,
    }
}

/// "name: reason" rows for the job history.
fn named(places: &[(Place, String)]) -> Vec<String> {
    places
        .iter()
        .map(|(place, reason)| {
            let name = place
                .name()
                .map_or_else(|| place.to_string(), str::to_owned);
            format!("{}: {reason}", diroxide_core::names::display_name(&name))
        })
        .collect()
}

impl App {
    /// The marked entries, or the focused one, frozen now: their places,
    /// and the plan's first line when the focused row is not among them.
    pub(super) fn frozen(&self, side: Side) -> Option<(Vec<Place>, Option<String>)> {
        let panel = self.panel(side);
        let frozen = panel.list().freeze();
        if frozen.ids.is_empty() {
            return None;
        }
        let sources = frozen
            .ids
            .iter()
            .filter_map(|id| panel.place().join(id).ok())
            .collect();
        Some((sources, frozen.focus_note()))
    }

    fn nothing_here(&mut self, side: Side) -> Vec<Effect> {
        let empty = self.panel(side).list().empty_text().to_owned();
        vec![self.say(Message::status(empty))]
    }

    /// Asks the engine for a plan; what happens next is the flow's.
    pub(super) fn plan_job(
        &mut self,
        side: Side,
        mut request: JobRequest,
        note: Option<String>,
        then: Then,
        confirm: bool,
    ) -> Vec<Effect> {
        self.note_job_over_list(request.id, side);
        // Delete, Rename and Make folder inside a zip rewrite it (lane AW).
        if let Some(effects) = self.rewrite_instead(side, &request, note.clone()) {
            return effects;
        }
        // A new job's error policy is the setting's unless its request
        // named one (R25 N9).
        if request.errors.is_ask() {
            request.errors = self.settings.jobs.on_errors.policy();
        }
        self.note_job_facts(&request);
        self.flows.insert(
            request.id,
            Flow {
                side,
                note,
                then,
                confirm,
                kind: request.kind,
            },
        );
        self.request(Request::Plan(Box::new(request)));
        Vec::new()
    }

    pub(super) fn copy_or_move(&mut self, kind: JobKind) -> Vec<Effect> {
        let side = self.active;
        let Some((sources, note)) = self.frozen(side) else {
            return self.nothing_here(side);
        };
        let destination = self.panel(side.other()).place().clone();
        self.copy_or_move_to(side, kind, sources, note, destination)
    }

    pub(super) fn copy_or_move_to(
        &mut self,
        side: Side,
        kind: JobKind,
        sources: Vec<Place>,
        note: Option<String>,
        destination: Place,
    ) -> Vec<Effect> {
        let archive = diroxide_core::PlaceKind::Archive;
        let from_archive = self.panel(side).place().kind() == archive;
        let into_archive = destination.kind() == archive;
        // Out of an archive, a copy is an unpack of those members: one pass
        // over a sequential archive, whatever the count. A move out of one
        // is refused: an archive is read only here.
        if from_archive && !into_archive {
            if kind == JobKind::Copy {
                return self.copy_out(side, sources, note, destination);
            }
            return vec![self.say(Message::error(super::archive::READ_ONLY))];
        }
        // The same folder twice, or once here and once under a list.
        let leaf = place_leaf(&destination);
        let shown = if self.goes_under_list(&destination) {
            format!("{leaf} is under the list")
        } else {
            format!("both panels show {leaf}")
        };
        if destination == *self.panel(side).place() && kind == JobKind::Move {
            let text = format!("Move needs another folder: {shown}.");
            return vec![self.say(Message::info(text))];
        }
        if destination == *self.panel(side).place() {
            let mut text = format!("Copy needs another folder: {shown}.");
            // Duplicate is refused inside an archive, so it is not named.
            if !into_archive {
                text.push_str(" Duplicate makes copies here.");
            }
            return vec![self.say(Message::info(text))];
        }
        // Into an archive: the files are added to the zip (lane AR2).
        if into_archive {
            let moving = kind == JobKind::Move;
            return self.add_instead(side, moving, sources, note, &destination, Then::Report);
        }
        let job = self.next_job_id();
        let request = JobRequest::new(job, kind, sources).to(destination);
        let confirm = match kind {
            JobKind::Move => self.settings.confirm.move_items,
            _ => self.settings.confirm.copy,
        };
        self.plan_job(side, request, note, Then::Report, confirm)
    }

    /// Copy or move to a place picked from a list: recent destinations
    /// first, then the other panel, then the places used most.
    pub(super) fn pick_destination(&mut self, kind: JobKind) -> Vec<Effect> {
        let side = self.active;
        let targets = self.panel(side).targets().len() as u64;
        if targets == 0 {
            return self.nothing_here(side);
        }
        let verb = if kind == JobKind::Move {
            "Move"
        } else {
            "Copy"
        };
        let label = format!("{verb} {} to", count(targets, "item", "items"));
        let field = EntryField::new(label, CompletionSource::Places)
            .with_history(state::keys::DESTINATIONS);
        let mut effects =
            self.open_dialog(Dialog::edit(field), Purpose::PickDestination { side, kind });
        effects.extend(self.refresh_candidates());
        effects
    }

    /// The candidates for a place field: recent destinations first (for
    /// the picker), the other panel, the places, then the folders used
    /// most.
    pub(super) fn place_candidates(&self, side: Side, destinations: bool) -> Vec<Candidate> {
        let mut out: Vec<Candidate> = Vec::new();
        let mut push = |text: String, kind: String| {
            if !out.iter().any(|c| c.text == text) {
                out.push(Candidate::new(text, kind));
            }
        };
        // Bookmarks first (W3l), so a place that is one keeps that kind.
        for candidate in self.bookmark_place_candidates() {
            push(candidate.text, candidate.kind);
        }
        if destinations {
            for entry in self.history_of(state::keys::DESTINATIONS) {
                push(entry, "recent destination".to_owned());
            }
            push(
                self.panel(side.other()).place().to_string(),
                if self.folder_under_list(side.other()) {
                    "other panel, under the list".to_owned()
                } else {
                    "other panel".to_owned()
                },
            );
        }
        if let Some(home) = &self.home {
            push(home.to_string(), "home folder".to_owned());
        }
        // The volumes the Volumes list read, each with a place (R25 3.6;
        // lane A3): their rows say "Volume" first.
        for volume in self.volume_rows() {
            if let Some(place) = &volume.place {
                push(place.to_string(), format!("volume {}", volume.words()));
            }
        }
        // The Sites group (R25 commit 78): each site its kind first, then
        // its state word, the plugin that offers it last.
        for site in &self.sites {
            let mut kind = format!("site {}, {}", site.name, site.state);
            if let Some(detail) = &site.detail {
                kind.push_str(&format!(", {detail}"));
            }
            kind.push_str(&format!(", by {}", site.plugin));
            push(site.place.to_string(), kind);
        }
        for place in &self.places {
            push(place.place.to_string(), place.words.clone());
        }
        // The trash browser, from the go-to-place list (lane A3).
        if !destinations {
            push(
                super::nav::TRASH_ROW.to_owned(),
                "the trash browser".to_owned(),
            );
        }
        let now = self.now().unix_seconds();
        for visit in self.visits.ranked(now).into_iter().take(50) {
            push(
                visit.place.to_string(),
                format!("visited {}", count(u64::from(visit.count), "time", "times")),
            );
        }
        out
    }

    pub(super) fn destination_chosen(
        &mut self,
        side: Side,
        kind: JobKind,
        text: &str,
    ) -> Vec<Effect> {
        let destination = match self.typed_place(side, text) {
            Ok(place) => place,
            Err(message) => return vec![self.say(message)],
        };
        let Some((sources, note)) = self.frozen(side) else {
            return self.nothing_here(side);
        };
        self.remember(state::keys::DESTINATIONS, &destination.to_string());
        self.copy_or_move_to(side, kind, sources, note, destination)
    }

    /// Make folder: a command with a `name` makes it; otherwise the name
    /// prompt opens.
    pub(super) fn make_folder(&mut self, command: &Command) -> Vec<Effect> {
        let side = self.active;
        if let Some(name) = command.text("name") {
            let name = name.to_owned();
            return self.make_folder_named(side, &name);
        }
        let label = format!("New folder in {}", place_leaf(self.panel(side).place()));
        let field =
            EntryField::new(label, CompletionSource::None).with_history(state::keys::MAKE_FOLDER);
        self.open_dialog(Dialog::edit(field), Purpose::MakeFolder(side))
    }

    /// Checks a new name against the place's rules: a name the place
    /// refuses is said in words and nothing is made.
    pub(super) fn name_refusal(&self, side: Side, name: &str, old: Option<&str>) -> Option<String> {
        let rules = match self.panel(side).capabilities() {
            Some(caps) => diroxide_vfs::NameRules::from_capabilities(&caps),
            None => diroxide_vfs::NameRules::native(),
        };
        let siblings: Vec<&str> = self
            .panel(side)
            .names()
            .into_iter()
            .filter(|n| Some(*n) != old)
            .collect();
        let issues = diroxide_vfs::check_name_with(name, &siblings, &rules);
        issues
            .iter()
            .find(|issue| issue.refused(&rules))
            .or_else(|| {
                issues
                    .iter()
                    .find(|issue| matches!(issue, diroxide_vfs::NameIssue::TrailingDotOrSpace))
            })
            .map(diroxide_vfs::NameIssue::line)
    }

    pub(super) fn make_folder_named(&mut self, side: Side, name: &str) -> Vec<Effect> {
        let name = name.trim_matches(['\r', '\n']).to_owned();
        if let Some(line) = self.name_refusal(side, &name, None) {
            return vec![self.say(Message::error(format!("{line}. Nothing was made.")))];
        }
        self.remember(state::keys::MAKE_FOLDER, &name);
        let job = self.next_job_id();
        let request = JobRequest::new(job, JobKind::MakeFolder, Vec::new())
            .to(self.panel(side).place().clone())
            .named(name.clone());
        self.plan_job(side, request, None, Then::MadeFolder(name), false)
    }

    pub(super) fn trash(&mut self) -> Vec<Effect> {
        let side = self.active;
        let Some((sources, note)) = self.frozen(side) else {
            return self.nothing_here(side);
        };
        let job = self.next_job_id();
        let request = JobRequest::new(job, JobKind::Trash, sources);
        let confirm = self.settings.confirm.trash;
        self.plan_job(side, request, note, Then::Report, confirm)
    }

    pub(super) fn delete_permanently(&mut self) -> Vec<Effect> {
        let side = self.active;
        let Some((sources, note)) = self.frozen(side) else {
            return self.nothing_here(side);
        };
        let job = self.next_job_id();
        let request = JobRequest::new(job, JobKind::DeletePermanently, sources);
        self.plan_job(side, request, note, Then::Report, true)
    }

    /// Rename: the focused entry (R10); the name prompt opens with the
    /// name in it and the cursor before the extension. Several marked
    /// entries open Batch rename (alpha 5, question 132). A command with
    /// a `name` renames the focused entry.
    pub(super) fn rename(&mut self, command: &Command) -> Vec<Effect> {
        let side = self.active;
        let targets = self.panel(side).targets();
        let Some((first, rest)) = targets.split_first() else {
            return self.nothing_here(side);
        };
        if let Some(name) = command.text("name")
            && rest.is_empty()
        {
            let name = name.to_owned();
            return self.rename_answer(side, first.clone(), Vec::new(), Vec::new(), &name);
        }
        // Several marked and no name: Batch rename (question 132); Rename
        // one by one is its own command.
        if !rest.is_empty() && command.text("name").is_none() {
            return self.batch_rename(command);
        }
        self.rename_prompt(side, first.clone(), rest.to_vec(), Vec::new())
    }

    pub(super) fn rename_prompt(
        &mut self,
        side: Side,
        current: Place,
        rest: Vec<Place>,
        done: Vec<(Place, String)>,
    ) -> Vec<Effect> {
        let name = current.name().unwrap_or_default().to_owned();
        let shown = diroxide_core::names::display_name(&name).into_owned();
        let label = format!("Rename {shown} to");
        let mut field = EntryField::new(label, CompletionSource::None)
            .with_text(name.clone())
            .with_history(state::keys::RENAME);
        let (_, extension) = diroxide_core::names::split_extension(&name);
        if !extension.is_empty() && extension.len() < name.len() {
            for _ in 0..extension.chars().count() {
                field.left();
            }
        }
        self.open_dialog(
            Dialog::edit(field),
            Purpose::Rename {
                side,
                current,
                rest,
                done,
            },
        )
    }

    /// One rename answered: checked, then the next entry, or the job.
    pub(super) fn rename_answer(
        &mut self,
        side: Side,
        current: Place,
        rest: Vec<Place>,
        mut done: Vec<(Place, String)>,
        text: &str,
    ) -> Vec<Effect> {
        let old = current.name().unwrap_or_default().to_owned();
        let new = text.trim_matches(['\r', '\n']).to_owned();
        if new != old {
            if let Some(line) = self.name_refusal(side, &new, Some(&old)) {
                let mut effects =
                    vec![self.say(Message::error(format!("{line}. Nothing renamed.")))];
                effects.extend(self.rename_prompt(side, current, rest, done));
                return effects;
            }
            self.remember(state::keys::RENAME, &new);
            done.push((current, new));
        }
        if let Some((next, more)) = rest.split_first() {
            return self.rename_prompt(side, next.clone(), more.to_vec(), done);
        }
        if done.is_empty() {
            return vec![self.say(Message::info("Name unchanged. Nothing renamed."))];
        }
        self.rename_finish(side, done)
    }

    /// The renames answered so far, as one job.
    pub(super) fn rename_finish(&mut self, side: Side, done: Vec<(Place, String)>) -> Vec<Effect> {
        if done.is_empty() {
            return vec![self.say(Message::info("Nothing renamed."))];
        }
        let pairs: Vec<(String, String)> = done
            .iter()
            .map(|(place, new)| (place.name().unwrap_or_default().to_owned(), new.clone()))
            .collect();
        let job = self.next_job_id();
        let request = JobRequest::new(job, JobKind::Rename, Vec::new()).renaming(done);
        self.plan_job(side, request, None, Then::Renamed(pairs), false)
    }

    /// Duplicate: each marked entry in turn, beside itself, under a name
    /// that is free ("report (2).pdf"), the prompt filled with it.
    pub(super) fn duplicate(&mut self) -> Vec<Effect> {
        let side = self.active;
        let targets = self.panel(side).targets();
        let Some((first, rest)) = targets.split_first() else {
            return self.nothing_here(side);
        };
        self.duplicate_prompt(side, first.clone(), rest.to_vec())
    }

    pub(super) fn duplicate_prompt(
        &mut self,
        side: Side,
        current: Place,
        rest: Vec<Place>,
    ) -> Vec<Effect> {
        let name = current.name().unwrap_or_default().to_owned();
        let free = diroxide_vfs::names::unused_name(&name, &self.panel(side).names())
            .unwrap_or_else(|| name.clone());
        let label = format!("Duplicate {} as", diroxide_core::names::display_name(&name));
        let field = EntryField::new(label, CompletionSource::None)
            .with_text(free)
            .with_history(state::keys::DUPLICATE);
        self.open_dialog(
            Dialog::edit(field),
            Purpose::Duplicate {
                side,
                current,
                rest,
            },
        )
    }

    pub(super) fn duplicate_answer(
        &mut self,
        side: Side,
        current: Place,
        rest: Vec<Place>,
        text: &str,
    ) -> Vec<Effect> {
        let new = text.to_owned();
        let mut effects = Vec::new();
        if let Some(line) = self.name_refusal(side, &new, None) {
            effects.push(self.say(Message::error(format!("{line}. Nothing duplicated."))));
            effects.extend(self.duplicate_prompt(side, current, rest));
            return effects;
        }
        let job = self.next_job_id();
        let request = JobRequest::new(job, JobKind::Duplicate, vec![current]).named(new);
        effects.extend(self.plan_job(side, request, None, Then::Report, false));
        if let Some((next, more)) = rest.split_first() {
            effects.extend(self.duplicate_prompt(side, next.clone(), more.to_vec()));
        }
        effects
    }

    pub(super) fn undo(&mut self) -> Vec<Effect> {
        // A removed internet mark is an undo record of its own, with its
        // extended items (lane AF), so it is undone as any job's.
        // A label change newer than the last job is undone first (W3l).
        if let Some(effects) = self.undo_label_change() {
            return effects;
        }
        let Some(record) = self.undo.last().cloned() else {
            return vec![self.say(Message::info("Nothing to undo"))];
        };
        // A tag write is undone by its own plan while this session still
        // holds its swap (ruling R33); otherwise by the engine's, below.
        if let Some(effects) = self.tags_undo(&record) {
            return effects;
        }
        let side = self.active;
        let job = self.next_job_id();
        self.flows.insert(
            job,
            Flow {
                side,
                note: None,
                then: Then::Undid(record.kind),
                confirm: false,
                kind: JobKind::Undo,
            },
        );
        self.request(Request::PlanUndo {
            job,
            record: Box::new(record),
        });
        Vec::new()
    }

    /// Copy or cut to the file clipboard: the marks, or the focused row.
    pub(super) fn clip(&mut self, cut: bool) -> Vec<Effect> {
        let side = self.active;
        let Some((places, _)) = self.frozen(side) else {
            return self.nothing_here(side);
        };
        let items = places.len() as u64;
        self.clipboard = Some(Clipboard { places, cut });
        let paste = self.key(&ids::CLIPBOARD_PASTE);
        let message = if cut {
            crate::messages::cut_pending(items, &paste)
        } else {
            crate::messages::copied_to_clipboard(items, &paste)
        };
        vec![self.say(message)]
    }

    /// Paste into the active panel's folder: a copy stays on the
    /// clipboard; a cut moves and leaves it empty.
    pub(super) fn paste(&mut self) -> Vec<Effect> {
        let Some(clipboard) = self.clipboard.clone() else {
            return vec![self.say(Message::info("The file clipboard is empty"))];
        };
        let side = self.active;
        let destination = self.panel(side).place().clone();
        let into_archive = destination.kind() == diroxide_core::PlaceKind::Archive;
        if !into_archive
            && !clipboard.cut
            && let Some(first) = clipboard.places.first()
            && let Some((container, _)) = first.archive()
        {
            // Copies out of one archive: an unpack of those members.
            let container = container.clone();
            let request = clipboard
                .places
                .iter()
                .all(|p| p.archive().is_some_and(|(c, _)| *c == container));
            if request {
                return self.copy_out(side, clipboard.places, None, destination);
            }
        }
        if clipboard
            .places
            .iter()
            .all(|p| p.parent().as_ref() == Some(&destination))
        {
            let text = if clipboard.cut {
                "Nothing to paste: these items are already here."
            } else if into_archive {
                // Duplicate is refused inside an archive, so it is not named.
                "These items are already here."
            } else {
                "These items are already here. Duplicate makes copies here."
            };
            return vec![self.say(Message::info(text))];
        }
        let then = if clipboard.cut {
            Then::ClearClipboard
        } else {
            Then::Report
        };
        // Into an archive: the files are added to the zip (lane AR2).
        if into_archive {
            let (cut, places) = (clipboard.cut, clipboard.places);
            return self.add_instead(side, cut, places, None, &destination, then);
        }
        let kind = if clipboard.cut {
            JobKind::Move
        } else {
            JobKind::Copy
        };
        let job = self.next_job_id();
        let request = JobRequest::new(job, kind, clipboard.places).to(destination);
        let confirm = if clipboard.cut {
            self.settings.confirm.move_items
        } else {
            self.settings.confirm.copy
        };
        self.plan_job(side, request, None, then, confirm)
    }

    /// A plan arrived: questions answered by the rules (an item too large
    /// or a name refused is left out and said), the trash's "no trash
    /// here" part split off as its own permanent delete, then the
    /// confirmation, or the run.
    pub(super) fn planned(
        &mut self,
        job: JobId,
        result: Result<Box<Plan>, OpsError>,
    ) -> Vec<Effect> {
        let Some(flow) = self.flows.get(&job).cloned() else {
            return Vec::new();
        };
        let mut plan = match result {
            Ok(plan) => plan,
            Err(error) => {
                let removed = self.flows.remove(&job);
                self.plugin_job_ended(removed.as_ref(), Err(error.to_string()));
                self.jobs.finish(job);
                let message = match &error {
                    OpsError::Refused(sentence)
                    | OpsError::NameRefused(sentence)
                    | OpsError::TrashNotConfirmed(sentence) => {
                        use diroxide_core::Explain;
                        Message::error(format!("{sentence}. {}", error.next_step()))
                    }
                    OpsError::NothingToUndo => Message::info("Nothing to undo"),
                    // A hook's veto is its own sentence, the plugin last
                    // (R25 commit 81): "Delete stopped: folder is
                    // protected. By Folder guard."
                    OpsError::HookStopped(line) => Message::warning(line.clone()),
                    // These say the whole sentence themselves: "Part 004 is
                    // missing. Nothing was joined."
                    OpsError::CannotJoin(sentence)
                    | OpsError::TooManyParts(sentence)
                    | OpsError::CannotLink(sentence)
                    | OpsError::OwnerRefused(sentence) => Message::error(sentence.clone()),
                    // The read-only refusal is a sentence of its own (P2b).
                    OpsError::Vfs(inner) if inner.sentence().is_some() => {
                        Message::error(inner.sentence().unwrap_or_default())
                    }
                    // The trash's own sentences (lane A3): "The trash is
                    // empty."; "The trash cannot be listed on this system."
                    OpsError::NoTrashList | OpsError::TrashEmpty => {
                        Message::info(error.sentence().unwrap_or_default())
                    }
                    _ => Message::from_error(flow.kind.verb(), "", &error),
                };
                return vec![Effect::Redraw(Redraw::JobsLine), self.say(message)];
            }
        };
        if let Some(why) = self.list_job_lost(job) {
            return self.list_job_let_go(job, why);
        }
        if flow.kind == JobKind::Undo {
            self.undo.pop();
        }
        plan.note = flow.note.clone();
        let mut effects = Vec::new();
        // A hook that did not answer lets the job go on, and says so.
        for warning in std::mem::take(&mut plan.facts.hook_warnings) {
            effects.push(self.say(Message::warning(warning)));
        }
        let mut forced = false;
        let questions = std::mem::take(&mut plan.facts.questions);
        let mut kept = Vec::new();
        let mut asked = Vec::new();
        for question in questions {
            match &question {
                Preflight::TooLarge { place, .. } => {
                    plan.leave_out(place, "too large for this drive");
                }
                Preflight::NameRefused { place, line } => {
                    let line = line.clone();
                    plan.leave_out(place, &line);
                }
                Preflight::NoTrash { gate, places } => {
                    let items = places.len() as u64;
                    if let Some(question) = gate.question(items) {
                        let delete = self.next_job_id();
                        let request =
                            JobRequest::new(delete, JobKind::DeletePermanently, places.clone());
                        effects.extend(self.plan_job(
                            flow.side,
                            request,
                            None,
                            Then::NoTrash(question),
                            true,
                        ));
                        self.split_list_job(job, delete, places);
                    }
                    continue;
                }
                Preflight::NotEnoughRoom { .. } => forced = true,
                // Asked one at a time before the confirmation, each with
                // what its No does (W2c's notes).
                Preflight::ManyParts { .. }
                | Preflight::WhichParts { .. }
                | Preflight::OddPart { .. }
                | Preflight::RunsAsOwner { .. }
                | Preflight::EveryoneCanChange { .. }
                | Preflight::LosesAccess { .. }
                | Preflight::TrashCopies { .. } => {
                    asked.push(question);
                    continue;
                }
                _ => forced = true,
            }
            kept.push(question);
        }
        plan.facts.questions = kept;
        if !asked.is_empty() {
            let first = asked.remove(0);
            effects.extend(self.ask_plan_preflight(plan, first, asked, forced));
            return effects;
        }
        effects.extend(self.finish_planning(job, plan, forced));
        effects
    }

    /// One of a plan's questions, before its confirmation: the line that
    /// asks, starting on No, with the plan's other lines under it.
    fn ask_plan_preflight(
        &mut self,
        plan: Box<Plan>,
        question: Preflight,
        rest: Vec<Preflight>,
        forced: bool,
    ) -> Vec<Effect> {
        let lines = question.lines();
        let asks = lines
            .iter()
            .rposition(|l| l.ends_with("y or n"))
            .unwrap_or(0);
        let text = lines.get(asks).cloned().unwrap_or_default();
        let listing: Vec<String> = lines
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != asks)
            .map(|(_, l)| l.clone())
            .collect();
        let message = with_default_no(Message::new(
            text,
            diroxide_core::Importance::High,
            diroxide_core::MessageKind::Question,
        ));
        self.open_dialog(
            Dialog::Confirm {
                question: message,
                listing,
                on_yes: Command::new(ids::YES),
            },
            Purpose::PlanQuestion {
                plan,
                question: Box::new(question),
                rest,
                forced,
            },
        )
    }

    /// The answer to one of a plan's questions: a file left out, the job
    /// cancelled, or the join planned again with the other set; then the
    /// next question, or the confirmation.
    pub(super) fn plan_preflight_answered(
        &mut self,
        mut plan: Box<Plan>,
        question: &Preflight,
        mut rest: Vec<Preflight>,
        forced: bool,
        yes: bool,
    ) -> Vec<Effect> {
        let job = plan.job;
        let cancel = |app: &mut App, words: &str| {
            app.flows.remove(&job);
            app.jobs.finish(job);
            vec![
                Effect::Redraw(Redraw::JobsLine),
                app.say(Message::info(words.to_owned())),
            ]
        };
        match question {
            Preflight::ManyParts { place, .. } if !yes => {
                plan.leave_out(place, "too many parts");
            }
            Preflight::RunsAsOwner { place } if !yes => {
                plan.leave_out(place, "would run as its owner");
            }
            Preflight::TrashCopies { places, .. } if !yes => {
                for place in places {
                    plan.leave_out(place, "left where it is");
                }
            }
            // A part is never left out of a join: No cancels it.
            Preflight::OddPart { .. } if !yes => return cancel(self, "Nothing was joined."),
            Preflight::EveryoneCanChange { .. } | Preflight::LosesAccess { .. } if !yes => {
                return cancel(self, "Nothing changed.");
            }
            Preflight::WhichParts { yes: parts, .. } if yes => {
                // Yes joins the other set: planned again with it.
                let destination = plan
                    .facts
                    .join
                    .as_ref()
                    .and_then(|j| j.output.parent())
                    .or_else(|| plan.facts.destination.clone());
                let mut request = JobRequest::new(job, JobKind::Join, parts.clone());
                if let Some(destination) = destination {
                    request = request.to(destination);
                }
                self.request(Request::Plan(Box::new(request)));
                return Vec::new();
            }
            _ => {}
        }
        if !rest.is_empty() {
            let next = rest.remove(0);
            return self.ask_plan_preflight(plan, next, rest, forced);
        }
        self.finish_planning(job, plan, forced)
    }

    /// The plan's destination when it is a folder hidden under a list now:
    /// its question is asked whatever the settings say, and names it.
    fn plan_under_list(&self, plan: &Plan) -> Option<Place> {
        let to_a_folder = matches!(
            plan.kind,
            JobKind::Copy | JobKind::Move | JobKind::Link | JobKind::Split | JobKind::Join
        );
        plan.facts
            .destination
            .clone()
            .filter(|to| to_a_folder && self.goes_under_list(to))
    }

    /// The folders hidden under a list that a restore puts something back
    /// into, each once: its question names them, so nothing comes back out
    /// of sight unsaid (lane LP1).
    fn restored_under_lists(&self, plan: &Plan) -> Vec<Place> {
        let mut folders: Vec<Place> = Vec::new();
        for step in &plan.steps {
            let Step::RestoreItem { item } = step else {
                continue;
            };
            if let Some(folder) = item.original.parent()
                && !folders.contains(&folder)
                && self.goes_under_list(&folder)
            {
                folders.push(folder);
            }
        }
        folders
    }

    /// A plan whose questions are answered: nothing left to do said, the
    /// typed confirmation of a big plan, the confirmation, or the run.
    fn finish_planning(&mut self, job: JobId, plan: Box<Plan>, forced: bool) -> Vec<Effect> {
        let Some(flow) = self.flows.get(&job).cloned() else {
            return Vec::new();
        };
        if let Some(why) = self.list_job_lost(job) {
            return self.list_job_let_go(job, why);
        }
        let mut effects = Vec::new();
        if plan.steps.is_empty() {
            let removed = self.flows.remove(&job);
            self.plugin_job_ended(
                removed.as_ref(),
                Ok(Box::new(JobReport::new(job, plan.kind))),
            );
            self.jobs.finish(job);
            effects.push(Effect::Redraw(Redraw::JobsLine));
            if let Some((place, reason)) = plan.facts.left_out.first() {
                let name = place
                    .name()
                    .map(diroxide_core::names::display_name)
                    .unwrap_or_default();
                let text = format!("Nothing to {}: {name}, {reason}.", flow.kind.verb());
                effects.push(self.say(Message::info(text)));
            } else if !matches!(flow.kind, JobKind::Trash) {
                let text = format!("Nothing to {}.", flow.kind.verb());
                effects.push(self.say(Message::info(text)));
            }
            return effects;
        }
        let under = self.plan_under_list(&plan);
        if let Some(typed) = plan.facts.typed.clone() {
            effects.extend(self.typed_confirmation(plan, typed, under.as_ref()));
            return effects;
        }
        let said = |text: String| match &under {
            Some(to) => under_list_words(&text, to, word_before_folder(plan.kind)),
            None => text,
        };
        if flow.confirm || forced || under.is_some() {
            let question = match &flow.then {
                Then::NoTrash(question) => question.clone(),
                _ => match plan.facts.questions.first() {
                    Some(Preflight::NotEnoughRoom { .. }) => {
                        let summary = said(plan.summary());
                        Message::question(&format!("{summary}. Not enough room. Go on anyway"))
                    }
                    _ => {
                        let question = short_question(&plan);
                        Message {
                            text: said(question.text.clone()),
                            ..question
                        }
                    }
                },
            };
            let question = with_default_no(question);
            let mut listing: Vec<String> = under.iter().map(under_list_row).collect();
            listing.extend(self.restored_under_lists(&plan).iter().map(under_list_row));
            listing.extend(confirmation_lines(&plan));
            effects.extend(self.open_dialog(
                Dialog::Confirm {
                    question,
                    listing,
                    on_yes: Command::new(ids::YES),
                },
                Purpose::RunPlan(plan),
            ));
            return effects;
        }
        effects.extend(self.run_plan(*plan));
        effects
    }

    /// A plan above the surprise threshold: its listing to read, and the
    /// count (or a protected folder's name) to type. `under` is its
    /// destination when that is hidden under a list.
    fn typed_confirmation(
        &mut self,
        plan: Box<Plan>,
        typed: String,
        under: Option<&Place>,
    ) -> Vec<Effect> {
        const ESCAPE: &str = ", or Escape";
        let mut label = plan.question().text;
        if let Some(to) = under {
            // "Type 40 to go on, into backup under the list, or Escape".
            let asks = label.strip_suffix(ESCAPE).unwrap_or(&label);
            label = format!("{}{ESCAPE}", under_list_words(asks, to, None));
        }
        let field = EntryField::new(label, CompletionSource::None);
        let rows = under
            .map(under_list_row)
            .into_iter()
            .chain(self.restored_under_lists(&plan).iter().map(under_list_row))
            .chain(confirmation_lines(&plan))
            .enumerate()
            .map(|(i, line)| ListRow::new(i.to_string(), line))
            .collect();
        let mut listing = ListModel::new(plan.summary()).with_rows(rows);
        listing.set_help("Up and Down read the listing; type the text and Enter to go on.");
        let dialog = Dialog::Edit {
            field,
            candidates: Some(listing),
            in_list: false,
        };
        self.open_dialog(dialog, Purpose::TypedPlan(plan, typed))
    }

    /// Runs a confirmed plan, exactly as shown. The queue starts it now or
    /// holds it until its turn (R25, 2.2): a job that may wait says its
    /// start line when the queue lets it start, or "Queued: ..." first.
    ///
    /// Every way to a run comes here: Yes, the typed count, and a question
    /// that is off. A job from a results list in a panel goes on only when
    /// that list still stands (lane RP4).
    pub(super) fn run_plan(&mut self, plan: Plan) -> Vec<Effect> {
        if let Some(why) = self.list_job_lost(plan.job) {
            return self.list_job_let_go(plan.job, why);
        }
        let line = start_line(&plan);
        let now = self.now();
        let waits = self.may_wait(&plan);
        let mut facts = self.facts_for_run(plan.job);
        if facts.what.is_empty() {
            facts.what = plan_object(&plan);
            facts.destination = plan.facts.destination.clone();
        }
        self.jobs
            .submit(plan.job, plan.kind, line.clone(), facts, !waits, now);
        let loud = matches!(
            plan.kind,
            JobKind::Copy | JobKind::Move | JobKind::Trash | JobKind::DeletePermanently
        ) || plan.entries() > 20;
        self.request(Request::Run(Box::new(plan)));
        if waits {
            return vec![Effect::Redraw(Redraw::JobsLine)];
        }
        let message = if loud {
            Message::info(line)
        } else {
            Message::status(line)
        };
        vec![Effect::Redraw(Redraw::JobsLine), self.say(message)]
    }

    /// A job from a results list in a panel whose list no longer stands:
    /// it never runs, and `why` is said.
    pub(super) fn list_job_let_go(&mut self, job: JobId, why: &'static str) -> Vec<Effect> {
        self.flows.remove(&job);
        self.list_job_ended(job);
        self.jobs.finish(job);
        vec![
            Effect::Redraw(Redraw::JobsLine),
            self.say(Message::info(why)),
        ]
    }

    pub(super) fn job_progress(&mut self, job: JobId, progress: &JobProgress) -> Vec<Effect> {
        let interval = if self.screen_reader {
            self.settings.progress_interval_seconds.saturating_mul(1000)
        } else {
            SIGHTED_INTERVAL_MS
        };
        use diroxide_core::JobState;
        // A job's end is said once, by its result line ("Unpack finished:
        // 4 done."), which always follows; the progress line's "Unpacking
        // finished" is neither shown nor said, as in the CLI.
        if progress.state == JobState::Finished {
            return Vec::new();
        }
        let now = self.now();
        let Some((line, changed)) = self.jobs.progress(job, progress, now, interval) else {
            return Vec::new();
        };
        let mut effects = vec![Effect::Redraw(Redraw::JobsLine)];
        // With several jobs only the front job's progress is said as it
        // goes; the others speak on a change of state (R25, 2.2).
        let front = self.jobs.front() == Some(job);
        let message = match progress.state {
            // "Copy waits for build: connection lost" (R25's 37 cells).
            JobState::WaitingForConnection if changed => {
                let verb = crate::jobs::line_verb(progress.kind);
                let host = progress
                    .waits_for
                    .clone()
                    .unwrap_or_else(|| "the connection".to_owned());
                Some(Message::info(format!(
                    "{verb} waits for {host}: connection lost"
                )))
            }
            JobState::Paused | JobState::Stalled | JobState::Verifying if changed => {
                Some(Message::info(line))
            }
            _ if changed || front => Some(Message::progress(line)),
            _ => None,
        };
        if let Some(message) = message {
            effects.push(Effect::Announce(message));
        }
        // An open Jobs list follows, at the line's own pace.
        effects.extend(self.refresh_jobs_list());
        effects
    }

    pub(super) fn job_finished(&mut self, report: JobReport) -> Vec<Effect> {
        let flow = self.flows.remove(&report.job);
        // What a results list in a panel is to know of its job (lane RP4).
        let (from_list, spared) = self.list_job_ended(report.job);
        // The editors of alpha 6 say their own result lines for a job of
        // theirs, in place of the report's summary (ruling R29).
        let own_lines = self.finish_lines.is_none().then(|| {
            self.extended_job_lines(&report)
                .or_else(|| self.tags_job_lines(&report))
                .or_else(|| self.dups_job_lines(&report))
        });
        let said_here = matches!(own_lines, Some(Some(_)));
        if let Some(Some(lines)) = own_lines {
            self.finish_lines = Some(lines);
        }
        // A plugin's file job: the plugin hears its report (W4d).
        self.plugin_job_ended(flow.as_ref(), Ok(Box::new(report.clone())));
        // Cancel names the job when other jobs run beside it, or when it
        // never started (R25, 2.2): "Copy cancelled: report.iso to build,
        // 0 done."
        let named_cancel = report.cancelled
            && (self.jobs.len() > 1 || self.jobs.waits(report.job))
            && self
                .jobs
                .what_of(report.job)
                .is_some_and(|what| !what.is_empty());
        let cancel_line = named_cancel.then(|| {
            format!(
                "{} cancelled: {}, {} done.",
                crate::jobs::line_verb(report.kind),
                self.jobs.what_of(report.job).unwrap_or_default(),
                report.done.len()
            )
        });
        let never_ran = self.jobs.waits(report.job);
        let closed = self.forget_job_questions(report.job);
        // Every open list of the trash follows a job that changed it
        // (lanes A3 and LP1).
        if !never_ran {
            self.trash_job_ended(&report);
        }
        self.jobs.finished(FinishedJob {
            job: report.job,
            kind: report.kind,
            summary: report.summary(),
            failed: named(&report.failed),
            skipped: named(&report.skipped),
            warnings: named(&report.warnings),
            failed_places: report
                .failed
                .iter()
                .map(|(place, _)| place.clone())
                .collect(),
            done: report.done.len() as u64,
            cancelled: report.cancelled,
            ..FinishedJob::default()
        });
        // A job that made, moved or trashed nothing (Test archive) leaves
        // the last undo where it was.
        if report.kind != JobKind::Undo
            && report.undo.origin != JobOrigin::Undo
            && !(report.kind == JobKind::TestArchive && report.undo.is_empty())
        {
            self.undo.record(report.undo.clone());
        }
        // Labels, notes and fields follow a move or a rename, and an undo
        // of one, in the same step (R30 commit 51): the panels listed
        // again below show them at the new places.
        self.labels_follow_moves(&report.undo.moves);
        let missing = report
            .reconciliation
            .as_ref()
            .is_some_and(|r| !r.missing.is_empty());
        let clean = report.failed.is_empty() && !report.cancelled && !missing;
        let done = report.done.len() as u64;
        let then = flow.as_ref().map_or(Then::Report, |f| f.then.clone());
        let mut focus: Option<String> = None;
        // An add to a zip: the folder it went into, and its first new name.
        let added = self
            .adding
            .remove(&report.job)
            .filter(|_| !report.done.is_empty());
        let text = match &then {
            Then::MadeFolder(name) if clean && done > 0 => {
                focus = Some(name.clone());
                format!(
                    "Created folder {}",
                    diroxide_core::names::display_name(name)
                )
            }
            Then::Renamed(pairs) if clean && pairs.len() == 1 && done == 1 => {
                let (old, new) = &pairs[0];
                focus = Some(new.clone());
                format!(
                    "Renamed {} to {}",
                    diroxide_core::names::display_name(old),
                    diroxide_core::names::display_name(new)
                )
            }
            // A batch: "Renamed 50 files." (17 cells), counted by the
            // names changed, not by the steps a swap takes (lane AS).
            // A name the engine skipped is never counted as renamed: "2
            // renamed, 1 not: " and its reason once (lane SF, granted).
            Then::Renamed(pairs) if clean && pairs.len() > 1 && done > 0 => {
                let skipped: Vec<&str> = report
                    .skipped
                    .iter()
                    .filter_map(|(place, _)| place.name())
                    .collect();
                let not = pairs
                    .iter()
                    .filter(|(old, _)| skipped.contains(&old.as_str()))
                    .count();
                if not == 0 {
                    format!("Renamed {}.", count(pairs.len() as u64, "file", "files"))
                } else {
                    let why = report
                        .skipped
                        .first()
                        .map(|(_, why)| why.as_str())
                        .unwrap_or_default();
                    format!("{} renamed, {not} not: {why}", pairs.len() - not)
                }
            }
            // Duplicates trashed: "Freed 4.0 KB: moved 2 items to the
            // trash. They can be restored." (lane AS).
            Then::Freed(bytes) if clean && report.kind == JobKind::Trash && done > 0 => {
                crate::dups_ui::freed_line(done, *bytes)
            }
            Then::Undid(kind) if clean => {
                undo_words(kind.as_ref(), done, report.undo.trashed.len() as u64)
            }
            _ if cancel_line.is_some() => cancel_line.clone().unwrap_or_default(),
            _ if clean && report.kind == JobKind::Trash => catalog::moved_to_trash(done).text,
            _ if self.finish_lines.is_some() => {
                self.finish_lines.take().unwrap_or_default().join(" ")
            }
            // A join says its verdict: "Joined big.bin: checksum matches."
            _ if report.joined.is_some() => report
                .joined
                .as_ref()
                .map(diroxide_ops::JoinOutcome::sentence)
                .unwrap_or_default(),
            _ => {
                let mut text = report.summary();
                if let Some(reconciliation) = report.reconciliation.as_ref().filter(|_| missing) {
                    text.push(' ');
                    text.push_str(&reconciliation.summary());
                    text.push('.');
                }
                text
            }
        };
        if then == Then::ClearClipboard && done > 0 {
            self.clipboard = None;
        }
        // Lines set above are this job's alone, said or not.
        if said_here {
            self.finish_lines = None;
        }
        // Its rows leave the list; the end line is said whatever shows.
        let text = match &from_list {
            Some(entry) => self.list_job_rows(entry, &report, text),
            None => text,
        };
        let message = if clean {
            Message::done(text)
        } else {
            Message::warning(text)
        };
        let mut effects = closed;
        effects.push(Effect::Redraw(Redraw::JobsLine));
        effects.push(self.say(message));
        effects.extend(self.refresh_jobs_list());
        // Change time reads back what the disk kept (lane AP).
        effects.extend(self.access_job_ended(&report));
        // A job that never started changed nothing: no panel is read again.
        if never_ran {
            return effects;
        }
        let side = flow.as_ref().map_or(self.active, |f| f.side);
        // After a tab switch the job only speaks: the tab now shown keeps
        // its cursor and marks (alpha 5, lane TB).
        let elsewhere = self.job_left_its_tab(report.job, side);
        if elsewhere {
            focus = None;
        }
        let folder = self.panel(side).place().clone();
        let failed: Vec<String> = report
            .failed
            .iter()
            .filter(|(place, _)| place.parent().as_ref() == Some(&folder))
            .filter_map(|(place, _)| place.name().map(str::to_owned))
            .collect();
        // A job on the trash's own rows leaves the marks of the folder
        // beneath the list as they were (lane LP1), and so does one from a
        // results list, also when that list is left by now (lane RP4).
        let beneath = spared
            || (matches!(report.kind, JobKind::Restore | JobKind::Purge)
                && self.panel(side).shows_list());
        if report.kind != JobKind::MakeFolder
            && report.kind != JobKind::Rename
            && !elsewhere
            && !beneath
        {
            self.keep_selection(side);
            let list = self.panel_mut(side).list_mut();
            list.select_none();
            list.select_matching(|row| failed.contains(&row.id));
        }
        for each in Side::BOTH {
            let panel = self.panel(each);
            let place = panel.place().clone();
            // Every panel that shows the folder added to goes to the first
            // new name, but not in a tab the job did not begin in.
            let new_name = added
                .as_ref()
                .filter(|_| each != side || !(elsewhere || spared))
                .filter(|(folder, _)| {
                    super::archive_jobs::folder_member(&place).as_ref() == Some(folder)
                })
                .map(|(_, name)| name.clone());
            let keep = if each == side { focus.clone() } else { None }
                .or(new_name)
                .or_else(|| panel.list().focused().map(|r| r.id.clone()));
            effects.extend(self.open_as(each, place, keep, Load::AfterJob));
        }
        if clean && let Some(outcome) = report.joined.clone() {
            effects.extend(self.offer_trash_parts(&outcome));
        }
        // A link Windows refused for the privilege: a junction instead,
        // which needs none (folders only).
        let refused = report.failed.iter().any(|(_, why)| {
            why.contains(diroxide_ops::links::NEEDS_DEVELOPER_MODE.trim_end_matches('.'))
        });
        if refused
            && let Then::Linked {
                targets, folder, ..
            } = then
            && !targets.is_empty()
        {
            effects.extend(self.offer_junction(targets, folder));
        }
        effects
    }

    /// A worker's question: a conflict or an item's error as a question
    /// dialog, the focus on the choice that changes nothing; a password as
    /// the masked prompt.
    pub(super) fn asks(&mut self, ask: AskId, question: Question) -> Vec<Effect> {
        match question {
            Question::Conflict {
                conflict,
                replace_undoable,
                adding,
                ..
            } => {
                let mut choices = conflict.choices();
                if adding {
                    // What an add to a zip can do; Cancel ends its plan.
                    let numbered = !conflict.keep_both_name.is_empty();
                    choices.retain(|choice| match choice.answer.action {
                        ConflictAction::ReplaceIfNewer | ConflictAction::Rename(_) => false,
                        ConflictAction::KeepBoth => numbered,
                        _ => true,
                    });
                }
                if choices.is_empty() {
                    self.request(Request::Answer {
                        ask,
                        reply: Reply::Conflict(diroxide_core::ConflictAnswer::skip()),
                    });
                    return Vec::new();
                }
                let clock = Arc::clone(&self.clock);
                let mut lines = conflict.lines(clock.as_ref());
                if let Some(folder) = conflict.target.parent() {
                    lines.insert(2.min(lines.len()), format!("In {}", place_leaf(&folder)));
                }
                if !replace_undoable {
                    lines.push("Replacing cannot be undone.".to_owned());
                }
                let rows = choices
                    .iter()
                    .enumerate()
                    .map(|(i, c)| ListRow::new(i.to_string(), c.label.clone()))
                    .collect();
                let mut list = ListModel::new(lines[0].clone()).with_rows(rows);
                list.set_help("Up and Down choose, Enter answers, Escape skips this one.");
                self.open_dialog(
                    Dialog::Question {
                        lines,
                        choices: list,
                    },
                    Purpose::Conflict {
                        ask,
                        conflict,
                        choices,
                    },
                )
            }
            Question::Error { error, .. } => {
                let choices = error.choices();
                let line = error.message().text;
                let rows = choices
                    .iter()
                    .enumerate()
                    .map(|(i, c)| ListRow::new(i.to_string(), c.label()))
                    .collect();
                let mut list = ListModel::new(line.clone()).with_rows(rows);
                list.set_help("Up and Down choose, Enter answers, Escape skips this one.");
                if let Some(skip) = choices
                    .iter()
                    .position(|c| *c == diroxide_core::ErrorAction::Skip)
                {
                    list.move_focus(diroxide_core::Move::To(skip));
                }
                self.open_dialog(
                    Dialog::Question {
                        lines: vec![line],
                        choices: list,
                    },
                    Purpose::ItemError { ask, choices },
                )
            }
            Question::Limit { question, .. } => self.ask_limit(ask, &question),
            Question::Connection { job, question } => self.ask_connection(ask, job, question),
            Question::OnlineOnly { name, size } => {
                let size = size
                    .map(|s| format!(", {}", diroxide_core::format::human_size(s)))
                    .unwrap_or_default();
                let name = diroxide_core::names::display_name(&name).into_owned();
                let question = with_default_no(Message::question(&format!(
                    "{name} is online only{size}. Download online-only files to search them"
                )));
                self.open_dialog(
                    Dialog::Confirm {
                        question,
                        listing: Vec::new(),
                        on_yes: Command::new(ids::YES),
                    },
                    Purpose::Limit { ask },
                )
            }
            Question::Secret { job, request } if request.attempt >= 2 => {
                // The next try: say the last one was wrong first, and ask
                // whether to try again, starting on No (W2b's notes).
                let _ = job;
                let question = with_default_no(diroxide_archive::wrong_password(&request));
                self.open_dialog(
                    Dialog::Confirm {
                        question,
                        listing: Vec::new(),
                        on_yes: Command::new(ids::YES),
                    },
                    Purpose::WrongPassword { ask, request },
                )
            }
            Question::Secret { job, request } => self.secret_prompt(ask, request, job.is_some()),
        }
    }

    /// The masked prompt for a password a worker waits on (ADR-0009): for a
    /// job, the jobs line's "Waiting for the password for course.zip."
    /// first, as a change of state.
    pub(super) fn secret_prompt(
        &mut self,
        ask: AskId,
        request: diroxide_core::SecretRequest,
        for_a_job: bool,
    ) -> Vec<Effect> {
        let mut effects = Vec::new();
        if for_a_job {
            effects.push(self.say(catalog::waiting_for_secret(&request.subject)));
        }
        let mut dialog = Dialog::secret(request);
        if let Dialog::Secret { shown, .. } = &mut dialog {
            *shown = self.settings.secret_show_toggle;
        }
        effects.extend(self.open_dialog(dialog, Purpose::Secret { ask }));
        effects
    }

    /// Escape outside a dialog: stops the job in front, naming it when
    /// other jobs run beside it.
    pub(super) fn cancel_front_job(&mut self) -> Vec<Effect> {
        let several = self.jobs.len() > 1;
        match self.jobs.front() {
            // A plugin command or a download says its own name (W4d).
            Some(job)
                if let Some(words) = self
                    .plugin_cancel_words(job)
                    .or_else(|| self.component_cancel_words(job))
                    .or_else(|| self.picture_cancel_words(job))
                    .or_else(|| self.meta_cancel_words(job)) =>
            {
                vec![Effect::CancelJob(job), self.say(Message::info(words))]
            }
            Some(job) if several => {
                let name = self.job_name(job);
                vec![
                    Effect::CancelJob(job),
                    self.say(Message::info(format!("Cancelling: {name}"))),
                ]
            }
            Some(job) => {
                let word = self
                    .jobs
                    .kind_of(job)
                    .map(|kind| kind.progress_word().to_lowercase())
                    .unwrap_or_else(|| "the job".to_owned());
                vec![
                    Effect::CancelJob(job),
                    self.say(Message::info(format!("{}: cancelling", capitalized(&word)))),
                ]
            }
            None => {
                self.quick = None;
                // A folder that is still listing stops, and keeps what
                // came (R25 commit 77).
                if let Some(effects) = self.stop_listing() {
                    return effects;
                }
                // With no job to cancel, Cancel takes the panel's filter
                // off (W3a): "Filter off, 120 shown".
                if self.panel(self.active).filter().is_some() {
                    return self.filter_clear();
                }
                Vec::new()
            }
        }
    }
}

/// The line after an undo, "Undid NOUN: HOW": the noun from the job's
/// kind and the how from where its items went (made files to the trash,
/// moved ones back, a rewritten archive's old copy back, a made folder
/// removed). Where items went to the trash, the number said is `trashed`,
/// the items the undo sent there, never its steps: an undo of a copy that
/// made 3 files and 3 folders says "3 copies are in the trash" (lane MC).
pub(crate) fn undo_words(kind: Option<&JobKind>, done: u64, trashed: u64) -> String {
    let noun = match kind {
        Some(JobKind::Trash) => "trash",
        Some(JobKind::Move) => "move",
        Some(JobKind::Rename) => "rename",
        Some(JobKind::Copy) => "copy",
        Some(JobKind::Duplicate) => "duplicate",
        Some(JobKind::MakeFolder) => "make folder",
        Some(JobKind::Unpack) => "unpack",
        Some(JobKind::Pack) => "pack",
        Some(JobKind::Split) => "split",
        Some(JobKind::Join) => "join",
        Some(JobKind::Rewrite) => "zip change",
        Some(JobKind::Convert) => "conversion",
        Some(JobKind::StripMetadata) => "strip",
        // What a plugin committed (lane AE).
        Some(JobKind::PluginCommand) => "plugin command",
        Some(JobKind::SetTimes) => "time change",
        // gpg's jobs make files beside their sources (lane AE; the
        // words after D3's reading).
        Some(JobKind::Encrypt) => "encrypt",
        Some(JobKind::Decrypt) => "decrypt",
        Some(JobKind::Sign) => "sign",
        // Remove the internet mark, its items written back (lane AF).
        Some(JobKind::EditMetadata) => "mark removal",
        // Alpha 6's three kinds, their words reserved by lane P6: the
        // extended-attribute editor (XA), tag writes (GA) and a link in
        // place of duplicates (FA).
        Some(JobKind::EditExtended) => "attribute edit",
        Some(JobKind::EditTags) => "tag write",
        Some(JobKind::Deduplicate) => "link in place",
        _ => "job",
    };
    let how = match kind {
        Some(JobKind::Copy | JobKind::Duplicate | JobKind::StripMetadata) => {
            format!("{} in the trash", count(trashed, "copy is", "copies are"))
        }
        Some(
            JobKind::Unpack
            | JobKind::Pack
            | JobKind::Split
            | JobKind::Join
            | JobKind::Convert
            | JobKind::PluginCommand
            | JobKind::Encrypt
            | JobKind::Decrypt
            | JobKind::Sign,
        ) => {
            format!("{} in the trash", count(trashed, "item is", "items are"))
        }
        Some(JobKind::MakeFolder) => {
            format!("{} removed", count(done, "folder", "folders"))
        }
        // The new archive to the trash, the old one back (lane AW).
        Some(JobKind::Rewrite) => "the old copy is back".to_owned(),
        _ => format!("{} back", count(done, "item is", "items are")),
    };
    format!("Undid {noun}: {how}")
}

#[cfg(test)]
mod start_line_tests {
    use diroxide_core::{ConflictPolicy, JobId, Place};
    use diroxide_ops::Step;

    use super::*;

    fn plan(kind: JobKind, steps: usize) -> Plan {
        let path = if cfg!(windows) {
            "D:\\set\\a"
        } else {
            "/set/a"
        };
        let place = Place::parse(path).unwrap();
        let steps = (0..steps)
            .map(|_| Step::Copy {
                from: place.clone(),
                to: place.clone(),
            })
            .collect();
        Plan::new(JobId::new(1), kind, steps, ConflictPolicy::Skip)
    }

    /// The three editors' jobs name their kind, meaning first, as a
    /// rename of one file does ("Rename started: 1 item").
    #[test]
    fn the_editors_jobs_name_their_kind_in_the_start_line() {
        use JobKind::{Deduplicate, EditExtended, EditTags, Rename};
        for (kind, steps, line, cells) in [
            (EditExtended, 1, "Attribute edit started: 1 item", 30),
            (EditTags, 2, "Tag write started: 2 items", 26),
            (Deduplicate, 3, "Duplicates job started: 3 items", 31),
            (Rename, 1, "Rename started: 1 item", 22),
        ] {
            assert_eq!(start_line(&plan(kind, steps)), line);
            assert_eq!(line.chars().count(), cells, "{line}");
        }
    }
}

#[cfg(test)]
mod undo_words_tests {
    use super::*;

    /// The undo line names the job and says where its items went, within
    /// 40 cells for the common counts.
    #[test]
    fn the_undo_line_names_the_job_and_where_its_items_went() {
        assert_eq!(
            undo_words(Some(&JobKind::Encrypt), 1, 1),
            "Undid encrypt: 1 item is in the trash"
        );
        assert_eq!(
            undo_words(Some(&JobKind::Decrypt), 2, 2),
            "Undid decrypt: 2 items are in the trash"
        );
        assert_eq!(
            undo_words(Some(&JobKind::Sign), 1, 1),
            "Undid sign: 1 item is in the trash"
        );
        assert_eq!(
            undo_words(Some(&JobKind::Convert), 1, 1),
            "Undid conversion: 1 item is in the trash"
        );
        assert_eq!(
            undo_words(Some(&JobKind::Rewrite), 1, 1),
            "Undid zip change: the old copy is back"
        );
        assert_eq!(
            undo_words(Some(&JobKind::Move), 3, 0),
            "Undid move: 3 items are back"
        );
        assert_eq!(undo_words(None, 1, 0), "Undid job: 1 item is back");
        // A copy that made 3 files and 3 folders: 6 steps done, 3 items
        // in the trash; the folders removed are never counted as copies
        // (lane MC).
        let line = "Undid copy: 3 copies are in the trash";
        assert_eq!(undo_words(Some(&JobKind::Copy), 6, 3), line);
        assert_eq!(line.chars().count(), 37, "{line}");
        let line = "Undid unpack: 2 items are in the trash";
        assert_eq!(undo_words(Some(&JobKind::Unpack), 5, 2), line);
        assert_eq!(line.chars().count(), 38, "{line}");
        // Alpha 6's three kinds (lane P6), each with its cell count.
        for (kind, done, line, cells) in [
            (
                JobKind::EditExtended,
                1,
                "Undid attribute edit: 1 item is back",
                36,
            ),
            (
                JobKind::EditTags,
                2,
                "Undid tag write: 2 items are back",
                33,
            ),
            (
                JobKind::Deduplicate,
                4,
                "Undid link in place: 4 items are back",
                37,
            ),
        ] {
            assert_eq!(undo_words(Some(&kind), done, 0), line);
            assert_eq!(line.chars().count(), cells, "{line}");
        }
        for line in [
            "Undid encrypt: 1 item is in the trash",
            "Undid decrypt: 2 items are in the trash",
            "Undid sign: 1 item is in the trash",
        ] {
            assert!(line.chars().count() <= 40, "{line}");
        }
    }
}
