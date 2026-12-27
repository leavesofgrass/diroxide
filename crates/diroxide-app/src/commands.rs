//! The command catalog: every built-in command's id, name, help, layer and
//! default keys in both columns (terminal and gui), in one table, so
//! menus, the palette, banks, F1 help and `docs/keyboard.md` all read the
//! same names and keys (ADR-0005).
//!
//! The defaults are plan section 5.7's: the CUA editing keys, Explorer's
//! and the Finder's file keys, and the Norton function-key row, with the
//! keys the owner added on Sunday, October 11, 2026 (answer 29), the sort
//! keys (answer 33), Say Status on Ctrl+D and details on Alt+Enter
//! (question 63). There are no sequences and no leader keys. Insert is
//! never bound: it is the NVDA and JAWS modifier key. A command with no
//! terminal key is marked palette-only and is reached by the palette and
//! its menu.
//!
//! Also here: the command text form shared by the banks and `diro run`
//! (an id, then `name=value` arguments), and the sort commands with the
//! Sort list.

use std::fmt;

use diroxide_core::{Command, CommandId, ListModel, ListRow, SortKey, SortSpec};

use diroxide_core::Layer;

/// The built-in menus, in menu bar order. `menus.toml` may add more; these
/// are the ones a `menu.*` command opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Menu {
    /// File.
    File,
    /// Edit.
    Edit,
    /// View.
    View,
    /// Go.
    Go,
    /// Select.
    Select,
    /// Tools.
    Tools,
    /// Plugins.
    Plugins,
    /// Help.
    Help,
}

impl Menu {
    /// Every menu, in order.
    pub const ALL: [Menu; 8] = [
        Menu::File,
        Menu::Edit,
        Menu::View,
        Menu::Go,
        Menu::Select,
        Menu::Tools,
        Menu::Plugins,
        Menu::Help,
    ];

    /// The menu's title.
    pub const fn title(self) -> &'static str {
        match self {
            Menu::File => "File",
            Menu::Edit => "Edit",
            Menu::View => "View",
            Menu::Go => "Go",
            Menu::Select => "Select",
            Menu::Tools => "Tools",
            Menu::Plugins => "Plugins",
            Menu::Help => "Help",
        }
    }

    /// The menu's id in `menus.toml`.
    pub const fn id(self) -> &'static str {
        match self {
            Menu::File => "file",
            Menu::Edit => "edit",
            Menu::View => "view",
            Menu::Go => "go",
            Menu::Select => "select",
            Menu::Tools => "tools",
            Menu::Plugins => "plugins",
            Menu::Help => "help",
        }
    }

    /// The command that opens the menu.
    pub const fn command(self) -> CommandId {
        match self {
            Menu::File => ids::MENU_FILE,
            Menu::Edit => ids::MENU_EDIT,
            Menu::View => ids::MENU_VIEW,
            Menu::Go => ids::MENU_GO,
            Menu::Select => ids::MENU_SELECT,
            Menu::Tools => ids::MENU_TOOLS,
            Menu::Plugins => ids::MENU_PLUGINS,
            Menu::Help => ids::MENU_HELP,
        }
    }
}

impl fmt::Display for Menu {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.title())
    }
}

/// One built-in command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandInfo {
    /// The id.
    pub id: CommandId,
    /// The name in menus and the palette, meaning first.
    pub name: &'static str,
    /// One sentence for F1 help.
    pub help: &'static str,
    /// The layer its keys belong to.
    pub layer: Layer,
    /// Default keys in the terminal column, as written in `keymap.toml`.
    pub terminal: &'static [&'static str],
    /// Default keys in the GUI column, as written in `keymap.toml`; on
    /// macOS Control becomes Command (see the keymap).
    pub gui: &'static [&'static str],
    /// No terminal key by design: the palette and the command's menu reach
    /// it.
    pub palette_only: bool,
}

/// Well-known command ids.
pub mod ids {
    use diroxide_core::CommandId;

    macro_rules! ids {
        ($($(#[$doc:meta])* $name:ident = $id:literal;)+) => {
            $($(#[$doc])* pub const $name: CommandId = CommandId::from_static($id);)+
        };
    }

    ids! {
        /// Leave diroxide.
        QUIT = "app.quit";
        /// Leave diroxide; the shell that started it moves to the active
        /// folder.
        QUIT_TO_FOLDER = "app.quit-to-folder";
        /// Leave diroxide; the shell that started it stays in its own
        /// folder, even with `--cwd-file`.
        QUIT_KEEP_FOLDER = "app.quit-keep-folder";
        /// Say help for where the focus is.
        HELP = "app.help";
        /// Say where the focus is, and any job's progress.
        SAY_STATUS = "app.say-status";
        /// Say the other panel's place and focused row.
        SAY_OTHER = "app.say-other";
        /// Say the key bar.
        SAY_KEY_BAR = "app.say-key-bar";
        /// Show the next bank on the key bar.
        SWITCH_BANK = "app.switch-bank";
        /// Open the command palette.
        PALETTE = "app.palette";
        /// Open the menus.
        MENU = "app.menu";
        /// Open the settings.
        SETTINGS = "app.settings";
        /// Say what a key sends and what it would run.
        KEY_TEST = "app.key-test";
        /// Close the menu or dialog, or stop the job in front.
        CANCEL = "app.cancel";
        /// Cycle the layouts.
        LAYOUT = "app.layout";
        /// The next theme.
        NEXT_THEME = "app.next-theme";
        /// List the config files' problems.
        PROBLEMS = "app.problems";
        /// Undo the last job.
        UNDO = "edit.undo";
        /// List the jobs that ran.
        JOB_HISTORY = "jobs.history";
        /// The Jobs list: running, waiting and finished jobs, each with
        /// its actions (lane A2).
        JOBS_LIST = "jobs.list";
        /// Pause the queue: nothing new starts.
        JOBS_PAUSE_QUEUE = "jobs.pause-queue";
        /// Let the queue start jobs again.
        JOBS_RESUME_QUEUE = "jobs.resume-queue";
        /// Pause the queue and every running job.
        JOBS_PAUSE_ALL = "jobs.pause-all";
        /// Let the queue and every paused job go on.
        JOBS_RESUME_ALL = "jobs.resume-all";
        /// Set the speed limit of every remote job.
        JOBS_SPEED_LIMIT = "jobs.speed-limit";
        /// Run the failed items of the last job again.
        JOBS_RETRY_FAILED = "jobs.retry-failed";
        /// Open the File menu.
        MENU_FILE = "menu.file";
        /// Open the Edit menu.
        MENU_EDIT = "menu.edit";
        /// Open the View menu.
        MENU_VIEW = "menu.view";
        /// Open the Go menu.
        MENU_GO = "menu.go";
        /// Open the Select menu.
        MENU_SELECT = "menu.select";
        /// Open the Tools menu.
        MENU_TOOLS = "menu.tools";
        /// Open the Plugins menu.
        MENU_PLUGINS = "menu.plugins";
        /// Open the Help menu.
        MENU_HELP = "menu.help";
        /// Make the other panel active.
        SWITCH_PANEL = "panel.switch";
        /// Swap the panels' places.
        SWAP_PANELS = "panel.swap";
        /// Show the focused folder in the other panel.
        SHOW_IN_OTHER = "panel.show-in-other";
        /// Show this folder in the other panel.
        THIS_IN_OTHER = "panel.this-in-other";
        /// Open the focused entry.
        ENTER = "panel.enter";
        /// Enter the focused folder or archive.
        INTO = "panel.into";
        /// Open the focused file as an archive, by its bytes.
        OPEN_AS_ARCHIVE = "archive.open-as";
        /// Make a link to each selected entry in the other panel.
        MAKE_LINK = "file.link";
        /// Point the focused link elsewhere.
        RELINK = "file.relink";
        /// Change the selection's permissions or attributes.
        PERMISSIONS = "file.permissions";
        /// Copy the focused entry's full path to the system clipboard.
        COPY_PATH = "file.copy-path";
        /// Copy the focused entry's name to the system clipboard.
        COPY_NAME = "file.copy-name";
        /// Split the focused file into numbered parts.
        SPLIT = "file.split";
        /// Join numbered parts back into one file.
        JOIN = "file.join";
        /// Pack the selection into a new archive.
        PACK = "archive.pack";
        /// Unpack the focused archive.
        UNPACK = "archive.unpack";
        /// Test the focused archive.
        TEST_ARCHIVE = "archive.test";
        /// Go up one folder.
        UP = "panel.up";
        /// List the place again.
        RELOAD = "panel.reload";
        /// Back in the folder history.
        BACK = "go.back";
        /// Forward in the folder history.
        FORWARD = "go.forward";
        /// The home folder.
        HOME = "go.home";
        /// Type a path to go to.
        GO_PATH = "go.path";
        /// The go-to-place list.
        PLACES = "go.places";
        /// The folder history list.
        HISTORY = "go.history";
        /// Focus up one row.
        LIST_UP = "list.up";
        /// Focus down one row.
        LIST_DOWN = "list.down";
        /// Focus up one page.
        LIST_PAGE_UP = "list.page-up";
        /// Focus down one page.
        LIST_PAGE_DOWN = "list.page-down";
        /// Focus the first row.
        LIST_HOME = "list.home";
        /// Focus the last row.
        LIST_END = "list.end";
        /// Select or unselect the focused row and move down.
        SELECT_TOGGLE = "select.toggle";
        /// Select every row.
        SELECT_ALL = "select.all";
        /// Clear the selection.
        SELECT_NONE = "select.none";
        /// Invert the selection.
        SELECT_INVERT = "select.invert";
        /// Select by a pattern.
        SELECT_PATTERN = "select.pattern";
        /// Unselect by a pattern.
        UNSELECT_PATTERN = "select.unpattern";
        /// The next selected row.
        SELECT_NEXT = "select.next";
        /// The previous selected row.
        SELECT_PREVIOUS = "select.previous";
        /// Bring back the selection the last wholesale change replaced.
        SELECT_RESTORE = "select.restore";
        /// View the focused file.
        VIEW = "file.view";
        /// Edit the focused file.
        EDIT = "file.edit";
        /// Copy to the other panel.
        COPY = "file.copy";
        /// Move to the other panel.
        MOVE = "file.move";
        /// Copy to a place chosen from a list.
        COPY_TO = "file.copy-to";
        /// Move to a place chosen from a list.
        MOVE_TO = "file.move-to";
        /// Make a folder.
        MAKE_FOLDER = "folder.make";
        /// Move to the trash.
        TRASH = "file.trash";
        /// Delete for good, after listing every path.
        DELETE_PERMANENTLY = "file.delete-permanently";
        /// Rename the focused entry.
        RENAME = "file.rename";
        /// Duplicate in this folder.
        DUPLICATE = "file.duplicate";
        /// The details of the focused entry.
        DETAILS = "file.details";
        /// The context menu of the focused entry.
        CONTEXT_MENU = "file.context-menu";
        /// Run a command line in this folder.
        RUN_COMMAND = "file.run-command";
        /// The shell in this folder.
        SHELL_HERE = "file.shell-here";
        /// Copy to the file clipboard.
        CLIPBOARD_COPY = "clipboard.copy";
        /// Cut to the file clipboard.
        CLIPBOARD_CUT = "clipboard.cut";
        /// Paste from the file clipboard.
        CLIPBOARD_PASTE = "clipboard.paste";
        /// Show or hide hidden entries.
        TOGGLE_HIDDEN = "view.hidden";
        /// Filter the names shown.
        FILTER = "view.filter";
        /// Clear the filter.
        FILTER_CLEAR = "view.filter-clear";
        /// Sort by name.
        SORT_NAME = "view.sort-name";
        /// Sort by extension.
        SORT_EXTENSION = "view.sort-extension";
        /// Sort by modified time.
        SORT_MODIFIED = "view.sort-modified";
        /// Sort by size.
        SORT_SIZE = "view.sort-size";
        /// The folder's own order.
        SORT_UNSORTED = "view.sort-unsorted";
        /// Sort by created time.
        SORT_CREATED = "view.sort-created";
        /// Sort by accessed time.
        SORT_ACCESSED = "view.sort-accessed";
        /// Sort by kind.
        SORT_KIND = "view.sort-kind";
        /// Sort by attributes or permissions.
        SORT_ATTRIBUTES = "view.sort-attributes";
        /// Sort by owner.
        SORT_OWNER = "view.sort-owner";
        /// Sort by label.
        SORT_LABEL = "view.sort-label";
        /// The Sort list.
        SORT_LIST = "view.sort-list";
        /// Read every column's cells in this folder, the on-demand ones
        /// too (alpha 4, lane MA).
        FILL_COLUMNS = "view.fill-columns";
        /// Add a label to the marked items, or the focused one.
        LABEL_SET = "label.set";
        /// Add a label, or take it off when every item has it.
        LABEL_TOGGLE = "label.toggle";
        /// Take every label off the marked items, or the focused one.
        LABEL_CLEAR = "label.clear";
        /// The Labels list.
        LABELS = "label.list";
        /// Set the owner's note on the marked items, or the focused one
        /// (alpha 4); an empty note removes it.
        LABEL_NOTE = "label.note";
        /// Set a named field, `name: value`, on the marked items, or the
        /// focused one (alpha 4); an empty value removes it.
        LABEL_FIELD = "label.field";
        /// Toggle the first label of the Labels list.
        LABEL_FAVORITE_1 = "label.favorite-1";
        /// Toggle the second label of the Labels list.
        LABEL_FAVORITE_2 = "label.favorite-2";
        /// Toggle the third label of the Labels list.
        LABEL_FAVORITE_3 = "label.favorite-3";
        /// Toggle the fourth label of the Labels list.
        LABEL_FAVORITE_4 = "label.favorite-4";
        /// Toggle the fifth label of the Labels list.
        LABEL_FAVORITE_5 = "label.favorite-5";
        /// Toggle the sixth label of the Labels list.
        LABEL_FAVORITE_6 = "label.favorite-6";
        /// Toggle the seventh label of the Labels list.
        LABEL_FAVORITE_7 = "label.favorite-7";
        /// The Bookmarks list; with an `alias`, jump to that bookmark.
        BOOKMARKS = "go.bookmarks";
        /// Bookmark the active panel's folder.
        BOOKMARK_ADD = "bookmark.add";
        /// Bookmark the focused item, opening its folder on it.
        BOOKMARK_ITEM = "bookmark.add-item";
        /// The History list: the folders visited in every session.
        HISTORY_LIST = "go.history-list";
        /// Take this folder out of the history.
        FORGET_PLACE = "go.forget-place";
        /// Save this folder's own view.
        SAVE_VIEW = "view.save-view";
        /// Stop applying this folder's own view.
        FORGET_VIEW = "view.forget-view";
        /// Closes the viewer and goes back to the file's row
        CLOSE_VIEWER = "viewer.close";
        /// Moves to the token before, or the byte before in hex mode, and says it
        VIEWER_LEFT = "viewer.left";
        /// Moves to the next token, or the next byte in hex mode, and says it
        VIEWER_RIGHT = "viewer.right";
        /// Wraps long lines at the screen's width, or stops wrapping
        VIEWER_WRAP = "viewer.wrap";
        /// Shows or hides the number of each line
        VIEWER_LINE_NUMBERS = "viewer.line-numbers";
        /// Asks for a line, an offset or a percent, and goes there
        VIEWER_JUMP = "viewer.jump";
        /// Asks for text, quoted text or hex bytes, and finds it after the cursor
        VIEWER_SEARCH = "viewer.search";
        /// Asks for text and finds it before the cursor
        VIEWER_SEARCH_BACK = "viewer.search-back";
        /// Goes to the next match of the last search
        VIEWER_NEXT_MATCH = "viewer.next-match";
        /// Goes to the match before, of the last search
        VIEWER_PREVIOUS_MATCH = "viewer.previous-match";
        /// Switches between the text and rows of bytes
        VIEWER_HEX = "viewer.hex";
        /// Says the byte at the cursor in hex and as a character
        VIEWER_BYTE = "viewer.byte";
        /// Reads further into a file larger than the viewer keeps
        VIEWER_READ_MORE = "viewer.read-more";
        /// Reads the file again from its place
        VIEWER_RELOAD = "viewer.reload";
        /// Goes to the end and stays there as the file grows, or stops
        VIEWER_FOLLOW = "viewer.follow";
        /// Shows the next file of the folder in the viewer
        VIEWER_NEXT_FILE = "viewer.next-file";
        /// Shows the file before in the viewer
        VIEWER_PREVIOUS_FILE = "viewer.previous-file";
        /// Closes the viewer with the file's row focused in its folder
        VIEWER_SHOW_IN_FOLDER = "viewer.show-in-folder";
        /// Puts the viewed file's full path on the system clipboard
        VIEWER_COPY_PATH = "viewer.copy-path";
        /// Puts the viewed file's name on the system clipboard
        VIEWER_COPY_NAME = "viewer.copy-name";
        /// Says what the token at the cursor is, such as a keyword or a function name
        VIEWER_TOKEN_KIND = "viewer.token-kind";
        /// Says the kinds of token on the cursor's line, in order
        VIEWER_LINE_KINDS = "viewer.line-kinds";
        /// Lists the file's symbols, to go to one
        VIEWER_OUTLINE = "viewer.outline";
        /// Goes to the next function, type or heading
        VIEWER_NEXT_SYMBOL = "viewer.next-symbol";
        /// Goes to the function, type or heading before
        VIEWER_PREVIOUS_SYMBOL = "viewer.previous-symbol";
        /// Goes to the bracket that matches the one at the cursor
        VIEWER_BRACKET = "viewer.bracket";
        /// Goes to the next line of code after a comment
        VIEWER_SKIP_COMMENT = "viewer.skip-comment";
        /// Says the indent level of the cursor's line
        VIEWER_INDENT = "viewer.indent";
        /// Goes to the next line at the same indent, within the block
        VIEWER_INDENT_NEXT = "viewer.indent-next";
        /// Goes to the line before at the same indent, within the block
        VIEWER_INDENT_PREVIOUS = "viewer.indent-previous";
        /// Goes to the line before with less indent
        VIEWER_INDENT_PARENT = "viewer.indent-parent";
        /// Goes to the next line with more indent, inside this one
        VIEWER_INDENT_CHILD = "viewer.indent-child";
        /// Says the function and the blocks the cursor is in
        VIEWER_CONTEXT = "viewer.context";
        /// Turns the other panel into a live preview of the file under the cursor, or back
        QUICK_VIEW = "view.quick-view";
        /// Hands the quick view's file to textweaver for full reading with speech
        OPEN_IN_TEXTWEAVER = "preview.textweaver";
        /// Goes back to the file panel, the cursor on its row
        PREVIEW_LEAVE = "preview.leave";
        /// Goes to the next heading below, its level said
        PREVIEW_NEXT_HEADING = "preview.next-heading";
        /// Goes to the heading above, its level said
        PREVIEW_PREVIOUS_HEADING = "preview.previous-heading";
        /// Goes to the next paragraph; a table or a code block is one
        PREVIEW_NEXT_PARAGRAPH = "preview.next-paragraph";
        /// Goes to the paragraph above, or the start of this one
        PREVIEW_PREVIOUS_PARAGRAPH = "preview.previous-paragraph";
        /// Goes to the next table, its size said
        PREVIEW_NEXT_TABLE = "preview.next-table";
        /// Goes to the table above, its size said
        PREVIEW_PREVIOUS_TABLE = "preview.previous-table";
        /// In a table, the cell to the left, said with its header
        PREVIEW_CELL_LEFT = "preview.cell-left";
        /// In a table, the cell to the right, said with its header
        PREVIEW_CELL_RIGHT = "preview.cell-right";
        /// In a table, the cell above, said with its header
        PREVIEW_CELL_UP = "preview.cell-up";
        /// In a table, the cell below, said with its header
        PREVIEW_CELL_DOWN = "preview.cell-down";
        /// Lists the preview's links, to go to one
        PREVIEW_LINKS = "preview.links";
        /// Goes to the next link, said with where it goes
        PREVIEW_NEXT_LINK = "preview.next-link";
        /// Goes to the link before, said with where it goes
        PREVIEW_PREVIOUS_LINK = "preview.previous-link";
        /// Opens the web or mail address of the link on this line, asked first
        PREVIEW_OPEN_LINK = "preview.open-link";
        /// Asks for text and finds it in the preview, the count said
        PREVIEW_FIND = "preview.find";
        /// Goes to the next match of the last find in the preview
        PREVIEW_NEXT_MATCH = "preview.next-match";
        /// Goes to the match before, of the last find in the preview
        PREVIEW_PREVIOUS_MATCH = "preview.previous-match";
        /// Shows the panel's next file in the preview without leaving it
        PREVIEW_NEXT_FILE = "preview.next-file";
        /// Shows the panel's file before in the preview without leaving it
        PREVIEW_PREVIOUS_FILE = "preview.previous-file";
        /// Manage plugins: the plugins and scripts, their state, and
        /// what each may do (W4d).
        PLUGINS = "plugins.list";
        /// Yes, in a question.
        YES = "dialog.yes";
        /// No, in a question.
        NO = "dialog.no";
        /// The focused answer, in a dialog.
        ACCEPT = "dialog.accept";
        /// Change a command's key (W3k): with a `command` argument, the
        /// capture waits for that command's new key; without one, the Keys
        /// list opens.
        KEYS_CHANGE = "keys.change";
        /// The Keys list (W3k).
        KEYS_LIST = "keys.list";
        /// Reset all keys (W3k).
        KEYS_RESET_ALL = "keys.reset-all";
        /// The single-letter switch (W3k).
        KEYS_SINGLE_LETTERS = "keys.single-letters";
        /// The preset chooser (W3k).
        KEYS_PRESET = "keys.preset";
    }

    // Plugins and optional components (W4d, R22 commits 36 to 41).
    ids! {
        /// Download the example plugins, after the question with their
        /// size and license.
        PLUGINS_EXAMPLES = "plugins.get-examples";
        /// The optional components, each with its state, size and
        /// license.
        COMPONENTS_MANAGE = "components.manage";
        /// Show the first-run components list at the next start again.
        COMPONENTS_FIRST_RUN = "components.first-run";
    }

    // The places of alpha 2's third stage (lane A3, R25 commits 88 and
    // 89).
    ids! {
        /// The trash browser: what is in the system trash, with Restore,
        /// Delete for good and Empty the trash.
        TRASH_BROWSER = "go.trash";
        /// The trash as a list inside the active panel, over its folder
        /// (alpha 7, lane LP1).
        TRASH_BROWSE_HERE = "trash.browse-here";
        /// Empty the trash: every item deleted for good, listed first.
        TRASH_EMPTY = "trash.empty";
        /// The Volumes list: drives, mounts, connected storages and
        /// devices, each its state first, with their actions.
        VOLUMES = "go.volumes";
        /// The volumes as a list inside the active panel, over its folder
        /// (alpha 7, lane LP2).
        VOLUMES_BROWSE_HERE = "volumes.browse-here";
    }

    // The arrival tracker's command (W3t, plan commit 34).
    ids! {
        /// Watch the active panel's folder and say each file that settles
        /// in it; again, or Cancel, stops.
        WATCH_FOLDER = "view.watch-folder";
    }

    // The panel filter on the filter language (W3a, plan commit 35).
    ids! {
        /// Say the panel's filter read back, with its dates spelled.
        SAY_FILTER = "view.say-filter";
        /// Keep the panel's filter aside and show everything.
        FILTER_STASH = "view.filter-stash";
        /// Bring back the filter kept aside last.
        FILTER_RESTORE = "view.filter-restore";
        /// Show only the folders; again, the filter before it.
        ONLY_FOLDERS = "view.only-folders";
        /// Show only the files; again, the filter before it.
        ONLY_FILES = "view.only-files";
    }

    // Selection on the filter language (W3a, plan commit 36).
    ids! {
        /// Select every entry of a kind or file-type group.
        SELECT_BY_KIND = "select.by-kind";
        /// Select by size, through the pattern prompt.
        SELECT_BY_SIZE = "select.by-size";
        /// Select by date, through the pattern prompt.
        SELECT_BY_DATE = "select.by-date";
        /// Select the focused entry's extension.
        SELECT_SAME_EXTENSION = "select.same-extension";
        /// Start a range, then mark it.
        SELECT_RANGE = "select.range";
        /// Select a number of rows from the focus.
        SELECT_NEXT_ROWS = "select.next-rows";
    }

    // Search (W3a, plan commit 37).
    ids! {
        /// Find files: the search dialog (reserved for alpha.3).
        FIND = "search.find";
        /// The last search's results again.
        SEARCH_RESULTS = "search.results";
        /// The current results as a list in the active panel (alpha 7,
        /// lane RP3a).
        SEARCH_RESULTS_HERE = "search.results-here";
        /// Hold the running search, or let it go on.
        SEARCH_PAUSE = "search.pause";
        /// Show the focused result in its folder.
        SEARCH_SHOW_IN_FOLDER = "search.show-in-folder";
        /// Take the focused result out of the list, the file staying.
        SEARCH_REMOVE_ROW = "search.remove-row";
        /// Search the archives the last search skipped as locked, each
        /// one's password asked (alpha 7, lane SA2).
        SEARCH_LOCKED = "search.locked-archives";
    }

    // Saved searches, the Space list, sizes and newest files (W3a, plan
    // commit 38).
    ids! {
        /// Save the last search under a name.
        SEARCH_SAVE = "search.save";
        /// The saved searches; Enter runs one.
        SEARCH_SAVED = "search.saved";
        /// What takes the space in this folder, item by item.
        SPACE_LIST = "search.space";
        /// What takes the space below this folder, by kind of file.
        SPACE_BY_KIND = "search.space-by-kind";
        /// What takes the space below this folder, by age.
        SPACE_BY_AGE = "search.space-by-age";
        /// The largest files anywhere below this folder.
        LARGEST_BELOW = "search.largest";
        /// The size of the marked folders, or the focused one.
        DIR_SIZES = "dir.sizes";
        /// The size of every folder in the panel.
        SIZE_EVERY_FOLDER = "dir.size-every-folder";
        /// The files changed on the latest day below this folder.
        NEWEST_FILES = "search.newest";
        /// Newest files of the day before the one listed.
        EARLIER_DAY = "search.earlier-day";
    }

    // Compare files (W3a, plan commit 40).
    ids! {
        /// Compare two files: two marked here, or one in each panel.
        COMPARE_FILES = "compare.files";
        /// The properties that differ between two files.
        COMPARE_PROPERTIES = "compare.properties";
        /// Mark what differs between the two panels.
        SELECT_DIFFERENCES = "select.differences";
        /// The next change in a compare.
        COMPARE_NEXT = "compare.next";
        /// The previous change in a compare.
        COMPARE_PREVIOUS = "compare.previous";
    }

    // The window's look (lane A6, G3's contract requests 1 and 2).
    ids! {
        /// Turn focus mode on or off: in the window, the bars fade after
        /// three seconds at rest. The `focus_mode` setting is kept in
        /// step.
        FOCUS_MODE = "view.focus-mode";
        /// Full screen on or off, in the window; the terminal has none.
        FULL_SCREEN = "view.full-screen";
    }

    // File types in the app: typed actions (alpha 4, lane TA, R30 commit
    // 30).
    ids! {
        /// The focused file's type's actions, the one Enter runs first.
        FILE_ACTIONS = "file.actions";
        /// The programs the system has for the focused file.
        OPEN_WITH = "file.open-with";
        /// The file groups, with how many files of each are here.
        GROUPS_LIST = "select.groups";
        /// Read the viewed or previewed file in another encoding.
        ENCODING = "viewer.encoding";
        /// Run user action 0 of the focused file's type.
        TYPE_USER_0 = "type.user0";
        /// Run user action 1 of the focused file's type.
        TYPE_USER_1 = "type.user1";
        /// Run user action 2 of the focused file's type.
        TYPE_USER_2 = "type.user2";
        /// Run user action 3 of the focused file's type.
        TYPE_USER_3 = "type.user3";
        /// Run user action 4 of the focused file's type.
        TYPE_USER_4 = "type.user4";
        /// Run user action 5 of the focused file's type.
        TYPE_USER_5 = "type.user5";
        /// Run user action 6 of the focused file's type.
        TYPE_USER_6 = "type.user6";
        /// Run user action 7 of the focused file's type.
        TYPE_USER_7 = "type.user7";
        /// Run user action 8 of the focused file's type.
        TYPE_USER_8 = "type.user8";
        /// Run user action 9 of the focused file's type.
        TYPE_USER_9 = "type.user9";
    }

    // The details view and previews in the app (alpha 4, lane VA, R30
    // commits 41 to 44). Say Details and Copy details have no default
    // key (R30 7.2): the palette, the File menu and a bank button.
    ids! {
        /// Say the focused file's summary; the focus stays.
        SAY_DETAILS = "file.say-details";
        /// Copy the focused file's details, private ones left out.
        COPY_DETAILS = "file.copy-details";
        /// Copy every detail of the focused file, private ones too.
        COPY_ALL_DETAILS = "file.copy-all-details";
        /// The Tools list: each helper program, its version and where it
        /// was found, or how to get it (Settings' Tools page).
        TOOLS_LIST = "app.tools";
        /// Preview the focused file now, in the quick view, the helper
        /// programs' previews included.
        PREVIEW_FILE = "file.preview";
        /// Read the text in the focused picture with Tesseract, into the
        /// viewer.
        READ_PICTURE_TEXT = "file.read-text-in-picture";
    }

    // Conversions in the app (alpha 4, lane AW, R30 commit 62). No
    // default keys: Shift+F5 is Duplicate.
    ids! {
        /// Convert the selection with a recipe, into the other panel.
        CONVERT = "file.convert";
        /// The last conversion reports; Enter reads one.
        CONVERT_REPORTS = "file.convert-reports";
        /// The Watched folders list: one row a task ("hot" finds it, R30
        /// commit 70).
        WATCHED_FOLDERS = "app.hot-folders";
    }

    // The metadata commands (alpha 4, lane MA, R30 commits 54 to 56),
    // none with a default key: the File menu and the palette.
    ids! {
        /// The SHA-256 of the marked files, or the focused one, to read,
        /// copy, compare with a pasted value or save as `SHA256SUMS`.
        CHECKSUM = "file.checksum";
        /// Check the focused file against the checksum list beside it, or
        /// every file a focused list names, the verdict first.
        VERIFY_CHECKSUM = "file.verify-checksum";
        /// Copy the marked pictures, or the focused one, without their
        /// private metadata, each beside its original.
        STRIP_METADATA = "file.strip-metadata";
        /// Say what the marked files, or the focused one, carry that could
        /// say who made them, where or with what; read only.
        CHECK_BEFORE_SHARING = "file.check-before-sharing";
        /// Remove the focused file's internet mark, after asking; Undo
        /// puts it back.
        REMOVE_INTERNET_MARK = "file.remove-internet-mark";
    }

    // Show picture (alpha 4, lane AE, G5b's request): the window's
    // picture view as the app's command, Enter in the GUI column's viewer.
    ids! {
        /// Show the picture in the viewer or the preview in the window's
        /// picture view.
        VIEW_PICTURE = "view.picture";
    }

    // The Encryption submenu (alpha 4, lane AE, R29 3.2): the File menu
    // and the palette, no default keys.
    ids! {
        /// Encrypt the marked files, or the focused one, with a passphrase
        /// typed twice (age, the encryption plugin).
        ENCRYPT_PASSPHRASE = "file.encrypt-passphrase";
        /// Encrypt them for a pasted age public key or a recipients file.
        ENCRYPT_RECIPIENT = "file.encrypt-recipient";
        /// Decrypt age files, asking a passphrase or an identity file.
        DECRYPT = "file.decrypt";
        /// Encrypt the marked files with gpg, for keys or a passphrase.
        GPG_ENCRYPT = "file.gpg-encrypt";
        /// Encrypt with gpg into ASCII armor, NAME.asc (lane AF).
        GPG_ENCRYPT_TEXT = "file.gpg-encrypt-text";
        /// Decrypt OpenPGP files with gpg.
        GPG_DECRYPT = "file.gpg-decrypt";
        /// Make a detached gpg signature of each marked file.
        SIGN = "file.sign";
        /// Sign with gpg into an ASCII armored signature, NAME.asc (lane
        /// AF).
        SIGN_TEXT = "file.sign-text";
        /// Check the focused file's signature, or the focused signature.
        VERIFY_SIGNATURE = "file.verify-signature";
    }

    // Change time and Change owner (alpha 4, lane AP, R30 commits 78 and
    // 79), none with a default key: the File menu and the palette.
    ids! {
        /// Set the times of the marked entries, or the focused one: now, a
        /// typed date, or the other panel's file's.
        CHANGE_TIME = "file.change-time";
        /// Change the owner and group of the marked entries, or the
        /// focused one; on Windows, the system's Security dialog.
        CHANGE_OWNER = "file.change-owner";
    }

    // The photo helpers (alpha 4, lane AP, R30 commits 83 to 85), none
    // with a default key: the menus and the palette.
    ids! {
        /// Move to the first picture of the next date.
        NEXT_DAY = "photo.next-day";
        /// Move to the first picture of the date before.
        PREVIOUS_DAY = "photo.previous-day";
        /// Sort the pictures by the date taken, else the modified time.
        SORT_DATE_TAKEN = "sort.date-taken";
        /// Select the files of the screenshots group.
        SELECT_SCREENSHOTS = "select.screenshots";
        /// Select the pictures from one camera within the burst gap.
        SELECT_BURSTS = "select.bursts";
        /// Select the pictures with no date taken.
        SELECT_NO_DATE = "select.no-date-taken";
        /// Step through the pictures, one key an answer.
        REVIEW_PICTURES = "photo.review";
        /// Move the pictures into folders by month, one job.
        MONTH_FOLDERS = "photo.month-folders";
        /// Open a new tab, a copy of the current one (alpha 5, lane TB).
        TAB_NEW = "tab.new";
        /// Open a new tab for the focused folder.
        TAB_NEW_FOCUSED = "tab.new-for-focused";
        /// Close the current tab.
        TAB_CLOSE = "tab.close";
        /// Bring back the tab closed last.
        TAB_UNDO_CLOSE = "tab.undo-close";
        /// Go to the next tab.
        TAB_NEXT = "tab.next";
        /// Go to the previous tab.
        TAB_PREVIOUS = "tab.previous";
        /// List this panel's tabs to choose one.
        TAB_LIST = "tab.list";
        /// Go to tab 1.
        TAB_GO_1 = "tab.go-1";
        /// Go to tab 2.
        TAB_GO_2 = "tab.go-2";
        /// Go to tab 3.
        TAB_GO_3 = "tab.go-3";
        /// Go to tab 4.
        TAB_GO_4 = "tab.go-4";
        /// Go to tab 5.
        TAB_GO_5 = "tab.go-5";
        /// Go to tab 6.
        TAB_GO_6 = "tab.go-6";
        /// Go to tab 7.
        TAB_GO_7 = "tab.go-7";
        /// Go to tab 8.
        TAB_GO_8 = "tab.go-8";
        /// Go to tab 9.
        TAB_GO_9 = "tab.go-9";
        /// Move the current tab to the other panel.
        TAB_TO_OTHER = "tab.to-other-panel";
        /// Copy the current tab to the other panel.
        TAB_COPY_TO_OTHER = "tab.copy-to-other-panel";
        /// Move the current tab one place left.
        TAB_MOVE_LEFT = "tab.move-left";
        /// Move the current tab one place right.
        TAB_MOVE_RIGHT = "tab.move-right";
        /// Close this panel's other tabs, keeping the locked ones.
        TAB_CLOSE_OTHERS = "tab.close-others";
        /// Lock or free the current tab.
        TAB_LOCK = "tab.lock";
        /// Pin or free the current tab.
        TAB_PIN = "tab.pin";
        /// Go back to a pinned tab's base folder.
        TAB_BASE = "tab.base";
        /// Save both panels' tabs as a named set.
        TAB_SAVE_SET = "tab.save-set";
        /// Load a saved tab set.
        TAB_LOAD_SET = "tab.load-set";
    }

    // Reserved by the pre-wiring step (alpha 5, lane P5) for the four app
    // lanes of stage 2: each id is in the catalog and the menus, and its
    // arm calls a stub in the lane's own file until the lane fills it
    // (`crate::app::reserved`). None has a default key.
    ids! {
        /// Batch rename the marked entries (lane RA).
        BATCH_RENAME = "rename.batch";
        /// Rename the marked entries one by one, as F2 always did.
        RENAME_ONE_BY_ONE = "rename.one-by-one";
        /// Edit the batch's new names in the text editor.
        RENAME_IN_EDITOR = "rename.in-editor";
        /// Make every new name in the batch unique.
        RENAME_MAKE_UNIQUE = "rename.make-unique";
        /// Skip every row of the batch that has a problem.
        RENAME_SKIP_PROBLEMS = "rename.skip-problems";
        /// Go to the batch's next problem.
        RENAME_NEXT_PROBLEM = "rename.next-problem";
        /// Go to the batch's previous problem.
        RENAME_PREVIOUS_PROBLEM = "rename.previous-problem";
        /// Say the focused row's old and new names in full.
        RENAME_SAY_BOTH = "rename.say-both";
        /// Apply this pass in memory and start another.
        RENAME_NEXT_PASS = "rename.next-pass";
        /// List the saved rename presets.
        RENAME_PRESETS = "rename.presets";
        /// Compare the two panels' folders (lane SA).
        COMPARE_FOLDERS = "compare.folders";
        /// Plan a synchronize from the folder compare.
        SYNCHRONIZE = "sync.plan";
        /// Set the focused plan row to copy toward this panel.
        SYNC_TOWARD_HERE = "sync.toward-here";
        /// Set the focused plan row to copy toward the other panel.
        SYNC_TOWARD_THERE = "sync.toward-there";
        /// Compare the folders again with the options as they are now.
        COMPARE_AGAIN = "compare.again";
        /// Find duplicate files (lane DA).
        FIND_DUPLICATES = "dups.find";
        /// Choose which copies to keep in every group.
        DUPS_KEEP = "dups.keep";
        /// Turn the flat view of this panel's folder on or off (lane LA).
        FLAT_VIEW = "view.flat";
        /// List the collections and saved searches.
        COLLECTIONS = "go.collections";
        /// List the files opened or edited lately.
        RECENT_FILES = "go.recent-files";
        /// Save the list or the marked entries as a collection.
        SAVE_AS_COLLECTION = "file.save-as-collection";
        /// Add the marked entries to the default collection.
        COLLECT = "file.collect";
        /// Remove a collection's missing items.
        COLLECTION_REMOVE_MISSING = "collection.remove-missing";
        /// Forget every recent file.
        RECENT_CLEAR = "recent.clear";
    }

    // Reserved by the contract step (alpha 6, lane P6) for the app lanes
    // of stages 3 to 5: each id is in the catalog and the menus, and its
    // arm calls a stub in the lane's own file until the lane fills it
    // (`crate::app::reserved`).
    ids! {
        /// Show or hide the folder tree (lane TA).
        VIEW_TREE = "view.tree";
        /// In the folder tree, opens the focused folder.
        TREE_EXPAND = "tree.expand";
        /// In the folder tree, closes the focused folder.
        TREE_COLLAPSE = "tree.collapse";
        /// In the folder tree, shows the focused folder in the panel.
        TREE_SHOW_IN_PANEL = "tree.show-in-panel";
        /// In the folder tree, copies the marked entries into it.
        TREE_COPY_INTO = "tree.copy-into";
        /// In the folder tree, moves the marked entries into it.
        TREE_MOVE_INTO = "tree.move-into";
        /// Move the focus into the folder tree (lane TA).
        TREE_FOCUS = "tree.focus";
        /// List the saved tasks (lane KA).
        TASKS_LIST = "app.tasks";
        /// Save the open plan as a task.
        TASKS_SAVE = "tasks.save";
        /// Make a task from an empty form.
        TASKS_NEW = "tasks.new";
        /// Open the focused task's form.
        TASKS_EDIT = "tasks.edit";
        /// Run the focused task.
        TASKS_RUN = "tasks.run";
        /// List what the focused task would change.
        TASKS_DRY_RUN = "tasks.dry-run";
        /// List the focused task's runs.
        TASKS_RUNS = "tasks.runs";
        /// Show the focused task's schedule line.
        TASKS_SCHEDULE = "tasks.schedule";
        /// Save the open plan or the focused task as a script.
        SCRIPT_SAVE = "script.save";
        /// List the focused entry's extended attributes (lane XA).
        FILE_EXTENDED = "file.extended";
        /// Add an extended attribute.
        EXTENDED_ADD = "extended.add";
        /// Change the focused extended attribute's value.
        EXTENDED_EDIT = "extended.edit";
        /// Remove the focused extended attribute.
        EXTENDED_REMOVE = "extended.remove";
        /// Edit the tags of audio files (lane GA).
        EDIT_TAGS = "file.edit-tags";
        /// Edit the marked entries' labels as text.
        LABELS_AS_TEXT = "label.edit-as-text";
        /// Replace the marked duplicates with links (lane FA).
        DUPS_LINK = "dups.link";
        /// Delete the marked duplicates for good.
        DUPS_DELETE_FOR_GOOD = "dups.delete-for-good";
    }
}

use Layer::{Dialog, Global, List, Panel, Preview, Tree, Viewer};

const fn command(
    id: CommandId,
    name: &'static str,
    help: &'static str,
    layer: Layer,
    terminal: &'static [&'static str],
    gui: &'static [&'static str],
) -> CommandInfo {
    CommandInfo {
        id,
        name,
        help,
        layer,
        terminal,
        gui,
        palette_only: terminal.is_empty(),
    }
}

/// Every built-in command, in the order the keyboard page lists them.
pub static CATALOG: [CommandInfo; 357] = [
    command(
        ids::QUIT,
        "Quit",
        "Leaves diroxide.",
        Global,
        &["ctrl+q"],
        &["ctrl+q"],
    ),
    command(
        ids::QUIT_TO_FOLDER,
        "Quit to this folder",
        "Leaves diroxide, and the shell that started it moves to the active folder.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::QUIT_KEEP_FOLDER,
        "Quit, shell stays where it was",
        "Leaves diroxide, and the shell that started it stays in its own folder.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::HELP,
        "Help",
        "Says help for where the focus is.",
        Global,
        &["shift+f1", "?"],
        &["f1"],
    ),
    command(
        ids::SAY_STATUS,
        "Say status",
        "Says the panel, the count, the selection, the focus and any job's progress.",
        Global,
        &["ctrl+d"],
        &["ctrl+d"],
    ),
    command(
        ids::SAY_OTHER,
        "Say other panel",
        "Says the other panel's place and its focused row.",
        Global,
        &["alt+o"],
        &["alt+o"],
    ),
    command(
        ids::SAY_KEY_BAR,
        "Say key bar",
        "Says the function keys and what each one does.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::SWITCH_BANK,
        "Switch bank",
        "Shows the next bank of buttons on the key bar.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::PALETTE,
        "Command palette",
        "Finds any command by name and runs it.",
        Global,
        &["ctrl+p"],
        &["ctrl+shift+p", "ctrl+p"],
    ),
    command(
        ids::MENU,
        "Menus",
        "Opens the menu bar.",
        Global,
        &["f9"],
        &["f9", "f10"],
    ),
    command(
        ids::SETTINGS,
        "Settings",
        "Lists the settings; Help on a setting says what it does.",
        Global,
        &[],
        &["ctrl+,"],
    ),
    command(
        ids::KEY_TEST,
        "Test keys",
        "Says what each key you press sends and what it would run; Cancel ends it.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::CANCEL,
        "Cancel",
        "Closes the menu or dialog, stops the job in front or the search, or else stops watching the folder or takes the filter off.",
        Global,
        &["escape"],
        &["escape"],
    ),
    command(
        ids::LAYOUT,
        "Change layout",
        "Moves between side by side, stacked and single panel.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::NEXT_THEME,
        "Next theme",
        "Switches to the next theme and says its contrast.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::FOCUS_MODE,
        "Focus mode",
        "Turns focus mode on or off: in the window, the bars fade after three seconds with no key or mouse move.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::FULL_SCREEN,
        "Full screen",
        "Fills the screen with the window, or gives the room back; in a terminal, the terminal program does it.",
        Global,
        &[],
        &["f11"],
    ),
    command(
        ids::PROBLEMS,
        "Config problems",
        "Lists what could not be read from the config files, and why.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::UNDO,
        "Undo",
        "Reverses the last job: a rename, move, copy, new folder or trashing.",
        Global,
        &["ctrl+z"],
        &["ctrl+z"],
    ),
    command(
        ids::JOB_HISTORY,
        "Job history",
        "Opens the Jobs list at the jobs that ran, with what failed in each and why.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::VOLUMES,
        "Volumes",
        "Lists the drives, mounts, connected storages and devices, each its state first: Open, Mount, Unmount, Eject, Hide.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::VOLUMES_BROWSE_HERE,
        "Volumes in this panel",
        "Lists the drives, mounts, connected storages and devices inside the active panel, over its folder, which shows again when the list is left.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::TRASH_BROWSER,
        "Trash",
        "Lists what is in the trash, newest first: Restore, Delete for good, Empty the trash.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::TRASH_BROWSE_HERE,
        "Trash in this panel",
        "Lists what is in the trash inside the active panel, over its folder, which shows again when the list is left.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::TRASH_EMPTY,
        "Empty the trash",
        "Deletes everything in the trash for good, after listing it; the question starts on No.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::JOBS_LIST,
        "Jobs",
        "Lists the running, waiting and finished jobs, each with its actions.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::JOBS_PAUSE_QUEUE,
        "Pause the queue",
        "Starts no new job until the queue goes on; running jobs go on.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::JOBS_RESUME_QUEUE,
        "Resume the queue",
        "Lets the queue start waiting jobs again.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::JOBS_PAUSE_ALL,
        "Pause all jobs",
        "Pauses every running job and the queue.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::JOBS_RESUME_ALL,
        "Resume all jobs",
        "Lets every paused job and the queue go on.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::JOBS_SPEED_LIMIT,
        "Speed limit",
        "Sets the speed limit of remote jobs, such as 500 KB a second, or turns it off.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::JOBS_RETRY_FAILED,
        "Retry the failed items",
        "Runs the items that failed in the last finished job again, skipping what is already there.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::MENU_FILE,
        "File menu",
        "Opens the File menu.",
        Global,
        &["alt+f"],
        &["alt+f"],
    ),
    command(
        ids::MENU_EDIT,
        "Edit menu",
        "Opens the Edit menu.",
        Global,
        &["alt+e"],
        &["alt+e"],
    ),
    command(
        ids::MENU_VIEW,
        "View menu",
        "Opens the View menu.",
        Global,
        &["alt+v"],
        &["alt+v"],
    ),
    command(
        ids::MENU_GO,
        "Go menu",
        "Opens the Go menu.",
        Global,
        &["alt+g"],
        &["alt+g"],
    ),
    command(
        ids::MENU_SELECT,
        "Select menu",
        "Opens the Select menu.",
        Global,
        &["alt+s"],
        &["alt+s"],
    ),
    command(
        ids::MENU_TOOLS,
        "Tools menu",
        "Opens the Tools menu.",
        Global,
        &["alt+t"],
        &["alt+t"],
    ),
    command(
        ids::MENU_PLUGINS,
        "Plugins menu",
        "Opens the Plugins menu.",
        Global,
        &["alt+p"],
        &["alt+p"],
    ),
    command(
        ids::MENU_HELP,
        "Help menu",
        "Opens the Help menu.",
        Global,
        &["alt+h"],
        &["alt+h"],
    ),
    command(
        ids::SWITCH_PANEL,
        "Switch panels",
        "Makes the other panel active.",
        Panel,
        &["tab"],
        &["tab"],
    ),
    command(
        ids::SWAP_PANELS,
        "Swap panels",
        "Swaps the places the two panels show.",
        Panel,
        &["ctrl+u"],
        &["ctrl+u"],
    ),
    command(
        ids::SHOW_IN_OTHER,
        "Folder to other panel",
        "Shows the focused folder in the other panel.",
        Panel,
        &["ctrl+right"],
        &["ctrl+right"],
    ),
    command(
        ids::THIS_IN_OTHER,
        "This folder to other panel",
        "Shows this folder in the other panel too.",
        Panel,
        &["ctrl+left"],
        &["ctrl+left"],
    ),
    command(
        ids::ENTER,
        "Open",
        "Opens the focused folder, archive or file.",
        Panel,
        &["enter"],
        &["enter"],
    ),
    command(
        ids::INTO,
        "Into folder",
        "Enters the focused folder or archive; on a file, says its kind.",
        Panel,
        &["right"],
        &["right"],
    ),
    command(
        ids::OPEN_AS_ARCHIVE,
        "Open as archive",
        "Opens the focused file as an archive by what its bytes say, whatever its name.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::MAKE_LINK,
        "Make symbolic link",
        "Makes a link to each selected entry in the other panel, after a list of its settings.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::RELINK,
        "Change link target",
        "Points the focused link to another place; Undo points it back.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::PERMISSIONS,
        "Change permissions",
        "Changes who may read, write and run the selection, after a list of its settings.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::CHANGE_TIME,
        "Change time",
        "Sets the modified, accessed or created time of the selection to now, a date you type, or the other panel's file's, after a list of its settings; Undo puts the old times back.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::CHANGE_OWNER,
        "Change owner",
        "Changes the owner and group of the selection, after a list of its settings, never as administrator; on Windows it opens the system's Security dialog for the focused item.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::COPY_PATH,
        "Copy path",
        "Puts the focused entry's full path on the system clipboard.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::COPY_NAME,
        "Copy name",
        "Puts the focused entry's name on the system clipboard.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SPLIT,
        "Split file",
        "Splits the focused file, or each marked file, into numbered parts in the other panel.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::JOIN,
        "Join files",
        "Joins numbered parts back into one file in the other panel, from any part.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::PACK,
        "Pack",
        "Packs the selection into a new archive in the other panel, after a list of its settings.",
        Panel,
        &[],
        &["alt+f5"],
    ),
    command(
        ids::UNPACK,
        "Unpack",
        "Unpacks the focused archive into the other panel, after a list of its settings.",
        Panel,
        &[],
        &["alt+f9"],
    ),
    command(
        ids::TEST_ARCHIVE,
        "Test archive",
        "Reads every member of the focused archive and checks it, writing nothing.",
        Panel,
        &[],
        &["alt+shift+f9"],
    ),
    command(
        ids::UP,
        "Up one folder",
        "Goes to the folder above, with the cursor on the folder just left.",
        Panel,
        &["left", "backspace", "alt+up"],
        &["left", "backspace", "alt+up"],
    ),
    command(
        ids::RELOAD,
        "Reload",
        "Lists the folder again.",
        Panel,
        &["ctrl+r"],
        &["ctrl+r"],
    ),
    command(
        ids::BACK,
        "Back",
        "Goes to the folder before this one, with its cursor and marks.",
        Panel,
        &["alt+left"],
        &["alt+left"],
    ),
    command(
        ids::FORWARD,
        "Forward",
        "Goes forward again after Back.",
        Panel,
        &["alt+right"],
        &["alt+right"],
    ),
    command(
        ids::HOME,
        "Home folder",
        "Goes to your home folder.",
        Panel,
        &["alt+home"],
        &["alt+home"],
    ),
    command(
        ids::GO_PATH,
        "Go to a path",
        "Asks for a path and goes there, completing names as you type.",
        Panel,
        &["ctrl+l", "alt+d"],
        &["ctrl+l", "alt+d", "ctrl+enter"],
    ),
    command(
        ids::PLACES,
        "Go to a place",
        "Lists the drives, home and the places you use most.",
        Panel,
        &["ctrl+g"],
        &["ctrl+g"],
    ),
    command(
        ids::HISTORY,
        "Folder history",
        "Lists the folders visited, newest first.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::LIST_UP,
        "Previous row",
        "Moves the focus up one row.",
        List,
        &["up"],
        &["up"],
    ),
    command(
        ids::LIST_DOWN,
        "Next row",
        "Moves the focus down one row.",
        List,
        &["down"],
        &["down"],
    ),
    command(
        ids::LIST_PAGE_UP,
        "Previous page",
        "Moves the focus up one page.",
        List,
        &["pageup"],
        &["pageup"],
    ),
    command(
        ids::LIST_PAGE_DOWN,
        "Next page",
        "Moves the focus down one page.",
        List,
        &["pagedown"],
        &["pagedown"],
    ),
    command(
        ids::LIST_HOME,
        "First row",
        "Moves the focus to the first row.",
        List,
        &["home"],
        &["home"],
    ),
    command(
        ids::LIST_END,
        "Last row",
        "Moves the focus to the last row.",
        List,
        &["end"],
        &["end"],
    ),
    command(
        ids::SELECT_TOGGLE,
        "Select or unselect",
        "Selects or unselects the focused row and moves down.",
        Panel,
        &["space"],
        &["space"],
    ),
    command(
        ids::SELECT_ALL,
        "Select all",
        "Selects every row.",
        Panel,
        &["ctrl+a"],
        &["ctrl+a", "kp-plus"],
    ),
    command(
        ids::SELECT_NONE,
        "Select none",
        "Clears the selection.",
        Panel,
        &[],
        &["ctrl+shift+a", "kp-minus"],
    ),
    command(
        ids::SELECT_INVERT,
        "Invert selection",
        "Selects what was not selected, and the reverse.",
        Panel,
        &["*"],
        &["*", "kp-multiply"],
    ),
    command(
        ids::SELECT_PATTERN,
        "Select by pattern",
        "Selects the rows whose names match a pattern; it starts as a star, which selects all.",
        Panel,
        &["plus"],
        &["plus", "kp-divide"],
    ),
    command(
        ids::UNSELECT_PATTERN,
        "Unselect by pattern",
        "Unselects the rows whose names match a pattern.",
        Panel,
        &["-"],
        &["-"],
    ),
    command(
        ids::SELECT_NEXT,
        "Next selected",
        "Moves to the next selected row.",
        Panel,
        &["ctrl+down"],
        &["ctrl+down"],
    ),
    command(
        ids::SELECT_PREVIOUS,
        "Previous selected",
        "Moves to the previous selected row.",
        Panel,
        &["ctrl+up"],
        &["ctrl+up"],
    ),
    command(
        ids::SELECT_BY_KIND,
        "Select by kind",
        "Lists the kinds and file-type groups, to select every entry of one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SELECT_SCREENSHOTS,
        "Select the screenshots",
        "Selects the pictures whose names are a screenshot's, by the screenshots group; the marks before can be restored.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SELECT_BURSTS,
        "Select the bursts",
        "Selects the pictures from one camera taken within the burst gap of each other, 2 seconds unless the setting says otherwise, and says each burst.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SELECT_NO_DATE,
        "Select pictures with no date",
        "Selects the pictures whose own data has no date taken, which the photo helpers place by their modified time.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SELECT_BY_SIZE,
        "Select by size",
        "Opens the pattern prompt on size over, to finish with a size such as 1 MB.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SELECT_BY_DATE,
        "Select by date",
        "Opens the pattern prompt on modified within, to finish with a time such as 3 days.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SELECT_SAME_EXTENSION,
        "Select same extension",
        "Selects every file with the focused file's extension.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SELECT_RANGE,
        "Mark range",
        "Starts a range at the focused row; again, marks every row from there to the focus.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SELECT_NEXT_ROWS,
        "Select next rows",
        "Asks how many, then marks that many rows from the focus.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SELECT_RESTORE,
        "Restore selection",
        "Brings back the selection the last select all, none, invert, pattern, finished job or folder change replaced.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::VIEW,
        "View",
        "Opens the focused file in the viewer.",
        Panel,
        &["f3"],
        &["f3"],
    ),
    command(
        ids::EDIT,
        "Edit",
        "Opens the focused file in your editor, then comes back.",
        Panel,
        &["f4"],
        &["f4"],
    ),
    command(
        ids::COPY,
        "Copy to other panel",
        "Copies the selection to the other panel's folder.",
        Panel,
        &["f5"],
        &["f5"],
    ),
    command(
        ids::MOVE,
        "Move to other panel",
        "Moves the selection to the other panel's folder, after listing it.",
        Panel,
        &["f6"],
        &["f6"],
    ),
    command(
        ids::COPY_TO,
        "Copy to a place",
        "Copies the selection to a place you choose, recent places first.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::MOVE_TO,
        "Move to a place",
        "Moves the selection to a place you choose, recent places first.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::MAKE_FOLDER,
        "Make folder",
        "Asks for a name and makes a folder here.",
        Panel,
        &["f7"],
        &["f7", "ctrl+shift+n"],
    ),
    command(
        ids::TRASH,
        "Move to trash",
        "Moves the selection to the trash, after listing it.",
        Panel,
        &["f8", "delete"],
        &["f8", "delete"],
    ),
    command(
        ids::DELETE_PERMANENTLY,
        "Delete for good",
        "Deletes the selection for good after listing every path; it cannot be undone.",
        Panel,
        &["shift+delete"],
        &["shift+delete"],
    ),
    command(
        ids::RENAME,
        "Rename",
        "Asks for a new name; with several selected, steps through them.",
        Panel,
        &["f2"],
        &["f2"],
    ),
    command(
        ids::DUPLICATE,
        "Duplicate",
        "Copies the selection into this folder under new names.",
        Panel,
        &["shift+f5"],
        &["shift+f5"],
    ),
    command(
        ids::DETAILS,
        "Details",
        "Says everything known about the focused entry.",
        Panel,
        &["alt+enter"],
        &["alt+enter"],
    ),
    command(
        ids::SAY_DETAILS,
        "Say details",
        "Says what the focused file is in one line, such as its picture's size or its song's length; the focus stays.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::COPY_DETAILS,
        "Copy details",
        "Puts the focused file's details on the clipboard, one a line, leaving out the private ones such as a location.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::COPY_ALL_DETAILS,
        "Copy all details",
        "Puts every detail of the focused file on the clipboard, the private ones too.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::CHECKSUM,
        "Checksum",
        "Computes the SHA-256 of the marked files, or the focused one, as a job Cancel stops; then lists it to read, copy, compare with a pasted value, or save as SHA256SUMS beside them.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::VERIFY_CHECKSUM,
        "Verify checksum",
        "Checks the focused file against the checksum list beside it (its own .sha256 first, then SHA256SUMS and the others), or every file a focused list names, reading each again; the verdict comes first, the failures next.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::STRIP_METADATA,
        "Strip metadata into a copy",
        "Copies the marked JPEG, PNG and WebP pictures, or the focused one, without their place, camera, people, comments and other private details, each beside its original as NAME-clean, after asking; the originals stay, and Undo puts the copies in the trash.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::CHECK_BEFORE_SHARING,
        "Check before sharing",
        "Says what the marked files, or the focused one, carry that could say who made them, where or with what, places to two decimals, and what a strip cannot reach; it reads only, and nothing is sent anywhere.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::REMOVE_INTERNET_MARK,
        "Remove the internet mark",
        "Removes the mark the system keeps on a downloaded file, after asking, so the system stops warning when it opens; Undo puts the mark back.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::ENCRYPT_PASSPHRASE,
        "Encrypt with a passphrase",
        "Encrypts the marked files, or the focused one, with age and a passphrase you type twice in hidden fields, each into NAME.age beside it; the originals stay, and nothing you type is kept. Needs the Encryption plugin.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::ENCRYPT_RECIPIENT,
        "Encrypt for a recipient",
        "Encrypts the marked files, or the focused one, with age for a pasted public key starting age1 or a recipients file you name by its path, each into NAME.age beside it; the originals stay. Needs the Encryption plugin.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::DECRYPT,
        "Decrypt",
        "Decrypts the marked age files, or the focused one, asking the passphrase in a hidden field or an identity file by its path each time; nothing is kept. Needs the Encryption plugin.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::GPG_ENCRYPT,
        "Encrypt with gpg",
        "Encrypts the marked files, or the focused one, with gpg for the keys you type, or with a passphrase typed twice when you type none, each into NAME.gpg beside it after a plan you answer, which starts on No; gpg must be installed.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::GPG_ENCRYPT_TEXT,
        "Encrypt with gpg, as text",
        "As Encrypt with gpg, into NAME.asc instead: ASCII armor, text that can be pasted into a mail or a form.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::GPG_DECRYPT,
        "Decrypt with gpg",
        "Decrypts the marked OpenPGP files, or the focused one, with gpg; a key gpg's agent holds asks nothing, otherwise its passphrase is asked in a hidden field, never on a command line.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SIGN,
        "Sign with gpg",
        "Makes a detached signature, NAME.sig, of the marked files, or the focused one, with the gpg key you type or your default key, its passphrase asked in a hidden field.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SIGN_TEXT,
        "Sign with gpg, as text",
        "As Sign with gpg, into NAME.asc instead: an ASCII armored signature, text that can be pasted.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::VERIFY_SIGNATURE,
        "Verify signature",
        "Checks the focused file's signature beside it (NAME.asc, NAME.sig, NAME.minisig or SHA256SUMS.asc), or the focused signature against its file, with gpg or minisign; the verdict first. A good signature means the key fits, not who holds it; diroxide never fetches a key.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::READ_PICTURE_TEXT,
        "Read text in picture",
        "Reads the text in the focused picture with Tesseract and shows it in the viewer, titled as machine read, since the words are a machine's guess.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::NEXT_DAY,
        "Next day",
        "Moves to the first picture of the next date, by the date taken or else the modified time, and says the date, how many pictures it has and its weekday.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::PREVIOUS_DAY,
        "Previous day",
        "Moves to the first picture of the date before, as Next day does.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::REVIEW_PICTURES,
        "Review pictures",
        "Steps through the marked pictures, or every picture here, from the focused one, each answered with one key: K keeps, L labels, M moves to a place you pick, T sends to the trash, S skips, B goes back; closing the list ends it and says what was done.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::MONTH_FOLDERS,
        "Move into month folders",
        "Moves the marked pictures, or every picture here, into folders named by year and month such as 2026-10, after a plan you answer, which starts on No; nothing is moved over a file, and one Undo puts them all back.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::ENCODING,
        "Encoding",
        "Reads the file in the viewer or the quick view in another encoding, chosen from a list by language, or by the automatic choice.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::OPEN_WITH,
        "Open with",
        "Lists the programs the system has for the focused file, the default program first; the chosen one opens it.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::GROUPS_LIST,
        "Groups",
        "Lists the file groups, yours among them, with how many files of each are here; the chosen group's files are selected.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::CONVERT,
        "Convert",
        "Lists the recipes that take the selection, then converts it into the other panel's folder after a plan you answer, which starts on No.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::CONVERT_REPORTS,
        "Conversion reports",
        "Lists the last 20 conversion reports, newest first; the chosen one is read, its failures first.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::FILE_ACTIONS,
        "Actions for this file",
        "Lists what the focused file's type offers, its open action first, then View, Preview, Convert, the user actions and the named ones.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TYPE_USER_0,
        "User action 0",
        "Runs user action 0 of the focused file's type, set in filetypes.toml; it has no key until you bind one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TYPE_USER_1,
        "User action 1",
        "Runs user action 1 of the focused file's type, set in filetypes.toml; it has no key until you bind one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TYPE_USER_2,
        "User action 2",
        "Runs user action 2 of the focused file's type, set in filetypes.toml; it has no key until you bind one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TYPE_USER_3,
        "User action 3",
        "Runs user action 3 of the focused file's type, set in filetypes.toml; it has no key until you bind one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TYPE_USER_4,
        "User action 4",
        "Runs user action 4 of the focused file's type, set in filetypes.toml; it has no key until you bind one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TYPE_USER_5,
        "User action 5",
        "Runs user action 5 of the focused file's type, set in filetypes.toml; it has no key until you bind one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TYPE_USER_6,
        "User action 6",
        "Runs user action 6 of the focused file's type, set in filetypes.toml; it has no key until you bind one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TYPE_USER_7,
        "User action 7",
        "Runs user action 7 of the focused file's type, set in filetypes.toml; it has no key until you bind one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TYPE_USER_8,
        "User action 8",
        "Runs user action 8 of the focused file's type, set in filetypes.toml; it has no key until you bind one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TYPE_USER_9,
        "User action 9",
        "Runs user action 9 of the focused file's type, set in filetypes.toml; it has no key until you bind one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::CONTEXT_MENU,
        "Context menu",
        "Lists what can be done with the focused entry or the selection.",
        Panel,
        &["shift+f10", "menu"],
        &["shift+f10", "menu", "ctrl+space"],
    ),
    command(
        ids::RUN_COMMAND,
        "Run a command",
        "Asks for a command line and runs it in this folder.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SHELL_HERE,
        "Shell here",
        "Opens your shell in this folder; exit it to come back.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::CLIPBOARD_COPY,
        "Copy",
        "Puts the selection on the file clipboard, to paste elsewhere.",
        Panel,
        &["ctrl+c"],
        &["ctrl+c"],
    ),
    command(
        ids::CLIPBOARD_CUT,
        "Cut",
        "Puts the selection on the file clipboard, to move when pasted.",
        Panel,
        &["ctrl+x"],
        &["ctrl+x"],
    ),
    command(
        ids::CLIPBOARD_PASTE,
        "Paste",
        "Copies or moves what is on the file clipboard into this folder.",
        Panel,
        &["ctrl+v"],
        &["ctrl+v"],
    ),
    command(
        ids::TOGGLE_HIDDEN,
        "Show hidden files",
        "Shows or hides hidden files and folders.",
        Panel,
        &["alt+."],
        &["alt+."],
    ),
    command(
        ids::FILTER,
        "Filter",
        "Shows only what matches what you type, in the filter language, such as size over 1 MB; Cancel or Clear filter ends it.",
        Panel,
        &["ctrl+s"],
        &["ctrl+s"],
    ),
    command(
        ids::FILTER_CLEAR,
        "Clear filter",
        "Shows every name again.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::COMPARE_FILES,
        "Compare files",
        "Compares two files: two marked here, or one in each panel, from the other panel's to this one's.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::COMPARE_PROPERTIES,
        "Compare properties",
        "Lists what differs between two files' size, times, type, permissions and owner.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SELECT_DIFFERENCES,
        "Select the differences",
        "Marks, in both panels, what is on one side only and what differs in size or is newer.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::COMPARE_NEXT,
        "Next change",
        "In a compare, goes to the next change.",
        Dialog,
        &["f7"],
        &["f7"],
    ),
    command(
        ids::COMPARE_PREVIOUS,
        "Previous change",
        "In a compare, goes to the previous change.",
        Dialog,
        &["shift+f7"],
        &["shift+f7"],
    ),
    command(
        ids::SAY_FILTER,
        "Say filter",
        "Says the panel's filter in one sentence, with the real days of date words such as last week.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::FILTER_STASH,
        "Stash filter",
        "Keeps the panel's filter aside and shows everything; Restore filter brings it back.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::FILTER_RESTORE,
        "Restore filter",
        "Brings back the filter kept aside last.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::ONLY_FOLDERS,
        "Folders only",
        "Shows only the folders; again, the filter before it comes back.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::ONLY_FILES,
        "Files only",
        "Shows only the files and archives; again, the filter before it comes back.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SORT_NAME,
        "Sort by name",
        "Sorts by name, A to Z; again for Z to A.",
        Panel,
        &["ctrl+f3"],
        &["ctrl+f3"],
    ),
    command(
        ids::SORT_EXTENSION,
        "Sort by extension",
        "Sorts by extension, A to Z; again for Z to A.",
        Panel,
        &["ctrl+f4"],
        &["ctrl+f4"],
    ),
    command(
        ids::SORT_MODIFIED,
        "Sort by modified",
        "Sorts by modified time, newest first; again for oldest first.",
        Panel,
        &["ctrl+f5"],
        &["ctrl+f5"],
    ),
    command(
        ids::SORT_SIZE,
        "Sort by size",
        "Sorts by size, largest first; again for smallest first.",
        Panel,
        &["ctrl+f6"],
        &["ctrl+f6"],
    ),
    command(
        ids::SORT_UNSORTED,
        "Unsorted",
        "Lists in the folder's own order.",
        Panel,
        &["ctrl+f7"],
        &["ctrl+f7"],
    ),
    command(
        ids::SORT_CREATED,
        "Sort by created",
        "Sorts by created time, newest first; again for oldest first.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SORT_ACCESSED,
        "Sort by accessed",
        "Sorts by accessed time, newest first; again for oldest first.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SORT_KIND,
        "Sort by kind",
        "Sorts by the kind of file, A to Z; again for Z to A.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SORT_ATTRIBUTES,
        "Sort by attributes",
        "Sorts by permissions or attributes; again to reverse.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SORT_OWNER,
        "Sort by owner",
        "Sorts by owner, A to Z; again for Z to A.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SORT_LABEL,
        "Sort by label",
        "Sorts by label, A to Z; again for Z to A.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SORT_LIST,
        "Sort list",
        "Lists every sort key, the current one marked with its direction.",
        Panel,
        &[],
        &["ctrl+shift+s"],
    ),
    command(
        ids::FILL_COLUMNS,
        "Fill columns",
        "Reads every column of this folder from its files now, those read only on request too, asking first when many files wait; nothing is read on a remote place.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SORT_DATE_TAKEN,
        "Sort by date taken",
        "Sorts the panel by each picture's date taken, its modified time where it has none, and says how many use it; again, the other way.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::FIND,
        "Find files",
        "Searches names and contents below this folder or the marked items, the results listed as they are found.",
        Panel,
        &["ctrl+f"],
        &["ctrl+f"],
    ),
    command(
        ids::SEARCH_RESULTS,
        "Search results",
        "Opens the last search's results again.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SEARCH_RESULTS_HERE,
        "Results in this panel",
        "Lists the search results inside the active panel, over its folder, which shows again when the list is left.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SEARCH_PAUSE,
        "Pause search",
        "In the search results, holds the running search; again, it goes on.",
        List,
        &["f2"],
        &["f2"],
    ),
    command(
        ids::SEARCH_SHOW_IN_FOLDER,
        "Show in its folder",
        "In the search results, shows the focused result in its folder.",
        List,
        &[],
        &[],
    ),
    command(
        ids::SEARCH_REMOVE_ROW,
        "Remove from results",
        "In the search results, takes the focused row out of the list; the file stays.",
        List,
        &[],
        &[],
    ),
    command(
        ids::SEARCH_LOCKED,
        "Search locked archives",
        "Asks the password of each locked archive the last search skipped, and adds what it finds there to the results.",
        List,
        &[],
        &[],
    ),
    command(
        ids::SEARCH_SAVE,
        "Save this search",
        "Keeps the last search under a name, so Saved searches runs it again.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SEARCH_SAVED,
        "Saved searches",
        "Lists the saved searches, each run again when chosen, its date words read anew.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SPACE_LIST,
        "Space list",
        "Lists what takes the space in this folder, the largest first, with the percent of the total.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SPACE_BY_KIND,
        "Space by kind",
        "Lists the space below this folder by kind of file: images, music, video and the rest.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SPACE_BY_AGE,
        "Space by age",
        "Lists the space below this folder by when the files last changed.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::LARGEST_BELOW,
        "Largest items below here",
        "Lists the largest files anywhere below this folder, as search results.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::DIR_SIZES,
        "Folder sizes",
        "Counts the size of the marked folders, or the focused one, everything inside them.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SIZE_EVERY_FOLDER,
        "Size every folder",
        "Counts the size of every folder here, then offers to sort by size.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::NEWEST_FILES,
        "Newest files",
        "Lists the files changed on the latest day below this folder, as search results.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::EARLIER_DAY,
        "Earlier day",
        "In newest files, lists the files of the day before.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::LABEL_SET,
        "Set label",
        "Adds a label to the marked items, or the focused one; a new name makes a new label.",
        Panel,
        &["alt+l"],
        &["alt+l"],
    ),
    command(
        ids::LABEL_TOGGLE,
        "Toggle label",
        "Adds a label to the marked items, or takes it off when every one has it.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::LABEL_CLEAR,
        "Clear labels",
        "Takes every label off the marked items, or the focused one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::LABELS,
        "Labels list",
        "Lists the labels with how many items carry each; choosing one lists its items.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::LABEL_NOTE,
        "Set note",
        "Keeps your own one-line note on the marked items, or the focused one, in diroxide's labels file, never in the file; an empty note removes it. It follows the file when diroxide moves it.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::LABEL_FIELD,
        "Set field",
        "Keeps a named field, typed as name: value, on the marked items, or the focused one, shown in the details and as the column custom.NAME; an empty value removes it.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::LABEL_FAVORITE_1,
        "Favorite label 1",
        "Adds the first label of the Labels list to the marked items, or takes it off when every one has it.",
        Panel,
        &["ctrl+1"],
        &["ctrl+1"],
    ),
    command(
        ids::LABEL_FAVORITE_2,
        "Favorite label 2",
        "Adds the second label of the Labels list to the marked items, or takes it off when every one has it.",
        Panel,
        &["ctrl+2"],
        &["ctrl+2"],
    ),
    command(
        ids::LABEL_FAVORITE_3,
        "Favorite label 3",
        "Adds the third label of the Labels list to the marked items, or takes it off when every one has it.",
        Panel,
        &["ctrl+3"],
        &["ctrl+3"],
    ),
    command(
        ids::LABEL_FAVORITE_4,
        "Favorite label 4",
        "Adds the fourth label of the Labels list to the marked items, or takes it off when every one has it.",
        Panel,
        &["ctrl+4"],
        &["ctrl+4"],
    ),
    command(
        ids::LABEL_FAVORITE_5,
        "Favorite label 5",
        "Adds the fifth label of the Labels list to the marked items, or takes it off when every one has it.",
        Panel,
        &["ctrl+5"],
        &["ctrl+5"],
    ),
    command(
        ids::LABEL_FAVORITE_6,
        "Favorite label 6",
        "Adds the sixth label of the Labels list to the marked items, or takes it off when every one has it.",
        Panel,
        &["ctrl+6"],
        &["ctrl+6"],
    ),
    command(
        ids::LABEL_FAVORITE_7,
        "Favorite label 7",
        "Adds the seventh label of the Labels list to the marked items, or takes it off when every one has it.",
        Panel,
        &["ctrl+7"],
        &["ctrl+7"],
    ),
    command(
        ids::BOOKMARKS,
        "Bookmarks",
        "Lists the bookmarks; the first row adds or removes this folder, and an alias letter jumps.",
        Panel,
        &["ctrl+b", "alt+b"],
        &["ctrl+b", "alt+b"],
    ),
    command(
        ids::BOOKMARK_ADD,
        "Bookmark this folder",
        "Adds the active panel's folder to the bookmarks.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::BOOKMARK_ITEM,
        "Bookmark the focused item",
        "Adds the focused file or folder as a bookmark that opens its folder with it focused.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::HISTORY_LIST,
        "History list",
        "Lists the folders visited in every session, most used first, to go back to one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::FORGET_PLACE,
        "Forget this place",
        "Takes the active panel's folder out of the History list and path jump.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SAVE_VIEW,
        "Save view for this folder",
        "Keeps this folder's sort, filter, hidden files and columns, applied each time it opens.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::FORGET_VIEW,
        "Forget this folder's view",
        "Stops applying this folder's saved view; the usual view returns on leaving it.",
        Panel,
        &[],
        &[],
    ),
    // The arrival tracker (W3t): no key; the palette and the View menu.
    command(
        ids::WATCH_FOLDER,
        "Watch this folder",
        "Says each new file in this folder once it stops changing; again stops watching.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::CLOSE_VIEWER,
        "Close viewer",
        "Closes the viewer and goes back to the file's row.",
        Viewer,
        &["escape", "q"],
        &["escape", "q"],
    ),
    command(
        ids::VIEW_PICTURE,
        "Show picture",
        "Shows the picture in the viewer or the preview in the window's picture view, which zooms, fits the window and goes back with its own keys, said as it opens; a terminal has no picture view.",
        Viewer,
        &[],
        &["enter"],
    ),
    command(
        ids::VIEWER_LEFT,
        "Previous token",
        "Moves to the token before, or the byte before in hex mode, and says it.",
        Viewer,
        &["left"],
        &["left"],
    ),
    command(
        ids::VIEWER_RIGHT,
        "Next token",
        "Moves to the next token, or the next byte in hex mode, and says it.",
        Viewer,
        &["right"],
        &["right"],
    ),
    command(
        ids::VIEWER_WRAP,
        "Wrap lines",
        "Wraps long lines at the screen's width, or stops wrapping.",
        Viewer,
        &["w"],
        &["w"],
    ),
    command(
        ids::VIEWER_LINE_NUMBERS,
        "Line numbers",
        "Shows or hides the number of each line.",
        Viewer,
        &["l"],
        &["l"],
    ),
    command(
        ids::VIEWER_JUMP,
        "Go to line",
        "Asks for a line, an offset or a percent, and goes there.",
        Viewer,
        &["g", "ctrl+g"],
        &["g", "ctrl+g"],
    ),
    command(
        ids::VIEWER_SEARCH,
        "Search in file",
        "Asks for text, quoted text or hex bytes, and finds it after the cursor.",
        Viewer,
        &["/", "f7"],
        &["/", "f7"],
    ),
    command(
        ids::VIEWER_SEARCH_BACK,
        "Search backward",
        "Asks for text and finds it before the cursor.",
        Viewer,
        &["?"],
        &["?"],
    ),
    command(
        ids::VIEWER_NEXT_MATCH,
        "Next match",
        "Goes to the next match of the last search.",
        Viewer,
        &["n"],
        &["n"],
    ),
    command(
        ids::VIEWER_PREVIOUS_MATCH,
        "Previous match",
        "Goes to the match before, of the last search.",
        Viewer,
        &["p"],
        &["p"],
    ),
    command(
        ids::VIEWER_HEX,
        "Hex mode",
        "Switches between the text and rows of bytes.",
        Viewer,
        &["h"],
        &["h"],
    ),
    command(
        ids::VIEWER_BYTE,
        "Say byte",
        "Says the byte at the cursor in hex and as a character.",
        Viewer,
        &["b"],
        &["b"],
    ),
    command(
        ids::VIEWER_READ_MORE,
        "Read more",
        "Reads further into a file larger than the viewer keeps.",
        Viewer,
        &["shift+r"],
        &["shift+r"],
    ),
    command(
        ids::VIEWER_RELOAD,
        "Reload file",
        "Reads the file again from its place.",
        Viewer,
        &["ctrl+r"],
        &["ctrl+r"],
    ),
    command(
        ids::VIEWER_FOLLOW,
        "Follow file",
        "Goes to the end and stays there as the file grows, or stops.",
        Viewer,
        &["f"],
        &["f"],
    ),
    command(
        ids::VIEWER_NEXT_FILE,
        "Next file",
        "Shows the next file of the folder in the viewer.",
        Viewer,
        &["alt+n"],
        &["alt+n"],
    ),
    command(
        ids::VIEWER_PREVIOUS_FILE,
        "Previous file",
        "Shows the file before in the viewer.",
        Viewer,
        &["alt+p"],
        &["alt+p"],
    ),
    command(
        ids::VIEWER_SHOW_IN_FOLDER,
        "Show in folder",
        "Closes the viewer with the file's row focused in its folder.",
        Viewer,
        &[],
        &[],
    ),
    command(
        ids::VIEWER_COPY_PATH,
        "Copy viewed file's path",
        "Puts the viewed file's full path on the system clipboard.",
        Viewer,
        &[],
        &[],
    ),
    command(
        ids::VIEWER_COPY_NAME,
        "Copy viewed file's name",
        "Puts the viewed file's name on the system clipboard.",
        Viewer,
        &[],
        &[],
    ),
    command(
        ids::VIEWER_TOKEN_KIND,
        "Say token kind",
        "Says what the token at the cursor is, such as a keyword or a function name.",
        Viewer,
        &["k"],
        &["k"],
    ),
    command(
        ids::VIEWER_LINE_KINDS,
        "Say line by kind",
        "Says the kinds of token on the cursor's line, in order.",
        Viewer,
        &["shift+k"],
        &["shift+k"],
    ),
    command(
        ids::VIEWER_OUTLINE,
        "Outline",
        "Lists the file's symbols, to go to one.",
        Viewer,
        &["o"],
        &["o"],
    ),
    command(
        ids::VIEWER_NEXT_SYMBOL,
        "Next symbol",
        "Goes to the next function, type or heading.",
        Viewer,
        &["s"],
        &["s"],
    ),
    command(
        ids::VIEWER_PREVIOUS_SYMBOL,
        "Previous symbol",
        "Goes to the function, type or heading before.",
        Viewer,
        &["shift+s"],
        &["shift+s"],
    ),
    command(
        ids::VIEWER_BRACKET,
        "Matching bracket",
        "Goes to the bracket that matches the one at the cursor.",
        Viewer,
        &["m"],
        &["m"],
    ),
    command(
        ids::VIEWER_SKIP_COMMENT,
        "Skip comment",
        "Goes to the next line of code after a comment.",
        Viewer,
        &["c"],
        &["c"],
    ),
    command(
        ids::VIEWER_INDENT,
        "Say indent",
        "Says the indent level of the cursor's line.",
        Viewer,
        &["i"],
        &["i"],
    ),
    command(
        ids::VIEWER_INDENT_NEXT,
        "Next at this indent",
        "Goes to the next line at the same indent, within the block.",
        Viewer,
        &[],
        &[],
    ),
    command(
        ids::VIEWER_INDENT_PREVIOUS,
        "Previous at this indent",
        "Goes to the line before at the same indent, within the block.",
        Viewer,
        &[],
        &[],
    ),
    command(
        ids::VIEWER_INDENT_PARENT,
        "Up an indent level",
        "Goes to the line before with less indent.",
        Viewer,
        &[],
        &[],
    ),
    command(
        ids::VIEWER_INDENT_CHILD,
        "Into the next indent",
        "Goes to the next line with more indent, inside this one.",
        Viewer,
        &[],
        &[],
    ),
    command(
        ids::VIEWER_CONTEXT,
        "Say context",
        "Says the function and the blocks the cursor is in.",
        Viewer,
        &["x"],
        &["x"],
    ),
    command(
        ids::QUICK_VIEW,
        "Quick view",
        "Turns the other panel into a live preview of the file under the cursor, or back to its files.",
        Global,
        &["shift+f3"],
        &["shift+f3"],
    ),
    command(
        ids::PREVIEW_FILE,
        "Preview",
        "Shows the focused file in the quick view at once, turning it on: sound and video through ffprobe and a PDF's text through pdftotext, which run by themselves only when auto-preview is on.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::OPEN_IN_TEXTWEAVER,
        "Open in textweaver",
        "Hands the quick view's file to textweaver for full reading with speech, when it is installed.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::PREVIEW_LEAVE,
        "Leave the preview",
        "Goes back to the file panel, the cursor on its row.",
        Preview,
        &["escape", "tab"],
        &["escape", "tab"],
    ),
    command(
        ids::PREVIEW_NEXT_HEADING,
        "Next heading",
        "Goes to the next heading below, its level said.",
        Preview,
        &["h"],
        &["h"],
    ),
    command(
        ids::PREVIEW_PREVIOUS_HEADING,
        "Previous heading",
        "Goes to the heading above, its level said.",
        Preview,
        &["shift+h"],
        &["shift+h"],
    ),
    command(
        ids::PREVIEW_NEXT_PARAGRAPH,
        "Next paragraph",
        "Goes to the next paragraph; a table or a code block is one.",
        Preview,
        &["ctrl+down"],
        &["ctrl+down"],
    ),
    command(
        ids::PREVIEW_PREVIOUS_PARAGRAPH,
        "Previous paragraph",
        "Goes to the paragraph above, or the start of this one.",
        Preview,
        &["ctrl+up"],
        &["ctrl+up"],
    ),
    command(
        ids::PREVIEW_NEXT_TABLE,
        "Next table",
        "Goes to the next table, its rows and columns said; the cell moves start on its first cell.",
        Preview,
        &["t"],
        &["t"],
    ),
    command(
        ids::PREVIEW_PREVIOUS_TABLE,
        "Previous table",
        "Goes to the table above, its rows and columns said.",
        Preview,
        &["shift+t"],
        &["shift+t"],
    ),
    command(
        ids::PREVIEW_CELL_LEFT,
        "Cell to the left",
        "In a table, the cell to the left, said with its header.",
        Preview,
        &["left"],
        &["left"],
    ),
    command(
        ids::PREVIEW_CELL_RIGHT,
        "Cell to the right",
        "In a table, the cell to the right, said with its header.",
        Preview,
        &["right"],
        &["right"],
    ),
    command(
        ids::PREVIEW_CELL_UP,
        "Cell above",
        "In a table, the cell above, said with its header.",
        Preview,
        &["shift+up"],
        &["shift+up"],
    ),
    command(
        ids::PREVIEW_CELL_DOWN,
        "Cell below",
        "In a table, the cell below, said with its header.",
        Preview,
        &["shift+down"],
        &["shift+down"],
    ),
    command(
        ids::PREVIEW_LINKS,
        "Links in the preview",
        "Lists the preview's links, its text first and where it goes after, to go to one.",
        Preview,
        &["l"],
        &["l"],
    ),
    command(
        ids::PREVIEW_NEXT_LINK,
        "Next link",
        "Goes to the next link, said with where it goes.",
        Preview,
        &["shift+l"],
        &["shift+l"],
    ),
    command(
        ids::PREVIEW_PREVIOUS_LINK,
        "Previous link",
        "Goes to the link before, said with where it goes.",
        Preview,
        &["ctrl+l"],
        &["ctrl+l"],
    ),
    command(
        ids::PREVIEW_OPEN_LINK,
        "Open link",
        "Opens the web or mail address of the link on this line in the browser or the mail program, asked first; never a file.",
        Preview,
        &["enter"],
        &["enter"],
    ),
    command(
        ids::PREVIEW_FIND,
        "Find in the preview",
        "Asks for text and finds it in the preview, ignoring case, the count said.",
        Preview,
        &["/"],
        &["/"],
    ),
    command(
        ids::PREVIEW_NEXT_MATCH,
        "Next match in the preview",
        "Goes to the next match of the last find in the preview.",
        Preview,
        &["n"],
        &["n"],
    ),
    command(
        ids::PREVIEW_PREVIOUS_MATCH,
        "Previous match in the preview",
        "Goes to the match before, of the last find in the preview.",
        Preview,
        &["p"],
        &["p"],
    ),
    command(
        ids::PREVIEW_NEXT_FILE,
        "Next file in the preview",
        "Shows the panel's next file in the preview without leaving it; the panel's cursor follows.",
        Preview,
        &["alt+n"],
        &["alt+n"],
    ),
    command(
        ids::PREVIEW_PREVIOUS_FILE,
        "Previous file in the preview",
        "Shows the panel's file before in the preview without leaving it; the panel's cursor follows.",
        Preview,
        &["alt+p"],
        &["alt+p"],
    ),
    // The folder tree (alpha 6, lane TA; reserved by lane P6): its key
    // where the plan promised it, and the tree's own layer, looked up
    // before a list's (spike S8, ruling R14).
    command(
        ids::VIEW_TREE,
        "Folder tree",
        "Shows or hides the folder tree beside the panels.",
        Global,
        &[],
        &["ctrl+shift+e"],
    ),
    command(
        ids::TREE_EXPAND,
        "Open in the tree",
        "In the folder tree, opens the focused folder; pressed again, goes to its first folder.",
        Tree,
        &["right"],
        &["right"],
    ),
    command(
        ids::TREE_COLLAPSE,
        "Close in the tree",
        "In the folder tree, closes the focused folder; pressed again, goes to its parent.",
        Tree,
        &["left"],
        &["left"],
    ),
    command(
        ids::TREE_SHOW_IN_PANEL,
        "Show in the panel",
        "In the folder tree, shows the focused folder in the active panel.",
        Tree,
        &["enter"],
        &["enter"],
    ),
    command(
        ids::TREE_COPY_INTO,
        "Copy into this folder",
        "In the folder tree, copies the active panel's marked entries into the focused folder.",
        Tree,
        &["f5"],
        &["f5"],
    ),
    command(
        ids::TREE_MOVE_INTO,
        "Move into this folder",
        "In the folder tree, moves the active panel's marked entries into the focused folder.",
        Tree,
        &["f6"],
        &["f6"],
    ),
    // Keys (W3k): Change key and the Keys list.
    command(
        ids::KEYS_LIST,
        "Keys list",
        "Lists every command with its keys in both columns; type to narrow it, and change any key.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::KEYS_PRESET,
        "Key presets",
        "Chooses a set of keys modeled on another file manager; your own keys stay on top.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::KEYS_RESET_ALL,
        "Reset all keys",
        "Takes every change of yours out of keymap.toml, after asking; the preset stays.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::KEYS_SINGLE_LETTERS,
        "Single letters",
        "Chooses what a key without Control or Alt does in a panel: jump to a name, run a command, or nothing.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::KEYS_CHANGE,
        "Change a key",
        "Waits for a command's new key, says it back, and says what it already does.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::PLUGINS,
        "Manage plugins",
        "Lists the plugins and scripts with their state; each is enabled after its question, or disabled.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::PLUGINS_EXAMPLES,
        "Get example plugins",
        "Downloads the example plugins after a question that says their size and license; nothing is enabled.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::COMPONENTS_MANAGE,
        "Manage optional components",
        "Lists the optional components with their state, size and license, to download, verify or remove one.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::TOOLS_LIST,
        "Tools list",
        "Lists each helper program diroxide can use, its version and where it was found, or what it would download and how to install it.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::WATCHED_FOLDERS,
        "Watched folders",
        "Lists the tasks that watch a folder, one a row with what it did today; a task's actions turn it on or off, pause it, preview it, show its log and put failed files back.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::COMPONENTS_FIRST_RUN,
        "Ask first-run choices again",
        "Opens the first-run list of optional components now, nothing chosen.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::YES,
        "Yes",
        "Answers yes to the question.",
        Dialog,
        &["y"],
        &["y"],
    ),
    command(
        ids::NO,
        "No",
        "Answers no to the question.",
        Dialog,
        &["n"],
        &["n"],
    ),
    command(
        ids::ACCEPT,
        "Accept",
        "Chooses the focused answer.",
        Dialog,
        &["enter"],
        &["enter"],
    ),
    // Tabs (alpha 5, lane TB): each tab keeps its own place, sort,
    // filter, columns, selection, cursor and history.
    command(
        ids::TAB_NEW,
        "New tab",
        "Opens a new tab in this panel, a copy of the current one.",
        Panel,
        &["ctrl+t"],
        &["ctrl+t"],
    ),
    command(
        ids::TAB_NEW_FOCUSED,
        "New tab for the focused folder",
        "Opens the focused folder in a new tab of this panel.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TAB_CLOSE,
        "Close tab",
        "Closes the current tab; a locked tab asks first, and the last tab stays open.",
        Panel,
        &["ctrl+w"],
        &["ctrl+w"],
    ),
    command(
        ids::TAB_CLOSE_OTHERS,
        "Close other tabs",
        "Closes this panel's other tabs, keeping the locked ones.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TAB_UNDO_CLOSE,
        "Undo close tab",
        "Brings back the tab closed last, in this session.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TAB_NEXT,
        "Next tab",
        "Goes to this panel's next tab.",
        Panel,
        &[],
        &["ctrl+tab"],
    ),
    command(
        ids::TAB_PREVIOUS,
        "Previous tab",
        "Goes to this panel's previous tab.",
        Panel,
        &[],
        &["ctrl+shift+tab"],
    ),
    command(
        ids::TAB_LIST,
        "Tab list",
        "Lists this panel's tabs, name first, to go to one.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TAB_MOVE_LEFT,
        "Move tab left",
        "Moves the current tab one place toward the first.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TAB_MOVE_RIGHT,
        "Move tab right",
        "Moves the current tab one place toward the last.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TAB_GO_1,
        "Go to tab 1",
        "Goes to this panel's first tab.",
        Panel,
        &[],
        &["alt+1"],
    ),
    command(
        ids::TAB_GO_2,
        "Go to tab 2",
        "Goes to this panel's second tab.",
        Panel,
        &[],
        &["alt+2"],
    ),
    command(
        ids::TAB_GO_3,
        "Go to tab 3",
        "Goes to this panel's third tab.",
        Panel,
        &[],
        &["alt+3"],
    ),
    command(
        ids::TAB_GO_4,
        "Go to tab 4",
        "Goes to this panel's fourth tab.",
        Panel,
        &[],
        &["alt+4"],
    ),
    command(
        ids::TAB_GO_5,
        "Go to tab 5",
        "Goes to this panel's fifth tab.",
        Panel,
        &[],
        &["alt+5"],
    ),
    command(
        ids::TAB_GO_6,
        "Go to tab 6",
        "Goes to this panel's sixth tab.",
        Panel,
        &[],
        &["alt+6"],
    ),
    command(
        ids::TAB_GO_7,
        "Go to tab 7",
        "Goes to this panel's seventh tab.",
        Panel,
        &[],
        &["alt+7"],
    ),
    command(
        ids::TAB_GO_8,
        "Go to tab 8",
        "Goes to this panel's eighth tab.",
        Panel,
        &[],
        &["alt+8"],
    ),
    command(
        ids::TAB_GO_9,
        "Go to tab 9",
        "Goes to this panel's ninth tab.",
        Panel,
        &[],
        &["alt+9"],
    ),
    command(
        ids::TAB_TO_OTHER,
        "Move tab to other panel",
        "Moves the current tab to the other panel, where it becomes current.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TAB_COPY_TO_OTHER,
        "Copy tab to other panel",
        "Opens a copy of the current tab in the other panel, where it becomes current.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TAB_LOCK,
        "Lock tab",
        "Locks or frees the current tab: closing a locked tab asks first, and a folder change opens a new tab.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TAB_PIN,
        "Pin tab",
        "Pins or frees the current tab: a pinned tab changes folder freely and remembers this folder as its base.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TAB_BASE,
        "Go to base folder",
        "Goes back to the pinned tab's base folder.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TAB_SAVE_SET,
        "Save tab set",
        "Saves both panels' tabs by a name, in the state folder.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::TAB_LOAD_SET,
        "Load tab set",
        "Lists the saved tab sets to load one in place of the open tabs.",
        Panel,
        &[],
        &[],
    ),
    // Reserved by the pre-wiring step (alpha 5, lane P5) for the app
    // lanes RA, SA, DA and LA; no default keys.
    command(
        ids::BATCH_RENAME,
        "Batch rename",
        "Renames the marked entries by rules, with a preview of every new name before anything changes.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::RENAME_ONE_BY_ONE,
        "Rename one by one",
        "Asks a new name for each marked entry in turn.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::RENAME_IN_EDITOR,
        "Edit names in editor",
        "In a batch rename, opens the new names in your text editor; the batch reads them back when it closes.",
        List,
        &[],
        &[],
    ),
    command(
        ids::RENAME_MAKE_UNIQUE,
        "Make names unique",
        "In a batch rename, numbers the new names that clash so every one is unique.",
        List,
        &[],
        &[],
    ),
    command(
        ids::RENAME_SKIP_PROBLEMS,
        "Skip problems",
        "In a batch rename, skips every row that has a problem; the others still rename.",
        List,
        &[],
        &[],
    ),
    command(
        ids::RENAME_NEXT_PROBLEM,
        "Next problem",
        "In a batch rename, goes to the next row with a problem.",
        List,
        &[],
        &[],
    ),
    command(
        ids::RENAME_PREVIOUS_PROBLEM,
        "Previous problem",
        "In a batch rename, goes to the row with a problem before this one.",
        List,
        &[],
        &[],
    ),
    command(
        ids::RENAME_SAY_BOTH,
        "Say both names",
        "In a batch rename, says the focused row's old and new names in full, hidden characters spelled out.",
        List,
        &[],
        &[],
    ),
    command(
        ids::RENAME_NEXT_PASS,
        "Next pass",
        "In a batch rename, applies these rules in memory and starts another set of rules on the result.",
        List,
        &[],
        &[],
    ),
    command(
        ids::RENAME_PRESETS,
        "Rename presets",
        "In a batch rename, lists the saved rule sets to load, save or delete one.",
        List,
        &[],
        &[],
    ),
    command(
        ids::COMPARE_FOLDERS,
        "Compare folders",
        "Compares this panel's folder with the other panel's, by names, size and time, or contents.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SYNCHRONIZE,
        "Synchronize",
        "Plans what to copy, replace and trash so the two panels' folders match, and shows the plan before anything changes.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SYNC_TOWARD_HERE,
        "Copy toward this panel",
        "In a synchronize plan, makes the focused row copy toward this panel.",
        List,
        &[],
        &[],
    ),
    command(
        ids::SYNC_TOWARD_THERE,
        "Copy toward other panel",
        "In a synchronize plan, makes the focused row copy toward the other panel.",
        List,
        &[],
        &[],
    ),
    command(
        ids::COMPARE_AGAIN,
        "Compare again",
        "In a folder compare or a synchronize plan, compares the folders again with the options as they are now.",
        List,
        &[],
        &[],
    ),
    command(
        ids::FIND_DUPLICATES,
        "Find duplicates",
        "Finds files with the same contents in this folder, the marked entries or both panels.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::DUPS_KEEP,
        "Choose copies to keep",
        "In the duplicates, marks every copy but one in each group: the oldest, the newest, or another rule.",
        List,
        &[],
        &[],
    ),
    command(
        ids::FLAT_VIEW,
        "Flat view",
        "Lists every file below this panel's folder in one list, or turns that list off.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::COLLECTIONS,
        "Collections",
        "Lists your collections and saved searches, each to open as a list.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::RECENT_FILES,
        "Recent files",
        "Lists the files you opened or edited lately, newest first.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::SAVE_AS_COLLECTION,
        "Save as collection",
        "Saves the list on the screen, or this panel's marked entries, as a collection by a name.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::COLLECT,
        "Collect",
        "Adds the marked entries, or the focused one, to the default collection.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::COLLECTION_REMOVE_MISSING,
        "Remove missing items",
        "In a collection, takes out the items that are gone; no file is touched.",
        List,
        &[],
        &[],
    ),
    command(
        ids::RECENT_CLEAR,
        "Clear recent files",
        "Forgets every recent file; no file is touched.",
        List,
        &[],
        &[],
    ),
    // Reserved by the contract step (alpha 6, lane P6) for the app lanes
    // of stages 3 to 5, none with a default key; each says "Not built
    // yet: NAME." until its lane fills it. The folder tree's own
    // commands, with their keys, are with the tree's layer above.
    command(
        ids::TREE_FOCUS,
        "Go to the folder tree",
        "Moves the focus into the folder tree, showing it first.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::TASKS_LIST,
        "Tasks",
        "Lists the saved tasks, each with its kind and its places.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::TASKS_SAVE,
        "Save as task",
        "Saves the open synchronize plan or batch rename as a task by a name.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::TASKS_NEW,
        "New task",
        "In the Tasks list, makes a task from an empty form.",
        List,
        &[],
        &[],
    ),
    command(
        ids::TASKS_EDIT,
        "Edit task",
        "In the Tasks list, opens the focused task's form.",
        List,
        &[],
        &[],
    ),
    command(
        ids::TASKS_RUN,
        "Run task",
        "In the Tasks list, runs the focused task after its question.",
        List,
        &[],
        &[],
    ),
    command(
        ids::TASKS_DRY_RUN,
        "Dry run task",
        "In the Tasks list, lists what the focused task would change, and changes nothing.",
        List,
        &[],
        &[],
    ),
    command(
        ids::TASKS_RUNS,
        "Task runs",
        "In the Tasks list, lists the focused task's runs, newest first.",
        List,
        &[],
        &[],
    ),
    command(
        ids::TASKS_SCHEDULE,
        "Schedule line",
        "In the Tasks list, shows a line that runs the focused task on a schedule; nothing is registered.",
        List,
        &[],
        &[],
    ),
    command(
        ids::SCRIPT_SAVE,
        "Save as script",
        "Saves the open plan or the focused task as a script that changes nothing until it is started to run.",
        Global,
        &[],
        &[],
    ),
    command(
        ids::FILE_EXTENDED,
        "Extended attributes",
        "Lists the focused entry's extended attributes, or its streams on Windows.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::EXTENDED_ADD,
        "Add attribute",
        "In the extended attributes, adds an item by its name and value.",
        List,
        &[],
        &[],
    ),
    command(
        ids::EXTENDED_EDIT,
        "Edit attribute value",
        "In the extended attributes, changes the focused item's value.",
        List,
        &[],
        &[],
    ),
    command(
        ids::EXTENDED_REMOVE,
        "Remove attribute",
        "In the extended attributes, removes the focused item after a question.",
        List,
        &[],
        &[],
    ),
    command(
        ids::EDIT_TAGS,
        "Edit tags",
        "Edits the tags of the focused or marked audio files; the old files go to the trash.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::LABELS_AS_TEXT,
        "Edit labels as text",
        "Opens the marked entries' labels in your text editor, one line a file.",
        Panel,
        &[],
        &[],
    ),
    command(
        ids::DUPS_LINK,
        "Link duplicates",
        "In the duplicates, replaces the marked copies with links to the ones kept.",
        List,
        &[],
        &[],
    ),
    command(
        ids::DUPS_DELETE_FOR_GOOD,
        "Delete copies for good",
        "In the duplicates, deletes the marked copies for good, after you type their count.",
        List,
        &[],
        &[],
    ),
];

/// Names kept for the commands of later alphas, so no command of this one
/// takes them in the palette: the name, and the alpha that brings it.
pub const RESERVED_NAMES: [(&str, &str); 1] = [("hot folder", "a later alpha")];

/// A built-in command by id.
pub fn info(id: &CommandId) -> Option<&'static CommandInfo> {
    CATALOG.iter().find(|info| &info.id == id)
}

/// A command's name, or its id when it is not built in.
pub fn name_of(id: &CommandId) -> String {
    info(id).map_or_else(|| id.to_string(), |info| info.name.to_owned())
}

/// The sort commands and their keys, in the Sort list's order.
pub const SORT_COMMANDS: [(CommandId, SortKey); 11] = [
    (ids::SORT_NAME, SortKey::Name),
    (ids::SORT_EXTENSION, SortKey::Extension),
    (ids::SORT_SIZE, SortKey::Size),
    (ids::SORT_MODIFIED, SortKey::Modified),
    (ids::SORT_CREATED, SortKey::Created),
    (ids::SORT_ACCESSED, SortKey::Accessed),
    (ids::SORT_KIND, SortKey::Kind),
    (ids::SORT_ATTRIBUTES, SortKey::Attributes),
    (ids::SORT_OWNER, SortKey::Owner),
    (ids::SORT_LABEL, SortKey::Label),
    (ids::SORT_UNSORTED, SortKey::Unsorted),
];

/// The sort key a sort command chooses.
pub fn sort_key_for(command: &CommandId) -> Option<SortKey> {
    SORT_COMMANDS
        .iter()
        .find(|(id, _)| id == command)
        .map(|(_, key)| key.clone())
}

/// The command that chooses a sort key.
pub fn sort_command_for(key: &SortKey) -> Option<CommandId> {
    SORT_COMMANDS
        .iter()
        .find(|(_, k)| k == key)
        .map(|(id, _)| id.clone())
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The Sort list (plan section 5.2): every panel sort key, the current
/// one marked "current" with its direction said, the focus on it. Each
/// row's id is its sort command, so Enter runs it, and the same choice
/// again reverses the direction.
pub fn sort_list(current: &SortSpec) -> ListModel {
    let rows = SORT_COMMANDS
        .iter()
        .map(|(id, key)| {
            let row = ListRow::new(id.as_str(), capitalized(&key.word()));
            if *key == current.key {
                let direction = key.direction_words(current.direction);
                if direction.is_empty() {
                    row.with_details(["current"])
                } else {
                    row.with_details(["current".to_owned(), direction.to_owned()])
                }
            } else {
                row
            }
        })
        .collect();
    let mut list = ListModel::new("Sort by").with_rows(rows);
    if let Some(id) = sort_command_for(&current.key) {
        list.focus_id(id.as_str());
    }
    list.set_help("Up and Down choose, Enter sorts, the same key again reverses, Escape closes.");
    list
}

/// Writes a command in the text form the banks and `diro run` share: the
/// id, then each argument as `name=value`. Core's `Display` for
/// [`Command`] is the one definition (the alpha.2 contract step); this
/// stays for the Wave 1 callers.
pub fn command_text(command: &Command) -> String {
    command.to_string()
}

/// Reads a command from its text form (see [`command_text`]), through
/// [`Command::parse_text`]. The error says what is wrong in words, meaning
/// first: "Not a command id: File.Copy".
pub fn parse_command_text(text: &str) -> Result<Command, String> {
    Command::parse_text(text).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use diroxide_core::format::within_cells;
    use diroxide_core::{ArgValue, Key, KeyCode, Place, SortDirection};
    use std::collections::HashSet;

    #[test]
    fn every_id_is_valid_and_unique() {
        let mut seen = HashSet::new();
        for info in &CATALOG {
            assert!(CommandId::is_valid(info.id.as_str()), "{}", info.id);
            assert!(seen.insert(info.id.clone()), "duplicate {}", info.id);
            assert!(
                !info.name.is_empty() && info.help.ends_with('.'),
                "{}",
                info.id
            );
        }
    }

    /// Whether text names a key literally, which a rebinding would make
    /// untrue.
    fn names_a_key(text: &str) -> bool {
        let fixed = ["Ctrl+", "Alt+", "Shift+", "Cmd+"];
        let words = ["Escape", "Enter", "Tab", "Backspace", "Insert", "Space"];
        fixed.iter().any(|f| text.contains(f))
            || text.split(|c: char| !c.is_alphanumeric()).any(|w| {
                words.contains(&w)
                    || (w.len() <= 3 && w.starts_with('F') && w[1..].parse::<u8>().is_ok())
            })
    }

    #[test]
    fn no_help_sentence_names_a_key() {
        for info in &CATALOG {
            assert!(!names_a_key(info.help), "{}: {}", info.id, info.help);
        }
        for info in diroxide_config::SCHEMA.iter() {
            assert!(!names_a_key(info.help), "{}: {}", info.key, info.help);
        }
        assert!(names_a_key("Press F5 now"));
        assert!(!names_a_key("Enters the folder"));
    }

    #[test]
    fn reserved_names_are_left_free() {
        for (name, _) in RESERVED_NAMES {
            for info in &CATALOG {
                assert!(!info.name.to_lowercase().contains(name), "{}", info.id);
                assert!(!info.help.to_lowercase().contains(name), "{}", info.id);
            }
        }
    }

    #[test]
    fn default_keys_parse_and_never_use_insert() {
        for info in &CATALOG {
            for keys in [info.terminal, info.gui] {
                for text in keys {
                    let key = Key::parse(text).unwrap_or_else(|e| panic!("{}: {e}", info.id));
                    assert!(key.code != KeyCode::Insert, "{}", info.id);
                }
            }
            assert_eq!(info.palette_only, info.terminal.is_empty(), "{}", info.id);
        }
    }

    #[test]
    fn names_fit_a_braille_line_with_their_key() {
        for info in &CATALOG {
            assert!(info.name.chars().count() <= 30, "{}", info.name);
            let row = format!("{}, Ctrl+Shift+F10", info.name);
            assert!(within_cells(&row, info.name), "{row}");
        }
        assert_eq!(name_of(&ids::COPY), "Copy to other panel");
        assert_eq!(name_of(&CommandId::from_static("x.y")), "x.y");
    }

    #[test]
    fn the_phase_0_keys_that_were_decided_away_are_gone() {
        for info in &CATALOG {
            for text in info.terminal.iter().chain(info.gui) {
                let key = Key::parse(text).unwrap();
                for gone in ["f10", "ctrl+i", "ctrl+h", "ctrl+shift+s"] {
                    if key == Key::parse(gone).unwrap() {
                        let allowed = (gone == "f10" && info.id == ids::MENU)
                            || (gone == "ctrl+shift+s" && info.id == ids::SORT_LIST);
                        assert!(allowed, "{} still has {gone}", info.id);
                    }
                }
            }
        }
        let quit = info(&ids::QUIT).unwrap();
        assert_eq!(quit.terminal, &["ctrl+q"]);
        assert_eq!(info(&ids::SAY_STATUS).unwrap().terminal, &["ctrl+d"]);
        assert_eq!(info(&ids::DETAILS).unwrap().gui, &["alt+enter"]);
    }

    #[test]
    fn the_sort_list_marks_the_current_key_and_its_direction() {
        let list = sort_list(&SortSpec::by(SortKey::Size));
        assert_eq!(list.title(), "Sort by");
        assert_eq!(
            list.announce_focus(),
            "Size, current, largest first, 3 of 11"
        );
        assert_eq!(list.rows()[0].spoken(), "Name");
        let reversed = SortSpec {
            direction: SortDirection::Ascending,
            ..SortSpec::by(SortKey::Size)
        };
        assert!(
            sort_list(&reversed)
                .announce_focus()
                .contains("smallest first")
        );
        assert_eq!(
            sort_list(&SortSpec::by(SortKey::Unsorted)).announce_focus(),
            "The folder's own order, current, 11 of 11"
        );
        for (id, key) in &SORT_COMMANDS {
            assert_eq!(sort_key_for(id).as_ref(), Some(key));
            assert!(info(id).is_some(), "{id}");
        }
        assert_eq!(sort_key_for(&ids::COPY), None);
    }

    #[test]
    fn the_command_text_form_reads_back() {
        let place = Place::parse(if cfg!(windows) {
            r"D:\My Backup"
        } else {
            "/my backup"
        })
        .unwrap();
        let command = Command::new(ids::COPY)
            .with_arg("dest", ArgValue::Place(place.clone()))
            .with_arg("count", ArgValue::Number(3))
            .with_arg("keep_dates", ArgValue::Flag(false))
            .with_arg("note", ArgValue::Text("say \"hi\"".into()))
            .with_arg("plain", ArgValue::Text("12".into()));
        let text = command_text(&command);
        assert_eq!(parse_command_text(&text).unwrap(), command, "{text}");
        assert!(text.starts_with("file.copy count=3 dest=\""), "{text}");
        assert!(text.contains(" plain=\"12\""), "{text}");
        for info in &CATALOG {
            let c = Command::new(info.id.clone());
            assert_eq!(parse_command_text(&command_text(&c)).unwrap(), c);
        }
        assert_eq!(
            parse_command_text("File.Copy").unwrap_err(),
            "Not a command id: File.Copy"
        );
        assert_eq!(
            parse_command_text("file.copy dest").unwrap_err(),
            "No value for dest: write dest=value"
        );
        assert_eq!(
            parse_command_text("file.copy note=\"open").unwrap_err(),
            "a quotation mark is not closed"
        );
        assert!(parse_command_text("   ").is_err());
    }
}
