//! A list shown inside a panel, over its place (alpha 7, lane LP1): a
//! plugin's ([`PanelList`], lane L) or one of diroxide's own
//! ([`BuiltInList`]). [`ListOver`] is either, with what both have in
//! common: the rows, the title, the count in words, the filter and the
//! sort. The place stays untouched beneath, and the list is never saved.
//!
//! The two are kept apart by their names. "A plugin's list" is what a
//! plugin opened and what the plugins are told of; "a list over the
//! panel" is either kind, and is what the panel, the title, the keys and
//! the refusals ask about. A plugin never hears of a built-in list.
//!
//! A new built-in list is a value of [`BuiltIn`] with its title, its
//! words and its columns, and the code that fills its rows and answers
//! Enter; everything else here and in the app serves it as it is.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use diroxide_core::format::count;
use diroxide_core::{ListModel, ListRow, Side, Timestamp};
use thiserror::Error;

use crate::panel::natural_cmp;
use crate::plugins::lister::PanelList;

/// The help of a Sort list, a plugin's or a built-in one's.
const SORT_HELP: &str =
    "Up and Down choose, Enter sorts, the same choice again reverses, Escape closes.";

/// Which of diroxide's own lists a panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BuiltIn {
    /// What is in the system trash.
    Trash,
    /// The drives, mounts, connected storages and devices.
    Volumes,
    /// What a search found, in the order it was found
    /// ([`BuiltInList::results`]).
    Results,
}

/// A column of a built-in list: what it is said by, and how it sorts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltInColumn {
    /// Its id, for the Sort list.
    pub id: &'static str,
    /// Its header, in the list's description: "Deleted".
    pub header: &'static str,
    /// Its row in the Sort list, and in lower case the sort's words:
    /// "Deleted time", "sorted by deleted time".
    pub choice: &'static str,
}

impl BuiltIn {
    /// Its id, for a frontend that tells one list from another.
    pub fn id(self) -> &'static str {
        match self {
            BuiltIn::Trash => "trash",
            BuiltIn::Volumes => "volumes",
            BuiltIn::Results => "results",
        }
    }

    /// Its title, first in every line about it.
    pub fn title(self) -> &'static str {
        match self {
            BuiltIn::Trash => "Trash",
            BuiltIn::Volumes => "Volumes",
            BuiltIn::Results => "Results",
        }
    }

    /// Said when nothing is in it.
    pub fn empty_text(self) -> &'static str {
        match self {
            BuiltIn::Trash => "Trash is empty",
            BuiltIn::Volumes => "No volumes",
            BuiltIn::Results => "Nothing found",
        }
    }

    /// Said when a command for files meets one of its rows.
    pub fn row_refusal(self) -> &'static str {
        match self {
            BuiltIn::Trash => "This row is in the trash. Restore it first.",
            BuiltIn::Volumes => "This row is a volume. Enter for actions.",
            BuiltIn::Results => "This row is a search result.",
        }
    }

    /// What Right says a row is: "Not a folder: notes, in the trash".
    pub fn row_words(self) -> &'static str {
        match self {
            BuiltIn::Trash => "in the trash",
            BuiltIn::Volumes => "a volume",
            BuiltIn::Results => "a search result",
        }
    }

    /// Why its rows are not marked, said by every key that marks; `None`
    /// for a list whose rows are.
    pub fn no_marks(self) -> Option<&'static str> {
        match self {
            BuiltIn::Trash | BuiltIn::Results => None,
            BuiltIn::Volumes => Some("Volumes are not marked."),
        }
    }

    /// Why its rows are not sorted, said by the Sort commands; `None` for
    /// a list that sorts. Rows that are not sorted keep the order they
    /// arrived in.
    pub fn no_sort(self) -> Option<&'static str> {
        match self {
            BuiltIn::Trash | BuiltIn::Volumes => None,
            BuiltIn::Results => Some("Results are not sorted."),
        }
    }

    /// Whether a letter jumps to the next name that starts with it: not
    /// where every row starts with its state.
    pub fn jumps_by_letter(self) -> bool {
        match self {
            BuiltIn::Trash | BuiltIn::Results => true,
            BuiltIn::Volumes => false,
        }
    }

    /// Whether its rows fill in while they show, so they stay where they
    /// are until the owner sorts or reads them again. Not asked of a list
    /// that never sorts ([`BuiltIn::no_sort`]).
    fn keeps_order(self) -> bool {
        match self {
            BuiltIn::Trash | BuiltIn::Results => false,
            BuiltIn::Volumes => true,
        }
    }

    /// The parts of a row in the order they are said, for the list's
    /// description.
    fn said_columns(self) -> Vec<String> {
        match self {
            BuiltIn::Trash => std::iter::once("Name")
                .chain(self.columns().iter().map(|column| column.header))
                .map(str::to_owned)
                .collect(),
            BuiltIn::Volumes => ["State", "Name", "Kind", "Free"].map(str::to_owned).into(),
            BuiltIn::Results => Vec::new(),
        }
    }

    /// Its columns after the name, in the order of [`BuiltInRow::keys`].
    pub fn columns(self) -> &'static [BuiltInColumn] {
        match self {
            BuiltIn::Trash => &[
                BuiltInColumn {
                    id: "deleted",
                    header: "Deleted",
                    choice: "Deleted time",
                },
                BuiltInColumn {
                    id: "from",
                    header: "From",
                    choice: "Original folder",
                },
            ],
            BuiltIn::Volumes => &[
                BuiltInColumn {
                    id: "state",
                    header: "State",
                    choice: "State",
                },
                BuiltInColumn {
                    id: "free",
                    header: "Free",
                    choice: "Free space",
                },
            ],
            BuiltIn::Results => &[],
        }
    }

    /// The column it is sorted by when it opens; none for a list that
    /// never sorts.
    fn first_sort(self) -> &'static str {
        match self {
            BuiltIn::Trash => "deleted",
            BuiltIn::Volumes => "name",
            BuiltIn::Results => "",
        }
    }
}

/// What a row sorts by in one column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SortKey {
    /// Words, in natural order.
    Text(String),
    /// A time, the newest first; a time not known is last either way.
    Time(Option<Timestamp>),
    /// A number, the greatest first; a number not known is last either
    /// way.
    Number(Option<u64>),
}

/// One row of a built-in list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuiltInRow {
    /// Its identity, which the focus and the marks follow.
    pub id: String,
    /// Its name, said first and jumped to by a letter.
    pub name: String,
    /// What the Name sort goes by where a row starts with something else
    /// (a volume's state); `None` sorts by the name.
    pub sort_name: Option<String>,
    /// What is said after the name.
    pub details: Vec<String>,
    /// What it sorts by, one for each of the list's columns.
    pub keys: Vec<SortKey>,
}

impl BuiltInRow {
    fn sorts_as(&self) -> &str {
        self.sort_name.as_deref().unwrap_or(&self.name)
    }

    /// Whether a filter's text, in lower case, is in its name or details.
    fn holds(&self, wanted: &str) -> bool {
        self.name.to_lowercase().contains(wanted)
            || self
                .details
                .iter()
                .any(|detail| detail.to_lowercase().contains(wanted))
    }

    /// The row as the panel shows it.
    fn shown(&self) -> ListRow {
        ListRow::new(self.id.clone(), self.name.clone()).with_details(self.details.clone())
    }
}

/// What a results list knows of its search; empty for the other lists.
#[derive(Clone, Debug, Default)]
struct OfSearch {
    /// The search's number.
    number: Option<u64>,
    /// The search in words, said after the panel.
    words: String,
    /// Whether it is still running.
    running: bool,
    /// Whether the caller keeps some of what was found out of the rows.
    held_back: bool,
}

/// A results list that is not of the search asked about: another search
/// took its place, and its rows must not be looked up among the new hits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("These results were replaced.")]
pub struct ResultsReplaced {
    /// The search the list's rows belong to; `None` for a list that is not
    /// of a search.
    pub held: Option<u64>,
    /// The search that was asked about.
    pub asked: u64,
}

/// Where the focus is after rows were removed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FocusAfter {
    /// On the row it was on.
    Stayed,
    /// Its row is gone, and it is now on the row with this id: the next
    /// one left below, or the last one when none is. The caller says it
    /// ([`ListModel::announce_focus`]).
    Moved(String),
    /// Rows are left, and the filter hides them all.
    AllHidden,
    /// No row is left: the caller says "List is empty."
    Empty,
}

/// What removing rows did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RowsRemoved {
    /// How many rows were removed.
    pub removed: usize,
    /// Where the focus is now.
    pub focus: FocusAfter,
}

/// One of diroxide's own lists in a panel: its rows, its sort and its
/// filter, and the rows as the panel shows them.
#[derive(Clone, Debug)]
pub struct BuiltInList {
    kind: BuiltIn,
    rows: Vec<BuiltInRow>,
    /// The rows in the order of the sort, by their index in `rows`.
    order: Vec<usize>,
    column: String,
    reversed: bool,
    filter: Option<String>,
    of_search: OfSearch,
    list: ListModel,
}

impl BuiltInList {
    /// A list of this kind, its focus on the first row; `help` is what F1
    /// says first, and `page_size` the rows Page Up and Page Down move.
    pub fn new(
        kind: BuiltIn,
        rows: Vec<BuiltInRow>,
        help: impl Into<String>,
        page_size: usize,
    ) -> Self {
        let mut list = ListModel::new(kind.title());
        list.set_help(help);
        list.set_page_size(page_size);
        let mut shown = Self {
            kind,
            rows,
            order: Vec::new(),
            column: kind.first_sort().to_owned(),
            reversed: false,
            filter: None,
            of_search: OfSearch::default(),
            list,
        };
        shown.sort();
        shown.rebuild();
        shown
    }

    /// The results of a search that is running, in the order found:
    /// `search` is its number and `words` what it looks for ("name matches
    /// *.txt"), said last on landing. The caller says when it ends
    /// ([`Self::set_running`]).
    pub fn results(
        search: u64,
        words: impl Into<String>,
        rows: Vec<BuiltInRow>,
        help: impl Into<String>,
        page_size: usize,
    ) -> Self {
        let mut shown = Self::new(BuiltIn::Results, rows, help, page_size);
        shown.of_search = OfSearch {
            number: Some(search),
            words: words.into(),
            running: true,
            held_back: false,
        };
        shown.word_empty();
        shown
    }

    /// Which list it is.
    pub fn kind(&self) -> BuiltIn {
        self.kind
    }

    /// Its rows as they show, with the focus.
    pub fn list(&self) -> &ListModel {
        &self.list
    }

    /// Whether it holds no rows at all, filtered or not.
    pub fn has_nothing(&self) -> bool {
        self.rows.is_empty()
    }

    /// The number of the search its rows belong to; `None` for a list
    /// that is not of a search.
    pub fn search(&self) -> Option<u64> {
        self.of_search.number
    }

    /// Whether its rows are still those of this search. Every action on a
    /// results list asks first: the same id can be in both searches.
    ///
    /// # Errors
    ///
    /// [`ResultsReplaced`], which names both searches and reads "These
    /// results were replaced."
    pub fn still_of(&self, search: u64) -> Result<(), ResultsReplaced> {
        if self.of_search.number == Some(search) {
            Ok(())
        } else {
            Err(ResultsReplaced {
                held: self.of_search.number,
                asked: search,
            })
        }
    }

    /// Whether its search is still running.
    pub fn is_running(&self) -> bool {
        self.of_search.running
    }

    /// Says whether its search is still running, which words an empty
    /// list: "Searching, nothing found yet" or "Nothing found".
    pub fn set_running(&mut self, running: bool) {
        self.of_search.running = running;
        self.word_empty();
    }

    /// Says whether the caller's own filter keeps some of what was found
    /// out of the rows it gave, so a list with no rows never says that
    /// nothing was found.
    pub fn set_held_back(&mut self, held_back: bool) {
        self.of_search.held_back = held_back;
        self.word_empty();
    }

    /// Changes what the search looks for, in words, for a search that
    /// knows it only at its end (newest files, whose day it finds).
    pub fn set_words(&mut self, words: impl Into<String>) {
        self.of_search.words = words.into();
    }

    /// The id of the row under the cursor, with no walk over the rows.
    pub fn focused_id(&self) -> Option<&str> {
        self.list.focused().map(|row| row.id.as_str())
    }

    /// Its rows, to put the marks and the focus of another list on them.
    pub(crate) fn list_mut(&mut self) -> &mut ListModel {
        &mut self.list
    }

    /// The ids of the marked rows that show, in the order of the list.
    pub fn marked_ids(&self) -> Vec<&str> {
        self.list.selected_ids()
    }

    /// Adds rows at the end, for rows that arrive in batches: the ones
    /// there are not built again, the focus and the marks stay, and
    /// nothing is said. The filter holds for the new rows too. Their ids
    /// must be new to the list. How many of them show.
    pub fn append(&mut self, rows: Vec<BuiltInRow>) -> usize {
        let wanted = self.wanted();
        let shown: Vec<ListRow> = rows
            .iter()
            .filter(|row| wanted.as_ref().is_none_or(|wanted| row.holds(wanted)))
            .map(BuiltInRow::shown)
            .collect();
        let added = shown.len();
        let first = self.rows.len();
        self.order.extend(first..first + rows.len());
        self.rows.extend(rows);
        self.list.extend_rows(shown);
        self.word_empty();
        added
    }

    /// Puts a row in the place of the one with its id, where it stands,
    /// its mark and the focus kept: a result found to be gone or changed.
    /// A row that shows goes on showing whatever the filter, so none goes
    /// from under the owner's fingers. Whether the id is in the list.
    pub fn replace_row(&mut self, row: BuiltInRow) -> bool {
        let Some(held) = self.rows.iter_mut().find(|held| held.id == row.id) else {
            return false;
        };
        let place = self.list.rows().iter().position(|r| r.id == row.id);
        if let Some(place) = place {
            self.list.set_row(place, row.shown());
        }
        *held = row;
        true
    }

    /// Takes the rows with these ids away, whether they show or not. The
    /// focus stays on its row, or goes to the next one left when that row
    /// is among them, and the answer says which, so the caller can say it.
    pub fn remove_ids(&mut self, ids: &[String]) -> RowsRemoved {
        let gone: HashSet<&str> = ids.iter().map(String::as_str).collect();
        let before = self.focused_id().map(str::to_owned);
        let rows = self.list.rows();
        let (above, below) = rows.split_at(self.list.focus_index().unwrap_or(0));
        let next = below
            .iter()
            .chain(above.iter().rev())
            .find(|row| !gone.contains(row.id.as_str()))
            .map(|row| row.id.clone());
        let mut kept = 0;
        let places: Vec<Option<usize>> = self
            .rows
            .iter()
            .map(|row| {
                (!gone.contains(row.id.as_str())).then(|| {
                    kept += 1;
                    kept - 1
                })
            })
            .collect();
        let removed = self.rows.len() - kept;
        if removed > 0 {
            self.order = self
                .order
                .iter()
                .filter_map(|&index| places.get(index).copied().flatten())
                .collect();
            self.rows.retain(|row| !gone.contains(row.id.as_str()));
            self.rebuild();
        }
        if let Some(id) = &next {
            self.list.focus_id(id);
        }
        // Read from the list, never assumed: a row replaced under a filter
        // can be hidden now.
        let focus = match self.focused_id() {
            _ if self.rows.is_empty() => FocusAfter::Empty,
            None => FocusAfter::AllHidden,
            now if now == before.as_deref() => FocusAfter::Stayed,
            Some(id) => FocusAfter::Moved(id.to_owned()),
        };
        RowsRemoved { removed, focus }
    }

    /// Takes the rows as they are now and sorts them, the focus and the
    /// marks kept by id; whether anything changed.
    pub fn set_rows(&mut self, rows: Vec<BuiltInRow>) -> bool {
        let same = rows == self.rows;
        if same && !self.kind.keeps_order() {
            return false;
        }
        let before = std::mem::take(&mut self.order);
        self.rows = rows;
        self.sort();
        if same && before == self.order {
            return false;
        }
        self.rebuild();
        true
    }

    /// Takes the rows as they are now, each where it was: a row that
    /// fills in never moves under the owner's fingers. A new row goes
    /// last. Whether anything changed.
    pub fn update_rows(&mut self, rows: Vec<BuiltInRow>) -> bool {
        if rows == self.rows {
            return false;
        }
        let places: HashMap<&str, usize> = self
            .order
            .iter()
            .filter_map(|&index| self.rows.get(index))
            .enumerate()
            .map(|(place, row)| (row.id.as_str(), place))
            .collect();
        let mut order: Vec<usize> = (0..rows.len()).collect();
        order.sort_by_key(|&index| {
            places
                .get(rows[index].id.as_str())
                .copied()
                .unwrap_or(usize::MAX)
        });
        self.order = order;
        self.rows = rows;
        self.rebuild();
        true
    }

    /// The ids chosen for an action: the marked rows shown, or the one
    /// under the cursor.
    pub fn chosen(&self) -> Vec<String> {
        self.list.freeze().ids
    }

    /// Puts the rows in the order of the sort, or in the order they came
    /// in where the list has none.
    fn sort(&mut self) {
        if self.kind.no_sort().is_some() {
            self.order = (0..self.rows.len()).collect();
            return;
        }
        let index = self
            .kind
            .columns()
            .iter()
            .position(|column| column.id == self.column);
        let by_name = |a: &BuiltInRow, b: &BuiltInRow| natural_cmp(a.sorts_as(), b.sorts_as());
        let mut order: Vec<usize> = (0..self.rows.len()).collect();
        order.sort_by(|&a, &b| {
            let (a, b) = (&self.rows[a], &self.rows[b]);
            match index {
                Some(index) => {
                    let order = compare(a.keys.get(index), b.keys.get(index), self.reversed);
                    // Rows that are alike go by name where a listing has
                    // no order of its own to keep.
                    if self.kind.keeps_order() {
                        order.then_with(|| by_name(a, b))
                    } else {
                        order
                    }
                }
                None => turned(by_name(a, b), self.reversed),
            }
        });
        self.order = order;
    }

    /// Shows the rows the filter lets through, in the order they have.
    fn rebuild(&mut self) {
        let wanted = self.wanted();
        let rows = self
            .order
            .iter()
            .filter_map(|&index| self.rows.get(index))
            .filter(|row| wanted.as_ref().is_none_or(|wanted| row.holds(wanted)))
            .map(BuiltInRow::shown)
            .collect();
        self.list.set_rows(rows);
        self.word_empty();
    }

    /// The filter's text in lower case, as [`BuiltInRow::holds`] takes it.
    fn wanted(&self) -> Option<String> {
        self.filter.as_ref().map(|text| text.to_lowercase())
    }

    /// Says what the list says when no row shows.
    fn word_empty(&mut self) {
        let hidden = self.filter.is_some() && !self.rows.is_empty();
        self.list
            .set_empty_text(if hidden || self.of_search.held_back {
                "No item matches the filter"
            } else if self.of_search.running {
                "Searching, nothing found yet"
            } else {
                self.kind.empty_text()
            });
    }

    /// A results list's title and count: the rows that show, or why none
    /// does. "Results, 4 found", "Results, searching", "Results, none
    /// found".
    fn found(&self) -> String {
        let title = self.kind.title();
        let shown = self.list.len();
        if shown > 0 {
            format!("{title}, {shown} found")
        } else if !self.rows.is_empty() || self.of_search.held_back {
            format!("{title}, none shown")
        } else if self.of_search.running {
            format!("{title}, searching")
        } else {
            format!("{title}, none found")
        }
    }

    fn choice_of(&self, column: &str) -> &'static str {
        self.kind
            .columns()
            .iter()
            .find(|c| c.id == column)
            .map_or("Name", |c| c.choice)
    }

    fn sort_words(&self) -> String {
        let back = if self.reversed { ", reversed" } else { "" };
        format!(
            "sorted by {}{back}",
            self.choice_of(&self.column).to_lowercase()
        )
    }

    fn sort_by(&mut self, column: &str) {
        if self.kind.no_sort().is_some() {
            return;
        }
        self.reversed = self.column == column && !self.reversed;
        self.column = column.to_owned();
        self.sort();
        self.rebuild();
    }

    fn sort_list(&self) -> ListModel {
        let choices = std::iter::once(("name", "Name"))
            .chain(self.kind.columns().iter().map(|c| (c.id, c.choice)));
        let rows = choices
            .map(|(id, choice)| {
                let row = ListRow::new(id, choice);
                if id == self.column {
                    row.with_details(["current"])
                } else {
                    row
                }
            })
            .collect();
        let mut list = ListModel::new("Sort the items by").with_rows(rows);
        list.set_help(SORT_HELP);
        list
    }
}

fn turned(order: Ordering, reversed: bool) -> Ordering {
    if reversed { order.reverse() } else { order }
}

fn compare(a: Option<&SortKey>, b: Option<&SortKey>, reversed: bool) -> Ordering {
    match (a, b) {
        (Some(SortKey::Text(a)), Some(SortKey::Text(b))) => turned(natural_cmp(a, b), reversed),
        (Some(SortKey::Time(a)), Some(SortKey::Time(b))) => greatest_first(a, b, reversed),
        (Some(SortKey::Number(a)), Some(SortKey::Number(b))) => greatest_first(a, b, reversed),
        _ => Ordering::Equal,
    }
}

/// The greatest first, or last when reversed; what is not known is last
/// either way.
fn greatest_first<T: Ord>(a: &Option<T>, b: &Option<T>, reversed: bool) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => turned(b.cmp(a), reversed),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// A list over a panel's place, a plugin's or a built-in one.
#[derive(Clone, Debug)]
pub enum ListOver {
    /// A plugin's list.
    Plugin(Box<PanelList>),
    /// One of diroxide's own.
    BuiltIn(Box<BuiltInList>),
}

impl ListOver {
    /// The rows as the panel shows them.
    pub fn list(&self) -> &ListModel {
        match self {
            ListOver::Plugin(shown) => shown.list(),
            ListOver::BuiltIn(shown) => &shown.list,
        }
    }

    /// The rows, to move the focus or mark.
    pub fn list_mut(&mut self) -> &mut ListModel {
        match self {
            ListOver::Plugin(shown) => shown.list_mut(),
            ListOver::BuiltIn(shown) => &mut shown.list,
        }
    }

    /// The plugin's list, when it is one.
    pub fn plugin(&self) -> Option<&PanelList> {
        match self {
            ListOver::Plugin(shown) => Some(shown),
            ListOver::BuiltIn(_) => None,
        }
    }

    /// The built-in list, when it is one.
    pub fn built_in(&self) -> Option<&BuiltInList> {
        match self {
            ListOver::Plugin(_) => None,
            ListOver::BuiltIn(shown) => Some(shown),
        }
    }

    /// What tells it from any other list: the plugin's id and its
    /// lister's, or no plugin and the built-in list's id.
    pub fn key(&self) -> (&str, &str) {
        match self {
            ListOver::Plugin(shown) => (shown.plugin_id(), shown.id()),
            ListOver::BuiltIn(shown) => ("", shown.kind.id()),
        }
    }

    /// The key with the number of the search a results list is of, which
    /// tells one results list from the next: for a frontend that keeps
    /// something of a list (the window's generation, the terminal's
    /// frozen lines).
    pub fn numbered_key(&self) -> (&str, &str, Option<u64>) {
        let (owner, id) = self.key();
        (owner, id, self.built_in().and_then(BuiltInList::search))
    }

    /// The title alone: "Changed files", "Trash".
    pub fn bare_title(&self) -> String {
        match self {
            ListOver::Plugin(shown) => shown.bare_title(),
            ListOver::BuiltIn(shown) => shown.kind.title().to_owned(),
        }
    }

    /// What its rows are called, one and many: a plugin's are rows, a
    /// built-in list's are items.
    pub fn noun(&self) -> (&'static str, &'static str) {
        match self {
            ListOver::Plugin(_) => ("row", "rows"),
            ListOver::BuiltIn(_) => ("item", "items"),
        }
    }

    /// The title and the count: "Changed files, 2 rows", "Trash, 12
    /// items", "Trash is empty", "Results, 4 found".
    pub fn title_and_count(&self) -> String {
        if let ListOver::BuiltIn(shown) = self
            && shown.kind == BuiltIn::Results
        {
            return shown.found();
        }
        if let ListOver::BuiltIn(shown) = self
            && shown.has_nothing()
        {
            return shown.kind.empty_text().to_owned();
        }
        let (one, many) = self.noun();
        format!(
            "{}, {}",
            self.bare_title(),
            count(self.list().len() as u64, one, many)
        )
    }

    /// The line said when the list opens or its panel is landed in:
    /// "Changed files, 2 rows, left panel (Changed files)", "Trash, 12
    /// items, left panel", "Results, 4 found, left panel, name matches
    /// *.txt". Results with no rows leave the search's words out.
    pub fn landing_line(&self, side: Side) -> String {
        if let ListOver::BuiltIn(shown) = self
            && shown.kind == BuiltIn::Results
            && !shown.list.is_empty()
            && !shown.of_search.words.is_empty()
        {
            let words = &shown.of_search.words;
            return format!("{}, {} panel, {words}", shown.found(), side.word());
        }
        self.with_source(format!("{}, {} panel", self.title_and_count(), side.word()))
    }

    /// A line about it with the plugin's name last (answer 90); a
    /// built-in list's line as it is.
    pub fn with_source(&self, line: String) -> String {
        match self {
            ListOver::Plugin(shown) => format!("{line} ({})", shown.plugin()),
            ListOver::BuiltIn(_) => line,
        }
    }

    /// The headers of its columns after the name.
    pub fn headers(&self) -> Vec<String> {
        match self {
            ListOver::Plugin(shown) => shown
                .lister()
                .columns()
                .iter()
                .map(|column| column.header.clone())
                .collect(),
            ListOver::BuiltIn(shown) => shown
                .kind
                .columns()
                .iter()
                .map(|column| column.header.to_owned())
                .collect(),
        }
    }

    /// The parts of a row in the order they are said, the first one too:
    /// "Name, Deleted, From"; "State, Name, Kind, Free". Empty when the
    /// rows have no part but their name.
    pub fn said_columns(&self) -> Vec<String> {
        match self {
            ListOver::Plugin(_) => {
                let headers = self.headers();
                if headers.is_empty() {
                    return headers;
                }
                std::iter::once("Name".to_owned()).chain(headers).collect()
            }
            ListOver::BuiltIn(shown) => shown.kind.said_columns(),
        }
    }

    /// Whether its rows can be marked: a plugin's always, a built-in
    /// list's when marks mean something in it.
    pub fn has_marks(&self) -> bool {
        self.built_in()
            .is_none_or(|shown| shown.kind.no_marks().is_none())
    }

    /// Its filter, as typed.
    pub fn filter(&self) -> Option<&str> {
        match self {
            ListOver::Plugin(shown) => shown.lister().filter.as_deref(),
            ListOver::BuiltIn(shown) => shown.filter.as_deref(),
        }
    }

    /// Shows only the rows that hold this text, or all of them; a mark on
    /// a row the filter hides is dropped, so an action reaches only rows
    /// that show.
    pub fn set_filter(&mut self, filter: Option<String>) {
        match self {
            ListOver::Plugin(shown) => shown.change(|lister| lister.filter = filter),
            ListOver::BuiltIn(shown) => {
                shown.filter = filter;
                shown.rebuild();
            }
        }
    }

    /// Its sort in words: "sorted by lines, reversed"; `None` in the
    /// plugin's own order and in a list that never sorts.
    pub fn sort_words(&self) -> Option<String> {
        match self {
            ListOver::Plugin(shown) => shown.lister().sort_words(),
            ListOver::BuiltIn(shown) => shown.kind.no_sort().is_none().then(|| shown.sort_words()),
        }
    }

    /// Sorts by a column, the same one again reversed, and says it:
    /// "Sorted by deleted time, reversed". A list that never sorts stays
    /// as it is and says so, with no period, as the other sentences here:
    /// "Results are not sorted".
    pub fn sort_by(&mut self, column: &str) -> String {
        if let Some(why) = self.no_sort() {
            return why.trim_end_matches('.').to_owned();
        }
        match self {
            ListOver::Plugin(shown) => shown.change(|lister| lister.sort_by(column)),
            ListOver::BuiltIn(shown) => {
                shown.sort_by(column);
                shown.sort_words().replacen("sorted", "Sorted", 1)
            }
        }
    }

    /// Why its rows are not sorted ([`BuiltIn::no_sort`]); `None` for a
    /// list that sorts, a plugin's always.
    pub fn no_sort(&self) -> Option<&'static str> {
        self.built_in().and_then(|shown| shown.kind.no_sort())
    }

    /// The choices of its Sort list, the current one marked.
    pub fn sort_list(&self) -> ListModel {
        match self {
            ListOver::Plugin(shown) => shown.lister().sort_list(),
            ListOver::BuiltIn(shown) => shown.sort_list(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use diroxide_core::format::within_cells;

    fn row(name: &str, time: Option<i64>, from: &str) -> BuiltInRow {
        BuiltInRow {
            id: format!("id-{name}"),
            name: name.to_owned(),
            sort_name: None,
            details: vec![format!("deleted then, {from}")],
            keys: vec![
                SortKey::Time(time.map(|secs| Timestamp::from_unix(secs, 0))),
                SortKey::Text(from.to_owned()),
            ],
        }
    }

    fn trash() -> ListOver {
        ListOver::BuiltIn(Box::new(BuiltInList::new(
            BuiltIn::Trash,
            vec![
                row("b10.txt", Some(10), "/work"),
                row("lost.txt", None, "/away"),
                row("b9.txt", Some(30), "/home"),
            ],
            "help",
            10,
        )))
    }

    fn names(list: &ListOver) -> Vec<&str> {
        list.list()
            .rows()
            .iter()
            .map(|r| r.label.as_str())
            .collect()
    }

    fn built_in(list: &mut ListOver) -> &mut BuiltInList {
        match list {
            ListOver::BuiltIn(shown) => shown,
            ListOver::Plugin(_) => panic!("a plugin's list"),
        }
    }

    #[test]
    fn it_opens_newest_first_and_an_unknown_time_is_last_either_way() {
        let mut list = trash();
        assert_eq!(names(&list), ["b9.txt", "b10.txt", "lost.txt"]);
        assert_eq!(list.sort_words().as_deref(), Some("sorted by deleted time"));
        assert_eq!(list.sort_by("deleted"), "Sorted by deleted time, reversed");
        assert_eq!(names(&list), ["b10.txt", "b9.txt", "lost.txt"]);
        assert_eq!(list.sort_by("name"), "Sorted by name");
        assert_eq!(names(&list), ["b9.txt", "b10.txt", "lost.txt"]);
        assert_eq!(list.sort_by("from"), "Sorted by original folder");
        assert_eq!(names(&list), ["lost.txt", "b9.txt", "b10.txt"]);
        // Another column first, and it is newest first again.
        assert_eq!(list.sort_by("deleted"), "Sorted by deleted time");
        assert_eq!(names(&list)[0], "b9.txt");
        let choices = list.sort_list();
        let said: Vec<String> = choices.rows().iter().map(ListRow::spoken).collect();
        assert_eq!(said, ["Name", "Deleted time, current", "Original folder"]);
    }

    #[test]
    fn a_filter_drops_the_marks_it_hides_and_the_focus_follows_its_row() {
        let mut list = trash();
        list.list_mut().select_all();
        list.list_mut().focus_id("id-b10.txt");
        list.set_filter(Some("WORK".to_owned()));
        assert_eq!(names(&list), ["b10.txt"]);
        assert_eq!(built_in(&mut list).chosen(), ["id-b10.txt"]);
        list.set_filter(None);
        assert_eq!(list.list().selected_ids(), ["id-b10.txt"]);
        assert_eq!(list.list().focused().unwrap().label, "b10.txt");
        list.set_filter(Some("nothing".to_owned()));
        assert_eq!(list.list().empty_text(), "No item matches the filter");
        assert_eq!(list.title_and_count(), "Trash, no items");
    }

    #[test]
    fn new_rows_keep_the_focus_and_the_marks_and_say_whether_they_differ() {
        let mut list = trash();
        list.list_mut().focus_id("id-lost.txt");
        list.list_mut().toggle_selected();
        let same = built_in(&mut list).rows.clone();
        assert!(!built_in(&mut list).set_rows(same.clone()));
        assert!(built_in(&mut list).set_rows(same[1..].to_vec()));
        assert_eq!(names(&list), ["b9.txt", "lost.txt"]);
        assert_eq!(list.list().focused().unwrap().id, "id-lost.txt");
        assert_eq!(list.list().selected_ids(), ["id-lost.txt"]);
        assert!(built_in(&mut list).set_rows(Vec::new()));
        assert_eq!(list.title_and_count(), "Trash is empty");
        assert_eq!(
            list.landing_line(Side::Right),
            "Trash is empty, right panel"
        );
    }

    #[test]
    fn its_words_fit_a_forty_cell_line() {
        let list = trash();
        let line = list.landing_line(Side::Right);
        assert_eq!(line, "Trash, 3 items, right panel");
        assert!(within_cells(&line, &line));
        let refusal = BuiltIn::Trash.row_refusal();
        assert!(within_cells(refusal, "This row is in the trash."));
        assert_eq!(list.key(), ("", "trash"));
        assert_eq!(list.headers(), ["Deleted", "From"]);
        assert_eq!(list.said_columns(), ["Name", "Deleted", "From"]);
        assert!(list.has_marks());
    }

    fn volume(name: &str, state: &str, free: Option<u64>) -> BuiltInRow {
        let space = free.map_or_else(|| "checking".to_owned(), |free| format!("{free} free"));
        BuiltInRow {
            id: format!("id-{name}"),
            name: format!("{state}: {name}, {space}"),
            sort_name: Some(name.to_owned()),
            details: Vec::new(),
            keys: vec![SortKey::Text(state.to_owned()), SortKey::Number(free)],
        }
    }

    fn volumes() -> ListOver {
        ListOver::BuiltIn(Box::new(BuiltInList::new(
            BuiltIn::Volumes,
            vec![
                volume("stick", "Mounted", Some(5)),
                volume("build", "Connected", None),
                volume("disk", "Mounted", Some(90)),
            ],
            "help",
            10,
        )))
    }

    fn ids(list: &ListOver) -> Vec<&str> {
        let rows = list.list().rows().iter();
        rows.map(|r| r.id.trim_start_matches("id-")).collect()
    }

    #[test]
    fn volumes_sort_by_their_own_name_their_state_and_their_free_space() {
        let mut list = volumes();
        assert_eq!(ids(&list), ["build", "disk", "stick"]);
        assert_eq!(list.sort_words().as_deref(), Some("sorted by name"));
        assert_eq!(list.sort_by("state"), "Sorted by state");
        assert_eq!(ids(&list), ["build", "disk", "stick"]);
        assert_eq!(list.sort_by("free"), "Sorted by free space");
        assert_eq!(ids(&list), ["disk", "stick", "build"]);
        assert_eq!(list.sort_by("free"), "Sorted by free space, reversed");
        assert_eq!(ids(&list), ["stick", "disk", "build"], "unknown is last");
        assert_eq!(list.said_columns(), ["State", "Name", "Kind", "Free"]);
        assert!(!list.has_marks());
        assert_eq!(list.key(), ("", "volumes"));
    }

    #[test]
    fn a_row_that_fills_in_stays_where_it_is_until_the_rows_are_set_again() {
        let mut list = volumes();
        list.sort_by("free");
        list.list_mut().focus_id("id-build");
        let filled = vec![
            volume("stick", "Mounted", Some(5)),
            volume("new", "Mounted", Some(70)),
            volume("build", "Connected", Some(400)),
            volume("disk", "Mounted", Some(90)),
        ];
        assert!(built_in(&mut list).update_rows(filled.clone()));
        assert_eq!(ids(&list), ["disk", "stick", "build", "new"]);
        assert_eq!(list.list().focused().unwrap().id, "id-build");
        assert!(!built_in(&mut list).update_rows(filled.clone()));
        // The same rows read again by the owner go where they belong.
        assert!(built_in(&mut list).set_rows(filled.clone()));
        assert_eq!(ids(&list), ["build", "disk", "new", "stick"]);
        assert!(!built_in(&mut list).set_rows(filled));
    }

    #[test]
    fn the_volumes_words_fit_a_forty_cell_line() {
        let list = volumes();
        let line = list.landing_line(Side::Right);
        assert_eq!(line, "Volumes, 3 items, right panel");
        assert!(within_cells(&line, &line));
        let none = BuiltInList::new(BuiltIn::Volumes, Vec::new(), "help", 10);
        let none = ListOver::BuiltIn(Box::new(none));
        assert_eq!(none.landing_line(Side::Left), "No volumes, left panel");
        let refusal = BuiltIn::Volumes.row_refusal();
        assert!(within_cells(refusal, refusal));
        let marks = BuiltIn::Volumes.no_marks().unwrap();
        assert!(within_cells(marks, marks));
    }

    fn hit(name: &str) -> BuiltInRow {
        BuiltInRow {
            id: format!("id-{name}"),
            name: name.to_owned(),
            sort_name: None,
            details: vec!["in work".to_owned()],
            keys: Vec::new(),
        }
    }

    fn hits(names: &[&str]) -> Vec<BuiltInRow> {
        names.iter().map(|name| hit(name)).collect()
    }

    fn results(names: &[&str]) -> ListOver {
        let list = BuiltInList::results(7, "name matches *.txt", hits(names), "help", 10);
        ListOver::BuiltIn(Box::new(list))
    }

    fn gone(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| format!("id-{name}")).collect()
    }

    /// Every line of a results list, whole, and its meaning in the first
    /// 40 cells.
    #[test]
    fn results_say_their_count_then_the_panel_then_the_search() {
        let mut list = results(&["d", "a", "c", "b"]);
        assert_eq!(list.bare_title(), "Results");
        assert_eq!(list.list().title(), "Results");
        assert_eq!(list.title_and_count(), "Results, 4 found");
        let line = list.landing_line(Side::Left);
        assert_eq!(line, "Results, 4 found, left panel, name matches *.txt");
        assert!(within_cells(&line, "Results, 4 found, left panel"));
        // The end of the search changes no count.
        built_in(&mut list).set_running(false);
        assert_eq!(list.title_and_count(), "Results, 4 found");
        assert_eq!(results(&["a"]).title_and_count(), "Results, 1 found");
        // A great count still fits, on the longer side.
        let mut many = results(&[]);
        let rows = (0..100_000).map(|n| hit(&n.to_string())).collect();
        assert_eq!(built_in(&mut many).append(rows), 100_000);
        let line = many.landing_line(Side::Right);
        assert!(within_cells(&line, "Results, 100000 found, right panel"));
        // No words, no loose comma.
        let plain = BuiltInList::results(1, "", hits(&["a"]), "help", 10);
        let plain = ListOver::BuiltIn(Box::new(plain));
        assert_eq!(
            plain.landing_line(Side::Left),
            "Results, 1 found, left panel"
        );
        let refusal = BuiltIn::Results.row_refusal();
        assert_eq!(refusal, "This row is a search result.");
        assert!(within_cells(refusal, refusal));
        assert_eq!(BuiltIn::Results.row_words(), "a search result");
        assert!(list.has_marks());
        assert!(BuiltIn::Results.jumps_by_letter());
        assert!(list.headers().is_empty());
        assert!(list.said_columns().is_empty());
    }

    #[test]
    fn results_with_no_rows_say_whether_the_search_still_runs() {
        let mut list = results(&[]);
        assert!(built_in(&mut list).is_running());
        let line = list.landing_line(Side::Left);
        assert_eq!(line, "Results, searching, left panel");
        assert!(within_cells(&line, &line));
        assert_eq!(list.list().empty_text(), "Searching, nothing found yet");
        built_in(&mut list).set_running(false);
        assert!(!built_in(&mut list).is_running());
        let line = list.landing_line(Side::Left);
        assert_eq!(line, "Results, none found, left panel");
        assert!(within_cells(&line, &line));
        assert_eq!(list.list().empty_text(), "Nothing found");
        // Found, and all of it held back by the caller's own filter.
        built_in(&mut list).set_held_back(true);
        let line = list.landing_line(Side::Right);
        assert_eq!(line, "Results, none shown, right panel");
        assert!(within_cells(&line, &line));
        assert_eq!(list.list().empty_text(), "No item matches the filter");
        built_in(&mut list).set_held_back(false);
        assert_eq!(list.title_and_count(), "Results, none found");
        // The list's own filter hides them all.
        let mut list = results(&["a", "b"]);
        list.set_filter(Some("zz".to_owned()));
        assert_eq!(list.title_and_count(), "Results, none shown");
        assert_eq!(list.list().empty_text(), "No item matches the filter");
    }

    #[test]
    fn results_keep_the_order_they_came_in_and_refuse_a_sort() {
        let refusal = BuiltIn::Results.no_sort().unwrap();
        assert_eq!(refusal, "Results are not sorted.");
        assert!(within_cells(refusal, refusal));
        assert_eq!(BuiltIn::Trash.no_sort(), None);
        assert_eq!(BuiltIn::Volumes.no_sort(), None);
        assert_eq!(trash().no_sort(), None);

        let mut list = results(&["d", "a"]);
        assert_eq!(list.no_sort(), Some(refusal));
        assert_eq!(list.sort_words(), None);
        built_in(&mut list).append(hits(&["c", "b"]));
        assert_eq!(names(&list), ["d", "a", "c", "b"]);
        for column in ["name", "", "name"] {
            assert_eq!(list.sort_by(column), "Results are not sorted");
            assert_eq!(names(&list), ["d", "a", "c", "b"]);
        }
        list.set_filter(Some("work".to_owned()));
        list.set_filter(None);
        assert_eq!(names(&list), ["d", "a", "c", "b"]);
        assert!(built_in(&mut list).set_rows(hits(&["z", "b", "a"])));
        assert_eq!(names(&list), ["z", "b", "a"]);
    }

    /// 256,000 rows in batches. The rows there first are the same strings
    /// in memory at the end, so no batch built or cloned them again.
    #[test]
    fn batches_join_at_the_end_and_move_nothing() {
        let mut list = results(&["first", "second", "third"]);
        list.list_mut().focus_id("id-second");
        list.list_mut().toggle_selected();
        list.list_mut().focus_id("id-third");
        let pointers = |list: &ListOver| {
            let shown = list.list().rows()[..3].iter();
            let held = list.built_in().unwrap().rows[..3].iter();
            shown
                .map(|row| (row.id.as_ptr(), row.label.as_ptr()))
                .chain(held.map(|row| (row.id.as_ptr(), row.name.as_ptr())))
                .collect::<Vec<_>>()
        };
        let before = pointers(&list);
        for batch in 0..1_000 {
            let rows = (0..256).map(|n| hit(&format!("{batch}-{n}"))).collect();
            assert_eq!(built_in(&mut list).append(rows), 256);
            assert_eq!(list.list().focus_index(), Some(2));
        }
        assert_eq!(pointers(&list), before);
        assert_eq!(list.title_and_count(), "Results, 256003 found");
        assert_eq!(list.list().rows()[256_002].id, "id-999-255");
        let shown = built_in(&mut list);
        assert_eq!(shown.focused_id(), Some("id-third"));
        assert_eq!(shown.marked_ids(), ["id-second"]);
    }

    #[test]
    fn a_batch_goes_through_the_filter_and_the_first_one_takes_the_focus() {
        let mut list = results(&[]);
        list.set_filter(Some("KEEP".to_owned()));
        assert_eq!(built_in(&mut list).append(hits(&["no", "keep-1"])), 1);
        assert_eq!(built_in(&mut list).append(hits(&["other"])), 0);
        assert_eq!(built_in(&mut list).focused_id(), Some("id-keep-1"));
        assert_eq!(list.title_and_count(), "Results, 1 found");
        list.set_filter(None);
        assert_eq!(names(&list), ["no", "keep-1", "other"]);
    }

    #[test]
    fn a_results_list_knows_its_search() {
        let mut list = results(&["a"]);
        let shown = built_in(&mut list);
        assert_eq!(shown.search(), Some(7));
        assert_eq!(shown.still_of(7), Ok(()));
        let replaced = shown.still_of(8).unwrap_err();
        assert_eq!(
            replaced,
            ResultsReplaced {
                held: Some(7),
                asked: 8
            }
        );
        let line = replaced.to_string();
        assert_eq!(line, "These results were replaced.");
        assert!(within_cells(&line, &line));
        // The next search's list has the same key and another number.
        let next = BuiltInList::results(8, "", hits(&["a"]), "help", 10);
        let next = ListOver::BuiltIn(Box::new(next));
        assert_eq!(list.key(), ("", "results"));
        assert_eq!(list.key(), next.key());
        assert_eq!(list.numbered_key(), ("", "results", Some(7)));
        assert_ne!(list.numbered_key(), next.numbered_key());
        // A list of no search is of none.
        let mut trash = trash();
        assert_eq!(trash.numbered_key(), ("", "trash", None));
        assert!(built_in(&mut trash).still_of(7).is_err());
    }

    #[test]
    fn one_row_is_replaced_where_it_stands() {
        let mut list = results(&["a", "b", "c"]);
        list.list_mut().focus_id("id-b");
        list.list_mut().toggle_selected();
        let mut missing = hit("b");
        missing.details = vec!["missing".to_owned()];
        assert!(built_in(&mut list).replace_row(missing.clone()));
        assert_eq!(list.list().announce_focus(), "b, selected, missing, 2 of 3");
        assert!(!built_in(&mut list).replace_row(hit("nowhere")));
        // Under a filter: a row that shows stays, a hidden one is held,
        // and both have their new words when the filter goes.
        list.set_filter(Some("missing".to_owned()));
        assert!(built_in(&mut list).replace_row(hit("b")));
        let mut changed = hit("c");
        changed.details = vec!["changed".to_owned()];
        assert!(built_in(&mut list).replace_row(changed));
        assert_eq!(list.list().announce_focus(), "b, selected, in work, 1 of 1");
        list.set_filter(None);
        let said: Vec<String> = list.list().rows().iter().map(ListRow::spoken).collect();
        assert_eq!(said, ["a, in work", "b, selected, in work", "c, changed"]);
    }

    /// Removes these from a b c d e with the focus on `focus`: what it
    /// says of the focus, and the row the focus is on.
    fn removed(focus: &str, ids: &[&str]) -> (RowsRemoved, Option<String>) {
        let mut list = results(&["a", "b", "c", "d", "e"]);
        list.list_mut().focus_id(&format!("id-{focus}"));
        let shown = built_in(&mut list);
        let removed = shown.remove_ids(&gone(ids));
        (removed, shown.focused_id().map(str::to_owned))
    }

    #[test]
    fn removing_rows_puts_the_focus_on_the_next_one_left() {
        let moved = |id: &str| FocusAfter::Moved(format!("id-{id}"));
        for (focus, ids, count, after, on) in [
            // At the start, in the middle and at the end.
            ("a", vec!["a"], 1, moved("b"), "b"),
            ("b", vec!["a", "b"], 2, moved("c"), "c"),
            ("c", vec!["c", "d"], 2, moved("e"), "e"),
            ("e", vec!["e"], 1, moved("d"), "d"),
            ("d", vec!["c", "d", "e"], 3, moved("b"), "b"),
            // Another row's removal leaves the focus on its own.
            ("c", vec!["a", "e"], 2, FocusAfter::Stayed, "c"),
            ("c", vec!["nowhere"], 0, FocusAfter::Stayed, "c"),
            ("c", vec![], 0, FocusAfter::Stayed, "c"),
        ] {
            let (removed, focused) = removed(focus, &ids);
            assert_eq!(removed.removed, count, "{focus} {ids:?}");
            assert_eq!(removed.focus, after, "{focus} {ids:?}");
            assert_eq!(focused, Some(format!("id-{on}")), "{focus} {ids:?}");
        }
        let (all, focused) = removed("c", &["e", "d", "c", "b", "a"]);
        assert_eq!(all.removed, 5);
        assert_eq!(all.focus, FocusAfter::Empty);
        assert_eq!(focused, None);
    }

    #[test]
    fn removing_rows_keeps_the_order_the_marks_and_what_the_filter_hides() {
        let mut list = results(&["d", "a", "c", "b"]);
        list.list_mut().focus_id("id-c");
        list.list_mut().toggle_selected();
        built_in(&mut list).remove_ids(&gone(&["a"]));
        built_in(&mut list).append(hits(&["a2"]));
        assert_eq!(names(&list), ["d", "c", "b", "a2"]);
        assert_eq!(built_in(&mut list).marked_ids(), ["id-c"]);
        assert_eq!(list.title_and_count(), "Results, 4 found");
        // Every row that shows is removed, and others are hidden.
        list.set_filter(Some("a2".to_owned()));
        let removed = built_in(&mut list).remove_ids(&gone(&["a2"]));
        assert_eq!(removed.focus, FocusAfter::AllHidden);
        assert_eq!(list.title_and_count(), "Results, none shown");
        // The hidden ones too.
        let removed = built_in(&mut list).remove_ids(&gone(&["d", "c", "b"]));
        assert_eq!(removed.removed, 3);
        assert_eq!(removed.focus, FocusAfter::Empty);
        assert!(built_in(&mut list).has_nothing());

        // The next row was replaced and the filter hides it now: the row
        // said is the one the focus is on.
        let mut list = results(&["w1", "w2", "w3"]);
        list.set_filter(Some("work".to_owned()));
        let mut missing = hit("w2");
        missing.details = vec!["missing".to_owned()];
        assert!(built_in(&mut list).replace_row(missing));
        let removed = built_in(&mut list).remove_ids(&gone(&["w1"]));
        assert_eq!(removed.focus, FocusAfter::Moved("id-w3".to_owned()));
        assert_eq!(built_in(&mut list).focused_id(), Some("id-w3"));

        // A sorted list keeps its sort.
        let mut list = trash();
        list.list_mut().focus_id("id-b9.txt");
        let removed = built_in(&mut list).remove_ids(&gone(&["b9.txt"]));
        assert_eq!(removed.focus, FocusAfter::Moved("id-b10.txt".to_owned()));
        assert_eq!(names(&list), ["b10.txt", "lost.txt"]);
    }
}
