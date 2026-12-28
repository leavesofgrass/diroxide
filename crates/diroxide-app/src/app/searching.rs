//! Search in the app (W3a, plan commit 37): the search dialog as a list
//! of settings, the results lister, and what the results do.
//!
//! - **The dialog** (Find files): a list named Search whose first row
//!   says what will happen and starts it ("Search work for *.txt"), then
//!   one labeled setting a row, meaning first: "Name or filter: *.txt",
//!   "Contains text: none", "Look in: work", "Hidden files: left out",
//!   "Ignore files: not read", "Links to folders: not followed", "Inside
//!   archives: not searched", "Depth: any", "Rows: one per file",
//!   "Online-only files: left out". Enter changes a setting; typing on a
//!   text row starts its field with what was typed, and Enter in a text
//!   field starts the search.
//! - **The results lister**: a list that streams the hits in arrival
//!   order and never moves the focus under the owner. "Searching work for
//!   *.txt" is said once; the count on the status line at the progress
//!   interval; "Done: 4 found in 3 folders. Hidden files skipped." at the
//!   end, or "Stopped at 214 found." after Escape. The panel's keys work
//!   on the real files: View at the match, Edit at the line, Copy, Move,
//!   Trash, Delete for good, mark, and the filter refines the results
//!   without a new walk; the key that goes up shows a result in its
//!   folder. A row is checked when it takes the focus, and one gone since
//!   the list was made says so and is refused.
//!
//! The walk runs on the runtime's worker ([`Request::Search`]); the app
//! keeps the hits and draws them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use diroxide_core::filter::{Filter, Lookup};
use diroxide_core::format::{count, grouped};
use diroxide_core::{
    Command, CommandId, DialogId, Effect, Entry, JobId, JobKind, JobRequest, Key, KeyCode, Layer,
    ListModel, ListRow, Message, Move, Place, Redraw, Side, Timestamp,
};
use diroxide_search::{
    ContentPattern, Freshness, OnlineOnly, RowShape, Scope, SearchHit, SearchProgress, SearchQuery,
    SearchSummary,
};

use super::archive_jobs::members_of;
use super::result_targets::{
    CHECK_STOPPED, CheckedTargets, Heard, Hits, ListJob, LostCheck, Stand, TargetAction, Waiting,
    Whereabouts, checking_line, places_once, state_word,
};
use super::{App, Open, Purpose, Then};
use crate::commands::ids;
use crate::dialog::Dialog;
use crate::entry::{CompletionSource, EntryField};
use crate::jobs::{SIGHTED_INTERVAL_MS, millis_between};
use crate::keymap::Lookup as KeyLookup;
use crate::list_over::BuiltIn;
use crate::panel::place_leaf;
use crate::request::{Request, SharedClock, SpawnKind};
use crate::state;

mod in_panel;

use in_panel::NO_SEARCH_YET;

/// The history key of the search dialog's expression field.
const EXPRESSION_HISTORY: &str = "search";
/// The history key of its contents field.
const CONTENT_HISTORY: &str = "search-content";
/// The history key of its place field.
const PLACE_HISTORY: &str = "search-place";
/// How long the focus rests on a result before its file is checked.
const STALE_PAUSE_MS: u64 = 300;
/// How long after "Press again to go on." was said the same command goes
/// on: time to hear it, so a held key or a quick double press does not
/// (alpha 7, lane RP3a).
const PRESS_AGAIN_AFTER_MS: u64 = 1_500;
/// Copy on results that are members of two archives, or of one beside
/// files outside it: an unpack reads one archive.
const COPY_ONE_ARCHIVE: &str = "Copy members of one archive at a time.";
/// The row of a copy out of a flat view into a zip: an add cannot keep the
/// folders the files came from.
const ALL_INTO_ONE: &str = "All into one folder: folders not kept";
/// Delete on members of two archives: each archive is a rewrite of its
/// own, with its own question.
const DELETE_ONE_ARCHIVE: &str = "Delete members of one archive at a time.";
/// Delete on members beside files outside archives.
const DELETE_MIXED: &str = "Cannot delete members and files together.";

/// Search locked archives when the last search skipped none.
const NO_LOCKED: &str = "No locked archives in this search.";

/// The row the focus goes to when the rows `gone` leave a list: the first
/// one left from the row `from` on, else the nearest one left before it.
fn next_left(list: &ListModel, from: Option<usize>, gone: &HashSet<String>) -> Option<String> {
    let (above, below) = list.rows().split_at(from.unwrap_or(0).min(list.len()));
    below
        .iter()
        .chain(above.iter().rev())
        .find(|row| !gone.contains(&row.id))
        .map(|row| row.id.clone())
}

/// How one locked archive's search went (alpha 7, lane SA2).
#[derive(Clone, Debug)]
pub enum LockedOutcome {
    /// It was opened and searched, or stopped partway.
    Searched {
        /// The summary of the archive's own search.
        summary: Box<SearchSummary>,
        /// Whether its names were locked, so the first search saw nothing
        /// of it.
        names_were_locked: bool,
    },
    /// It was skipped: no password was given, or none of the tries fit.
    Skipped {
        /// The wrong passwords given.
        wrong_passwords: u32,
    },
    /// It could not be opened for another reason.
    Failed(Message),
}

/// The search of the locked archives while it runs: what the results
/// already list, so nothing is listed twice, and what is new since the
/// last archive ended.
#[derive(Clone, Debug)]
struct Adding {
    /// The search it adds to.
    id: u64,
    /// The rows already listed.
    listed: HashSet<String>,
    /// New hits in the archive searched now.
    found: u64,
    /// Those of them listed: fewer when the row cap is reached.
    shown: u64,
}

/// The settings of a search, as its dialog shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SearchForm {
    pub side: Side,
    pub places: Vec<Place>,
    pub expression: String,
    pub content: String,
    pub hidden: bool,
    pub ignore_files: bool,
    pub follow_links: bool,
    pub archives: bool,
    pub depth: Option<u32>,
    pub per_line: bool,
    pub online_read: bool,
}

/// Which text a search setting's field changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SearchField {
    Expression,
    Content,
    Place,
    Depth,
}

/// One search: what was asked, the hits so far, and how it ended.
#[derive(Clone, Debug)]
pub(super) struct Search {
    id: u64,
    /// The start, when there is one, for the rows' "in Documents/q3".
    root: Option<Place>,
    title: String,
    /// The hits, each found by its row's id.
    hits: Hits,
    running: bool,
    paused: bool,
    found: u64,
    summary: Option<SearchSummary>,
    /// When the progress line was last said.
    said_at: Option<Timestamp>,
    /// A refining filter on the results, with no new walk.
    refine: Option<Filter>,
    /// The rows checked since they took the focus, or before an action.
    stale: HashMap<String, Freshness>,
    /// The rows taken out of the list by Remove from results.
    removed: HashSet<String>,
    /// The label whose items these are, when the Labels list opened them:
    /// the trash key then takes the label off.
    label: Option<String>,
    /// The day newest files listed, for Earlier day.
    day: Option<diroxide_search::Day>,
    /// What the list is (alpha 5, lane P5): a search's results, a
    /// collection, the flat view, ...
    kind: ListKind,
    /// The panel and tab that asked for it: a list belongs to its tab.
    owner: Option<(Side, u64)>,
    /// Words said after a row's name, by the row's id: a duplicate's
    /// "oldest", a compare's status.
    notes: HashMap<String, String>,
    /// The results were moved into a panel ([`in_panel`]): the progress
    /// and the end are said only while that list is on the screen.
    in_panel: bool,
    /// Their list in a panel was left while the search ran: what the
    /// search still says is not said.
    left: bool,
    /// Its hits come all at once at its end (the largest items, the newest
    /// files, places looked up), so it has no count while it runs.
    at_once: bool,
    /// Such a walk was stopped, and ended here: its late answer adds no
    /// row and says nothing, also after the results are opened again.
    stopped: bool,
}

/// How a walk with no count stands after a stop, for its lists.
const STOPPED_UNLISTED: &str = "Stopped. Nothing was listed";

impl Search {
    /// How a walk whose hits come at its end stands while it has none:
    /// what its empty list says, and Say status. `None` for every other
    /// search, and once the walk has ended by itself.
    fn unlisted_words(&self) -> Option<&'static str> {
        if !self.at_once {
            None
        } else if self.stopped {
            Some(STOPPED_UNLISTED)
        } else if !self.running {
            None
        } else if self.paused {
            Some("Paused, nothing listed yet")
        } else {
            Some("Searching, nothing listed yet")
        }
    }
}

/// The results lister taken off the dialog stack while the viewer shows
/// one of its files, put back when the viewer closes.
#[derive(Clone, Debug)]
pub(super) struct Parked {
    id: DialogId,
    dialog: Dialog,
    open: Open,
}

/// A row of the results list in a panel, under the cursor there.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RowOn {
    search: u64,
    side: Side,
    tab: u64,
    row: String,
}

/// What the app keeps for search.
#[derive(Clone, Debug, Default)]
pub(super) struct SearchState {
    next: u64,
    /// The last search, live or ended.
    current: Option<Box<Search>>,
    /// The last dialog's settings, for the next Find files.
    form: Option<SearchForm>,
    /// The dialogs (the results lister, a compare's lists) taken aside
    /// while the viewer shows one of their files, the top last.
    parked: Vec<Parked>,
    /// The viewer opening now came from the results: park them.
    park_on_open: bool,
    /// The viewer opening now came from the results list in this panel:
    /// it goes back to that list (alpha 7, lane RP3b).
    over_list: Option<Side>,
    /// When the focus last moved on a result, for its check.
    stale_at: Option<Timestamp>,
    /// The row under the cursor of the results list in the active panel,
    /// as it was last looked at: another one is checked after a rest.
    row_on: Option<RowOn>,
    /// A command let a waiting action of a panel list go, and nothing said
    /// so yet: said at the end of the command or event.
    check_lost: Option<LostCheck>,
    /// The jobs that began on a results list in a panel (alpha 7, lane
    /// RP4), good while their flow is there.
    list_jobs: HashMap<JobId, ListJob>,
    /// The jobs planned while a results list hid their panel's folder, a
    /// Retry too: they never touch that folder's marks.
    over_list_jobs: HashSet<JobId>,
    /// The action waiting while its targets are checked (alpha 7, lane
    /// RP1): one at a time.
    waiting: Option<Waiting>,
    /// The "Press again to go on." he heard last, until something else is
    /// done (alpha 7, lane RP1b). It outlives the waiting action: the
    /// second press may come from the Actions list, the palette or a menu.
    heard: Option<Heard>,
    /// The number of the last check of targets.
    checks: u64,
    /// The line the viewer goes to when the result opening now has one.
    view_line: Option<u64>,
    /// The last search that can be saved, with the name offered for it.
    last: Option<(String, SearchQuery)>,
    /// The query of the results on the screen, with their number, for
    /// Search locked archives.
    asked: Option<(u64, SearchQuery)>,
    /// The search of the locked archives, while it runs.
    adding: Option<Adding>,
    /// "Replaces the search results." was said once this session.
    replaced_said: bool,
    /// A list of places to open once the app starts (`diro -`): its
    /// title, its start line and its places.
    at_start: Option<(String, String, Vec<Place>)>,
}

/// A search command of this module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    Find,
    Results,
    ResultsHere,
    Pause,
    ShowInFolder,
    Remove,
    Locked,
}

const ROUTES: [(CommandId, Do); 7] = [
    (ids::FIND, Do::Find),
    (ids::SEARCH_RESULTS, Do::Results),
    (ids::SEARCH_RESULTS_HERE, Do::ResultsHere),
    (ids::SEARCH_PAUSE, Do::Pause),
    (ids::SEARCH_SHOW_IN_FOLDER, Do::ShowInFolder),
    (ids::SEARCH_REMOVE_ROW, Do::Remove),
    (ids::SEARCH_LOCKED, Do::Locked),
];

/// The commands that act on the list on the screen when the palette or a
/// menu runs them over the results lister (alpha 5, lane AS).
const LIST_COMMANDS: [CommandId; 4] = [
    ids::SAVE_AS_COLLECTION,
    ids::COLLECT,
    ids::COLLECTION_REMOVE_MISSING,
    ids::SEARCH_LOCKED,
];

/// The other commands that work over the results lister when the palette
/// or a menu runs them (alpha 7, lane RP0): each does what its key does
/// there. What is on neither list, nor on [`BESIDE_RESULTS`], is refused.
const RESULTS_COMMANDS: [CommandId; 22] = [
    ids::VIEW,
    ids::EDIT,
    ids::COPY,
    ids::MOVE,
    ids::TRASH,
    ids::DELETE_PERMANENTLY,
    ids::SELECT_TOGGLE,
    ids::SELECT_ALL,
    ids::SELECT_NONE,
    ids::SELECT_INVERT,
    ids::FILTER,
    ids::UP,
    ids::CONTEXT_MENU,
    ids::SEARCH_SHOW_IN_FOLDER,
    ids::SEARCH_REMOVE_ROW,
    ids::SEARCH_PAUSE,
    ids::SEARCH_RESULTS_HERE,
    ids::FIND,
    ids::SEARCH_SAVE,
    ids::EARLIER_DAY,
    ids::SAY_STATUS,
    ids::HELP,
];

/// The commands that touch no panel and no result: they close the
/// results and run, as from anywhere (alpha 7, lane RP0).
const BESIDE_RESULTS: [CommandId; 34] = [
    ids::PALETTE,
    ids::MENU,
    ids::MENU_FILE,
    ids::MENU_EDIT,
    ids::MENU_VIEW,
    ids::MENU_GO,
    ids::MENU_SELECT,
    ids::MENU_TOOLS,
    ids::MENU_PLUGINS,
    ids::MENU_HELP,
    ids::SETTINGS,
    ids::KEY_TEST,
    ids::QUIT,
    ids::QUIT_TO_FOLDER,
    ids::QUIT_KEEP_FOLDER,
    ids::CANCEL,
    ids::JOB_HISTORY,
    ids::JOBS_LIST,
    ids::JOBS_PAUSE_QUEUE,
    ids::JOBS_RESUME_QUEUE,
    ids::JOBS_PAUSE_ALL,
    ids::JOBS_RESUME_ALL,
    ids::JOBS_SPEED_LIMIT,
    ids::JOBS_RETRY_FAILED,
    ids::KEYS_LIST,
    ids::KEYS_CHANGE,
    ids::KEYS_PRESET,
    ids::KEYS_RESET_ALL,
    ids::KEYS_SINGLE_LETTERS,
    ids::PLUGINS,
    ids::PLUGINS_EXAMPLES,
    ids::COMPONENTS_MANAGE,
    ids::COMPONENTS_FIRST_RUN,
    ids::SEARCH_RESULTS,
];

/// The commands that leave a "Press again to go on." standing (alpha 7,
/// lane RP1b): they say something, or open a list the command can be
/// chosen from again.
const KEEPS_HEARD: [CommandId; 13] = [
    ids::SAY_STATUS,
    ids::HELP,
    ids::CONTEXT_MENU,
    ids::PALETTE,
    ids::MENU,
    ids::MENU_FILE,
    ids::MENU_EDIT,
    ids::MENU_VIEW,
    ids::MENU_GO,
    ids::MENU_SELECT,
    ids::MENU_TOOLS,
    ids::MENU_PLUGINS,
    ids::MENU_HELP,
];

/// Said for a command that is not for the results.
const NOT_OVER_RESULTS: &str = "Not over the results. Escape closes them.";

fn route(id: &CommandId) -> Option<Do> {
    ROUTES
        .iter()
        .find(|(route, _)| route == id)
        .map(|(_, action)| *action)
}

/// The facts of a hit beyond its entry, for a refining filter: its path
/// and its depth below the start.
struct HitLookup<'a>(&'a SearchHit);

impl Lookup for HitLookup<'_> {
    fn path(&self, _entry: &Entry) -> Option<String> {
        Some(self.0.place.to_string())
    }

    fn depth(&self, _entry: &Entry) -> Option<u32> {
        Some(self.0.depth)
    }
}

/// A place said in a row: its own name, or its title at a top.
fn place_words(places: &[Place]) -> String {
    match places {
        [one] => place_leaf(one),
        many => count(many.len() as u64, "place", "places"),
    }
}

impl SearchForm {
    /// The line the first row says, and what starts: "Search work for
    /// *.txt, containing total due".
    fn summary(&self) -> String {
        let what = if self.expression.trim().is_empty() {
            "every entry".to_owned()
        } else {
            self.expression.trim().to_owned()
        };
        let mut line = format!("Search {} for {what}", place_words(&self.places));
        if !self.content.is_empty() {
            line.push_str(&format!(", containing {}", self.content));
        }
        line
    }

    /// The dialog: the summary row, then each setting.
    fn list(&self) -> ListModel {
        let yes_no =
            |on: bool, yes: &str, no: &str| if on { yes.to_owned() } else { no.to_owned() };
        let expression = if self.expression.trim().is_empty() {
            "every entry".to_owned()
        } else {
            self.expression.clone()
        };
        let content = if self.content.is_empty() {
            "none".to_owned()
        } else {
            self.content.clone()
        };
        let place = match self.places.as_slice() {
            [one] => place_leaf(one),
            many => format!("{} marked items", many.len()),
        };
        let depth = match self.depth {
            None => "any".to_owned(),
            Some(n) => count(u64::from(n), "level down", "levels down"),
        };
        let rows = vec![
            ListRow::new("go", self.summary()),
            ListRow::new("expression", format!("Name or filter: {expression}")),
            ListRow::new("content", format!("Contains text: {content}")),
            ListRow::new("place", format!("Look in: {place}")),
            ListRow::new(
                "hidden",
                format!(
                    "Hidden files: {}",
                    yes_no(self.hidden, "searched", "left out")
                ),
            ),
            ListRow::new(
                "ignore",
                format!(
                    "Ignore files: {}",
                    yes_no(
                        self.ignore_files,
                        "read, ignored files left out",
                        "not read"
                    )
                ),
            ),
            ListRow::new(
                "links",
                format!(
                    "Links to folders: {}",
                    yes_no(self.follow_links, "followed", "not followed")
                ),
            ),
            ListRow::new(
                "archives",
                format!(
                    "Inside archives: {}",
                    yes_no(self.archives, "searched", "not searched")
                ),
            ),
            ListRow::new("depth", format!("Depth: {depth}")),
            ListRow::new(
                "rows",
                format!(
                    "Rows: {}",
                    yes_no(self.per_line, "one per matching line", "one per file")
                ),
            ),
            ListRow::new(
                "online",
                format!(
                    "Online-only files: {}",
                    yes_no(self.online_read, "read after asking", "left out")
                ),
            ),
        ];
        let mut list = ListModel::new("Search").with_rows(rows);
        list.set_help(
            "Up and Down choose, Enter changes a setting or starts the search, typing on a text row fills it, Escape closes.",
        );
        list
    }
}

impl App {
    /// Runs a search command; `None` when the command is another's.
    pub(super) fn search_dispatch(&mut self, command: &Command) -> Option<Vec<Effect>> {
        let action = route(&command.id)?;
        let in_results = self.results_on_top();
        Some(match action {
            Do::Find if in_results => {
                let mut effects = self.close_top();
                effects.extend(self.find_files());
                effects
            }
            Do::Pause
                if self.dialogs.is_empty()
                    && self.shows_built_in(self.active, BuiltIn::Results) =>
            {
                self.results_here_pause(self.active)
            }
            Do::Pause => self.pause_search(),
            Do::ShowInFolder if in_results => self.show_result_in_folder(),
            Do::Remove if in_results => self.remove_results(),
            Do::Locked if in_results => self.search_locked(),
            Do::ResultsHere if in_results => self.results_here(),
            _ if !self.dialogs.is_empty() => {
                vec![self.say(Message::status("Close this dialog first."))]
            }
            Do::Find => self.find_files(),
            Do::Results => self.reopen_results(),
            Do::ResultsHere => self.results_here(),
            // From a panel: the results first, which take the new hits.
            Do::Locked if self.locked_archives().is_empty() => {
                vec![self.say(Message::status(NO_LOCKED))]
            }
            Do::Locked => {
                let mut effects = self.reopen_results();
                effects.extend(self.search_locked());
                effects
            }
            Do::ShowInFolder | Do::Remove => {
                vec![self.say(Message::status("No search results are open."))]
            }
        })
    }

    /// Whether the results lister is the dialog on top.
    fn results_on_top(&self) -> bool {
        matches!(
            self.opens.last().map(|o| &o.purpose),
            Some(Purpose::Results)
        )
    }

    /// Whether the search results are on the screen, so the key bar shows
    /// their keys.
    pub fn results_shown(&self) -> bool {
        self.results_on_top()
    }

    /// Find files: the search dialog, on the active panel's folder or its
    /// marked entries, with the last search's settings.
    pub(super) fn find_files(&mut self) -> Vec<Effect> {
        let side = self.active;
        let panel = self.panel(side);
        let marked: Vec<Place> = panel
            .list()
            .selected_ids()
            .into_iter()
            .filter_map(|id| panel.place().join(id).ok())
            .collect();
        let places = if marked.is_empty() {
            vec![panel.place().clone()]
        } else {
            marked
        };
        let hidden = panel.shows_hidden();
        let form = match self.searching.form.clone() {
            Some(last) => SearchForm {
                side,
                places,
                hidden,
                ..last
            },
            None => SearchForm {
                side,
                places,
                expression: String::new(),
                content: String::new(),
                hidden,
                ignore_files: self.settings.search_respect_ignore,
                follow_links: false,
                archives: false,
                depth: None,
                per_line: false,
                online_read: false,
            },
        };
        self.show_search_form(form, "expression")
    }

    fn show_search_form(&mut self, form: SearchForm, focus: &str) -> Vec<Effect> {
        let mut list = form.list();
        list.focus_id(focus);
        self.open_dialog(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::FIND),
            },
            Purpose::SearchForm(Box::new(form)),
        )
    }

    /// A letter on a text row of the search dialog: its field opens with
    /// what was typed. `None` for any other key or row.
    pub(super) fn search_form_key(&mut self, key: &Key) -> Option<Vec<Effect>> {
        let Some(Purpose::SearchForm(form)) = self.opens.last().map(|o| o.purpose.clone()) else {
            return None;
        };
        let c = super::typed(key)?;
        let row = self.top_row_id()?;
        let field = match row.as_str() {
            "expression" => SearchField::Expression,
            "content" => SearchField::Content,
            "place" => SearchField::Place,
            "depth" => SearchField::Depth,
            _ => return None,
        };
        let mut effects = self.close_top();
        effects.extend(self.search_field(*form, field, Some(c.to_string())));
        Some(effects)
    }

    /// Enter on a row of the search dialog.
    pub(super) fn search_form_row(&mut self, mut form: SearchForm, row: &str) -> Vec<Effect> {
        let mut effects = self.close_top();
        let toggled = |form: &mut SearchForm| match row {
            "hidden" => form.hidden = !form.hidden,
            "ignore" => form.ignore_files = !form.ignore_files,
            "links" => form.follow_links = !form.follow_links,
            "archives" => form.archives = !form.archives,
            "rows" => form.per_line = !form.per_line,
            "online" => form.online_read = !form.online_read,
            _ => {}
        };
        match row {
            "go" => effects.extend(self.start_search(form)),
            "expression" => effects.extend(self.search_field(form, SearchField::Expression, None)),
            "content" => effects.extend(self.search_field(form, SearchField::Content, None)),
            "place" => effects.extend(self.search_field(form, SearchField::Place, None)),
            "depth" => effects.extend(self.search_field(form, SearchField::Depth, None)),
            other => {
                toggled(&mut form);
                effects.extend(self.show_search_form(form, other));
            }
        }
        effects
    }

    /// A text setting's field, with its text, or with what was typed.
    fn search_field(
        &mut self,
        form: SearchForm,
        field: SearchField,
        typed: Option<String>,
    ) -> Vec<Effect> {
        let (label, source, history, text) = match field {
            SearchField::Expression => (
                "Name or filter",
                CompletionSource::Filter,
                EXPRESSION_HISTORY,
                form.expression.clone(),
            ),
            SearchField::Content => (
                "Contains text",
                CompletionSource::History,
                CONTENT_HISTORY,
                form.content.clone(),
            ),
            SearchField::Place => (
                "Look in",
                CompletionSource::Paths,
                PLACE_HISTORY,
                match form.places.as_slice() {
                    [one] => one.to_string(),
                    _ => String::new(),
                },
            ),
            SearchField::Depth => (
                "Depth, levels down, empty for any",
                CompletionSource::None,
                EXPRESSION_HISTORY,
                form.depth.map(|d| d.to_string()).unwrap_or_default(),
            ),
        };
        let mut entry = EntryField::new(label, source).with_text(typed.unwrap_or(text));
        if field != SearchField::Depth {
            entry = entry.with_history(history);
        }
        self.open_dialog(
            Dialog::edit(entry),
            Purpose::SearchText(Box::new(form), field),
        )
    }

    /// Enter in a field of the search dialog: the text and depth start the
    /// search; the place and the depth go back to the dialog.
    pub(super) fn search_text_entered(
        &mut self,
        mut form: SearchForm,
        field: SearchField,
        text: &str,
    ) -> Vec<Effect> {
        match field {
            SearchField::Expression => {
                if let Err(error) = self.read_filter(text) {
                    return vec![self.say(Message::error(error.line()))];
                }
                form.expression = text.trim().to_owned();
                let mut effects = self.close_top();
                effects.extend(self.start_search(form));
                effects
            }
            SearchField::Content => {
                form.content = text.to_owned();
                let mut effects = self.close_top();
                effects.extend(self.start_search(form));
                effects
            }
            SearchField::Place => match self.typed_place(form.side, text) {
                Ok(place) => {
                    self.remember(PLACE_HISTORY, &place.to_string());
                    form.places = vec![place];
                    let mut effects = self.close_top();
                    effects.extend(self.show_search_form(form, "place"));
                    effects
                }
                Err(message) => vec![self.say(message)],
            },
            SearchField::Depth => {
                let text = text.trim();
                if text.is_empty() {
                    form.depth = None;
                } else {
                    match text.parse::<u32>() {
                        Ok(n) if n > 0 => form.depth = Some(n),
                        _ => {
                            let line = "Type a number of levels, such as 2, or leave it empty";
                            return vec![self.say(Message::error(line))];
                        }
                    }
                }
                let mut effects = self.close_top();
                effects.extend(self.show_search_form(form, "depth"));
                effects
            }
        }
    }

    /// Escape in a field of the search dialog: back to the dialog.
    pub(super) fn search_text_escaped(
        &mut self,
        form: SearchForm,
        field: SearchField,
    ) -> Vec<Effect> {
        let row = match field {
            SearchField::Expression => "expression",
            SearchField::Content => "content",
            SearchField::Place => "place",
            SearchField::Depth => "depth",
        };
        self.show_search_form(form, row)
    }

    /// The line said when a search starts and the results' title, the
    /// expression as typed in the first and read back in the second:
    /// "Searching work for *.txt", "Results: name matches *.txt"; a text
    /// to find inside files follows as ", containing total due".
    fn search_words(&self, form: &SearchForm) -> (String, String) {
        let typed = form.expression.trim();
        let (typed, sentence) = if typed.is_empty() {
            ("every entry".to_owned(), "every entry".to_owned())
        } else {
            let sentence = self
                .read_filter(typed)
                .ok()
                .flatten()
                .map_or_else(|| typed.to_owned(), |f| f.sentence());
            (typed.to_owned(), sentence)
        };
        let containing = if form.content.is_empty() {
            String::new()
        } else {
            format!(", containing {}", form.content)
        };
        let place = diroxide_core::names::display_name(&place_words(&form.places)).into_owned();
        (
            format!("Searching {place} for {typed}{containing}"),
            format!("Results: {sentence}{containing}"),
        )
    }

    /// The query for a dialog's settings, or the problem in words.
    fn query_for(&self, form: &SearchForm) -> Result<SearchQuery, Message> {
        let options = self.filter_options();
        let root = form
            .places
            .first()
            .cloned()
            .ok_or_else(|| Message::error("Choose a folder to search in."))?;
        let mut query = SearchQuery::parse_with(root, &form.expression, &options)
            .map_err(|error| Message::error(error.sentences()))?;
        if !form.content.is_empty() {
            let case_sensitive = match options.case {
                diroxide_core::pattern::CaseRule::Smart => {
                    form.content.chars().any(char::is_uppercase)
                }
                diroxide_core::pattern::CaseRule::Match => true,
                _ => false,
            };
            query = query
                .with_content(&ContentPattern::literal(&form.content, case_sensitive))
                .map_err(|error| Message::error(error.sentences()))?;
        }
        let scope = Scope::of(form.places.clone())
            .with_hidden(form.hidden)
            .with_ignore_files(form.ignore_files)
            .with_follow_links(form.follow_links)
            .with_archives(form.archives)
            .with_max_depth(form.depth)
            .with_online_only(if form.online_read {
                OnlineOnly::Read
            } else {
                OnlineOnly::Skip
            })
            .with_row_cap(Some(self.settings.search_row_cap))
            .with_skip_places(
                self.organize
                    .labels
                    .places_with(crate::labels::SKIP_IN_SEARCHES)
                    .into_iter()
                    .cloned()
                    .collect(),
            );
        let rows = if form.per_line {
            RowShape::PerLine
        } else {
            RowShape::PerFile
        };
        Ok(query.with_scope(scope).with_rows(rows))
    }

    /// Starts a search and opens its results lister: "Searching work for
    /// *.txt" is said once.
    pub(super) fn start_search(&mut self, form: SearchForm) -> Vec<Effect> {
        let query = match self.query_for(&form) {
            Ok(query) => query,
            Err(message) => {
                let mut effects = vec![self.say(message)];
                effects.extend(self.show_search_form(form, "expression"));
                return effects;
            }
        };
        if !form.expression.is_empty() {
            self.remember(EXPRESSION_HISTORY, &form.expression);
        }
        if !form.content.is_empty() {
            self.remember(CONTENT_HISTORY, &form.content);
        }
        self.searching.form = Some(form.clone());
        self.searching.next += 1;
        let id = self.searching.next;
        let root = match form.places.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        };
        let (start, title) = self.search_words(&form);
        self.keep_last_search(&title, &query);
        self.searching.asked = Some((id, query.clone()));
        self.request(Request::Search {
            search: id,
            query: Box::new(query.clone()),
            clock: SharedClock(Arc::clone(&self.clock)),
        });
        self.close_results_lists();
        self.searching.current = Some(Box::new(Search {
            id,
            root,
            title,
            hits: Hits::default(),
            running: true,
            paused: false,
            found: 0,
            summary: None,
            said_at: Some(self.now()),
            refine: None,
            stale: HashMap::new(),
            removed: HashSet::new(),
            label: None,
            day: None,
            kind: ListKind::Search,
            owner: Some((self.active, self.panel(self.active).tab_id())),
            notes: HashMap::new(),
            in_panel: false,
            left: false,
            at_once: false,
            stopped: false,
        }));
        self.searching.parked.clear();
        let list = self.results_model();
        self.open_dialog_saying(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::SEARCH_RESULTS),
            },
            Purpose::Results,
            Message::info(start),
        )
    }

    /// Runs a search from its query (a saved search), titled by its name
    /// when it has one.
    pub(super) fn start_query_search(
        &mut self,
        query: SearchQuery,
        name: Option<String>,
    ) -> Vec<Effect> {
        let root = match query.scope.places.as_slice() {
            [one] => Some(one.clone()),
            _ => None,
        };
        let (title, start) = match &name {
            Some(name) => (
                format!("Results: {name}"),
                format!("Running {name}: {}", query.start_line()),
            ),
            None => (format!("Results: {}", query.sentence()), query.start_line()),
        };
        self.keep_last_search(&title, &query);
        let id = self.begin_results(root, title);
        if let Some(search) = self.searching.current.as_mut() {
            // Its rows come as they are found.
            search.at_once = false;
        }
        self.searching.asked = Some((id, query.clone()));
        self.request(Request::Search {
            search: id,
            query: Box::new(query),
            clock: SharedClock(Arc::clone(&self.clock)),
        });
        self.open_results_saying(start)
    }

    /// A new search's state, running, its results empty: returns its
    /// number. Its hits come all at its end ([`App::finish_results`]).
    pub(super) fn begin_results(&mut self, root: Option<Place>, title: String) -> u64 {
        self.searching.next += 1;
        let id = self.searching.next;
        self.close_results_lists();
        self.searching.current = Some(Box::new(Search {
            id,
            root,
            title,
            hits: Hits::default(),
            running: true,
            paused: false,
            found: 0,
            summary: None,
            said_at: Some(self.now()),
            refine: None,
            stale: HashMap::new(),
            removed: HashSet::new(),
            label: None,
            day: None,
            kind: ListKind::Search,
            owner: Some((self.active, self.panel(self.active).tab_id())),
            notes: HashMap::new(),
            in_panel: false,
            left: false,
            at_once: true,
            stopped: false,
        }));
        self.searching.parked.clear();
        id
    }

    /// Opens the results lister of the current search, saying `start`.
    pub(super) fn open_results_saying(&mut self, start: String) -> Vec<Effect> {
        let list = self.results_model();
        self.open_dialog_saying(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::SEARCH_RESULTS),
            },
            Purpose::Results,
            Message::info(start),
        )
    }

    /// Hits found all at once (the largest items, newest files): they fill
    /// the results, the end said; newest files retitle them with the day.
    /// The late answer of a walk that was stopped changes nothing.
    pub(super) fn finish_results(
        &mut self,
        id: u64,
        hits: Vec<SearchHit>,
        line: String,
        newest: Option<(String, Option<diroxide_search::Day>)>,
    ) -> Vec<Effect> {
        let current = self.searching.current.as_mut();
        let Some(search) = current.filter(|s| s.id == id && !s.stopped) else {
            return Vec::new();
        };
        search.running = false;
        search.paused = false;
        search.found = hits.len() as u64;
        search.hits = Hits::new(hits);
        if let Some((title, day)) = newest {
            search.title = title;
            search.day = day;
            search.kind = ListKind::Newest;
        }
        let title = search.title.clone();
        let rows = match self.searching.current.as_ref() {
            Some(search) => self.result_rows(search),
            None => Vec::new(),
        };
        let quiet = self.end_is_quiet();
        let first = self.first_row_wanted();
        let held_back = self.refine_holds_back();
        if let Some(mut sink) = self.results_sink() {
            sink.reset_rows(rows);
            sink.retitle(title);
            sink.held_back(held_back);
            sink.running(false);
        }
        self.searching.stale_at = Some(self.now());
        let mut effects = vec![Effect::Redraw(Redraw::All)];
        if !quiet {
            effects.push(self.say(Message::done(line)));
        }
        effects.extend(self.first_row_said(first));
        effects
    }

    /// A list that streamed ended with its own line (alpha 5, lane AS):
    /// "Flat view on, 3 files in 3 folders." The list stops running and
    /// the line is said; an empty list says "Nothing found". A line for
    /// a list that is no longer on the screen is dropped.
    pub(super) fn finish_list(&mut self, id: u64, line: Message) -> Vec<Effect> {
        let Some(search) = self.searching.current.as_mut().filter(|s| s.id == id) else {
            return Vec::new();
        };
        search.running = false;
        search.paused = false;
        if let Some(mut sink) = self.results_sink() {
            sink.running(false);
        }
        vec![Effect::Redraw(Redraw::All), self.say(line)]
    }

    /// A walk for the results failed: it is said, and the list stays. The
    /// failure of a search that was left or replaced changes no list, and
    /// that of one that was stopped is not said.
    pub(super) fn finish_results_failed(&mut self, id: u64, message: Message) -> Vec<Effect> {
        let Some(search) = self.searching.current.as_mut().filter(|s| s.id == id) else {
            return vec![self.say(message)];
        };
        if search.stopped {
            return Vec::new();
        }
        search.running = false;
        search.paused = false;
        if search.left {
            return Vec::new();
        }
        if let Some(mut sink) = self.results_sink() {
            sink.running(false);
        }
        vec![Effect::Redraw(Redraw::All), self.say(message)]
    }

    /// The day the newest files on the screen were changed.
    pub(super) fn newest_day(&self) -> Option<diroxide_search::Day> {
        self.searching.current.as_ref()?.day
    }

    /// The last search's query and a name to save it under: its sentence.
    pub(super) fn last_search_query(&self) -> Option<(String, SearchQuery)> {
        self.searching.last.clone()
    }

    /// Notes a search that can be saved: Find files' and a saved one's,
    /// not a label's items, the largest items or newest files.
    fn keep_last_search(&mut self, title: &str, query: &SearchQuery) {
        let name = title.strip_prefix("Results: ").unwrap_or(title).to_owned();
        self.searching.last = Some((name, query.clone()));
    }

    /// Enter on a row of the Labels list: the label's items as results,
    /// each looked up where it was labeled; a missing one says so, and
    /// the trash key takes the label off.
    pub(super) fn labeled_results(&mut self, label: &str) -> Vec<Effect> {
        let places: Vec<Place> = self
            .organize
            .labels
            .places_with(label)
            .into_iter()
            .cloned()
            .collect();
        let name = crate::labels::in_sentence(label);
        if places.is_empty() {
            return vec![self.say(Message::info(format!("No item has the label {name}.")))];
        }
        self.searching.next += 1;
        let id = self.searching.next;
        self.request(Request::StatPlaces {
            search: id,
            places: places.clone(),
        });
        self.close_results_lists();
        self.searching.current = Some(Box::new(Search {
            id,
            root: None,
            title: format!("Results: label {name}"),
            hits: Hits::default(),
            running: true,
            paused: false,
            found: 0,
            summary: None,
            said_at: Some(self.now()),
            refine: None,
            stale: HashMap::new(),
            removed: HashSet::new(),
            label: Some(label.to_owned()),
            day: None,
            kind: ListKind::Labels,
            owner: Some((self.active, self.panel(self.active).tab_id())),
            notes: HashMap::new(),
            in_panel: false,
            left: false,
            at_once: true,
            stopped: false,
        }));
        self.searching.parked.clear();
        let list = self.results_model();
        let start = format!(
            "Looking for {} labeled {name}",
            count(places.len() as u64, "item", "items")
        );
        self.open_dialog_saying(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::SEARCH_RESULTS),
            },
            Purpose::Results,
            Message::info(start),
        )
    }

    /// A label's items were looked up: the ones there join the results,
    /// the missing ones too, said so. Nothing when the check was stopped.
    pub(super) fn labeled_found(
        &mut self,
        id: u64,
        found: Vec<SearchHit>,
        missing: Vec<Place>,
        unreadable: usize,
    ) -> Vec<Effect> {
        let current = self.searching.current.as_mut();
        let Some(search) = current.filter(|s| s.id == id && !s.stopped) else {
            return Vec::new();
        };
        let label = search.label.clone().unwrap_or_default();
        let mut hits = found;
        for hit in &mut hits {
            hit.entry.labels = self.organize.labels.labels_of(&hit.place).to_vec();
        }
        for place in &missing {
            let name = place.name().unwrap_or_default().to_owned();
            let entry = Entry::new(name, diroxide_core::EntryKind::File);
            let hit = SearchHit::new(place.clone(), entry);
            search.stale.insert(hit.id(), Freshness::Gone);
            hits.push(hit);
        }
        let there = hits.len() - missing.len();
        search.running = false;
        search.paused = false;
        search.found = hits.len() as u64;
        search.hits = Hits::new(hits);
        let rows = match self.searching.current.as_ref() {
            Some(search) => self.result_rows(search),
            None => Vec::new(),
        };
        if let Some(list) = self.results_list_mut() {
            list.set_rows(rows);
            list.set_empty_text("Nothing found");
        }
        self.searching.stale_at = None;
        let name = crate::labels::in_sentence(&label);
        let mut line = format!(
            "Done: {} labeled {name}",
            count(there as u64, "item", "items")
        );
        if !missing.is_empty() {
            line.push_str(&format!(", {} missing", missing.len()));
        }
        if unreadable > 0 {
            line.push_str(&format!(", {unreadable} not checked"));
        }
        line.push('.');
        vec![Effect::Redraw(Redraw::All), self.say(Message::done(line))]
    }

    /// The results as a list, the refining filter and removed rows left
    /// out, in arrival order.
    fn results_model(&self) -> ListModel {
        let Some(search) = self.searching.current.as_ref() else {
            return ListModel::new("Results");
        };
        let mut list = ListModel::new(search.title.clone()).with_rows(self.result_rows(search));
        list.set_empty_text(match search.unlisted_words() {
            Some(words) => words,
            None if search.running => "Searching, nothing found yet",
            None => "Nothing found",
        });
        list.set_help(
            "Enter opens, the view key views at the match, the edit key edits at the line, the copy, move and trash keys act on the files, Escape stops or closes.",
        );
        list
    }

    fn shows_hit(search: &Search, hit: &SearchHit, clock: &dyn diroxide_core::Clock) -> bool {
        if search.removed.contains(&hit.id()) {
            return false;
        }
        let Some(filter) = &search.refine else {
            return true;
        };
        let evaluator = filter.evaluator(clock);
        if evaluator.matches(&hit.entry, &HitLookup(hit)) {
            return true;
        }
        // In a flat view the filter also matches the folder words said
        // after the name, "work/b/deep" (alpha 5, lane AS): the folder
        // text stands in for the name.
        if search.kind == ListKind::Flat {
            let words = hit.flat_folder_words(search.root.as_ref());
            let folder = words.strip_prefix("in ").unwrap_or(&words);
            if !folder.is_empty() {
                let mut entry = hit.entry.clone();
                entry.name = folder.to_owned();
                return evaluator.matches(&entry, &HitLookup(hit));
            }
        }
        false
    }

    fn result_rows(&self, search: &Search) -> Vec<ListRow> {
        let clock = self.clock.as_ref();
        search
            .hits
            .iter()
            .filter(|hit| Self::shows_hit(search, hit, clock))
            .map(|hit| Self::result_row(search, hit))
            .collect()
    }

    /// A result's row: the hit's words, with "missing" after the name of a
    /// label's or a collection's item that is gone, and "gone" after it in
    /// any other list, so the row is found again (alpha 7, lane RP1); in
    /// every list "changed" or "not checked" after the name of a file found
    /// so (lane RP1b).
    fn result_row(search: &Search, hit: &SearchHit) -> ListRow {
        // A flat view's rows drop its own folder's name: "readme.txt, in
        // b/deep", a file directly in it its name alone (lane FA).
        let row = if search.kind == ListKind::Flat {
            hit.flat_row(search.root.as_ref())
        } else {
            hit.row(search.root.as_ref())
        };
        let state = search.stale.get(&hit.id()).copied();
        let gone = state == Some(Freshness::Gone);
        if (search.label.is_some() || search.kind.trash_removes_item()) && gone {
            let mut details = vec!["missing".to_owned()];
            details.push(hit.folder_words(None));
            return ListRow::new(row.id, row.label).with_details(details);
        }
        // The list's own words after the name (alpha 5): a duplicate's
        // "oldest", a compare's status.
        let note = search.notes.get(&row.id);
        let word = state_word(state);
        if word.is_none() && note.is_none() {
            return row;
        }
        let mut details: Vec<String> = word.map(str::to_owned).into_iter().collect();
        details.extend(note.cloned());
        details.extend(row.details.iter().cloned());
        ListRow::new(row.id, row.label).with_details(details)
    }

    /// The results lister's list, open or parked.
    fn results_list_mut(&mut self) -> Option<&mut ListModel> {
        if let Some(parked) = self
            .searching
            .parked
            .iter_mut()
            .rfind(|p| matches!(p.open.purpose, Purpose::Results))
        {
            return match &mut parked.dialog {
                Dialog::Choose { list, .. } => Some(list),
                _ => None,
            };
        }
        let index = self
            .opens
            .iter()
            .rposition(|o| matches!(o.purpose, Purpose::Results))?;
        match self.dialogs.get_mut(index) {
            Some((_, Dialog::Choose { list, .. })) => Some(list),
            _ => None,
        }
    }

    /// Hits arrived: they join the list at its end, silently; the focus
    /// stays where it is. Those of a locked archive searched again join
    /// it when they are not listed yet.
    pub(super) fn search_found(&mut self, id: u64, mut hits: Vec<SearchHit>) -> Vec<Effect> {
        let clock = Arc::clone(&self.clock);
        let Some(search) = self.searching.current.as_mut().filter(|s| s.id == id) else {
            return Vec::new();
        };
        if let Some(adding) = self.searching.adding.as_mut().filter(|a| a.id == id) {
            hits.retain(|hit| adding.listed.insert(hit.id()));
            adding.found += hits.len() as u64;
            search.found += hits.len() as u64;
            let cap = search.summary.as_ref().and_then(|s| s.row_cap);
            if let Some(cap) = cap.and_then(|cap| usize::try_from(cap).ok()) {
                hits.truncate(cap.saturating_sub(search.hits.len()));
            }
            adding.shown += hits.len() as u64;
        } else {
            search.found += hits.len() as u64;
        }
        let new_rows: Vec<ListRow> = hits
            .iter()
            .filter(|hit| Self::shows_hit(search, hit, clock.as_ref()))
            .map(|hit| Self::result_row(search, hit))
            .collect();
        search.hits.extend(hits);
        let held_back = self.refine_holds_back();
        let say_first = self.first_row_wanted();
        let Some(mut sink) = self.results_sink() else {
            return Vec::new();
        };
        sink.held_back(held_back);
        if new_rows.is_empty() {
            return Vec::new();
        }
        let first = sink.is_empty();
        sink.append(new_rows);
        if first {
            self.searching.stale_at = Some(self.now());
        }
        if self.results_on_top() {
            return vec![Effect::Redraw(Redraw::All)];
        }
        let mut effects = self.results_panel_redraw();
        effects.extend(self.first_row_said(say_first));
        effects
    }

    /// The pace of the progress line: the progress interval in
    /// screen-reader mode, half a second otherwise.
    fn progress_pace_ms(&self) -> u64 {
        if self.screen_reader {
            self.settings
                .progress_interval_seconds
                .max(1)
                .saturating_mul(1000)
        } else {
            SIGHTED_INTERVAL_MS
        }
    }

    /// How far the search got: its line is said at the progress interval,
    /// never on every report.
    pub(super) fn search_progress(&mut self, id: u64, progress: &SearchProgress) -> Vec<Effect> {
        let now = self.now();
        let pace = self.progress_pace_ms();
        let quiet = self.end_is_quiet();
        let Some(search) = self.searching.current.as_mut().filter(|s| s.id == id) else {
            return Vec::new();
        };
        if !search.running || search.paused || quiet {
            return Vec::new();
        }
        let due = search
            .said_at
            .is_none_or(|at| millis_between(at, now) >= pace);
        if !due {
            return Vec::new();
        }
        search.said_at = Some(now);
        // A locked archive's own count would say fewer than are listed.
        let line = if self.searching.adding.as_ref().is_some_and(|a| a.id == id) {
            format!("Searching: {} found so far", grouped(search.found))
        } else {
            progress.line()
        };
        vec![self.say(Message::progress(line))]
    }

    /// The search ended: the count and everything skipped, in one line.
    pub(super) fn search_done(
        &mut self,
        id: u64,
        result: Result<SearchSummary, Message>,
    ) -> Vec<Effect> {
        let quiet = self.end_is_quiet();
        let Some(search) = self.searching.current.as_mut().filter(|s| s.id == id) else {
            return Vec::new();
        };
        search.running = false;
        search.paused = false;
        let left = search.left;
        let summary = match result {
            Ok(summary) => summary,
            Err(message) => {
                self.results_panel_ended();
                // A failure is said wherever the list is, unless the
                // owner left the search.
                return if left {
                    Vec::new()
                } else {
                    vec![self.say(message)]
                };
            }
        };
        let line = Self::summary_line(&summary);
        search.summary = Some(summary);
        if let Some(mut sink) = self.results_sink() {
            sink.running(false);
        }
        let mut effects = vec![Effect::Redraw(Redraw::All)];
        if !quiet {
            effects.push(self.say(Message::done(line)));
        }
        effects
    }

    /// A summary as the search's end says it: the status line, then a
    /// sentence for each thing skipped.
    fn summary_line(summary: &SearchSummary) -> String {
        let mut line = if summary.cancelled {
            summary.status_line()
        } else {
            format!("{}.", summary.status_line())
        };
        for sentence in summary.skip_sentences() {
            line.push_str(&format!(" {sentence}"));
        }
        line
    }

    /// The archives the results' search skipped as locked, when it can be
    /// made again: a list that is not a search's has none.
    fn locked_archives(&self) -> Vec<Place> {
        let Some(search) = self.searching.current.as_ref() else {
            return Vec::new();
        };
        let asked = self.searching.asked.as_ref();
        if asked.is_none_or(|(id, _)| *id != search.id) {
            return Vec::new();
        }
        search
            .summary
            .as_ref()
            .map(|summary| summary.skipped.locked_archives.clone())
            .unwrap_or_default()
    }

    /// Search locked archives (alpha 7, lane SA2, the owner's answer 192):
    /// each locked archive's password is asked in turn, in the prompt an
    /// archive opened in a panel has, and what is found there joins the
    /// results. The results run again meanwhile, so Escape in the list
    /// stops it, and Escape at a prompt skips that archive.
    fn search_locked(&mut self) -> Vec<Effect> {
        if self.searching.current.as_ref().is_some_and(|s| s.running) {
            let line = "Still searching. Wait for the end, or press Escape.";
            return vec![self.say(Message::status(line))];
        }
        let archives = self.locked_archives();
        let asked = self.searching.asked.clone();
        let now = self.now();
        let (Some(search), Some((id, query)), false) =
            (self.searching.current.as_mut(), asked, archives.is_empty())
        else {
            return vec![self.say(Message::status(NO_LOCKED))];
        };
        search.running = true;
        search.paused = false;
        search.said_at = Some(now);
        self.searching.adding = Some(Adding {
            id,
            listed: search.hits.iter().map(SearchHit::id).collect(),
            found: 0,
            shown: 0,
        });
        if let Some(mut sink) = self.results_sink() {
            sink.running(true);
        }
        let line = format!(
            "Searching {}",
            count(archives.len() as u64, "locked archive", "locked archives")
        );
        self.request(Request::SearchLocked {
            search: id,
            archives,
            query: Box::new(query),
            clock: SharedClock(Arc::clone(&self.clock)),
        });
        vec![Effect::Redraw(Redraw::All), self.say(Message::info(line))]
    }

    /// One locked archive is done with: what came of it is said, the
    /// reason first and the name last, and the summary takes it in.
    pub(super) fn locked_searched(
        &mut self,
        id: u64,
        archive: &Place,
        outcome: LockedOutcome,
    ) -> Vec<Effect> {
        let quiet = self.end_is_quiet();
        let (Some(search), Some(adding)) = (
            self.searching.current.as_mut().filter(|s| s.id == id),
            self.searching.adding.as_mut().filter(|a| a.id == id),
        ) else {
            return Vec::new();
        };
        let found = std::mem::take(&mut adding.found);
        let shown = std::mem::take(&mut adding.shown);
        let name = place_leaf(archive);
        let message = match outcome {
            LockedOutcome::Searched {
                summary,
                names_were_locked,
            } => {
                if let Some(whole) = search.summary.as_mut() {
                    whole.take_in(archive, &summary, names_were_locked, found, shown);
                }
                if summary.cancelled {
                    return Vec::new();
                }
                match found {
                    0 => Message::info(format!("Opened, nothing more found: {name}")),
                    n => Message::info(format!("Opened, {} more found: {name}", grouped(n))),
                }
            }
            LockedOutcome::Skipped { wrong_passwords: 0 } => {
                Message::info(format!("Skipped, no password: {name}"))
            }
            LockedOutcome::Skipped { wrong_passwords } => {
                let tries = count(
                    u64::from(wrong_passwords),
                    "wrong password",
                    "wrong passwords",
                );
                Message::info(format!("Skipped, {tries}: {name}"))
            }
            LockedOutcome::Failed(message) => message,
        };
        if quiet {
            return Vec::new();
        }
        vec![self.say(message)]
    }

    /// The locked archives are done with: the summary again, with the new
    /// counts; after Escape it says it stopped.
    pub(super) fn locked_done(&mut self, id: u64, stopped: bool) -> Vec<Effect> {
        if self.searching.adding.as_ref().is_some_and(|a| a.id == id) {
            self.searching.adding = None;
        }
        let quiet = self.end_is_quiet();
        let Some(search) = self.searching.current.as_mut().filter(|s| s.id == id) else {
            return Vec::new();
        };
        search.running = false;
        search.paused = false;
        let Some(mut summary) = search.summary.clone() else {
            return Vec::new();
        };
        // The stop is this run's own: the first search's end stays as it
        // was in the summary kept.
        summary.cancelled |= stopped;
        let line = Self::summary_line(&summary);
        if let Some(mut sink) = self.results_sink() {
            sink.running(false);
        }
        let mut effects = vec![Effect::Redraw(Redraw::All)];
        if !quiet {
            effects.push(self.say(Message::done(line)));
        }
        effects
    }

    /// Stops the running search, its list open. Find files, a flat view
    /// and a collection end with their own line. A walk whose hits come at
    /// its end has none to give, so it ends here and now: "Stopped. Nothing
    /// was listed."
    fn stop_search(&mut self) -> Vec<Effect> {
        self.request(Request::StopSearch);
        if !self.end_unlisted() {
            return Vec::new();
        }
        let line = format!("{STOPPED_UNLISTED}.");
        vec![Effect::Redraw(Redraw::All), self.say(Message::done(line))]
    }

    /// Ends a running walk whose hits come at its end, for a stop: nothing
    /// it still answers counts. Whether the current search is such a walk.
    fn end_unlisted(&mut self) -> bool {
        let current = self.searching.current.as_mut();
        let Some(search) = current.filter(|s| s.running && s.at_once) else {
            return false;
        };
        search.stopped = true;
        search.running = false;
        search.paused = false;
        self.word_unlisted();
        true
    }

    /// Pause search: the walk holds, and resumes on the same command.
    pub(super) fn pause_search(&mut self) -> Vec<Effect> {
        let Some(search) = self.searching.current.as_mut().filter(|s| s.running) else {
            return vec![self.say(Message::status("No search is running."))];
        };
        search.paused = !search.paused;
        let paused = search.paused;
        let at_once = search.at_once;
        let found = grouped(search.found);
        self.request(Request::PauseSearch(paused));
        let line = match (paused, at_once) {
            (true, true) => "Paused.".to_owned(),
            (false, true) => "Searching again.".to_owned(),
            (true, false) => format!("Paused at {found} found."),
            (false, false) => format!("Searching again, {found} found so far."),
        };
        if at_once {
            self.word_unlisted();
        }
        vec![self.say(Message::info(line))]
    }

    /// Search results: the last results again.
    fn reopen_results(&mut self) -> Vec<Effect> {
        if self.searching.current.is_none() {
            return vec![self.say(Message::status(NO_SEARCH_YET))];
        }
        // Never both: a list in a panel closes, its marks and its focus
        // come along, and the search goes on (lane RP3a).
        let stand = self.results_stand();
        self.close_results_lists();
        self.results_belong(false);
        self.searching.parked.clear();
        let mut list = self.results_model();
        if let Some(stand) = &stand {
            stand.restore(&mut list);
        }
        let line = match self.searching.current.as_ref() {
            Some(search) if search.running && search.at_once => {
                let state = if search.paused { "paused" } else { "searching" };
                format!("{}, {state}, nothing listed yet", search.title)
            }
            Some(search) if search.running => {
                format!(
                    "{}, searching, {} found so far",
                    search.title,
                    grouped(search.found)
                )
            }
            Some(search) => format!("{}, {}", search.title, list.announce_focus()),
            None => String::new(),
        };
        self.open_dialog_saying(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::SEARCH_RESULTS),
            },
            Purpose::Results,
            Message::info(line),
        )
    }

    /// The hit a results row stands for.
    fn hit_of(&self, row: &str) -> Option<SearchHit> {
        self.searching.current.as_ref()?.hits.get(row).cloned()
    }

    /// The focused result, refused in words when it is known to be gone.
    fn focused_hit(&mut self) -> Result<SearchHit, Vec<Effect>> {
        let Some(row) = self.results_row() else {
            return Err(self.no_results_line());
        };
        let gone = self
            .searching
            .current
            .as_ref()
            .and_then(|s| s.stale.get(&row))
            .is_some_and(|f| !f.allows_action());
        let Some(hit) = self.hit_of(&row) else {
            return Err(Vec::new());
        };
        if gone {
            return Err(self.gone_since(&hit));
        }
        Ok(hit)
    }

    /// Said for an action on a list with no rows.
    fn no_results_line(&mut self) -> Vec<Effect> {
        if let Some(side) = self.results_panel_over() {
            let text = self.panel(side).shown_list().empty_text().to_owned();
            return vec![self.say(Message::status(text))];
        }
        let search = self.searching.current.as_ref();
        let text = match search.and_then(|search| search.unlisted_words()) {
            Some(words) => words,
            None if search.is_some_and(|s| s.running) => "Searching, nothing found yet",
            None => "Nothing found",
        };
        vec![self.say(Message::status(text))]
    }

    /// Enter, View, Edit and Show in its folder on a result that is gone.
    fn gone_since(&mut self, hit: &SearchHit) -> Vec<Effect> {
        let words = Freshness::Gone.words(&hit.entry.name).unwrap_or_default();
        vec![self.say(Message::error(format!("{words}. Nothing was done.")))]
    }

    /// The files that rows of the current list stand for, one hit for
    /// each file: what every file command on the results acts on. The
    /// caller gives the row ids, so no dialog is needed.
    fn result_targets(&self, rows: &[String]) -> Vec<SearchHit> {
        match self.searching.current.as_ref() {
            Some(search) => search.hits.targets(rows),
            None => Vec::new(),
        }
    }

    /// Where the results stand, for reading: in the lister on top, or in
    /// a panel's list with nothing over it (lane RP3a): the marked rows,
    /// or the focused one, and the focus. `None` when neither shows them.
    fn results_stand(&self) -> Option<Stand> {
        let search = self.searching.current.as_ref()?.id;
        let (at, list) = if self.results_on_top() {
            let Some((dialog, Dialog::Choose { list, .. })) = self.dialogs.last() else {
                return None;
            };
            (Whereabouts::Dialog(*dialog), list)
        } else {
            let side = self
                .results_side()
                .filter(|_| self.dialogs.is_empty() && self.viewing.is_none())?;
            let panel = self.panel(side);
            let tab = panel.tab_id();
            (Whereabouts::Panel { side, tab }, panel.shown_list())
        };
        let frozen = list.freeze();
        Some(Stand {
            at,
            search,
            rows: frozen.ids,
            focused: frozen.focused_id,
            marked: list.selected_count(),
        })
    }

    /// Asks for a check of an action's targets, all of them, just before
    /// it: the action waits, and goes on in [`App::targets_checked`]. Each
    /// action checks again, whatever an earlier check said.
    fn check_then(
        &mut self,
        command: CommandId,
        action: TargetAction,
        stand: Stand,
        targets: Vec<SearchHit>,
    ) -> Vec<Effect> {
        let Some(search) = self.searching.current.as_ref().map(|s| s.id) else {
            return Vec::new();
        };
        self.searching.checks += 1;
        let token = self.searching.checks;
        self.request(Request::CheckTargets {
            search,
            token,
            hits: targets.clone(),
        });
        let side = self.active;
        self.searching.waiting = Some(Waiting {
            token,
            search,
            command,
            action,
            targets,
            stand,
            side,
            destination: self.panel(side.other()).place().clone(),
        });
        Vec::new()
    }

    /// Whether the results stand as they did when the waiting action was
    /// asked for: the same list on top or in the active panel, the same
    /// focus and marks.
    fn still_stands(&self, waiting: &Waiting) -> bool {
        let same_list = self
            .searching
            .current
            .as_ref()
            .is_some_and(|s| s.id == waiting.search);
        same_list
            && waiting.side == self.active
            && self.results_stand().as_ref() == Some(&waiting.stand)
    }

    /// Lets the waiting action go, when there is one: its answer is
    /// dropped, and nothing is done. Whether one waited.
    pub(super) fn drop_waiting(&mut self) -> bool {
        if self.searching.waiting.take().is_none() {
            return false;
        }
        self.request(Request::StopTargetCheck);
        // The focused row's own check, held while the action waited.
        self.results_focus_moved();
        true
    }

    /// A command runs: another one than the waiting action's lets it go.
    /// Say Status changes nothing, and a second press of the same command
    /// does nothing. Over a list in a panel, Escape lets it go itself,
    /// saying so, and a command that leaves the list says so too
    /// ([`App::check_stopped_said`]).
    pub(super) fn command_over_waiting(&mut self, id: &CommandId) {
        let Some(waiting) = self.searching.waiting.as_ref() else {
            return;
        };
        if *id == ids::SAY_STATUS || waiting.command == *id {
            return;
        }
        let in_panel = matches!(waiting.stand.at, Whereabouts::Panel { .. });
        if in_panel && *id == ids::CANCEL && self.dialogs.is_empty() {
            return;
        }
        let refined = self
            .searching
            .current
            .as_ref()
            .is_some_and(|search| search.refine.is_some());
        let lost = in_panel.then(|| LostCheck {
            search: waiting.search,
            job: matches!(waiting.action, TargetAction::Job(_)),
            list_changed: *id == ids::SEARCH_REMOVE_ROW || (refined && *id == ids::FILTER_CLEAR),
        });
        self.drop_waiting();
        // A move of the cursor says its row, and only that.
        let moves = matches!(super::route(id), Some(super::Action::Focus(_)));
        self.searching.check_lost = lost.filter(|lost| lost.list_changed || !moves);
    }

    /// Forgets the "Press again to go on." he heard: the next press of its
    /// command says it again.
    fn forget_heard(&mut self) {
        self.searching.heard = None;
    }

    /// Forgets it when the results are on top and no longer stand as they
    /// did: other rows, another focus or another list. While the Actions
    /// list, the palette or a menu is over them, nothing is compared.
    fn forget_moved_heard(&mut self) {
        if !self.results_on_top() {
            return;
        }
        let Some(heard) = self.searching.heard.as_ref() else {
            return;
        };
        let same_list = self
            .searching
            .current
            .as_ref()
            .is_some_and(|s| s.id == heard.search);
        if self
            .results_stand()
            .is_some_and(|stand| !same_list || stand != heard.stand)
        {
            self.forget_heard();
        }
    }

    /// A command runs on the results: any but the one he may press again
    /// forgets the line. Say Status, Help, and what only opens a list to
    /// choose that command from, change nothing.
    fn command_over_heard(&mut self, id: &CommandId) {
        if self
            .searching
            .heard
            .as_ref()
            .is_some_and(|heard| heard.command != *id)
            && !KEEPS_HEARD.contains(id)
        {
            self.forget_heard();
        }
    }

    /// Whether this is the press that would go on, too soon after "Press
    /// again to go on." was said for the owner to have heard it: a held key
    /// or a quick double press. It does nothing, and the line stands.
    fn pressed_too_soon(&self, id: &CommandId, stand: Option<&Stand>) -> bool {
        self.searching.heard.as_ref().is_some_and(|heard| {
            heard.command == *id
                && millis_between(heard.said_at, self.now()) < PRESS_AGAIN_AFTER_MS
                && stand == Some(&heard.stand)
        })
    }

    /// What every command on the results goes through first, in the dialog
    /// and in a panel alike (alpha 7, lane RP4): another command lets a
    /// waiting action go and forgets "Press again to go on."; a second
    /// press of the one that waits, or the press that would go on but came
    /// too soon, does nothing. Whether this press does nothing.
    pub(super) fn results_press_held(&mut self, id: &CommandId, stand: Option<&Stand>) -> bool {
        self.command_over_waiting(id);
        self.command_over_heard(id);
        self.searching
            .waiting
            .as_ref()
            .is_some_and(|w| w.command == *id)
            || self.pressed_too_soon(id, stand)
    }

    /// The check of the waiting action takes long: said once, so the wait
    /// is not silent.
    pub(super) fn targets_slow(&mut self, search: u64, token: u64) -> Vec<Effect> {
        let targets = match self.searching.waiting.as_ref() {
            Some(waiting)
                if (waiting.search, waiting.token) == (search, token)
                    && self.still_stands(waiting) =>
            {
                waiting.targets.len()
            }
            _ => return Vec::new(),
        };
        vec![self.say(Message::info(checking_line(targets)))]
    }

    /// The waiting action's targets are checked. When the results stand as
    /// they did, the action goes on; when a file is gone nothing is done,
    /// for the others either, and the line says how many. A file that
    /// changed, or that could not be checked, is named at the first press
    /// of Move, Move to the trash and Delete for good, and the next press
    /// goes on; Copy, View and Edit go on at once.
    pub(super) fn targets_checked(
        &mut self,
        search: u64,
        token: u64,
        results: Vec<(Place, Freshness)>,
    ) -> Vec<Effect> {
        let Some(mut waiting) = self
            .searching
            .waiting
            .take_if(|w| (w.search, w.token) == (search, token))
        else {
            return Vec::new();
        };
        // The focused row's own check, held while the action waited.
        self.results_focus_moved();
        if !self.still_stands(&waiting) {
            self.note_lost(&waiting);
            return Vec::new();
        }
        let checked = CheckedTargets::new(std::mem::take(&mut waiting.targets), results);
        // Used once, whatever comes of this press.
        let heard = self.searching.heard.take();
        let doubt = match waiting.action {
            TargetAction::Job(kind) if kind != JobKind::Copy => checked.doubt_line(),
            _ => None,
        }
        .filter(|_| !heard.is_some_and(|heard| heard.covers(&waiting, &checked)));
        let mut effects = self.note_checked(&checked, doubt.is_some());
        if let Some(line) = doubt {
            effects.push(self.say(Message::warning(line)));
            let now = self.now();
            self.searching.heard = Some(Heard::new(&waiting, &checked, now));
            return effects;
        }
        let focused = waiting.stand.focused.as_deref();
        let focused = focused.and_then(|row| self.hit_of(row));
        match (waiting.action, focused) {
            (TargetAction::Job(kind), _) => match checked.gone_line() {
                Some(line) => effects.push(self.say(Message::error(line))),
                None => {
                    let places = checked.into_places();
                    let before: HashSet<JobId> = self.flows.keys().copied().collect();
                    effects.extend(self.result_job_checked(
                        kind,
                        waiting.side,
                        places.clone(),
                        waiting.destination,
                    ));
                    self.note_list_job(kind, &waiting.stand, places, &before);
                }
            },
            (_, Some(hit)) if !checked.in_state(Freshness::Gone).is_empty() => {
                effects.extend(self.gone_since(&hit));
            }
            (TargetAction::View, Some(hit)) => effects.extend(self.view_hit(hit)),
            (TargetAction::Edit, Some(hit)) => effects.extend(self.edit_hit(hit)),
            (_, None) => {}
        }
        effects
    }

    /// Keeps what a check found, over what an earlier one said, for every
    /// row of each file, and draws the rows again when one gains or loses
    /// its word. `doubts_said` when the line said now is about the files
    /// that changed or could not be checked: their rows then say so, and
    /// the focused row's own check does not say it again. The marks and the
    /// focus stay.
    fn note_checked(&mut self, checked: &CheckedTargets, doubts_said: bool) -> Vec<Effect> {
        let Some(search) = self.searching.current.as_mut() else {
            return Vec::new();
        };
        let found = checked.by_place();
        let mut redraw = false;
        for hit in search.hits.iter() {
            let Some(&state) = found.get(&hit.place) else {
                continue;
            };
            let id = hit.id();
            let before = search.stale.get(&id).copied();
            let after = match state {
                // Not said here, so the row's own check says it when the
                // focus rests on it, unless it did already.
                Freshness::Changed | Freshness::Unknown
                    if !doubts_said && before != Some(state) =>
                {
                    search.stale.remove(&id);
                    None
                }
                _ => {
                    search.stale.insert(id, state);
                    Some(state)
                }
            };
            redraw |= state_word(before) != state_word(after);
        }
        if !redraw {
            return Vec::new();
        }
        let rows = match self.searching.current.as_ref() {
            Some(search) => self.result_rows(search),
            None => Vec::new(),
        };
        if let Some(mut sink) = self.results_sink() {
            sink.reset_rows(rows);
        }
        vec![Effect::Redraw(Redraw::All)]
    }

    /// A key in the results lister, before the dialog's own: the panel's
    /// file keys act on the results; Escape stops a running search.
    pub(super) fn results_key(&mut self, key: &Key) -> Option<Vec<Effect>> {
        if !self.results_on_top() {
            return None;
        }
        // A letter or a click may have moved the focus since.
        self.drop_moved_waiting();
        self.forget_moved_heard();
        if key.code == KeyCode::Escape && key.mods.is_empty() {
            self.forget_heard();
            // The check of a waiting action first, then the search, then
            // the list.
            if self.drop_waiting() {
                return Some(vec![self.say(Message::info(CHECK_STOPPED))]);
            }
            let running = self.searching.current.as_ref().is_some_and(|s| s.running);
            if running {
                return Some(self.stop_search());
            }
            return None;
        }
        let command = match self.keymap.lookup(&[Layer::Panel], key) {
            KeyLookup::Command(id) => id,
            KeyLookup::NoMatch => return None,
        };
        self.results_command(&command)
    }

    /// What a panel's command does on the results, one meaning however it
    /// was asked for: by its key, from the Actions list, the palette or a
    /// menu (alpha 7, lane RP0). `None` when it has no meaning there.
    fn results_command(&mut self, id: &CommandId) -> Option<Vec<Effect>> {
        let stand = self.results_stand();
        if self.results_press_held(id, stand.as_ref()) {
            return Some(Vec::new());
        }
        let effects = match id {
            id if *id == ids::VIEW => self.check_focused_then(id, TargetAction::View),
            id if *id == ids::EDIT => self.check_focused_then(id, TargetAction::Edit),
            id if *id == ids::COPY => self.result_job(id, JobKind::Copy, stand),
            id if *id == ids::MOVE => self.result_job(id, JobKind::Move, stand),
            id if *id == ids::TRASH && self.labeled_label().is_some() => self.unlabel_result(),
            id if *id == ids::TRASH && self.list_collection().is_some() => self.uncollect_result(),
            id if *id == ids::TRASH => self.result_job(id, JobKind::Trash, stand),
            id if *id == ids::DELETE_PERMANENTLY => {
                self.result_job(id, JobKind::DeletePermanently, stand)
            }
            id if *id == ids::SELECT_TOGGLE => self.toggle_result_mark(),
            id if [ids::SELECT_ALL, ids::SELECT_NONE, ids::SELECT_INVERT].contains(id) => {
                self.mark_all_results(id)
            }
            id if *id == ids::FILTER => self.refine_prompt(),
            id if *id == ids::UP => self.show_result_in_folder(),
            id if *id == ids::CONTEXT_MENU => self.results_menu(),
            _ => return None,
        };
        Some(effects)
    }

    /// The actions on the results, as a list (the context menu's key):
    /// each runs on the marked results, or the focused one.
    fn results_menu(&mut self) -> Vec<Effect> {
        // Where the trash command takes an item out of the list's store,
        // its row says so (alpha 7, lane RP0).
        let trash = match self.list_kind() {
            Some(ListKind::Collection(_)) => "Remove from collection",
            Some(ListKind::Labels) => "Take the label off",
            _ => "Move to the trash",
        };
        let mut actions: Vec<(CommandId, &str)> = vec![
            (ids::VIEW, "View at the match"),
            (ids::EDIT, "Edit at the line"),
            (ids::SEARCH_SHOW_IN_FOLDER, "Show in its folder"),
            (ids::COPY, "Copy to other panel"),
            (ids::MOVE, "Move to other panel"),
            (ids::TRASH, trash),
            (ids::FILTER, "Refine results"),
            (ids::SEARCH_REMOVE_ROW, "Remove from results"),
            (ids::SEARCH_PAUSE, "Pause or resume search"),
            (ids::SEARCH_RESULTS_HERE, "Results in this panel"),
            (ids::SAVE_AS_COLLECTION, "Save as collection"),
            (ids::COLLECT, "Collect"),
        ];
        if !self.locked_archives().is_empty() {
            actions.push((ids::SEARCH_LOCKED, "Search locked archives"));
        }
        if self.list_collection().is_some() {
            actions.push((ids::COLLECTION_REMOVE_MISSING, "Remove missing items"));
        }
        actions.extend([
            (ids::FIND, "Search again"),
            (ids::SEARCH_SAVE, "Save this search"),
            (ids::EARLIER_DAY, "Earlier day"),
        ]);
        let rows = actions
            .iter()
            .map(|(id, name)| {
                let key = self.key(id);
                let row = ListRow::new(id.as_str(), *name);
                if key.is_empty() {
                    row
                } else {
                    row.with_details([key])
                }
            })
            .collect();
        let mut list = ListModel::new("Actions on the results").with_rows(rows);
        list.set_help("Up and Down choose, Enter runs it on the marked results or the focused one, Escape closes.");
        self.open_dialog(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::CONTEXT_MENU),
            },
            Purpose::ResultsMenu,
        )
    }

    /// An action chosen from the results' list, or a command from the
    /// palette or a menu over them, with the results on top again.
    pub(super) fn results_action(&mut self, id: &CommandId) -> Vec<Effect> {
        if !self.results_on_top() {
            return Vec::new();
        }
        if let Some(effects) = self.results_command(id) {
            return effects;
        }
        self.command_over_waiting(id);
        match id {
            id if *id == ids::SEARCH_LOCKED => self.search_locked(),
            // Save as collection, Collect and Remove missing items act on
            // the list on the screen, which is on top here.
            id if LIST_COMMANDS.contains(id) => self
                .lists_dispatch(&Command::new(id.clone()))
                .unwrap_or_default(),
            id => self.dispatch(&Command::new(id.clone())),
        }
    }

    /// The label of the results when the Labels list opened them.
    fn labeled_label(&self) -> Option<String> {
        self.searching.current.as_ref()?.label.clone()
    }

    /// The rows the trash command takes out of a label's or a
    /// collection's list: the marked ones, or the focused one. A row
    /// whose file is gone is taken out too: only the list's store
    /// changes, and no file is touched.
    fn rows_to_take_out(&self) -> Vec<SearchHit> {
        let Some((_, Dialog::Choose { list, .. })) = self.dialogs.last() else {
            return Vec::new();
        };
        let ids = list.freeze().ids;
        ids.iter().filter_map(|id| self.hit_of(id)).collect()
    }

    /// A sentence about rows that left the list, then the row now
    /// focused, or that none is left or that the filter hides them all:
    /// one message, the count first. The sentence alone when the list is
    /// neither on top nor in the active panel.
    pub(super) fn then_focused_row(&self, sentence: &str) -> String {
        let Some(list) = self.results_list() else {
            return sentence.to_owned();
        };
        let row = if !list.is_empty() {
            list.announce_focus()
        } else if self.refine_holds_back() {
            "No item matches the filter.".to_owned()
        } else {
            "List is empty.".to_owned()
        };
        format!("{}. {row}", sentence.trim_end_matches('.'))
    }

    /// The trash command in a label's results: the label comes off the
    /// marked items, or the focused one, which leave the list. One undo
    /// step puts it back on them all.
    fn unlabel_result(&mut self) -> Vec<Effect> {
        let Some(label) = self.labeled_label() else {
            return Vec::new();
        };
        let hits = self.rows_to_take_out();
        let one = match hits.as_slice() {
            [] => return Vec::new(),
            [hit] => Some(hit.entry.display_name().into_owned()),
            _ => None,
        };
        let side = self.active;
        let mut effects = self.change_labels(
            side,
            crate::labels::LabelChange::Remove(label),
            places_once(&hits),
            one,
        );
        // Its sentence is said below, with the row now focused after it.
        let said = match effects.pop() {
            Some(Effect::Announce(message)) => {
                self.status_log.pop();
                Some(message)
            }
            other => {
                effects.extend(other);
                None
            }
        };
        if let Some(search) = self.searching.current.as_mut() {
            search.removed.extend(hits.iter().map(SearchHit::id));
        }
        let rows = match self.searching.current.as_ref() {
            Some(search) => self.result_rows(search),
            None => Vec::new(),
        };
        if let Some(list) = self.results_list_mut() {
            list.set_rows(rows);
        }
        // The Labels list under the results counts one item fewer.
        let labels = self.labels_list_model();
        self.replace_open_list(|w| matches!(w, super::organize::Wants::Labels), labels);
        effects.push(Effect::Redraw(Redraw::All));
        if let Some(mut message) = said {
            message.text = self.then_focused_row(&message.text);
            effects.push(self.say(message));
        }
        effects
    }

    /// Enter on a result: a file opens with its program, one inside an
    /// archive in the viewer, as the view key does (the owner's answer
    /// 195), a folder opens in the panel; a label's item goes to its
    /// folder, focused, as the Labels list always did.
    pub(super) fn open_result(&mut self) -> Vec<Effect> {
        self.forget_heard();
        if self.labeled_label().is_some() {
            return self.show_result_in_folder();
        }
        let hit = match self.focused_hit() {
            Ok(hit) => hit,
            Err(effects) => return effects,
        };
        if hit.entry.is_container() {
            let side = self.active;
            let place = if hit.entry.kind == diroxide_core::EntryKind::Archive {
                hit.place.into_archive()
            } else {
                hit.place
            };
            // Over a panel no dialog closes: the list goes as the folder
            // opens, by its one way out (lane RP3b).
            let mut effects = if self.results_on_top() {
                self.close_top()
            } else {
                Vec::new()
            };
            effects.extend(self.open(side, place, None));
            return effects;
        }
        if hit.place.archive().is_some() {
            return self.view_hit(hit);
        }
        let text = format!("Opening {}", hit.entry.display_name());
        vec![
            self.say(Message::info(text)),
            Effect::OpenExternally(hit.place),
        ]
    }

    /// The view and edit keys on the focused result, whatever is marked:
    /// its file is checked, then it opens.
    fn check_focused_then(&mut self, id: &CommandId, action: TargetAction) -> Vec<Effect> {
        let Some(stand) = self.results_stand() else {
            return Vec::new();
        };
        let targets = self.result_targets(stand.focused.as_slice());
        if targets.is_empty() {
            return self.no_results_line();
        }
        self.check_then(id.clone(), action, stand, targets)
    }

    /// A result in the viewer at the matching line, the results put back
    /// when it closes; Next and Previous file step through the results.
    fn view_hit(&mut self, hit: SearchHit) -> Vec<Effect> {
        if hit.entry.is_folder_like() && hit.entry.kind != diroxide_core::EntryKind::Archive {
            let text = format!("Not a file: {}, folder", hit.entry.display_name());
            return vec![self.say(Message::info(text))];
        }
        let siblings: Vec<crate::viewer::Sibling> = self
            .searching
            .current
            .as_ref()
            .map(|s| {
                let mut seen: HashSet<&Place> = HashSet::new();
                s.hits
                    .iter()
                    .filter(|h| !h.entry.is_folder_like())
                    .filter(|h| seen.insert(&h.place))
                    .map(|h| crate::viewer::Sibling::new(h.place.clone(), h.entry.size))
                    .collect()
            })
            .unwrap_or_default();
        self.forget_viewed_from();
        match self.results_panel_over() {
            Some(side) => self.searching.over_list = Some(side),
            None => self.searching.park_on_open = true,
        }
        self.searching.view_line = hit.line.as_ref().map(|l| l.line_number);
        self.view_place_at(hit.place, hit.entry.size, siblings)
    }

    /// The viewer on a file from a dialog (a compared file), at a line,
    /// the dialogs aside until it closes.
    pub(super) fn searching_view_at(
        &mut self,
        place: Place,
        size: Option<u64>,
        siblings: Vec<crate::viewer::Sibling>,
        line: u64,
    ) -> Vec<Effect> {
        self.forget_viewed_from();
        self.searching.park_on_open = true;
        self.searching.view_line = Some(line);
        self.view_place_at(place, size, siblings)
    }

    /// A result in the editor at the matching line.
    fn edit_hit(&mut self, hit: SearchHit) -> Vec<Effect> {
        if hit.entry.is_folder_like() {
            let text = format!("Not a file: {}", hit.entry.display_name());
            return vec![self.say(Message::info(text))];
        }
        let kind = match hit.line.as_ref() {
            Some(line) => SpawnKind::EditorAt {
                file: hit.place.clone(),
                line: line.line_number,
            },
            None => SpawnKind::Editor(hit.place.clone()),
        };
        let side = self.active;
        let mut spawn = self.spawn_for(side, kind);
        if let Some(folder) = hit.place.parent() {
            spawn.folder = folder;
        }
        spawn.cursor = Some(hit.place.clone());
        spawn.selection = vec![hit.place];
        self.request(Request::Spawn(Box::new(spawn)));
        Vec::new()
    }

    /// Show in its folder: the results close (Search results opens them
    /// again) and the panel shows the result's folder with it focused.
    fn show_result_in_folder(&mut self) -> Vec<Effect> {
        let hit = match self.focused_hit() {
            Ok(hit) => hit,
            Err(effects) => return effects,
        };
        let side = self.active;
        let (Some(folder), Some(name)) = (hit.place.parent(), hit.place.name().map(str::to_owned))
        else {
            return Vec::new();
        };
        if self.results_panel_over() == Some(side) {
            return self.list_to_folder(side, folder, name);
        }
        let mut effects = self.close_all();
        if &folder == self.panel(side).place() {
            self.panel_mut(side).list_mut().focus_id(&name);
            effects.extend(self.focus_effects(side));
        } else {
            effects.extend(self.open(side, folder, Some(name)));
        }
        effects
    }

    /// Remove from results, in the dialog and in a panel: the marked rows,
    /// or the focused one, leave the list; their files stay. The focus goes
    /// to the next row left, which is said after the count.
    fn remove_results(&mut self) -> Vec<Effect> {
        let Some(list) = self.results_list() else {
            return Vec::new();
        };
        let gone = list.freeze().ids;
        let next = next_left(list, list.focus_index(), &gone.iter().cloned().collect());
        let line = match gone.as_slice() {
            [] => return self.no_results_line(),
            [row] => {
                let name = self
                    .hit_of(row)
                    .map(|h| h.entry.display_name().into_owned())
                    .unwrap_or_default();
                format!("Removed {name} from the results. The file stays.")
            }
            rows => format!(
                "Removed {} from the results. The files stay.",
                grouped(rows.len() as u64)
            ),
        };
        if let Some(search) = self.searching.current.as_mut() {
            search.removed.extend(gone);
        }
        self.results_rebuilt(next.as_deref());
        self.results_focus_moved();
        let line = self.then_focused_row(&line);
        vec![Effect::Redraw(Redraw::All), self.say(Message::info(line))]
    }

    /// Builds the rows again from the hits, the refining filter and the
    /// removed ones left out, in whichever list shows them, and puts the
    /// focus on `focus`, or on the first row. How many rows show.
    fn results_rebuilt(&mut self, focus: Option<&str>) -> usize {
        let rows = match self.searching.current.as_ref() {
            Some(search) => self.result_rows(search),
            None => Vec::new(),
        };
        let shown = rows.len();
        let held_back = self.refine_holds_back();
        if let Some(mut sink) = self.results_sink() {
            sink.held_back(held_back);
            sink.reset_rows(rows);
            sink.focus(focus);
        }
        self.word_unlisted();
        shown
    }

    /// Why a job on these results is refused before it is planned: some
    /// of them are members of archives. Members are copied out of, or
    /// deleted from, one archive at a time, and are never moved. `None`
    /// when the job can go on.
    fn members_refused(kind: JobKind, sources: &[Place]) -> Option<&'static str> {
        let is_member = |place: &Place| place.archive().is_some_and(|(_, m)| !m.is_empty());
        if !sources.iter().any(is_member) {
            return None;
        }
        let one_archive = members_of(sources).is_some();
        match kind {
            JobKind::Move => Some(super::archive::READ_ONLY),
            JobKind::Copy if !one_archive => Some(COPY_ONE_ARCHIVE),
            JobKind::Trash | JobKind::DeletePermanently if !one_archive => {
                Some(if sources.iter().all(is_member) {
                    DELETE_ONE_ARCHIVE
                } else {
                    DELETE_MIXED
                })
            }
            _ => None,
        }
    }

    /// The copy, move and trash keys on the results, marked or focused, in
    /// the dialog or in a panel, as they stand: every file is checked
    /// first, and the job is planned when none is gone. What is refused for
    /// members of archives, and a move into an archive, is refused before
    /// any file is read, so no line asks for another press of a key that
    /// would be refused.
    pub(super) fn result_job(
        &mut self,
        id: &CommandId,
        kind: JobKind,
        stand: Option<Stand>,
    ) -> Vec<Effect> {
        let Some(stand) = stand else {
            return Vec::new();
        };
        let targets = self.result_targets(&stand.rows);
        if targets.is_empty() {
            return self.no_results_line();
        }
        if let Some(refusal) = Self::members_refused(kind, &places_once(&targets)) {
            return vec![self.say(Message::error(refusal))];
        }
        let into = self.panel(self.active.other()).place().kind();
        if kind == JobKind::Move && into == diroxide_core::PlaceKind::Archive {
            return vec![self.say(Message::error(super::archive::READ_ONLY))];
        }
        self.check_then(id.clone(), TargetAction::Job(kind), stand, targets)
    }

    /// A job on the results' real files, all of them checked, planned and
    /// confirmed as from a panel. Copy and move go to the folder the other
    /// panel had when the key was pressed. Members of one archive are
    /// copied by unpacking them there, all into that folder.
    fn result_job_checked(
        &mut self,
        kind: JobKind,
        side: Side,
        sources: Vec<Place>,
        destination: Place,
    ) -> Vec<Effect> {
        let flat = self
            .searching
            .current
            .as_ref()
            .is_some_and(|search| search.kind == ListKind::Flat);
        // Into an archive: a copy adds the files to the zip, all into the
        // one folder (lane AR2). A move was refused before the check.
        if kind == JobKind::Copy && destination.kind() == diroxide_core::PlaceKind::Archive {
            let note = flat.then(|| ALL_INTO_ONE.to_owned());
            return self.add_instead(side, false, sources, note, &destination, Then::Report);
        }
        if kind == JobKind::Copy && !flat && members_of(&sources).is_some() {
            return self.copy_out(side, sources, None, destination);
        }
        let job = self.next_job_id();
        let mut request = JobRequest::new(job, kind, sources);
        let confirm = match kind {
            JobKind::Copy | JobKind::Move => {
                let confirm = if kind == JobKind::Move {
                    self.settings.confirm.move_items
                } else {
                    self.settings.confirm.copy
                };
                // Out of a flat view: keep the folders, or all in one
                // folder? (lane AS)
                if let Some(search) = self.searching.current.as_ref()
                    && search.kind == ListKind::Flat
                    && let Some(root) = search.root.clone()
                {
                    return self.flat_copy_question(super::flat::FlatCopy {
                        side,
                        kind,
                        root,
                        destination,
                        sources: request.sources,
                        confirm,
                    });
                }
                request = request.to(destination);
                confirm
            }
            JobKind::Trash => self.settings.confirm.trash,
            _ => true,
        };
        self.plan_job(side, request, None, Then::Report, confirm)
    }

    /// Space on a result: marked or not, and the focus moves on.
    fn toggle_result_mark(&mut self) -> Vec<Effect> {
        let Some((_, Dialog::Choose { list, .. })) = self.dialogs.last_mut() else {
            return Vec::new();
        };
        let Some(selected) = list.toggle_selected() else {
            return Vec::new();
        };
        let label = list.focused().map(|r| r.label.clone()).unwrap_or_default();
        let total = list.selected_count();
        list.move_focus(Move::Down);
        let text = if selected {
            format!("Selected {label}. {total} selected.")
        } else {
            format!("Not selected {label}. {total} selected.")
        };
        vec![Effect::Redraw(Redraw::All), self.say(Message::info(text))]
    }

    fn mark_all_results(&mut self, id: &CommandId) -> Vec<Effect> {
        let Some((_, Dialog::Choose { list, .. })) = self.dialogs.last_mut() else {
            return Vec::new();
        };
        if *id == ids::SELECT_ALL {
            list.select_all();
        } else if *id == ids::SELECT_NONE {
            list.select_none();
        } else {
            list.invert_selection();
        }
        let total = list.selected_count() as u64;
        let text = if total == 0 {
            "Nothing selected".to_owned()
        } else {
            format!("{} selected", count(total, "item", "items"))
        };
        vec![Effect::Redraw(Redraw::All), self.say(Message::info(text))]
    }

    /// The filter key on the results: refine them with the filter
    /// language, no new walk.
    fn refine_prompt(&mut self) -> Vec<Effect> {
        let text = self
            .searching
            .current
            .as_ref()
            .and_then(|s| s.refine.as_ref())
            .map(|f| f.text().to_owned())
            .unwrap_or_default();
        let field = EntryField::new("Refine results", CompletionSource::Filter)
            .with_text(text)
            .with_history(state::keys::FILTER);
        self.open_dialog(Dialog::edit(field), Purpose::Refine)
    }

    /// Enter in the refine field: the results narrow, "Refined: 2 of 4
    /// shown", or come back whole when it is empty.
    pub(super) fn refine_entered(&mut self, text: &str) -> Vec<Effect> {
        let filter = match self.read_filter(text) {
            Ok(filter) => filter,
            Err(error) => return vec![self.say(Message::error(error.line()))],
        };
        if filter.as_ref().is_some_and(Filter::reads_content) {
            let line = "Refining by contents is not built yet. Search again with Contains text.";
            return vec![self.say(Message::error(line))];
        }
        let mut effects = self.close_top();
        effects.extend(self.refine_with(filter));
        effects
    }

    /// The results through this filter, or whole again, and the count: in
    /// a panel with the row now focused after it, "Refined: 2 of 4 shown.
    /// a.txt, in work, 1 of 2".
    fn refine_with(&mut self, filter: Option<Filter>) -> Vec<Effect> {
        let Some(search) = self.searching.current.as_mut() else {
            return Vec::new();
        };
        search.refine = filter;
        let refined = search.refine.is_some();
        let hits = search.hits.len();
        // The rows the owner removed are not among those that could show.
        let left = search
            .hits
            .iter()
            .filter(|hit| !search.removed.contains(&hit.id()))
            .count();
        let shown = self.results_rebuilt(None);
        self.results_focus_moved();
        let line = if self.results_panel_over().is_some() {
            let line = if refined {
                format!(
                    "Refined: {} of {} shown.",
                    grouped(shown as u64),
                    grouped(left as u64)
                )
            } else {
                format!("Refine off. {} shown.", grouped(shown as u64))
            };
            self.then_focused_row(&line)
        } else if refined {
            format!("Refined: {shown} of {hits} shown")
        } else {
            format!("Refine off, {hits} shown")
        };
        vec![Effect::Redraw(Redraw::All), self.say(Message::info(line))]
    }

    /// The focus moved in the results: its file is checked after a short
    /// rest, and an action that waited for its check is let go.
    pub(super) fn results_focus_moved(&mut self) {
        if self.results_row().is_some() {
            self.searching.stale_at = Some(self.now());
        }
        self.drop_moved_waiting();
        self.forget_moved_heard();
    }

    /// Lets the waiting action go when the results no longer stand as
    /// they did: something moved, so it is not what was asked for.
    fn drop_moved_waiting(&mut self) {
        if let Some(waiting) = self.searching.waiting.clone()
            && !self.still_stands(&waiting)
        {
            self.drop_waiting();
            self.note_lost(&waiting);
        }
    }

    /// The milliseconds until the focused result's check, when one waits.
    pub(super) fn stale_wants_tick(&self) -> Option<u64> {
        let at = self.searching.stale_at?;
        Some(STALE_PAUSE_MS.saturating_sub(millis_between(at, self.now())))
    }

    /// The rest is over: the focused result's file is checked.
    pub(super) fn stale_tick(&mut self) {
        let Some(at) = self.searching.stale_at else {
            return;
        };
        if millis_between(at, self.now()) < STALE_PAUSE_MS {
            return;
        }
        self.searching.stale_at = None;
        // While an action waits, its own check says what there is to say.
        if self.searching.waiting.is_some() {
            return;
        }
        let Some(row) = self.results_row() else {
            return;
        };
        let Some(hit) = self.hit_of(&row) else {
            return;
        };
        let Some(search) = self.searching.current.as_ref() else {
            return;
        };
        if search.stale.contains_key(&row) {
            return;
        }
        let id = search.id;
        self.request(Request::CheckStale {
            search: id,
            row,
            hit: Box::new(hit),
        });
    }

    /// Keeps what a check found about one row, saying and drawing nothing:
    /// the answer kept before, or `None` when this one is not kept or is
    /// no news.
    pub(super) fn keep_checked(
        &mut self,
        id: u64,
        row: String,
        freshness: Freshness,
    ) -> Option<Option<Freshness>> {
        // An action waits: its own check answers for its files, and the
        // focused row is checked again after it, so nothing is said twice.
        let waiting = self.searching.waiting.as_ref();
        if waiting.is_some_and(|w| w.search == id) {
            return None;
        }
        let search = self.searching.current.as_mut().filter(|s| s.id == id)?;
        let before = search.stale.insert(row, freshness);
        (before != Some(freshness)).then_some(before)
    }

    /// A result's file was checked: one that changed or is gone says so
    /// when the cursor is on it, and its row has the word at once (alpha
    /// 7, lane RP6). That row alone is drawn again; the marks and the
    /// focus stay.
    pub(super) fn stale_checked(
        &mut self,
        id: u64,
        row: String,
        freshness: Freshness,
    ) -> Vec<Effect> {
        let Some(before) = self.keep_checked(id, row.clone(), freshness) else {
            return Vec::new();
        };
        let Some(hit) = self.hit_of(&row) else {
            return Vec::new();
        };
        let mut effects = Vec::new();
        if state_word(before) != state_word(Some(freshness)) {
            let current = self.searching.current.as_ref();
            let new_row = current.map(|search| Self::result_row(search, &hit));
            if let (Some(new_row), Some(mut sink)) = (new_row, self.results_sink()) {
                sink.replace_row(new_row);
                effects.push(Effect::Redraw(Redraw::All));
            }
        }
        let focused = self.results_row().as_deref() == Some(row.as_str());
        if focused && let Some(words) = freshness.words(&hit.entry.name) {
            effects.push(self.say(Message::info(words)));
        }
        effects
    }

    /// Takes every open dialog off the stack while the viewer shows a file
    /// one of them named (a search result, a compared file).
    pub(super) fn park_results(&mut self) {
        while let (Some((id, dialog)), Some(open)) = (self.dialogs.pop(), self.opens.pop()) {
            self.searching.parked.push(Parked { id, dialog, open });
        }
        self.searching.parked.reverse();
    }

    /// Whether dialogs wait aside while the viewer shows one of their
    /// files.
    pub(super) fn results_parked(&self) -> bool {
        !self.searching.parked.is_empty()
    }

    /// Whether a viewer opening now came from the results, which then go
    /// aside until it closes.
    pub(super) fn take_park_on_open(&mut self) -> bool {
        std::mem::take(&mut self.searching.park_on_open)
    }

    /// The panel whose results list the viewer opening now came from.
    pub(super) fn take_over_list(&mut self) -> Option<Side> {
        self.searching.over_list.take()
    }

    /// No viewer that opens from now on came from the results: the read of
    /// the one that did failed, or another file is read instead.
    pub(super) fn forget_viewed_from(&mut self) {
        self.searching.park_on_open = false;
        self.searching.over_list = None;
        self.searching.view_line = None;
    }

    /// The line a result opening in the viewer goes to.
    pub(super) fn take_view_line(&mut self) -> Option<u64> {
        self.searching.view_line.take()
    }

    /// Puts the dialogs back after the viewer closed, each focus as it
    /// was: "Back in the results, notes.txt, ...".
    pub(super) fn unpark_results(&mut self) -> Vec<Effect> {
        if self.searching.parked.is_empty() {
            return Vec::new();
        }
        let mut effects = Vec::new();
        let opened = self.now();
        for Parked { id, dialog, open } in std::mem::take(&mut self.searching.parked) {
            self.dialogs.push((id, dialog));
            self.opens.push(Open { opened, ..open });
            effects.push(Effect::OpenDialog(id));
        }
        let line = self
            .dialogs
            .last()
            .map(|(_, d)| d.focus_line())
            .unwrap_or_default();
        let back = if self.results_on_top() {
            format!("Back in the results, {line}")
        } else {
            format!("Back in {line}")
        };
        effects.push(Effect::Redraw(Redraw::All));
        effects.push(self.say(Message::info(back)));
        effects
    }

    /// Escape on the results lister, after it closed.
    pub(super) fn results_closed(&mut self) -> Vec<Effect> {
        let key = self.key(&ids::SEARCH_RESULTS);
        let again = if key.is_empty() {
            "Search results opens them again".to_owned()
        } else {
            format!("{key} opens them again")
        };
        vec![self.say(Message::info(format!("Results closed. {again}.")))]
    }

    /// Say Status in the results lister: how the search stands, then the
    /// focused row.
    pub(super) fn results_status(&self) -> Option<String> {
        if !self.results_on_top() {
            return None;
        }
        let search = self.searching.current.as_ref()?;
        if let Some(words) = search.unlisted_words() {
            return Some(format!("{words}."));
        }
        let state = if search.paused {
            format!("Paused at {} found", grouped(search.found))
        } else if search.running {
            format!("Searching, {} found so far", grouped(search.found))
        } else {
            match &search.summary {
                Some(summary) => summary.status_line().trim_end_matches('.').to_owned(),
                None => format!("{} found", grouped(search.found)),
            }
        };
        let focus = match self.dialogs.last() {
            Some((_, dialog)) => dialog.focus_line(),
            None => String::new(),
        };
        Some(format!("{state}. {focus}"))
    }
}

/// What a list in the results lister is (alpha 5, the pre-wiring step,
/// lane P5): the results of a search, and the lists that are not folders
/// (question 130). It decides the words of the list's rows and what the
/// trash key does in it; the title and the start line are the opener's.
/// One list at a time: opening one replaces the last.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ListKind {
    /// A search's results: Find files, a saved search, the largest items.
    Search,
    /// A label's items, from the Labels list: the trash key takes the
    /// label off.
    Labels,
    /// The newest files of a day.
    Newest,
    /// The flat view of a folder (lane LA).
    Flat,
    /// A collection, by its name: the trash key takes the item out of the
    /// collection and touches no file (lane LA).
    Collection(String),
    /// The recent files (lane LA).
    Recent,
    /// A folder compare's files (lane SA).
    Compared,
    /// One duplicate group's members (lane DA).
    DuplicateGroup,
}

impl ListKind {
    /// What the list is, in words, for a sentence: "search results", "the
    /// collection Trip photos".
    #[allow(
        dead_code,
        reason = "the pre-wiring step's (P5) words; no lane says them yet"
    )]
    pub(crate) fn words(&self) -> String {
        match self {
            ListKind::Search => "search results".to_owned(),
            ListKind::Labels => "a label's items".to_owned(),
            ListKind::Newest => "newest files".to_owned(),
            ListKind::Flat => "the flat view".to_owned(),
            ListKind::Collection(name) => format!("the collection {name}"),
            ListKind::Recent => "recent files".to_owned(),
            ListKind::Compared => "the compared files".to_owned(),
            ListKind::DuplicateGroup => "a duplicate group".to_owned(),
        }
    }

    /// Whether the trash key takes the focused item out of the list's
    /// store instead of sending the file to the trash.
    pub(crate) fn trash_removes_item(&self) -> bool {
        matches!(self, ListKind::Labels | ListKind::Collection(_))
    }
}

/// A list to open in the results lister ([`App::open_list`]).
#[derive(Clone, Debug)]
pub(crate) struct ListOpen {
    /// What it is.
    pub kind: ListKind,
    /// The panel that asked; the list belongs to its shown tab.
    pub side: Side,
    /// The list's name, said when it opens: "Trip photos, collection".
    pub title: String,
    /// The folder the rows' "in b/deep" words start from, when there is
    /// one (the flat view's root).
    pub root: Option<Place>,
    /// The rows' files, in the list's order.
    pub hits: Vec<SearchHit>,
    /// Places in the list that are gone: their rows say "missing".
    pub gone: Vec<Place>,
    /// Words after a row's name, by place: "oldest", "Different".
    pub notes: Vec<(Place, String)>,
    /// The line said as it opens, its count first: "Trip photos,
    /// collection, 3 items".
    pub start: String,
    /// Whether more rows come later ([`App::search_found`] with the
    /// returned number); else the list is complete as given.
    pub streaming: bool,
}

/// Said once a session when another list replaces a search's results: 28
/// cells.
pub(crate) const REPLACES_RESULTS: &str = "Replaces the search results.";

impl App {
    /// Opens a list in the results lister, in place of the last search's
    /// results or list (one list at a time, question 130): its rows, its
    /// title, its start line; "Replaces the search results." is said once
    /// a session when a search's results were there. Returns the effects
    /// and the list's number, which [`App::search_found`] and
    /// [`App::finish_results`] take for a list that streams. Every key of
    /// the lister works on it: Enter, the view and edit keys, Copy, Move,
    /// the trash key (a collection's item leaves the collection; a label's
    /// item loses the label), Show in its folder, Remove from results and
    /// the refining filter.
    pub(crate) fn open_list(&mut self, open: ListOpen) -> (Vec<Effect>, u64) {
        let replaces = !self.searching.replaced_said
            && open.kind != ListKind::Search
            && self
                .searching
                .current
                .as_ref()
                .is_some_and(|s| s.kind == ListKind::Search && !s.hits.is_empty());
        // A list that is complete starts no walk of its own to take the
        // place of this one. A walk with no rows yet is of no more use, and
        // a held one, a search's too, would wait for ever (lane RP6).
        let current = self.searching.current.as_ref();
        if current.is_some_and(|s| s.running && (s.at_once || s.paused)) {
            self.request(Request::StopSearch);
        }
        self.searching.next += 1;
        let id = self.searching.next;
        let mut stale = HashMap::new();
        let mut hits = open.hits;
        for place in &open.gone {
            let name = place.name().unwrap_or_default().to_owned();
            let entry = Entry::new(name, diroxide_core::EntryKind::File);
            let hit = SearchHit::new(place.clone(), entry);
            stale.insert(hit.id(), Freshness::Gone);
            hits.push(hit);
        }
        // A row's id is its place for a hit without a line.
        let notes = open
            .notes
            .into_iter()
            .map(|(place, note)| (place.to_string(), note))
            .collect();
        let found = hits.len() as u64;
        self.close_results_lists();
        self.searching.current = Some(Box::new(Search {
            id,
            root: open.root,
            title: open.title,
            hits: Hits::new(hits),
            running: open.streaming,
            paused: false,
            found,
            summary: None,
            said_at: Some(self.now()),
            refine: None,
            stale,
            removed: HashSet::new(),
            label: None,
            day: None,
            kind: open.kind,
            owner: Some((open.side, self.panel(open.side).tab_id())),
            notes,
            in_panel: false,
            left: false,
            at_once: false,
            stopped: false,
        }));
        self.searching.parked.clear();
        if !open.streaming {
            self.searching.stale_at = Some(self.now());
        }
        let list = self.results_model();
        let mut effects = self.open_dialog_saying(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::SEARCH_RESULTS),
            },
            Purpose::Results,
            Message::info(open.start),
        );
        if replaces {
            self.searching.replaced_said = true;
            effects.push(self.say(Message::info(REPLACES_RESULTS)));
        }
        (effects, id)
    }

    /// What the list on the screen is, when one is.
    pub(crate) fn list_kind(&self) -> Option<&ListKind> {
        self.searching.current.as_ref().map(|s| &s.kind)
    }

    /// The panel and tab the list belongs to.
    pub(crate) fn list_owner(&self) -> Option<(Side, u64)> {
        self.searching.current.as_ref()?.owner
    }

    /// Asks for a list of places to open in the results lister as soon
    /// as [`App::start`] runs, after the panels: `diro -`'s way in, since
    /// each frontend starts the app itself. `title` names the list,
    /// `start` is said as it opens, its count first ("3 paths from
    /// standard input"), as [`App::open_place_list`] takes them.
    pub fn open_place_list_at_start(&mut self, title: &str, start: &str, places: Vec<Place>) {
        self.searching.at_start = Some((title.to_owned(), start.to_owned(), places));
    }

    /// The list asked for at start, opened now (lane AS).
    pub(super) fn start_place_list(&mut self) -> Vec<Effect> {
        match self.searching.at_start.take() {
            Some((title, start, places)) => self.open_place_list(&title, &start, places),
            None => Vec::new(),
        }
    }

    /// The places of the list on the screen (alpha 5, lane AS): its marked
    /// rows, or every row it shows, each place once, in the list's order;
    /// empty when the results lister is not on top. Save as collection
    /// keeps these.
    pub(crate) fn list_places(&self) -> Vec<Place> {
        if !self.results_on_top() {
            return Vec::new();
        }
        let Some((_, Dialog::Choose { list, .. })) = self.dialogs.last() else {
            return Vec::new();
        };
        let marked: Vec<String> = list.selected_ids().into_iter().map(str::to_owned).collect();
        let ids: Vec<String> = if marked.is_empty() {
            list.rows().iter().map(|r| r.id.clone()).collect()
        } else {
            marked
        };
        let Some(search) = self.searching.current.as_ref() else {
            return Vec::new();
        };
        places_once(ids.iter().filter_map(|id| search.hits.get(id)))
    }

    /// A command chosen in the palette or a menu over the results lister.
    /// The dialogs above the lister close and the lister stays: a command
    /// for the results runs on them through [`App::results_action`], and
    /// any other is refused in words, so nothing acts on the panel the
    /// results cover (alpha 7, lane RP0). `None` when no lister is open
    /// under the dialog, or for a command that touches neither.
    pub(super) fn list_command_over(&mut self, id: &CommandId) -> Option<Vec<Effect>> {
        let index = self
            .opens
            .iter()
            .rposition(|o| matches!(o.purpose, Purpose::Results))?;
        if BESIDE_RESULTS.contains(id) {
            return None;
        }
        let mut effects = Vec::new();
        while self.opens.len() > index + 1 && !self.dialogs.is_empty() {
            effects.extend(self.close_top());
        }
        if self.is_for_results(id) {
            effects.extend(self.results_action(id));
        } else {
            self.forget_heard();
            effects.push(self.say(Message::warning(NOT_OVER_RESULTS)));
        }
        Some(effects)
    }

    /// Whether a command works over the list on the screen. The flat
    /// view's switch and Clear recent files belong to their own lists.
    fn is_for_results(&self, id: &CommandId) -> bool {
        match id {
            id if *id == ids::FLAT_VIEW => self.list_kind() == Some(&ListKind::Flat),
            id if *id == ids::RECENT_CLEAR => self.list_kind() == Some(&ListKind::Recent),
            id => LIST_COMMANDS.contains(id) || RESULTS_COMMANDS.contains(id),
        }
    }

    /// The collection whose items the list shows, when it is one.
    fn list_collection(&self) -> Option<String> {
        match &self.searching.current.as_ref()?.kind {
            ListKind::Collection(name) => Some(name.clone()),
            _ => None,
        }
    }

    /// The trash command in a collection's list: the marked items, or the
    /// focused one, leave the collection through lane LA's
    /// [`App::collection_remove_items`], and their rows leave the list
    /// once that says so. No file is touched.
    fn uncollect_result(&mut self) -> Vec<Effect> {
        let Some(name) = self.list_collection() else {
            return Vec::new();
        };
        let places = places_once(&self.rows_to_take_out());
        if places.is_empty() {
            return Vec::new();
        }
        self.collection_remove_items(&name, places)
    }

    /// Takes rows out of the list on the screen by their places, as Remove
    /// from results does, for a list whose store dropped them.
    pub(crate) fn list_remove_places(&mut self, places: &[Place]) -> Vec<Effect> {
        let Some(search) = self.searching.current.as_mut() else {
            return Vec::new();
        };
        let places: HashSet<&Place> = places.iter().collect();
        for hit in search.hits.iter() {
            if places.contains(&hit.place) {
                search.removed.insert(hit.id());
            }
        }
        let rows = match self.searching.current.as_ref() {
            Some(search) => self.result_rows(search),
            None => Vec::new(),
        };
        if let Some(list) = self.results_list_mut() {
            list.set_rows(rows);
        }
        vec![Effect::Redraw(Redraw::All)]
    }
}
