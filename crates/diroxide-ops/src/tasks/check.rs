//! A saved task as a checked value (lane TK, commit 17): the task file's
//! keys read through serde into a [`SavedShape`], then checked into a
//! [`CheckedTask`], every problem a sentence that names the task first
//! ("Task photos-to-nas: there is missing."). A task with any problem
//! never plans and never runs.
//!
//! The config crate's `TaskConfig` reaches this module through
//! [`CheckedTask::from_serialized`], as a watched folder's does through
//! [`crate::hot::Task::from_serialized`], so the engine gains no
//! dependency on config. The literal path rules and the refused folders
//! are the watched folders' own ([`crate::hot::refuse`]), called, not
//! copied.
//!
//! What the checks hold to:
//!
//! - **The kinds are the one-plan kinds:** `synchronize`, `rename` and
//!   `trash`. A watched folder's kind is said to belong in Watched
//!   folders.
//! - **Places are literal and absolute,** or the word `panels`, which the
//!   caller fills when the task runs.
//! - **Keys of another kind are refused, not ignored:** a `to`, a
//!   `recipe`, or a `[run]` value that is not its default is a problem
//!   with its reason, so nothing in a saved task is silently dropped.
//! - **A rename recipe is the presets file's shape** (`pass`, `rule`,
//!   `compound_extensions`); any other key in `[rename]` is refused, and a
//!   recipe with no rules too.
//! - **A trash task needs a filter,** so it can never mean "everything".

use std::fmt::Write as _;

use diroxide_core::Place;
use diroxide_core::filter::Filter;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::hot::refuse::{Surroundings, literal_folder, refused};
use crate::hot::{TaskProblem, task::title as hot_title};
use crate::rename_rules::Recipe;
use crate::sync::SyncMode;

/// The keys a `[rename]` table may hold: the presets file's shape.
pub const RECIPE_KEYS: [&str; 2] = ["pass", "compound_extensions"];

/// A task file's keys as written, every word a string so a wrong one is
/// said in words. The config crate's `TaskConfig` has the same keys; the
/// tables a watched folder uses are kept whole, so a value that is not
/// its default can be refused instead of ignored.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case", deny_unknown_fields)]
pub struct SavedShape {
    /// The task's name, plain.
    pub name: String,
    /// What it does, in one sentence.
    pub about: String,
    /// `synchronize`, `rename` or `trash`.
    pub kind: String,
    /// A watched folder's recipe; refused here.
    pub recipe: Option<String>,
    /// A watched folder's script; refused here.
    pub script: Option<String>,
    /// A watched folder's plugin command; refused here.
    pub plugin: Option<String>,
    /// A watched folder's destination; refused here.
    pub to: Option<String>,
    /// `panels`, or absent for written places.
    pub places: Option<String>,
    /// The place a rename or trash works in; a synchronize's first side.
    pub here: Option<String>,
    /// A synchronize's other side.
    pub there: Option<String>,
    /// A synchronize's mode: `update-there`, `update-here`, `both-ways`,
    /// `mirror-there`, `mirror-here`.
    pub mode: Option<String>,
    /// A rename task's saved preset, by name.
    pub preset: Option<String>,
    /// A rename task's own recipe.
    pub rename: Option<toml::Table>,
    /// The filter a rename or trash task's files must pass.
    pub filter: Option<String>,
    /// What an unattended run does with a question: `stop`.
    pub on_question: Option<String>,
    /// `[trigger]`, kept whole.
    pub trigger: toml::Table,
    /// `[run]`, kept whole.
    pub run: toml::Table,
    /// `[say]`, kept whole.
    pub say: toml::Table,
}

/// What a saved task does.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TaskAction {
    /// Compares two places and runs the plan in this mode.
    Synchronize {
        /// The mode.
        mode: SyncMode,
    },
    /// Renames the files of a place that pass the filter.
    Rename {
        /// A saved preset, by name, resolved by the caller.
        preset: Option<String>,
        /// The task's own recipe, run after the preset's passes.
        recipe: Option<Recipe>,
    },
    /// Moves the files of a place that pass the filter to the trash.
    Trash,
}

impl TaskAction {
    /// The kind's word in the file: `synchronize`.
    pub fn word(&self) -> &'static str {
        match self {
            TaskAction::Synchronize { .. } => "synchronize",
            TaskAction::Rename { .. } => "rename",
            TaskAction::Trash => "trash",
        }
    }
}

/// Where a task's places come from.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TaskPlaces {
    /// Two literal places written in the task file: `here`, and `there`
    /// for a synchronize.
    Written(Box<Places>),
    /// Whatever the panels show when the task runs; a run with no panels
    /// (a shell) refuses in words.
    Panels,
}

/// The places a run uses, the panels filled in by the caller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    /// The place a rename or trash works in; a synchronize's first side.
    pub here: Place,
    /// A synchronize's other side.
    pub there: Option<Place>,
}

/// A task file's task, checked: what it does, where, and with what
/// filter. See the module documentation.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CheckedTask {
    /// The task's name, its file's plain stem: `photos-to-nas`.
    pub name: String,
    /// What it does, in one sentence.
    pub about: String,
    /// Where its places come from.
    pub places: TaskPlaces,
    /// What it does.
    pub action: TaskAction,
    /// The filter a rename or trash task's files must pass, as written.
    pub filter: Option<String>,
}

/// The defaults of a watched folder's tables, which a saved task does not
/// use: each key with its default as the config crate writes it.
fn defaults(table: &str) -> &'static [(&'static str, &'static str)] {
    match table {
        "trigger" => &[
            ("home", "\"\""),
            ("match", "[]"),
            ("settle", "\"2s\""),
            ("catch-up", "\"ask\""),
        ],
        "run" => &[
            ("after", "\"move\""),
            ("conflicts", "\"keep-both\""),
            ("parallel", "1"),
            ("retries", "3"),
            ("online-only", "\"skip\""),
        ],
        "say" => &[("announce", "\"summary\"")],
        _ => &[],
    }
}

/// Whether a value is the one written as `text` in TOML.
fn is_written_as(value: &toml::Value, text: &str) -> bool {
    toml::from_str::<toml::Table>(&format!("v = {text}"))
        .ok()
        .and_then(|table| table.get("v").cloned())
        .is_some_and(|default| &default == value)
}

/// Checks a word against a closed list, saying the list when it is not on
/// it: "mode cannot be sideways; use update-there, ... or mirror-here".
fn word<'a>(
    key: &str,
    value: &str,
    words: &[&'a str],
    problems: &mut Vec<String>,
) -> Option<&'a str> {
    if let Some(found) = words.iter().find(|w| **w == value) {
        return Some(found);
    }
    let list = match words.split_last() {
        Some((last, rest)) if !rest.is_empty() => format!("{} or {last}", rest.join(", ")),
        Some((last, _)) => (*last).to_owned(),
        None => String::new(),
    };
    problems.push(format!("{key} cannot be {value}; use {list}"));
    None
}

/// A literal folder, checked against the refused folders.
fn folder(
    key: &str,
    text: &str,
    around: &Surroundings,
    problems: &mut Vec<String>,
) -> Option<Place> {
    match literal_folder(key, text, around.style) {
        Ok(place) => {
            if let Some(words) = refused(key, &place, around) {
                problems.push(words);
                None
            } else {
                Some(place)
            }
        }
        Err(words) => {
            problems.push(words);
            None
        }
    }
}

/// Reads a `[rename]` table strictly as the engine's recipe. Every
/// problem is the rest of a sentence about the task.
pub fn recipe_of(table: &toml::Table) -> Result<Recipe, String> {
    if let Some(key) = table
        .keys()
        .find(|key| !RECIPE_KEYS.contains(&key.as_str()))
    {
        return Err(format!("rename.{key}: not a key. Use pass, rule"));
    }
    let recipe: Recipe =
        toml::Value::Table(table.clone())
            .try_into()
            .map_err(|error: toml::de::Error| {
                let cause = error.message().trim().trim_end_matches('.').to_owned();
                format!("rename could not be read: {cause}")
            })?;
    // A pass's own keys are the presets file's too.
    for pass in table
        .get("pass")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
    {
        if let Some(pass) = pass.as_table()
            && let Some(key) = pass
                .keys()
                .find(|k| !["rule", "counter"].contains(&k.as_str()))
        {
            return Err(format!("rename.pass.{key}: not a key. Use rule"));
        }
    }
    Ok(recipe)
}

impl CheckedTask {
    /// Checks a task as written, in this computer's surroundings. Every
    /// problem is said, not only the first; a task with any never runs.
    pub fn from_shape(shape: &SavedShape, around: &Surroundings) -> Result<Self, Vec<TaskProblem>> {
        let name = shape.name.trim();
        let who = if name.is_empty() { "unnamed" } else { name };
        let mut problems: Vec<String> = Vec::new();
        if name.is_empty() {
            problems.push("it has no name".to_owned());
        } else if !crate::convert::recipe::is_plain_id(name) {
            problems.push("its name may hold only letters, digits, - and _".to_owned());
        }
        let kind_text = shape.kind.trim();
        let kind = match kind_text {
            "convert" | "move" | "copy" | "script" | "plugin" | "tell" => {
                problems.push(format!(
                    "a {kind_text} task is a watched folder; see Watched folders"
                ));
                None
            }
            other => word(
                "kind",
                other,
                &["synchronize", "rename", "trash"],
                &mut problems,
            ),
        };
        let kind_word = kind.unwrap_or("this");

        // A watched folder's keys.
        for (key, value) in [
            ("recipe", &shape.recipe),
            ("script", &shape.script),
            ("plugin", &shape.plugin),
            ("to", &shape.to),
        ] {
            if value.is_some() && kind.is_some() {
                problems.push(format!("{key} is not used by a {kind_word} task"));
            }
        }
        for (table, values) in [
            ("trigger", &shape.trigger),
            ("run", &shape.run),
            ("say", &shape.say),
        ] {
            for (key, value) in values {
                if table == "trigger" && key == "kind" {
                    match value.as_str() {
                        Some("manual" | "folder") => {}
                        Some(other) => {
                            word("trigger kind", other, &["manual"], &mut problems);
                        }
                        None => problems.push("trigger kind must be a word".to_owned()),
                    }
                    continue;
                }
                let default = defaults(table)
                    .iter()
                    .find(|(k, _)| k == key)
                    .is_some_and(|(_, text)| is_written_as(value, text));
                if !default && kind.is_some() {
                    problems.push(format!("{table} {key} is not used by a {kind_word} task"));
                }
            }
        }

        // The places.
        let panels = match shape.places.as_deref().map(str::trim) {
            None => false,
            Some(text) => word("places", text, &["panels"], &mut problems).is_some(),
        };
        let wants_there = kind == Some("synchronize");
        let places = if panels {
            for (key, value) in [("here", &shape.here), ("there", &shape.there)] {
                if value.is_some() {
                    problems.push(format!("{key} is not used with places = panels"));
                }
            }
            Some(TaskPlaces::Panels)
        } else {
            let here = match &shape.here {
                Some(text) => folder("here", text, around, &mut problems),
                None => {
                    problems.push("here is missing; name a folder or places = panels".to_owned());
                    None
                }
            };
            let there = match (&shape.there, wants_there) {
                (Some(text), true) => folder("there", text, around, &mut problems),
                (None, true) => {
                    problems.push("there is missing; a synchronize needs two".to_owned());
                    None
                }
                (Some(_), false) if kind.is_some() => {
                    problems.push(format!("there is not used by a {kind_word} task"));
                    None
                }
                _ => None,
            };
            if let (Some(here), Some(there)) = (&here, &there)
                && (here.is_within(there) || there.is_within(here))
            {
                problems.push("here and there are one inside the other".to_owned());
            }
            match (here, there, wants_there) {
                (Some(here), there, false) => {
                    Some(TaskPlaces::Written(Box::new(Places { here, there })))
                }
                (Some(here), Some(there), true) => Some(TaskPlaces::Written(Box::new(Places {
                    here,
                    there: Some(there),
                }))),
                _ => None,
            }
        };

        // What it does.
        if shape.mode.is_some() && kind.is_some_and(|k| k != "synchronize") {
            problems.push(format!("mode is not used by a {kind_word} task"));
        }
        for (key, value) in [
            ("preset", shape.preset.is_some()),
            ("rename", shape.rename.is_some()),
        ] {
            if value && kind.is_some_and(|k| k != "rename") {
                problems.push(format!("{key} is not used by a {kind_word} task"));
            }
        }
        if shape.filter.is_some() && kind == Some("synchronize") {
            problems.push("filter is not used by a synchronize task".to_owned());
        }
        let filter = shape
            .filter
            .as_deref()
            .map(str::trim)
            .filter(|f| !f.is_empty())
            .map(str::to_owned);
        if let Some(text) = &filter
            && let Err(error) = Filter::parse(text)
        {
            problems.push(format!("filter needs care: {error}"));
        }
        if let Some(word_text) = shape.on_question.as_deref().map(str::trim) {
            word("on-question", word_text, &["stop"], &mut problems);
        }
        let action = match kind {
            Some("synchronize") => {
                let mode = match shape.mode.as_deref().map(str::trim) {
                    None => Some(SyncMode::UpdateThere),
                    Some(text) => word(
                        "mode",
                        text,
                        &[
                            "update-there",
                            "update-here",
                            "both-ways",
                            "mirror-there",
                            "mirror-here",
                        ],
                        &mut problems,
                    )
                    .map(|w| match w {
                        "update-here" => SyncMode::UpdateHere,
                        "both-ways" => SyncMode::BothWays,
                        "mirror-there" => SyncMode::MirrorThere,
                        "mirror-here" => SyncMode::MirrorHere,
                        _ => SyncMode::UpdateThere,
                    }),
                };
                mode.map(|mode| TaskAction::Synchronize { mode })
            }
            Some("rename") => {
                let preset = shape
                    .preset
                    .as_deref()
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .map(str::to_owned);
                if shape.preset.is_some() && preset.is_none() {
                    problems.push("preset is empty".to_owned());
                }
                let recipe = match &shape.rename {
                    Some(table) => match recipe_of(table) {
                        Ok(recipe) => Some(recipe),
                        Err(words) => {
                            problems.push(words);
                            None
                        }
                    },
                    None => None,
                };
                let rules = recipe.as_ref().map_or(0, Recipe::rule_count);
                if preset.is_none()
                    && rules == 0
                    && !problems.iter().any(|p| p.starts_with("rename"))
                {
                    problems.push("rename has no rules".to_owned());
                }
                Some(TaskAction::Rename { preset, recipe })
            }
            Some(_) => {
                if filter.is_none() && shape.filter.is_none() {
                    problems.push("a trash task needs a filter".to_owned());
                } else if filter.is_none() {
                    problems.push("filter is empty".to_owned());
                }
                Some(TaskAction::Trash)
            }
            None => None,
        };

        if !problems.is_empty() {
            return Err(problems
                .into_iter()
                .map(|words| TaskProblem::new(who, words))
                .collect());
        }
        let (Some(action), Some(places)) = (action, places) else {
            return Err(vec![TaskProblem::new(who, "it could not be read")]);
        };
        Ok(Self {
            name: name.to_owned(),
            about: shape.about.trim().to_owned(),
            places,
            action,
            filter,
        })
    }

    /// A task from any value with a task's keys, such as the config
    /// crate's `TaskConfig`; `label` names it when its keys cannot be read
    /// (its file: `tasks/photos-to-nas.toml`).
    pub fn from_serialized<T: Serialize>(
        value: &T,
        label: &str,
        around: &Surroundings,
    ) -> Result<Self, Vec<TaskProblem>> {
        let value = toml::Value::try_from(value)
            .map_err(|_| vec![TaskProblem::new(label, "its keys could not be read")])?;
        let shape: SavedShape = value.try_into().map_err(|error: toml::de::Error| {
            let cause = error.message().trim().trim_end_matches('.').to_owned();
            vec![TaskProblem::new(
                label,
                format!("its keys could not be read: {cause}"),
            )]
        })?;
        Self::from_shape(&shape, around)
    }

    /// A task from a task file's text; `label` names it when the text is
    /// not a task (`tasks/photos-to-nas.toml`).
    pub fn from_toml(
        text: &str,
        label: &str,
        around: &Surroundings,
    ) -> Result<Self, Vec<TaskProblem>> {
        let shape: SavedShape = toml::from_str(text).map_err(|error| {
            vec![TaskProblem::new(
                label,
                error.message().trim().trim_end_matches('.').to_owned(),
            )]
        })?;
        Self::from_shape(&shape, around)
    }

    /// The task's name as said: `photos-to-nas` is "Photos to nas".
    pub fn title(&self) -> String {
        hot_title(&self.name)
    }

    /// The places written in the file, when it names them.
    pub fn written_places(&self) -> Option<&Places> {
        match &self.places {
            TaskPlaces::Written(places) => Some(places),
            TaskPlaces::Panels => None,
        }
    }

    /// Whether a run can remove a file: a mirror, or a trash task.
    pub fn removes(&self) -> bool {
        match &self.action {
            TaskAction::Synchronize { mode } => mode.removes(),
            TaskAction::Trash => true,
            TaskAction::Rename { .. } => false,
        }
    }

    /// Whether a run can replace a file: every synchronize, whose copies
    /// replace older files (the old one to the trash where there is one).
    pub fn replaces(&self) -> bool {
        matches!(self.action, TaskAction::Synchronize { .. })
    }

    /// Whether the owner must approve the task before it runs, and again
    /// after any change to it (question 162): a task that removes or
    /// replaces.
    pub fn needs_approval(&self) -> bool {
        self.removes() || self.replaces()
    }

    /// The task as lines in one form, what it does and not how it is
    /// described: the text an approval is keyed by. `preset` is the
    /// preset's recipe as found now, so an edited preset changes it.
    pub fn canonical(&self, preset: Option<&Recipe>) -> String {
        let mut text = format!("name {:?}\nkind {}\n", self.name, self.action.word());
        match &self.places {
            TaskPlaces::Panels => text.push_str("places panels\n"),
            TaskPlaces::Written(places) => {
                let _ = writeln!(text, "here {:?}", places.here.to_string());
                if let Some(there) = &places.there {
                    let _ = writeln!(text, "there {:?}", there.to_string());
                }
            }
        }
        match &self.action {
            TaskAction::Synchronize { mode } => {
                let _ = writeln!(text, "mode {mode:?}");
            }
            TaskAction::Rename {
                preset: name,
                recipe,
            } => {
                if let Some(name) = name {
                    let _ = writeln!(text, "preset {name:?}");
                    let found = preset.and_then(|r| r.to_toml().ok());
                    let _ = writeln!(text, "preset-recipe {:?}", found.unwrap_or_default());
                }
                if let Some(recipe) = recipe {
                    let _ = writeln!(text, "recipe {:?}", recipe.to_toml().unwrap_or_default());
                }
            }
            TaskAction::Trash => {}
        }
        if let Some(filter) = &self.filter {
            let _ = writeln!(text, "filter {filter:?}");
        }
        text
    }

    /// The approval key: a SHA-256 in hexadecimal of
    /// [`CheckedTask::canonical`]. A comment, a blank line or the
    /// description changes nothing; every real change does.
    pub fn approval_key(&self, preset: Option<&Recipe>) -> String {
        let mut hasher = Sha256::new();
        hasher.update(b"diroxide saved task approval 1\n");
        hasher.update(self.canonical(preset).as_bytes());
        crate::hot::approval::hex(&hasher.finalize())
    }
}
