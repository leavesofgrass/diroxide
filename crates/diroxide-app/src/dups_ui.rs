//! Duplicates, their types and words in the app (alpha 5, lane DA): the
//! scope, the options, the scan, the groups and their marks, over the
//! engine half in `diroxide_ops::dups`; the full hash is BLAKE3 through
//! `diroxide-meta`, supplied by the runtime.
//!
//! [`DupsAsk`] travels as [`Request::Duplicates`](crate::Request::Duplicates)
//! to the runtime, which answers in `runtime/duplicates.rs`, and
//! [`DupsNote`] comes back as
//! [`AppEvent::Duplicates`](crate::AppEvent::Duplicates), handled in
//! `app/duplicates.rs`. The scan and the check before the trash run as
//! `JobKind::FindDuplicates` jobs, cancellable from the Jobs list.
//!
//! The marks live in a [`DupView`]: nothing is marked when the groups
//! open; a keep rule marks every copy but its keeper in each group
//! ([`DupView::apply`]); Enter on a copy changes its mark
//! ([`DupView::toggle`]), and the last unmarked copy of a group can never
//! be marked: "One copy must stay." Nothing here deletes: the marked
//! copies go to the trash through the engine's plan, after the engine's
//! check of every keeper and every marked copy.

use std::time::Duration;

use diroxide_core::format::{count, grouped, human_size};
use diroxide_core::names::display_name;
use diroxide_core::{Entry, EntryKind, JobId, Place, Side};
use diroxide_ops::OpsError;
use diroxide_ops::dups::{
    ActPlan, DupError, DupEstimate, DupFile, DupOptions, DupProgress, DupResult, DupStage,
    GroupChoice, KeepRule, LeftOut, Rechecked, Selection, select,
};

/// Said when marking would leave a group with no copy: 19 cells.
pub const ONE_COPY_MUST_STAY: &str = "One copy must stay.";

/// Said by Choose copies to keep when no duplicates are open: 36 cells.
pub const NO_GROUPS_OPEN: &str = "No duplicates open: Find them first.";

/// Said when Trash is chosen with nothing marked: 38 cells.
pub const NOTHING_MARKED: &str = "Nothing marked: choose copies to keep.";

/// Said when the trash question is answered No: 27 cells.
pub const NOTHING_TRASHED: &str = "Nothing moved to the trash.";

/// Said when the keep rules are closed without one: 31 cells.
pub const MARKS_UNCHANGED: &str = "No rule chosen; the marks stay.";

/// Said when the scope list is closed: 32 cells.
pub const NOTHING_SEARCHED: &str = "Nothing searched for duplicates.";

/// The list's title for where to look: 21 cells.
pub const SCOPE_TITLE: &str = "Find duplicates where";

/// The options list's title: 23 cells.
pub const OPTIONS_TITLE: &str = "Find duplicates options";

/// The keep rules' title: 21 cells.
pub const RULES_TITLE: &str = "Choose copies to keep";

/// The least sizes the options step through: any size, 1 KB, 1 MB, 100
/// MB.
pub const LEAST_SIZES: [u64; 4] = [0, 1_000, 1_000_000, 100_000_000];

/// The groups list's action rows, the trash first and the default (alpha
/// 6, lane FA): 28 cells.
pub const TRASH_ROW: &str = "Move the marked to the trash";

/// 34 cells.
pub const HARD_ROW: &str = "Replace the marked with hard links";

/// 38 cells.
pub const SYMBOLIC_ROW: &str = "Replace the marked with symbolic links";

/// 26 cells.
pub const FOR_GOOD_ROW: &str = "Delete the marked for good";

/// The list of the two kinds of link, hard links first: 18 cells.
pub const LINK_KIND_TITLE: &str = "Which kind of link";

/// Said when a link is not made, after No, Escape or a plan with nothing
/// to link: 15 cells.
pub const NOTHING_LINKED: &str = "Nothing linked.";

/// Said when a delete for good is not made, after No or Escape: 25
/// cells.
pub const NOTHING_DELETED: &str = "Nothing deleted for good.";

/// The typed count's answers that delete nothing: 35, 34 and 37 cells.
pub const NOTHING_TYPED: &str = "Nothing typed. Nothing was deleted.";

/// 34 cells.
pub const NOT_A_NUMBER: &str = "Not a number. Nothing was deleted.";

/// 37 cells.
pub const NUMBER_TOO_LONG: &str = "Number too long. Nothing was deleted.";

/// Said when the plan made after the typed count removes other places
/// than the ones listed: 40 cells.
pub const COPIES_CHANGED: &str = "The copies changed. Nothing was deleted.";

/// Said when a plan would remove a copy that is kept: 37 cells.
pub const KEPT_WOULD_GO: &str = "Refused: a kept copy would be removed";

/// The jobs line of a search waiting on its large-read question: 23
/// cells.
pub const WAITING: &str = "Waiting for your answer";

/// Said when the hash cache cannot be read: the search goes on without
/// it. 29 cells.
pub const CACHE_NOT_READ: &str = "Hash cache could not be read.";

/// Said when the hash cache cannot be saved after a search: 30 cells.
pub const CACHE_NOT_SAVED: &str = "Hash cache could not be saved.";

/// Said for Yes to a large-read question whose search has ended: 30
/// cells.
pub const SEARCH_ENDED: &str = "That search has already ended.";

/// The scope list's row for a collection: 15 cells.
pub const IN_A_COLLECTION: &str = "In a collection";

/// The title of the list of collections to search: 35 cells.
pub const WHICH_COLLECTION: &str = "Find duplicates in which collection";

/// The row of Find duplicates that brings back the marks kept after
/// Escape: "Last search: 3 groups, 2 marked" (31).
pub fn last_search_row(view: &DupView) -> String {
    format!(
        "Last search: {}, {} marked",
        count(view.result.groups.len() as u64, "group", "groups"),
        grouped(view.marked_totals().0 as u64)
    )
}

/// A collection's items that are gone, not searched: "2 items gone, not
/// searched." (27).
pub fn gone_line(gone: u64) -> String {
    format!("{} gone, not searched.", count(gone, "item", "items"))
}

/// What a delete for good would delete, from the engine's preview: each
/// marked copy with the kept copy chosen for it, and the copies left out.
pub type DeletePreview = (Vec<(Place, Place)>, Vec<LeftOut>);

/// What a job of duplicates does to the marked copies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DupAct {
    /// Replaced with links of this kind to the copies kept.
    Link(diroxide_core::access::LinkKind),
    /// Deleted for good, with no undo.
    DeleteForGood,
}

/// A job of duplicates that runs, kept until its report is said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActRun {
    /// What it does.
    pub act: DupAct,
    /// How many copies its plan acts on.
    pub copies: usize,
    /// The bytes each marked copy frees, by its place.
    pub sizes: Vec<(Place, u64)>,
}

/// Duplicates' and the lists' own state for the session (lane FA; ruling
/// R37): nothing here is saved.
#[derive(Debug, Default)]
pub struct DupsState {
    /// The groups and their marks kept after Escape on the groups list,
    /// for this session only; dropped by a new search and by any job of
    /// duplicates.
    pub kept: Option<DupView>,
    /// The jobs of duplicates that run, by job.
    pub runs: std::collections::HashMap<JobId, ActRun>,
    /// The flat view's settings, kept for the session while the setting
    /// `flat.remember` is on.
    pub flat: Option<diroxide_search::FlatOptions>,
}

/// "Link 3 copies to the ones kept?" (31), "Link 1 copy to the one
/// kept?" (28).
pub fn link_question(copies: usize) -> String {
    if copies == 1 {
        return "Link 1 copy to the one kept?".to_owned();
    }
    format!("Link {} copies to the ones kept?", grouped(copies as u64))
}

/// "Delete 4 files for good?" (24), "Delete 1 file for good?" (23).
pub fn for_good_question(files: usize) -> String {
    format!("Delete {} for good?", count(files as u64, "file", "files"))
}

/// The typed count's label: "Type 4 to delete 4 files for good" (33),
/// "Type 1 to delete 1 file for good" (32).
pub fn for_good_label(files: usize) -> String {
    format!(
        "Type {files} to delete {} for good",
        count(files as u64, "file", "files")
    )
}

/// The typed count read: trimmed, then a whole number of digits only. An
/// empty text, a text that is not a number and a number too long to hold
/// are each refused with the line that says so; none of them panics.
pub fn typed_count(text: &str) -> Result<u64, &'static str> {
    let text = text.trim();
    if text.is_empty() {
        return Err(NOTHING_TYPED);
    }
    if !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(NOT_A_NUMBER);
    }
    text.parse::<u64>().map_err(|_| NUMBER_TOO_LONG)
}

/// A number typed that is not the count: "Typed 5. Nothing was deleted."
/// (29).
pub fn typed_wrong(typed: u64) -> String {
    format!("Typed {typed}. Nothing was deleted.")
}

/// One copy to be deleted for good, its name first, then its folder,
/// then the copy kept for it: "a.txt, in D:\m, kept: D:\k\a.txt".
pub fn for_good_row(marked: &Place, kept: &Place) -> String {
    let name = marked.name().map(display_name).unwrap_or_default();
    match marked.parent() {
        Some(folder) => format!("{name}, in {folder}, kept: {kept}"),
        None => format!("{name}, kept: {kept}"),
    }
}

/// The places a plan of duplicates removes, each with the copy kept for
/// it, in the plan's order.
pub fn act_pairs(plan: &diroxide_ops::Plan) -> Vec<(Place, Place)> {
    plan.steps
        .iter()
        .filter_map(|step| match step {
            diroxide_ops::Step::Deduplicate { place, kept, .. } => {
                Some((place.clone(), kept.clone()))
            }
            _ => None,
        })
        .collect()
}

/// The app's own check of a plan of duplicates before it runs (safety
/// rule 6): no step removes a place that a step keeps, no step's kept
/// copy is its own place, every step is one of duplicates, and every
/// group the selection acts on keeps a copy. The refusal's line
/// otherwise.
pub fn check_act_plan(plan: &diroxide_ops::Plan, selection: &Selection) -> Result<(), String> {
    let pairs = act_pairs(plan);
    if pairs.len() != plan.steps.len() {
        return Err(KEPT_WOULD_GO.to_owned());
    }
    let kept: Vec<&Place> = pairs.iter().map(|(_, kept)| kept).collect();
    if pairs.iter().any(|(place, _)| kept.contains(&place)) {
        return Err(KEPT_WOULD_GO.to_owned());
    }
    for choice in &selection.choices {
        if !choice.mark.is_empty() && choice.keep.is_empty() {
            return Err(format!(
                "Refused: group {} would keep no copy",
                choice.group + 1
            ));
        }
    }
    Ok(())
}

/// The lines said when a job of duplicates ends (safety rules 2 and 7):
/// the result line, which names the act, then each cause of the copies
/// not done once, its count first, then the engine's warnings once each.
/// `done` copies freed `bytes`; `not_done` are the report's failed and
/// skipped copies with the engine's words.
pub fn act_result_lines(
    act: DupAct,
    planned: usize,
    done: usize,
    bytes: u64,
    cancelled: bool,
    not_done: &[(Place, String)],
    warnings: &[(Place, String)],
) -> Vec<String> {
    let link = matches!(act, DupAct::Link(_));
    let mut lines = Vec::new();
    let copies = |n: usize| count(n as u64, "copy", "copies");
    if cancelled {
        let left = planned.saturating_sub(done);
        lines.push(if link {
            format!("Cancelled: {done} linked, {left} not.")
        } else {
            format!("Cancelled: {done} deleted for good, {left} not.")
        });
    } else if done == 0 && !not_done.is_empty() {
        lines.push(if link {
            format!("Nothing linked. {} failed.", copies(not_done.len()))
        } else {
            format!(
                "Nothing deleted for good: {} failed.",
                grouped(not_done.len() as u64)
            )
        });
    } else if done == 0 {
        lines.push(
            if link {
                NOTHING_LINKED
            } else {
                NOTHING_DELETED
            }
            .to_owned(),
        );
    } else if link {
        lines.push(format!(
            "Linked {}, {} freed",
            copies(done),
            human_size(bytes)
        ));
    } else {
        lines.push(format!(
            "Deleted {} for good. {} freed.",
            count(done as u64, "file", "files"),
            human_size(bytes)
        ));
    }
    // Each cause once, its count first: "3 copies not linked: ..."
    let verb = if link { "Not linked" } else { "Not deleted" };
    let said = if link { "not linked" } else { "not deleted" };
    let mut causes: Vec<(String, usize)> = Vec::new();
    for (_, why) in not_done {
        match causes.iter_mut().find(|(cause, _)| cause == why) {
            Some((_, n)) => *n += 1,
            None => causes.push((why.clone(), 1)),
        }
    }
    let all_one_cause = done == 0 && !cancelled && causes.len() == 1;
    for (why, n) in causes {
        let rest = why.strip_prefix(verb).unwrap_or(&why);
        if all_one_cause {
            // The count is in the line above: the cause alone, once, or
            // the engine's whole line when it is a reason of its own.
            lines.push(rest.strip_prefix(": ").unwrap_or(&why).to_owned());
        } else if rest.starts_with(':') || rest.starts_with(',') {
            lines.push(format!("{} {said}{rest}", copies(n)));
        } else {
            lines.push(format!("{} {said}: {rest}", copies(n)));
        }
    }
    let mut seen: Vec<&str> = Vec::new();
    for (_, warning) in warnings {
        if !seen.contains(&warning.as_str()) {
            seen.push(warning);
            lines.push(warning.clone());
        }
    }
    lines
}

/// Where Find duplicates looks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DupScope {
    /// The active panel's folder, and every folder below it.
    ThisFolder,
    /// The active panel's marked entries: files, and folders searched
    /// whole.
    Marked,
    /// Both panels' folders, as one search.
    BothPanels,
    /// A collection's items that are there, by its name (alpha 6).
    Collection(String),
}

impl DupScope {
    /// The row id in the scope list; a collection's row is the one that
    /// lists the collections.
    pub fn id(&self) -> &'static str {
        match self {
            DupScope::ThisFolder => "this",
            DupScope::Marked => "marked",
            DupScope::BothPanels => "both",
            DupScope::Collection(_) => "collection",
        }
    }

    /// The scope a row id names.
    pub fn from_id(id: &str) -> Option<Self> {
        [DupScope::ThisFolder, DupScope::Marked, DupScope::BothPanels]
            .into_iter()
            .find(|scope| scope.id() == id)
    }
}

/// A search's scope and options, as chosen in the lists before it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupSetup {
    /// The panel it was asked from: the trash plan's panel, and "the one
    /// in this folder".
    pub side: Side,
    /// Where it looks.
    pub scope: DupScope,
    /// The places searched: folders, and files for a marked file.
    pub roots: Vec<Place>,
    /// The least size, by its index in [`LEAST_SIZES`].
    pub least: usize,
    /// Whether whole files are compared byte by byte after their hashes
    /// match.
    pub byte_compare: bool,
    /// Whether hidden files and the files in hidden folders are read.
    pub hidden: bool,
    /// Above this many bytes to hash, the search stops and asks first;
    /// `None` never asks.
    pub ask_above: Option<u64>,
    /// The shortest time between two progress lines, in milliseconds.
    pub interval_ms: u64,
    /// Whether the search reads and fills the hash cache of the state
    /// folder; the setting `duplicates.hash_cache` gives its start.
    pub cache: bool,
}

impl DupSetup {
    /// The engine's options for this setup.
    pub fn options(&self) -> DupOptions {
        DupOptions {
            min_size: self.least_size(),
            byte_compare: self.byte_compare,
            include_hidden: self.hidden,
            ask_above: self.ask_above,
            progress_interval: Duration::from_millis(self.interval_ms),
            ..DupOptions::default()
        }
    }

    /// The least size in bytes.
    pub fn least_size(&self) -> u64 {
        LEAST_SIZES.get(self.least).copied().unwrap_or_default()
    }

    /// The options list's rows, the action first: each (id, words).
    pub fn option_rows(&self) -> Vec<(&'static str, String)> {
        let least = match self.least_size() {
            0 => "any size".to_owned(),
            bytes => format!("{} or more", human_size(bytes)),
        };
        let bytes = if self.byte_compare {
            "on, slower"
        } else {
            "off, hashes only"
        };
        let hidden = if self.hidden { "read" } else { "left out" };
        let cache = if self.cache {
            "Hash cache: on"
        } else {
            "Hash cache: off, reads every file"
        };
        vec![
            ("find", format!("Find now: {}", self.where_words())),
            ("least", format!("Least size: {least}")),
            ("bytes", format!("Byte check: {bytes}")),
            ("hidden", format!("Hidden files: {hidden}")),
            ("cache", cache.to_owned()),
        ]
    }

    /// Where it looks, in words: "D:\photos", "3 marked entries", "both
    /// panels".
    pub fn where_words(&self) -> String {
        match &self.scope {
            DupScope::ThisFolder => self
                .roots
                .first()
                .map(ToString::to_string)
                .unwrap_or_default(),
            DupScope::Marked => count(self.roots.len() as u64, "marked entry", "marked entries"),
            DupScope::BothPanels => "both panels".to_owned(),
            DupScope::Collection(name) => format!("collection {}", display_name(name.as_str())),
        }
    }

    /// The jobs line as the search starts: "Finding duplicates in
    /// D:\photos".
    pub fn start_line(&self) -> String {
        format!("Finding duplicates in {}", self.where_words())
    }
}

/// What the app asks the runtime for duplicates.
#[derive(Clone, Debug, PartialEq)]
pub enum DupsAsk {
    /// Search, as a job.
    Find {
        /// The job.
        job: JobId,
        /// The scope and options, given back with the answer.
        setup: Box<DupSetup>,
    },
    /// Read every keeper and every marked copy again before the trash, as
    /// a job.
    Recheck {
        /// The job.
        job: JobId,
        /// The groups and their marks, given back with the answer.
        view: Box<DupView>,
    },
    /// Plan links in place of the marked copies, as a job (alpha 6). The
    /// plan never reads the hash cache (ruling R12).
    Link {
        /// The planning job, in the Jobs list while it reads.
        job: JobId,
        /// The plan's own job, a fresh one.
        plan_job: JobId,
        /// Hard or symbolic.
        kind: diroxide_core::access::LinkKind,
        /// The groups and their marks, given back with the answer.
        view: Box<DupView>,
    },
    /// Read what a delete for good would delete, planning nothing, as a
    /// job (the engine's preview).
    Preview {
        /// The job.
        job: JobId,
        /// The groups and their marks, given back with the answer.
        view: Box<DupView>,
    },
    /// Plan the delete for good with the count the owner typed, as a job.
    DeleteForGood {
        /// The planning job.
        job: JobId,
        /// The plan's own job, a fresh one.
        plan_job: JobId,
        /// The number typed, which reaches the engine as typed.
        typed: u64,
        /// The copies the preview listed, each with its kept copy, given
        /// back with the answer.
        listed: Vec<(Place, Place)>,
        /// The groups and their marks, given back with the answer.
        view: Box<DupView>,
    },
    /// Look up a collection's items, for a search of them: the ones there
    /// are its roots, the gone ones are counted.
    CollectionRoots {
        /// The panel that asked.
        side: Side,
        /// The collection's name.
        name: String,
    },
    /// The owner's answer to a search waiting on its large-read question.
    Answer {
        /// The search.
        job: JobId,
        /// Yes goes on; No ends it.
        yes: bool,
    },
}

/// What the runtime answers a [`DupsAsk`].
#[derive(Debug)]
pub enum DupsNote {
    /// How far a search or a check has got, at the setup's interval.
    Progress {
        /// The job.
        job: JobId,
        /// The step and the counts.
        progress: DupProgress,
    },
    /// A search ended.
    Found {
        /// The job.
        job: JobId,
        /// The scope and options it ran with.
        setup: Box<DupSetup>,
        /// The groups, or why there are none.
        result: Result<Box<DupResult>, DupError>,
        /// Copies left out after the search because they are hidden or
        /// in a hidden folder.
        hidden_left_out: u64,
        /// Lines to say beside the result: the hash cache that could not
        /// be read or saved.
        warnings: Vec<String>,
    },
    /// A search waits on its large-read question: the worker holds it
    /// until the owner answers, cancels, or the channel drops.
    Asked {
        /// The search.
        job: JobId,
        /// Its scope and options.
        setup: Box<DupSetup>,
        /// What it would read.
        estimate: DupEstimate,
    },
    /// A collection's items were looked up for a search.
    CollectionRoots {
        /// The panel that asked.
        side: Side,
        /// The collection's name.
        name: String,
        /// The items there, the search's roots.
        roots: Vec<Place>,
        /// How many items are gone.
        gone: u64,
        /// Or why the collection could not be read.
        problem: Option<String>,
    },
    /// The check before the trash ended.
    Rechecked {
        /// The job.
        job: JobId,
        /// The groups and their marks it checked.
        view: Box<DupView>,
        /// What may go, and what was held back.
        result: Result<Rechecked, DupError>,
    },
    /// A link plan was made, or refused.
    Linked {
        /// The planning job.
        job: JobId,
        /// Hard or symbolic.
        kind: diroxide_core::access::LinkKind,
        /// The groups and their marks.
        view: Box<DupView>,
        /// The plan and what it left out, or the engine's refusal.
        result: Result<Box<ActPlan>, OpsError>,
    },
    /// What a delete for good would delete was read.
    Previewed {
        /// The job.
        job: JobId,
        /// The groups and their marks.
        view: Box<DupView>,
        /// Each copy with its kept copy, and the copies left out; or the
        /// engine's refusal.
        result: Result<DeletePreview, OpsError>,
    },
    /// The delete for good was planned with the typed count, or refused.
    Deleting {
        /// The planning job.
        job: JobId,
        /// The copies the preview listed.
        listed: Vec<(Place, Place)>,
        /// The groups and their marks.
        view: Box<DupView>,
        /// The plan, or the engine's refusal.
        result: Result<Box<ActPlan>, OpsError>,
    },
}

/// The progress line, the step first and within 40 cells: "Hashing 120
/// of 450 files" (24 cells), "Listing, 1,200 files found".
pub fn progress_line(progress: &DupProgress) -> String {
    if progress.paused {
        return progress.describe();
    }
    let of = |word: &str| {
        format!(
            "{word} {} of {}",
            grouped(progress.files_done),
            files(progress.files_total)
        )
    };
    match progress.stage {
        DupStage::Listing => format!("Listing, {} found", files(progress.files_done)),
        DupStage::QuickCheck => of("Quick check,"),
        DupStage::Hashing => of("Hashing"),
        DupStage::Comparing => of("Comparing"),
        DupStage::Rechecking => of("Checking again,"),
    }
}

fn files(n: u64) -> String {
    match n {
        0 | 1 => count(n, "file", "files"),
        _ => format!("{} files", grouped(n)),
    }
}

/// The groups a search found and the copies marked in each.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupView {
    /// The scope and options it ran with.
    pub setup: DupSetup,
    /// The groups.
    pub result: DupResult,
    /// Each group's copies, marked or not, in the group's order.
    pub marks: Vec<Vec<bool>>,
    /// Copies left out after the search as hidden.
    pub hidden_left_out: u64,
}

impl DupView {
    /// The groups, nothing marked.
    pub fn new(setup: DupSetup, result: DupResult, hidden_left_out: u64) -> Self {
        let marks = result
            .groups
            .iter()
            .map(|g| vec![false; g.files.len()])
            .collect();
        Self {
            setup,
            result,
            marks,
            hidden_left_out,
        }
    }

    /// The line said as the groups open: the count line first, then what
    /// was left out: "1 group, 2 files, 5 bytes to free. 1 empty file left
    /// out."
    pub fn start_line(&self) -> String {
        // The engine's notes say the hidden files left out (lane AS).
        let mut parts = vec![self.result.count_line()];
        parts.extend(self.result.notes());
        format!("{}.", parts.join(". "))
    }

    /// The groups list's title: "Duplicates, 3 groups".
    pub fn title(&self) -> String {
        format!(
            "Duplicates, {}",
            count(self.result.groups.len() as u64, "group", "groups")
        )
    }

    /// A group's row, the number first, and its marks: "Group 1 of 3, 3
    /// copies, 2.1 MB each, 4.2 MB to free", "2 marked".
    pub fn group_row(&self, group: usize) -> Option<(String, String)> {
        let found = self.result.groups.get(group)?;
        let row = found.row(group + 1, self.result.groups.len());
        let marked = self.marked_in(group);
        let marks = if marked == 0 {
            "none marked".to_owned()
        } else {
            format!("{marked} marked")
        };
        Some((row, marks))
    }

    /// How many copies of a group are marked.
    pub fn marked_in(&self, group: usize) -> usize {
        self.marks
            .get(group)
            .map(|m| m.iter().filter(|on| **on).count())
            .unwrap_or_default()
    }

    /// A copy's row, its mark first and its name next: "Kept: a.txt, in
    /// D:\x", "Marked: b.txt, in D:\y".
    pub fn member_row(&self, group: usize, file: usize) -> Option<String> {
        let member = self.member(group, file)?;
        let word = if self.is_marked(group, file) {
            "Marked"
        } else {
            "Kept"
        };
        Some(format!("{word}: {}", member.row()))
    }

    /// The members list's title: "Group 1 of 3, 3 copies".
    pub fn members_title(&self, group: usize) -> String {
        let files = self
            .result
            .groups
            .get(group)
            .map(|g| g.files.len())
            .unwrap_or_default();
        format!(
            "Group {} of {}, {}",
            group + 1,
            self.result.groups.len(),
            count(files as u64, "copy", "copies")
        )
    }

    /// One copy of a group.
    pub fn member(&self, group: usize, file: usize) -> Option<&DupFile> {
        self.result.groups.get(group)?.files.get(file)
    }

    /// Whether a copy is marked.
    pub fn is_marked(&self, group: usize, file: usize) -> bool {
        self.marks
            .get(group)
            .and_then(|m| m.get(file))
            .copied()
            .unwrap_or_default()
    }

    /// Changes a copy's mark; the line to say: "Marked b.txt", "Kept
    /// b.txt". Marking the last unmarked copy is refused with
    /// [`ONE_COPY_MUST_STAY`].
    pub fn toggle(&mut self, group: usize, file: usize) -> Result<String, &'static str> {
        let name = self
            .member(group, file)
            .and_then(|m| m.place.name().map(|n| display_name(n).into_owned()))
            .ok_or(ONE_COPY_MUST_STAY)?;
        let marks = self.marks.get_mut(group).ok_or(ONE_COPY_MUST_STAY)?;
        let was = marks.get(file).copied().unwrap_or_default();
        if !was && marks.iter().filter(|on| !**on).count() <= 1 {
            return Err(ONE_COPY_MUST_STAY);
        }
        if let Some(mark) = marks.get_mut(file) {
            *mark = !was;
        }
        Ok(if was {
            format!("Kept {name}")
        } else {
            format!("Marked {name}")
        })
    }

    /// Marks every copy but the ones `rule` keeps, in every group, as the
    /// engine's helper chooses; a group it leaves alone keeps its marks.
    /// Returns the helper's choice, for its words.
    pub fn apply(&mut self, rule: &KeepRule) -> Selection {
        let selection = select(&self.result, rule);
        for choice in &selection.choices {
            if choice.mark.is_empty() {
                continue;
            }
            if let Some(marks) = self.marks.get_mut(choice.group) {
                marks.iter_mut().for_each(|m| *m = false);
                for file in &choice.mark {
                    if let Some(mark) = marks.get_mut(*file) {
                        *mark = true;
                    }
                }
            }
        }
        selection
    }

    /// The marks as a selection for the engine's check: in each group, the
    /// unmarked copies kept and the marked ones marked.
    pub fn selection(&self) -> Selection {
        let mut choices = Vec::new();
        let mut marked = Vec::new();
        let mut bytes = 0u64;
        for (at, group) in self.result.groups.iter().enumerate() {
            let (mut keep, mut mark) = (Vec::new(), Vec::new());
            for (file, member) in group.files.iter().enumerate() {
                if self.is_marked(at, file) {
                    mark.push(file);
                    marked.push(member.place.clone());
                    if member.same_file_as.is_none() {
                        bytes = bytes.saturating_add(group.size);
                    }
                } else {
                    keep.push(file);
                }
            }
            choices.push(GroupChoice {
                group: at,
                keep,
                mark,
                left_alone: None,
            });
        }
        Selection {
            rule: KeepRule::default(),
            choices,
            marked,
            bytes,
        }
    }

    /// The marked copies and the bytes they free.
    pub fn marked_totals(&self) -> (usize, u64) {
        let selection = self.selection();
        (selection.marked.len(), selection.bytes)
    }

    /// The trash row's details, after [`TRASH_ROW`]: "4 files, 44 KB",
    /// "none marked yet".
    pub fn trash_details(&self) -> String {
        let (files, bytes) = self.marked_totals();
        if files == 0 {
            return "none marked yet".to_owned();
        }
        format!(
            "{}, {}",
            count(files as u64, "file", "files"),
            human_size(bytes)
        )
    }

    /// The bytes each marked copy frees, by its place.
    pub fn sizes_of(&self, places: &[Place]) -> Vec<(Place, u64)> {
        places
            .iter()
            .map(|place| (place.clone(), self.bytes_of(std::slice::from_ref(place))))
            .collect()
    }

    /// What the search saw of a copy, for the plan's check before each
    /// step: its kind, size and time as hashed.
    pub fn seen(&self, place: &Place) -> Option<Entry> {
        let member = self
            .result
            .groups
            .iter()
            .flat_map(|g| g.files.iter())
            .find(|f| &f.place == place)?;
        let name = member.place.name().unwrap_or_default().to_owned();
        let mut entry = Entry::new(name, EntryKind::File);
        entry.size = Some(member.size);
        entry.modified = member.modified;
        Some(entry)
    }

    /// The bytes the given copies free.
    pub fn bytes_of(&self, places: &[Place]) -> u64 {
        self.result
            .groups
            .iter()
            .flat_map(|g| g.files.iter().map(move |f| (g.size, f)))
            .filter(|(_, f)| f.same_file_as.is_none() && places.contains(&f.place))
            .map(|(size, _)| size)
            .sum()
    }
}

/// The trash question, the count first: "Trash 4 copies, 44 KB? y or n".
pub fn trash_question(files: usize, bytes: u64) -> String {
    format!(
        "Trash {}, {}? y or n",
        count(files as u64, "copy", "copies"),
        human_size(bytes)
    )
}

/// The report after duplicates went to the trash (lane AS): the trash's
/// bytes freed first, then the trash's own sentence: "Freed 4.0 KB:
/// moved 2 items to the trash. They can be restored."
pub fn freed_line(items: u64, bytes: u64) -> String {
    let moved = diroxide_core::catalog::moved_to_trash(items).text;
    let moved = match moved.strip_prefix("Moved") {
        Some(rest) => format!("moved{rest}"),
        None => moved,
    };
    format!("Freed {}: {moved}", human_size(bytes))
}

/// "3 hidden files left out".
pub fn hidden_line(n: u64) -> String {
    if n == 1 {
        return "1 hidden file left out".to_owned();
    }
    format!("{} hidden files left out", grouped(n))
}

/// Drops from `result` the copies `hidden` says are hidden, and every
/// group left with fewer than two; the number dropped.
pub fn leave_out(result: &mut DupResult, hidden: impl Fn(&Place) -> bool) -> u64 {
    let mut dropped = 0;
    for group in &mut result.groups {
        let keep: Vec<bool> = group.files.iter().map(|f| !hidden(&f.place)).collect();
        if keep.iter().all(|k| *k) {
            continue;
        }
        let mut new_index = Vec::with_capacity(keep.len());
        let mut next = 0usize;
        for k in &keep {
            new_index.push(k.then_some(next));
            if *k {
                next += 1;
            }
        }
        let mut files = Vec::new();
        for (at, mut file) in std::mem::take(&mut group.files).into_iter().enumerate() {
            if !keep[at] {
                dropped += 1;
                continue;
            }
            file.same_file_as = file.same_file_as.and_then(|of| new_index[of]);
            files.push(file);
        }
        group.files = files;
    }
    result.groups.retain(|g| g.distinct() >= 2);
    result.groups.sort_by_key(|g| std::cmp::Reverse(g.waste()));
    dropped
}

#[cfg(test)]
mod tests {
    use diroxide_core::Timestamp;
    use diroxide_ops::dups::DupGroup;

    use super::*;

    /// A place written the Unix way, on Windows under `C:`; no test reads
    /// it.
    fn place(text: &str) -> Place {
        if cfg!(windows) {
            Place::parse(&format!("C:{}", text.replace('/', "\\"))).unwrap()
        } else {
            Place::parse(text).unwrap()
        }
    }

    fn file(path: &str, found: usize, day: u8) -> DupFile {
        DupFile {
            place: place(path),
            size: 2_000,
            modified: Timestamp::from_civil(2026, 11, day, 9, 0, 0, diroxide_core::UtcOffset::UTC),
            found,
            same_file_as: None,
        }
    }

    pub(crate) fn result() -> DupResult {
        DupResult {
            groups: vec![DupGroup {
                size: 2_000,
                files: vec![
                    file("/a/new.txt", 0, 10),
                    file("/b/old.txt", 1, 2),
                    file("/c/mid.txt", 2, 5),
                ],
                digest: vec![1, 2, 3],
                bytes_compared: false,
            }],
            files_seen: 5,
            left_out: Vec::new(),
            empty_left_out: 1,
            small_left_out: 0,
            hidden_left_out: 0,
            hard_links_left_out: 0,
            unreadable: 0,
            reached_twice: 0,
            no_quick: 0,
            hasher: "BLAKE3",
        }
    }

    fn setup() -> DupSetup {
        DupSetup {
            side: Side::Left,
            scope: DupScope::ThisFolder,
            roots: vec![place("/a")],
            least: 0,
            byte_compare: false,
            hidden: false,
            ask_above: None,
            interval_ms: 500,
            cache: false,
        }
    }

    fn cells(text: &str) -> usize {
        text.chars().count()
    }

    #[test]
    fn the_words_fit_a_line_of_the_display() {
        for (line, n) in [
            (ONE_COPY_MUST_STAY, 19),
            (NO_GROUPS_OPEN, 36),
            (NOTHING_MARKED, 38),
            (NOTHING_TRASHED, 27),
            (MARKS_UNCHANGED, 31),
            (NOTHING_SEARCHED, 32),
            (SCOPE_TITLE, 21),
            (OPTIONS_TITLE, 23),
            (RULES_TITLE, 21),
        ] {
            assert_eq!(cells(line), n, "{line}");
        }
        let mut hashing = DupProgress::start(DupStage::Hashing, 450, 0);
        hashing.files_done = 120;
        assert_eq!(progress_line(&hashing), "Hashing 120 of 450 files");
        assert_eq!(cells(&progress_line(&hashing)), 24);
        let mut listing = DupProgress::start(DupStage::Listing, 0, 0);
        listing.files_done = 1200;
        assert_eq!(progress_line(&listing), "Listing, 1,200 files found");
        let mut checking = DupProgress::start(DupStage::Rechecking, 6, 0);
        checking.files_done = 3;
        assert_eq!(progress_line(&checking), "Checking again, 3 of 6 files");
        assert_eq!(trash_question(4, 44_000), "Trash 4 copies, 44.0 KB? y or n");
        let freed = freed_line(2, 4_000);
        assert_eq!(
            freed,
            "Freed 4.0 KB: moved 2 items to the trash. They can be restored."
        );
        assert_eq!(cells("Freed 4.0 KB: moved 2 items to the trash."), 41);
        assert_eq!(cells("Freed 4.0 KB: moved 2 items"), 27);
        assert_eq!(hidden_line(1), "1 hidden file left out");
        assert_eq!(hidden_line(3), "3 hidden files left out");
        let rows = setup().option_rows();
        assert_eq!(rows[0].1, format!("Find now: {}", place("/a")));
        assert_eq!(rows[1].1, "Least size: any size");
        assert_eq!(rows[2].1, "Byte check: off, hashes only");
        assert_eq!(rows[3].1, "Hidden files: left out");
        for (_, row) in &rows[1..] {
            assert!(cells(row) <= 40, "{row}");
        }
    }

    #[test]
    fn the_act_words_name_the_act_and_fit_a_line() {
        for (line, n) in [
            (TRASH_ROW, 28),
            (HARD_ROW, 34),
            (SYMBOLIC_ROW, 38),
            (FOR_GOOD_ROW, 26),
            (LINK_KIND_TITLE, 18),
            (NOTHING_LINKED, 15),
            (NOTHING_DELETED, 25),
            (NOTHING_TYPED, 35),
            (NOT_A_NUMBER, 34),
            (NUMBER_TOO_LONG, 37),
            (COPIES_CHANGED, 40),
            (KEPT_WOULD_GO, 37),
        ] {
            assert_eq!(cells(line), n, "{line}");
        }
        for (line, n) in [
            (link_question(3), 31),
            (link_question(1), 28),
            (for_good_question(4), 24),
            (for_good_question(1), 23),
            (for_good_label(4), 33),
            (for_good_label(1), 32),
            (typed_wrong(5), 29),
        ] {
            assert_eq!(cells(&line), n, "{line}");
        }
        assert_eq!(link_question(3), "Link 3 copies to the ones kept?");
        assert_eq!(link_question(1), "Link 1 copy to the one kept?");
        assert_eq!(for_good_question(4), "Delete 4 files for good?");
        assert_eq!(for_good_label(4), "Type 4 to delete 4 files for good");
        assert_eq!(for_good_label(1), "Type 1 to delete 1 file for good");
        assert_eq!(typed_wrong(5), "Typed 5. Nothing was deleted.");
        let row = for_good_row(&place("/m/a.txt"), &place("/k/a.txt"));
        assert!(row.starts_with("a.txt, in "), "{row}");
        assert!(
            row.ends_with(&format!(", kept: {}", place("/k/a.txt"))),
            "{row}"
        );
    }

    #[test]
    fn a_copys_row_says_its_mark_and_name_first_with_a_long_folder() {
        let deep = "/a/very/long/folder/name/that/goes/on/and/on/for/a/while";
        let mut found = result();
        found.groups[0].files[0].place = place(&format!("{deep}/new.txt"));
        let view = DupView::new(setup(), found, 0);
        let row = view.member_row(0, 0).unwrap();
        assert!(row.chars().count() > 40, "{row}");
        let first: String = row.chars().take(40).collect();
        assert!(first.starts_with("Kept: new.txt, in "), "{first}");
        // The group's row: its number and count first, inside 40 cells.
        let (group, _) = view.group_row(0).unwrap();
        let first: String = group.chars().take(40).collect();
        assert!(first.starts_with("Group 1 of 1, 3 copies"), "{first}");
    }

    #[test]
    fn the_typed_count_is_a_whole_number_or_deletes_nothing() {
        assert_eq!(typed_count(" 4 "), Ok(4));
        assert_eq!(typed_count(""), Err(NOTHING_TYPED));
        assert_eq!(typed_count("   "), Err(NOTHING_TYPED));
        assert_eq!(typed_count("four"), Err(NOT_A_NUMBER));
        assert_eq!(typed_count("+4"), Err(NOT_A_NUMBER));
        assert_eq!(typed_count("-4"), Err(NOT_A_NUMBER));
        assert_eq!(typed_count("4.0"), Err(NOT_A_NUMBER));
        assert_eq!(typed_count(&"9".repeat(40)), Err(NUMBER_TOO_LONG));
        assert_eq!(typed_count("18446744073709551616"), Err(NUMBER_TOO_LONG));
    }

    #[test]
    fn the_result_lines_name_the_act_and_say_each_cause_once() {
        use diroxide_core::access::LinkKind;
        let hard = DupAct::Link(LinkKind::Hard);
        let lines = act_result_lines(hard, 3, 3, 30, false, &[], &[]);
        assert_eq!(lines, ["Linked 3 copies, 30 bytes freed"]);
        assert_eq!(cells(&lines[0]), 31);
        let lines = act_result_lines(DupAct::DeleteForGood, 4, 4, 44_000, false, &[], &[]);
        assert_eq!(lines, ["Deleted 4 files for good. 44.0 KB freed."]);
        assert_eq!(cells(&lines[0]), 40);
        // Every copy failed the same way: never "Linked 0 copies", and
        // the cause once.
        let cause = "Not linked: Cannot link: needs developer mode.".to_owned();
        let failed: Vec<(Place, String)> = ["/m/1", "/m/2", "/m/3"]
            .iter()
            .map(|p| (place(p), cause.clone()))
            .collect();
        let lines = act_result_lines(hard, 3, 0, 0, false, &failed, &[]);
        assert_eq!(
            lines,
            [
                "Nothing linked. 3 copies failed.",
                "Cannot link: needs developer mode."
            ]
        );
        assert_eq!(cells(&lines[0]), 32);
        // Some failed: the result for the copies done, then each cause
        // once, its count first.
        let lines = act_result_lines(hard, 5, 2, 20, false, &failed, &[]);
        assert_eq!(lines[0], "Linked 2 copies, 20 bytes freed");
        assert_eq!(
            lines[1],
            "3 copies not linked: Cannot link: needs developer mode."
        );
        assert_eq!(cells("3 copies not linked: "), 21);
        assert_eq!(lines.len(), 2);
        // A cancel says how many were done and how many not.
        let lines = act_result_lines(hard, 3, 1, 10, true, &[], &[]);
        assert_eq!(lines, ["Cancelled: 1 linked, 2 not."]);
        let lines = act_result_lines(DupAct::DeleteForGood, 3, 1, 10, true, &[], &[]);
        assert_eq!(lines, ["Cancelled: 1 deleted for good, 2 not."]);
        assert_eq!(cells(&lines[0]), 37);
        let skipped = vec![(
            place("/m/1"),
            "Not deleted, changed: copies differ now".to_owned(),
        )];
        let lines = act_result_lines(DupAct::DeleteForGood, 2, 1, 10, false, &skipped, &[]);
        assert_eq!(lines[1], "1 copy not deleted, changed: copies differ now");
        let lines = act_result_lines(DupAct::DeleteForGood, 1, 0, 0, false, &skipped, &[]);
        assert_eq!(
            lines,
            [
                "Nothing deleted for good: 1 failed.",
                "Not deleted, changed: copies differ now"
            ]
        );
        assert_eq!(cells(&lines[0]), 35);
    }

    #[test]
    fn a_plan_that_would_remove_a_kept_copy_is_refused() {
        use diroxide_ops::{Plan, Step};
        let view = {
            let mut view = DupView::new(setup(), result(), 0);
            view.apply(&KeepRule::Oldest);
            view
        };
        let step = |place_: &str, kept: &str| Step::Deduplicate {
            place: place(place_),
            kept: place(kept),
            request: None,
        };
        let job = JobId::new(5);
        let kind = diroxide_core::JobKind::Deduplicate;
        let policy = diroxide_core::ConflictPolicy::Skip;
        let good = Plan::new(
            job,
            kind,
            vec![
                step("/a/new.txt", "/b/old.txt"),
                step("/c/mid.txt", "/b/old.txt"),
            ],
            policy,
        );
        assert_eq!(check_act_plan(&good, &view.selection()), Ok(()));
        let bad = Plan::new(
            job,
            kind,
            vec![
                step("/a/new.txt", "/b/old.txt"),
                step("/b/old.txt", "/c/mid.txt"),
            ],
            policy,
        );
        assert_eq!(
            check_act_plan(&bad, &view.selection()),
            Err(KEPT_WOULD_GO.to_owned())
        );
        let itself = Plan::new(job, kind, vec![step("/a/new.txt", "/a/new.txt")], policy);
        assert!(check_act_plan(&itself, &view.selection()).is_err());
        let trash = Plan::new(
            job,
            kind,
            vec![Step::Trash {
                place: place("/a/new.txt"),
            }],
            policy,
        );
        assert!(check_act_plan(&trash, &view.selection()).is_err());
        let mut none_kept = view.selection();
        none_kept.choices[0].keep.clear();
        assert_eq!(
            check_act_plan(&good, &none_kept),
            Err("Refused: group 1 would keep no copy".to_owned())
        );
    }

    #[test]
    fn the_groups_open_with_nothing_marked_and_their_count_line_first() {
        let found = DupResult {
            hidden_left_out: 2,
            ..result()
        };
        let view = DupView::new(setup(), found, 2);
        assert_eq!(
            view.start_line(),
            "1 group, 3 files, 4.0 KB to free. 1 empty file left out. 2 hidden files left out."
        );
        assert_eq!(view.title(), "Duplicates, 1 group");
        let (row, marks) = view.group_row(0).unwrap();
        assert_eq!(row, "Group 1 of 1, 3 copies, 2.0 KB each, 4.0 KB to free");
        assert_eq!(marks, "none marked");
        assert_eq!(view.trash_details(), "none marked yet");
        assert_eq!(view.members_title(0), "Group 1 of 1, 3 copies");
        assert!(view.member_row(0, 0).unwrap().starts_with("Kept: new.txt"));
    }

    #[test]
    fn a_rule_marks_all_but_its_keeper_and_the_last_copy_always_stays() {
        let mut view = DupView::new(setup(), result(), 0);
        let chosen = view.apply(&KeepRule::Oldest);
        assert_eq!(
            chosen.summary(),
            "Marked 2 files, 4.0 KB. Kept the oldest in 1 group."
        );
        assert!(!view.is_marked(0, 1), "the oldest stays");
        assert!(view.is_marked(0, 0) && view.is_marked(0, 2));
        assert_eq!(view.group_row(0).unwrap().1, "2 marked");
        assert_eq!(view.trash_details(), "2 files, 4.0 KB");
        assert!(
            view.member_row(0, 0)
                .unwrap()
                .starts_with("Marked: new.txt")
        );
        // Marking the keeper too is refused: one copy must stay.
        assert_eq!(view.toggle(0, 1), Err(ONE_COPY_MUST_STAY));
        assert_eq!(view.toggle(0, 0).as_deref(), Ok("Kept new.txt"));
        assert_eq!(view.toggle(0, 1).as_deref(), Ok("Marked old.txt"));
        assert_eq!(view.toggle(0, 0), Err(ONE_COPY_MUST_STAY));
        let selection = view.selection();
        assert_eq!(selection.choices[0].keep, [0]);
        assert_eq!(selection.choices[0].mark, [1, 2]);
        assert_eq!(selection.bytes, 4_000);
        let seen = view.seen(&place("/b/old.txt")).unwrap();
        assert_eq!(seen.size, Some(2_000));
        assert_eq!(seen.kind, EntryKind::File);
        assert_eq!(view.bytes_of(&selection.marked), 4_000);
    }

    #[test]
    fn hidden_copies_are_left_out_and_a_lone_copy_is_no_group() {
        let mut found = result();
        let dropped = leave_out(&mut found, |p| p.is_within(&place("/c")));
        assert_eq!(dropped, 1);
        assert_eq!(found.groups[0].files.len(), 2);
        let dropped = leave_out(&mut found, |p| p.is_within(&place("/b")));
        assert_eq!(dropped, 1);
        assert!(found.groups.is_empty(), "one copy left is no group");
    }
}
