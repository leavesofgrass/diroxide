//! The targets of a file command on the search results (alpha 7, lane
//! RP1): the hits with a map from a row's id to its hit, one action that
//! waits while its targets are checked, and what the check found.
//!
//! The app's side of it, which row ids an action takes and what is said,
//! is in `searching.rs`; the reading of the files is the runtime's
//! ([`Request::CheckTargets`](crate::Request::CheckTargets)).

use std::collections::{HashMap, HashSet};

use diroxide_core::format::{count, grouped};
use diroxide_core::{CommandId, DialogId, JobKind, ListModel, Place, Side, Timestamp};
use diroxide_ops::JobReport;
use diroxide_search::{Freshness, SearchHit};

/// Said when Escape stops a check: nothing was done.
pub(super) const CHECK_STOPPED: &str = "Check stopped. Nothing was done.";
/// Said when an action from a results list in a panel is let go because
/// the list is not the one he acted on any more: its rows left it, or
/// another search took its place (alpha 7, lane RP4).
pub(super) const LIST_CHANGED: &str = "The list changed. Nothing was done.";

/// A list's hits in arrival order, and where each row's hit is, so a row
/// is found without a walk over them all. Hits are only added, or all
/// replaced; a row taken out of the list keeps its hit.
#[derive(Clone, Debug, Default)]
pub(super) struct Hits {
    list: Vec<SearchHit>,
    by_id: HashMap<String, usize>,
}

impl Hits {
    /// These hits, in this order.
    pub(super) fn new(hits: Vec<SearchHit>) -> Self {
        let mut all = Self::default();
        all.extend(hits);
        all
    }

    /// Adds hits at the end. Of two with one id, the first is the row's.
    pub(super) fn extend(&mut self, hits: Vec<SearchHit>) {
        for hit in hits {
            self.by_id.entry(hit.id()).or_insert(self.list.len());
            self.list.push(hit);
        }
    }

    /// The hit a row stands for.
    pub(super) fn get(&self, id: &str) -> Option<&SearchHit> {
        self.list.get(*self.by_id.get(id)?)
    }

    pub(super) fn iter(&self) -> std::slice::Iter<'_, SearchHit> {
        self.list.iter()
    }

    pub(super) fn len(&self) -> usize {
        self.list.len()
    }

    pub(super) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// The files these rows stand for, one hit for each file, in the rows'
    /// order: two rows of one file, one for each matching line, are one
    /// target. The first of its rows is the hit kept.
    pub(super) fn targets(&self, ids: &[String]) -> Vec<SearchHit> {
        let mut seen: HashSet<&Place> = HashSet::new();
        ids.iter()
            .filter_map(|id| self.get(id))
            .filter(|hit| seen.insert(&hit.place))
            .cloned()
            .collect()
    }
}

/// The places of some hits, each once, in their order.
pub(super) fn places_once<'a>(hits: impl IntoIterator<Item = &'a SearchHit>) -> Vec<Place> {
    let mut seen: HashSet<&Place> = HashSet::new();
    hits.into_iter()
        .filter(|hit| seen.insert(&hit.place))
        .map(|hit| hit.place.clone())
        .collect()
}

/// What goes on once an action's targets are checked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum TargetAction {
    /// Copy, Move, Move to the trash or Delete for good.
    Job(JobKind),
    /// The viewer at the match.
    View,
    /// The editor at the line.
    Edit,
}

/// What shows the results (alpha 7, lane RP3a).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Whereabouts {
    /// The results lister, by its dialog: one closed and opened again is
    /// another.
    Dialog(DialogId),
    /// A list in a panel, in the tab with this id.
    Panel {
        /// The panel.
        side: Side,
        /// Its tab.
        tab: u64,
    },
}

/// Where the results stand, for reading, and where they stood when an
/// action was asked for. The action goes on only when they stand the same:
/// he acts only on what he heard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Stand {
    /// What shows them.
    pub at: Whereabouts,
    /// The search or list the rows are of.
    pub search: u64,
    /// The marked rows, or the focused one.
    pub rows: Vec<String>,
    /// The focused row.
    pub focused: Option<String>,
    /// How many rows are marked.
    pub marked: usize,
}

impl Stand {
    /// Puts these marks and this focus on another list of the same rows.
    pub(super) fn restore(&self, list: &mut ListModel) {
        if self.marked > 0 {
            let marked: HashSet<&str> = self.rows.iter().map(String::as_str).collect();
            list.select_matching(|row| marked.contains(row.id.as_str()));
        }
        if let Some(focused) = &self.focused {
            list.focus_id(focused);
        }
    }
}

/// The one action that waits for its targets' check.
#[derive(Clone, Debug)]
pub(super) struct Waiting {
    /// The check's number: an older check's answer is dropped.
    pub token: u64,
    /// The search or list the rows are of.
    pub search: u64,
    /// The command, so a second press of it is known.
    pub command: CommandId,
    /// What goes on.
    pub action: TargetAction,
    /// The files, one hit each.
    pub targets: Vec<SearchHit>,
    /// Where the results stood.
    pub stand: Stand,
    /// The panel that was active.
    pub side: Side,
    /// The other panel's folder then: where a copy or a move goes.
    pub destination: Place,
}

/// An action of a panel list that was let go before its check answered,
/// and nothing said so yet (alpha 7, lane RP4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LostCheck {
    /// The search its rows were of.
    pub search: u64,
    /// Whether it was a file job, which is never let go in silence, or
    /// View.
    pub job: bool,
    /// Whether rows left the list, or came back to it, so it is not the
    /// list he acted on.
    pub list_changed: bool,
}

/// A copy, a move or a move to the trash that began on a results list in a
/// panel (alpha 7, lane RP4). What comes after the job reads this, never
/// the job's own kind: a copy into a zip and a member moved to the trash
/// are both rewrites. Good while the job's flow is there.
#[derive(Clone, Debug)]
pub(super) struct ListJob {
    /// The search its rows were of.
    pub search: u64,
    /// The command pressed.
    pub kind: JobKind,
    /// The files it acts on.
    pub places: Vec<Place>,
    /// The panel of the list.
    pub side: Side,
    /// Its tab.
    pub tab: u64,
    /// The row under the cursor when the command was pressed.
    pub focused: Option<String>,
}

impl ListJob {
    /// The files whose rows leave the list now that the job ended: moved
    /// or trashed, by the command he pressed. A file that failed or was
    /// skipped stays, and so does a folder that still holds one. After a
    /// Move that was cancelled or stopped, every row stays.
    pub(super) fn gone(&self, report: &JobReport) -> HashSet<Place> {
        if !matches!(self.kind, JobKind::Move | JobKind::Trash) {
            return HashSet::new();
        }
        // A change inside a zip is done whole or not at all, and its
        // report names the files kept in it, not the ones taken out.
        if report.kind == JobKind::Rewrite {
            let whole = report.failed.is_empty() && report.skipped.is_empty() && !report.cancelled;
            return if whole {
                self.places.iter().cloned().collect()
            } else {
                HashSet::new()
            };
        }
        // A folder moved item by item is "done" as soon as its target is
        // made, before anything in it went. Cut short, the report does not
        // tell it from one that is gone. A trash or a delete says "done"
        // only of what is gone.
        if self.kind == JobKind::Move && (report.cancelled || report.stopped) {
            return HashSet::new();
        }
        let done: HashSet<&Place> = report.done.iter().collect();
        let mut stays: HashSet<Place> = HashSet::new();
        for (place, _) in report.failed.iter().chain(&report.skipped) {
            let mut up = Some(place.clone());
            while let Some(place) = up {
                up = place.parent();
                if !stays.insert(place) {
                    break;
                }
            }
        }
        self.places
            .iter()
            .filter(|place| done.contains(place) && !stays.contains(place))
            .cloned()
            .collect()
    }
}

/// The last "Press again to go on.", once it was said: a Move, a Move to
/// the trash or a Delete for good did nothing because files changed since
/// they were listed, or could not be checked (alpha 7, lane RP1b). The
/// same command goes on at its next press when the results still stand the
/// same and the new check finds nothing he did not hear of.
#[derive(Clone, Debug)]
pub(super) struct Heard {
    /// The search or list the rows are of.
    pub search: u64,
    /// The command that did nothing.
    pub command: CommandId,
    /// Where the results stood.
    pub stand: Stand,
    /// The files that changed or could not be checked, and which of the
    /// two.
    doubts: HashMap<Place, Freshness>,
    /// When the line was said.
    pub said_at: Timestamp,
}

impl Heard {
    /// What the line for this action, said now, is about.
    pub(super) fn new(waiting: &Waiting, checked: &CheckedTargets, now: Timestamp) -> Self {
        Self {
            search: waiting.search,
            command: waiting.command.clone(),
            stand: waiting.stand.clone(),
            doubts: checked.doubts(),
            said_at: now,
        }
    }

    /// Whether this is the press after the line: the same command on the
    /// same rows, and every file changed or not checkable now was so when
    /// the line was said.
    pub(super) fn covers(&self, waiting: &Waiting, checked: &CheckedTargets) -> bool {
        self.search == waiting.search
            && self.command == waiting.command
            && self.stand == waiting.stand
            && checked
                .doubts()
                .iter()
                .all(|(place, state)| self.doubts.get(place) == Some(state))
    }
}

/// The first word after a row's name for what a check found: "gone",
/// "changed" or "not checked". `None` for a file as listed.
pub(super) fn state_word(state: Option<Freshness>) -> Option<&'static str> {
    match state? {
        Freshness::Fresh => None,
        Freshness::Changed => Some("changed"),
        Freshness::Gone => Some("gone"),
        Freshness::Unknown => Some("not checked"),
    }
}

/// An action's targets, each with what its check found.
#[derive(Clone, Debug)]
pub(super) struct CheckedTargets {
    found: Vec<(SearchHit, Freshness)>,
}

impl CheckedTargets {
    /// The targets with the answers, matched by place; a target with no
    /// answer could not be checked.
    pub(super) fn new(targets: Vec<SearchHit>, answers: Vec<(Place, Freshness)>) -> Self {
        let answers: HashMap<Place, Freshness> = answers.into_iter().collect();
        let found = targets
            .into_iter()
            .map(|hit| {
                let state = answers.get(&hit.place).copied();
                (hit, state.unwrap_or(Freshness::Unknown))
            })
            .collect();
        Self { found }
    }

    /// How many files were checked.
    pub(super) fn len(&self) -> usize {
        self.found.len()
    }

    /// The files the check found so, in the rows' order: gone, changed,
    /// not checkable, or as listed.
    pub(super) fn in_state(&self, state: Freshness) -> Vec<&SearchHit> {
        self.found
            .iter()
            .filter(|(_, found)| *found == state)
            .map(|(hit, _)| hit)
            .collect()
    }

    /// What was found, by place.
    pub(super) fn by_place(&self) -> HashMap<&Place, Freshness> {
        self.found
            .iter()
            .map(|(hit, state)| (&hit.place, *state))
            .collect()
    }

    /// The files.
    pub(super) fn into_places(self) -> Vec<Place> {
        self.found.into_iter().map(|(hit, _)| hit.place).collect()
    }

    /// Why a job does nothing, when files are gone, the count first: "3 of
    /// 5 are gone. Nothing was done. First: notes.txt." For the only
    /// target: "Gone: notes.txt. Nothing was done."
    pub(super) fn gone_line(&self) -> Option<String> {
        let gone = self.in_state(Freshness::Gone);
        let name = gone.first()?.entry.display_name();
        if self.len() == 1 {
            return Some(format!("Gone: {name}. Nothing was done."));
        }
        let are = if gone.len() == 1 { "is" } else { "are" };
        Some(format!(
            "{} of {} {are} gone. Nothing was done. First: {name}.",
            grouped(gone.len() as u64),
            grouped(self.len() as u64),
        ))
    }

    /// The files that changed or could not be checked, and which.
    fn doubts(&self) -> HashMap<Place, Freshness> {
        self.found
            .iter()
            .filter(|(_, state)| matches!(state, Freshness::Changed | Freshness::Unknown))
            .map(|(hit, state)| (hit.place.clone(), *state))
            .collect()
    }

    /// Why a move or a delete waits for another press, when files changed
    /// or could not be checked, the count first: "2 of 5 changed since
    /// listed. Press again to go on. First: notes.txt." For the only
    /// target: "Changed since listed: notes.txt. Press again to go on."
    /// `None` when all are as listed, and when one is gone, which stops
    /// the job whatever the others are.
    pub(super) fn doubt_line(&self) -> Option<String> {
        if !self.in_state(Freshness::Gone).is_empty() {
            return None;
        }
        let changed = self.in_state(Freshness::Changed);
        let unknown = self.in_state(Freshness::Unknown);
        let (first, one, many, those) = match (changed.first(), unknown.first()) {
            (Some(hit), _) => (
                hit,
                "Changed since listed",
                "changed since listed",
                changed.len(),
            ),
            (None, Some(hit)) => (
                hit,
                "Could not check",
                "could not be checked",
                unknown.len(),
            ),
            (None, None) => return None,
        };
        let name = first.entry.display_name();
        if self.len() == 1 {
            return Some(format!("{one}: {name}. Press again to go on."));
        }
        let mut line = format!(
            "{} of {} {many}. Press again to go on. First: {name}.",
            grouped(those as u64),
            grouped(self.len() as u64),
        );
        if !changed.is_empty() && !unknown.is_empty() {
            line.push_str(&format!(
                " {} more could not be checked.",
                grouped(unknown.len() as u64)
            ));
        }
        Some(line)
    }
}

/// Said once when a check takes long: "Checking 500 files. Escape stops."
pub(super) fn checking_line(targets: usize) -> String {
    format!(
        "Checking {}. Escape stops.",
        count(targets as u64, "file", "files")
    )
}

#[cfg(test)]
mod tests {
    use diroxide_core::format::within_cells;
    use diroxide_core::{Entry, EntryKind};
    use diroxide_search::ContentMatch;

    use super::*;

    fn hit(name: &str) -> SearchHit {
        let place = Place::parse(&format!("fake://box/{name}")).unwrap();
        SearchHit::new(place, Entry::new(name, EntryKind::File))
    }

    fn ids(hits: &[SearchHit]) -> Vec<String> {
        hits.iter().map(SearchHit::id).collect()
    }

    #[test]
    fn a_row_finds_its_hit_after_hits_are_added_and_replaced() {
        let mut hits = Hits::new(vec![hit("a.txt"), hit("b.txt")]);
        hits.extend(vec![hit("c.txt")]);
        for name in ["a.txt", "b.txt", "c.txt"] {
            assert_eq!(hits.get(&hit(name).id()), Some(&hit(name)));
        }
        assert_eq!((hits.len(), hits.is_empty()), (3, false));
        // Of two hits with one id, the first is the row's.
        let mut again = hit("a.txt");
        again.depth = 7;
        hits.extend(vec![again, hit("d.txt")]);
        assert_eq!(hits.get(&hit("a.txt").id()).unwrap().depth, 0);
        assert_eq!(hits.get(&hit("d.txt").id()), Some(&hit("d.txt")));
        hits = Hits::new(vec![hit("d.txt")]);
        assert_eq!(hits.get(&hit("a.txt").id()), None);
        assert_eq!(hits.get(&hit("d.txt").id()), Some(&hit("d.txt")));
    }

    #[test]
    fn two_rows_of_one_file_are_one_target() {
        let line = |number| hit("a.txt").with_line(ContentMatch::new(number, "x"), 0);
        let rows = vec![line(1), hit("b.txt"), line(4)];
        let hits = Hits::new(rows.clone());
        let targets = hits.targets(&ids(&rows));
        assert_eq!(ids(&targets), [line(1).id(), hit("b.txt").id()]);
        assert_eq!(places_once(&rows).len(), 2);
    }

    #[test]
    fn the_lines_say_the_count_first_and_name_the_first_gone_file() {
        let targets: Vec<SearchHit> = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"]
            .map(hit)
            .into();
        let checked = |gone: &[&str], of: usize| {
            let answers = targets.iter().take(of).map(|target| {
                let state = if gone.contains(&target.entry.name.as_str()) {
                    Freshness::Gone
                } else {
                    Freshness::Fresh
                };
                (target.place.clone(), state)
            });
            CheckedTargets::new(targets[..of].to_vec(), answers.collect()).gone_line()
        };
        assert_eq!(checked(&[], 5), None);
        let three = checked(&["b.txt", "c.txt", "e.txt"], 5).unwrap();
        assert_eq!(three, "3 of 5 are gone. Nothing was done. First: b.txt.");
        assert!(within_cells(&three, "3 of 5 are gone. Nothing was done."));
        assert_eq!(
            checked(&["b.txt"], 5).unwrap(),
            "1 of 5 is gone. Nothing was done. First: b.txt."
        );
        assert_eq!(
            checked(&["a.txt"], 1).unwrap(),
            "Gone: a.txt. Nothing was done."
        );
        assert_eq!(checking_line(500), "Checking 500 files. Escape stops.");
        assert_eq!(checking_line(1), "Checking 1 file. Escape stops.");
        for line in [CHECK_STOPPED, &checking_line(500)] {
            assert!(line.chars().count() <= 40, "{line}");
        }
    }

    /// Five files, or the first few of them, with what a check found.
    fn found(states: &[Freshness]) -> CheckedTargets {
        let names = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"];
        let targets: Vec<SearchHit> = names[..states.len()].iter().copied().map(hit).collect();
        let answers = targets.iter().zip(states);
        let answers = answers.map(|(hit, state)| (hit.place.clone(), *state));
        CheckedTargets::new(targets.clone(), answers.collect())
    }

    #[test]
    fn the_press_again_lines_say_what_is_wrong_first() {
        use Freshness::{Changed, Fresh, Gone, Unknown};
        let says = |states: &[Freshness], line: &str, start: &str| {
            assert_eq!(found(states).doubt_line().as_deref(), Some(line));
            assert!(within_cells(line, start), "{line}");
        };
        says(
            &[Changed],
            "Changed since listed: a.txt. Press again to go on.",
            "Changed since listed: a.txt.",
        );
        says(
            &[Unknown],
            "Could not check: a.txt. Press again to go on.",
            "Could not check: a.txt.",
        );
        says(
            &[Fresh, Changed, Fresh, Changed, Fresh],
            "2 of 5 changed since listed. Press again to go on. First: b.txt.",
            "2 of 5 changed since listed. Press again",
        );
        says(
            &[Fresh, Fresh, Unknown, Unknown, Fresh],
            "2 of 5 could not be checked. Press again to go on. First: c.txt.",
            "2 of 5 could not be checked.",
        );
        says(
            &[Unknown, Changed, Unknown],
            "1 of 3 changed since listed. Press again to go on. First: b.txt. 2 more could not be checked.",
            "1 of 3 changed since listed.",
        );
        says(
            &[Changed, Unknown],
            "1 of 2 changed since listed. Press again to go on. First: a.txt. 1 more could not be checked.",
            "1 of 2 changed since listed.",
        );
        // All as listed, or one gone: another line, or none.
        assert_eq!(found(&[Fresh, Fresh]).doubt_line(), None);
        assert_eq!(found(&[Changed, Gone, Unknown]).doubt_line(), None);
    }

    #[test]
    fn each_target_keeps_what_the_check_found() {
        let targets: Vec<SearchHit> = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt"]
            .map(hit)
            .into();
        let answers = vec![
            (targets[3].place.clone(), Freshness::Unknown),
            (targets[1].place.clone(), Freshness::Changed),
            (targets[0].place.clone(), Freshness::Gone),
            (targets[2].place.clone(), Freshness::Fresh),
        ];
        let checked = CheckedTargets::new(targets.clone(), answers);
        assert_eq!(checked.in_state(Freshness::Gone), [&targets[0]]);
        assert_eq!(checked.in_state(Freshness::Changed), [&targets[1]]);
        assert_eq!(checked.in_state(Freshness::Fresh), [&targets[2]]);
        // One with no answer could not be checked.
        assert_eq!(
            checked.in_state(Freshness::Unknown),
            [&targets[3], &targets[4]]
        );
        assert_eq!(checked.by_place()[&targets[1].place], Freshness::Changed);
        assert_eq!(checked.into_places().len(), 5);
    }
}
