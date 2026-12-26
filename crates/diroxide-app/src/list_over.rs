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
use std::collections::HashMap;

use diroxide_core::format::count;
use diroxide_core::{ListModel, ListRow, Side, Timestamp};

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
        }
    }

    /// Its title, first in every line about it.
    pub fn title(self) -> &'static str {
        match self {
            BuiltIn::Trash => "Trash",
            BuiltIn::Volumes => "Volumes",
        }
    }

    /// Said when nothing is in it.
    pub fn empty_text(self) -> &'static str {
        match self {
            BuiltIn::Trash => "Trash is empty",
            BuiltIn::Volumes => "No volumes",
        }
    }

    /// Said when a command for files meets one of its rows.
    pub fn row_refusal(self) -> &'static str {
        match self {
            BuiltIn::Trash => "This row is in the trash. Restore it first.",
            BuiltIn::Volumes => "This row is a volume. Enter for actions.",
        }
    }

    /// What Right says a row is: "Not a folder: notes, in the trash".
    pub fn row_words(self) -> &'static str {
        match self {
            BuiltIn::Trash => "in the trash",
            BuiltIn::Volumes => "a volume",
        }
    }

    /// Why its rows are not marked, said by every key that marks; `None`
    /// for a list whose rows are.
    pub fn no_marks(self) -> Option<&'static str> {
        match self {
            BuiltIn::Trash => None,
            BuiltIn::Volumes => Some("Volumes are not marked."),
        }
    }

    /// Whether a letter jumps to the next name that starts with it: not
    /// where every row starts with its state.
    pub fn jumps_by_letter(self) -> bool {
        match self {
            BuiltIn::Trash => true,
            BuiltIn::Volumes => false,
        }
    }

    /// Whether its rows fill in while they show, so they stay where they
    /// are until the owner sorts or reads them again.
    fn keeps_order(self) -> bool {
        match self {
            BuiltIn::Trash => false,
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
        }
    }

    /// The column it is sorted by when it opens.
    fn first_sort(self) -> &'static str {
        match self {
            BuiltIn::Trash => "deleted",
            BuiltIn::Volumes => "name",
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
            list,
        };
        shown.sort();
        shown.rebuild();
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

    /// Puts the rows in the order of the sort.
    fn sort(&mut self) {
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
        let wanted = self.filter.as_ref().map(|text| text.to_lowercase());
        let rows = self
            .order
            .iter()
            .filter_map(|&index| self.rows.get(index))
            .filter(|row| {
                wanted.as_ref().is_none_or(|wanted| {
                    row.name.to_lowercase().contains(wanted)
                        || row
                            .details
                            .iter()
                            .any(|detail| detail.to_lowercase().contains(wanted))
                })
            })
            .map(|row| {
                ListRow::new(row.id.clone(), row.name.clone()).with_details(row.details.clone())
            })
            .collect();
        self.list.set_rows(rows);
        self.list
            .set_empty_text(if self.filter.is_some() && !self.rows.is_empty() {
                "No item matches the filter"
            } else {
                self.kind.empty_text()
            });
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
    /// items", "Trash is empty".
    pub fn title_and_count(&self) -> String {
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
    /// items, left panel".
    pub fn landing_line(&self, side: Side) -> String {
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
    /// plugin's own order.
    pub fn sort_words(&self) -> Option<String> {
        match self {
            ListOver::Plugin(shown) => shown.lister().sort_words(),
            ListOver::BuiltIn(shown) => Some(shown.sort_words()),
        }
    }

    /// Sorts by a column, the same one again reversed, and says it:
    /// "Sorted by deleted time, reversed".
    pub fn sort_by(&mut self, column: &str) -> String {
        match self {
            ListOver::Plugin(shown) => shown.change(|lister| lister.sort_by(column)),
            ListOver::BuiltIn(shown) => {
                shown.sort_by(column);
                shown.sort_words().replacen("sorted", "Sorted", 1)
            }
        }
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
}
