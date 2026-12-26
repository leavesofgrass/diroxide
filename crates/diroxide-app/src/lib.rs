//! The app core of diroxide: it holds every panel, job and dialog, turns
//! keys into commands, dispatches commands, and returns [`Effect`]s for a
//! frontend and the [`Runtime`] to carry out. Frontends draw and announce;
//! a feature exists when the core has it. Tests drive the core without a
//! terminal or the GUI.
//!
//! A frontend's loop is three steps: hand each key to [`App::handle`],
//! give the effects to [`Runtime::carry_out`] (which does the I/O and
//! returns what to draw and say), and feed [`Runtime::poll`]'s events back
//! to [`App::handle`]. [`startup::load`] reads what the app starts with,
//! and [`startup::local_clock`] gives dates in local time.
//!
//! Module owners after Phase 0: W1c owns `commands`, `keymap`, `menu`,
//! `palette`, `settings`, `entry` and `messages`; W1d owns the rest
//! (`app`, `panel`, `dialog`, `jobs`, `runtime`, `request`, `startup`,
//! `state`); later waves add their own files: W2d owns `viewer`, W2e owns
//! `quickview`; W2f wires the archives (`archives`), the viewer, the quick
//! view and the alpha.2 dialogs; W3l owns `labels`, `bookmarks` and
//! `views` (the label, bookmark and folder-view stores and the History
//! list) and their wiring in `app`.
//!
//! [`Effect`]: diroxide_core::Effect

// The access rows, Change time and Change owner (alpha 4, lane AP).
pub mod access;
// What a Move into a zip does to its sources, for the program and the
// command line (alpha 7, lane AR2).
pub mod add_sources;
pub mod app;
pub mod archives;
pub mod bookmarks;
// The custom columns: fields' keys, regex and plugin columns (alpha 4,
// lane MA).
pub mod columns;
pub mod commands;
// Optional components in the app (W4d).
pub mod components;
// Conversions in the app and the command line (alpha 4, lane AW).
pub mod conversions;
// The Encryption submenu's words and requests (alpha 4, lane AE).
pub mod crypt;
// The details view's reading and words (alpha 4, lane VA).
pub mod details;
pub mod dialog;
pub mod entry;
pub mod jobs;
pub mod keymap;
pub mod labels;
// A list in a panel, over its folder: a plugin's or a built-in one (alpha
// 7, lane LP1).
pub mod list_over;
pub mod menu;
// The metadata commands' requests, answers and words (alpha 4, lane MA).
pub mod messages;
pub mod metadata;
pub mod palette;
pub mod panel;
// The photo helpers (alpha 4, lane AP).
pub mod photos;
// Read text in picture, through Tesseract (alpha 4, lane VA).
pub mod picture_text;
// Plugins and script commands in the app (W4d).
pub mod plugins;
pub mod quickview;
pub mod request;
pub mod runtime;
pub mod settings;
pub mod startup;
pub mod state;
// Tabs: their words and the saved tab sets (alpha 5, lane TB).
pub mod tabs;
// Reserved for alpha 5's app lanes by the pre-wiring step (lane P5):
// each lane's requests and notes (RA, SA, DA, LA).
pub mod dups_ui;
pub mod lists;
pub mod rename_batch;
pub mod sync_ui;
// Reserved for alpha 6's app lanes by the contract step (lane P6): each
// lane's requests and notes (KA, TA, XA, GA), and the tree's model (TA).
pub mod extended_ui;
pub mod tags_ui;
pub mod tasks_ui;
// Test support, never used by the program: a runtime whose doors to the
// system start nothing, for this crate's tests and, through the
// `test-doors` feature, other crates' tests (lane NW).
#[cfg(any(test, feature = "test-doors"))]
pub mod test_doors;
pub mod tree;
// The Settings Tools page's rows (alpha 4, lane VA).
pub mod tools_page;
// Watch this folder (W3t).
pub mod tracker;
// Watched folders in the app and the command line (alpha 4, lane AW).
pub mod watched;
// File types in the app: the background check (alpha 4, lane TA).
pub mod typing;
pub mod viewer;
pub mod views;

/// The configuration types a frontend reads through the app: the terminal
/// crate may depend only on core, app and theme (`cargo xtask deps`), and
/// draws from [`App::settings`]. The GUI reads its own three settings
/// here too: which frontend starts, how it draws, and whether its menus
/// are native or lists (lane A4).
pub mod config {
    /// How the window gives the folder tree to a screen reader
    /// (`tree.roles`).
    pub use diroxide_config::settings::TreeRoles;
    pub use diroxide_config::{
        Frontend, Graphics, KeymapConfig, Layout, Menus, Paths, ScreenReaderMode, SecretEcho,
        Settings, SingleLetters,
    };
}

pub use app::{App, AppEvent, AppOptions, Clipboard};
pub use commands::{CATALOG, CommandInfo, Menu};
pub use dialog::{Answer, Dialog};
pub use jobs::JobTable;
pub use keymap::{Binding, Keymap, Lookup};
pub use panel::{Column, Panel};
pub use request::{AskId, Question, Reply, Request, Spawn, SpawnKind};
pub use runtime::{Handover, Launcher, OpenWithPrograms, Opener, Program, Runtime, SystemOpenWith};
pub use startup::Startup;
