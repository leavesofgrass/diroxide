//! Reading the task files, `tasks/NAME.toml` in the config folder (alpha.7,
//! R28 6.3; plan question 52): one file a task, each read on its own, so
//! one that cannot be used is said and the others load.
//!
//! What this reader says, each problem naming the file first:
//!
//! - a file whose name is not plain ("tasks/My Scans.toml: a task file's
//!   name may hold only letters, digits, - and _."), by its file name;
//!   every other problem names the task by its file's stem first;
//! - text that is not TOML, or a value of the wrong kind, with its line;
//! - a key no task has, with its line, because a misspelled `match` would
//!   otherwise take every file ("Task scans: mtach is not a task
//!   key, line 9.");
//! - `conflicts = "ask"` or `"overwrite"`, refused with the reason (a task
//!   never asks and never replaces a file);
//! - a `name` that is not the file's.
//!
//! A missing `name` takes the file's. The job engine then checks each task
//! in full (its folders, its words, loops between tasks:
//! `diroxide_ops::hot`), and the app says those problems too.
//!
//! One writer, [`save_task`] (alpha 6, ruling R3), for Save as task and
//! the task form: a plain file stem, never over a file that holds a
//! different task, and through `toml_edit` one value at a time, as the
//! settings are saved, so the owner's comments survive.

use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

use toml_edit::DocumentMut;

use crate::paths::Paths;
use crate::store::{
    ConfigProblem, Loaded, ReadText, line_of, read_text, set_in_document, write_atomic,
};
use crate::tasks::TaskConfig;

/// The keys a task file may hold at its top, and in each table; the last
/// eight are alpha 6's, for the one-plan kinds.
pub const TASK_KEYS: [&str; 18] = [
    "name",
    "about",
    "kind",
    "recipe",
    "script",
    "plugin",
    "to",
    "trigger",
    "run",
    "say",
    "places",
    "here",
    "there",
    "mode",
    "preset",
    "rename",
    "filter",
    "on-question",
];
/// The keys of `[trigger]`.
pub const TRIGGER_KEYS: [&str; 6] = ["kind", "home", "match", "filter", "settle", "catch-up"];
/// The keys of `[run]`.
pub const RUN_KEYS: [&str; 6] = [
    "after",
    "conflicts",
    "parallel",
    "timeout",
    "retries",
    "online-only",
];
/// The keys of `[say]`.
pub const SAY_KEYS: [&str; 1] = ["announce"];

/// One task file, read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskFile {
    /// Its name as said in a problem: `tasks/scans.toml`.
    pub file: String,
    /// The task.
    pub task: TaskConfig,
}

/// The file a task of this name lives in.
pub fn task_path(paths: &Paths, name: &str) -> PathBuf {
    paths
        .config_dir
        .join(Paths::TASKS)
        .join(format!("{name}.toml"))
}

/// Whether a file stem is plain: letters, digits, `-` and `_`.
fn is_plain(stem: &str) -> bool {
    !stem.is_empty()
        && stem
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// The line a key is first written on in `text`, counted from 1: the
/// first line whose text starts with the key and an equals sign.
fn line_of_key(text: &str, key: &str) -> Option<usize> {
    text.lines()
        .position(|line| {
            line.trim_start()
                .strip_prefix(key)
                .is_some_and(|rest| rest.trim_start().starts_with('='))
        })
        .map(|at| at + 1)
}

/// Reads one task file's text. `stem` is the file's name without
/// `.toml`, which a missing `name` takes and every problem names first:
/// "Task scans: mtach is not a task key, line 9."
pub fn read_task(text: &str, stem: &str) -> Result<TaskConfig, String> {
    let table: toml::Table = toml::from_str(text).map_err(|error| {
        let line = error.span().map(|span| line_of(text, span.start));
        match line {
            Some(line) => format!("Task {stem} could not be read: line {line} is not valid TOML."),
            None => format!("Task {stem} could not be read: it is not valid TOML."),
        }
    })?;
    let at = |key: &str| {
        line_of_key(text, key).map_or_else(String::new, |line| format!(", line {line}"))
    };
    let mut unknown = table
        .keys()
        .filter(|key| !TASK_KEYS.contains(&key.as_str()))
        .map(String::as_str)
        .collect::<Vec<_>>();
    for (section, keys) in [
        ("trigger", &TRIGGER_KEYS[..]),
        ("run", &RUN_KEYS[..]),
        ("say", &SAY_KEYS[..]),
    ] {
        match table.get(section) {
            None => {}
            Some(toml::Value::Table(inner)) => unknown.extend(
                inner
                    .keys()
                    .filter(|key| !keys.contains(&key.as_str()))
                    .map(String::as_str),
            ),
            Some(_) => {
                return Err(format!(
                    "Task {stem}: {section} must be a [{section}] table."
                ));
            }
        }
    }
    if let Some(key) = unknown.first() {
        return Err(format!("Task {stem}: {key} is not a task key{}.", at(key)));
    }
    if let Some(conflicts) = table
        .get("run")
        .and_then(|run| run.get("conflicts"))
        .and_then(toml::Value::as_str)
    {
        let why = match conflicts {
            "ask" => Some("a task never asks"),
            "overwrite" | "replace" => Some("a task never replaces a file"),
            _ => None,
        };
        if let Some(why) = why {
            return Err(format!(
                "Task {stem}: {conflicts} is refused{}; {why}.",
                at("conflicts")
            ));
        }
    }
    let mut task: TaskConfig = toml::from_str(text).map_err(|error| {
        let line = error.span().map(|span| line_of(text, span.start));
        let cause = error.message().trim().trim_end_matches('.').to_owned();
        match line {
            Some(line) => format!("Task {stem}: line {line}: {cause}."),
            None => format!("Task {stem}: {cause}."),
        }
    })?;
    let name = task.name.trim().to_owned();
    if name.is_empty() {
        task.name = stem.to_owned();
    } else if name != stem {
        return Err(format!(
            "Task {stem}: its name is {name}; it must be {stem}."
        ));
    }
    Ok(task)
}

/// Reads every task file in the config folder's `tasks` folder, in name
/// order. A missing folder means no tasks; every file that cannot be used
/// is left out and said.
pub fn load_tasks(paths: &Paths) -> Loaded<Vec<TaskFile>> {
    let folder = paths.config_dir.join(Paths::TASKS);
    let mut problems = Vec::new();
    let entries = match fs::read_dir(&folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Loaded::clean(Vec::new()),
        Err(error) => {
            problems.push(ConfigProblem::new(
                Paths::TASKS,
                format!("The tasks folder could not be read: {error}."),
            ));
            return Loaded {
                value: Vec::new(),
                problems,
            };
        }
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| {
            name.rsplit_once('.')
                .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("toml"))
        })
        .collect();
    names.sort();
    let mut tasks = Vec::new();
    for name in names {
        let file = format!("{}/{name}", Paths::TASKS);
        let stem = name
            .rsplit_once('.')
            .map_or(name.as_str(), |(stem, _)| stem);
        if !is_plain(stem) {
            problems.push(ConfigProblem::new(
                &file,
                format!("{file}: a task file's name may hold only letters, digits, - and _."),
            ));
            continue;
        }
        let text = match read_text(&folder.join(&name), &file) {
            ReadText::Text(text) => text,
            ReadText::Missing => continue,
            ReadText::Failed(_) => {
                problems.push(ConfigProblem::new(
                    &file,
                    format!("Task {stem} could not be read: it is not UTF-8 text."),
                ));
                continue;
            }
        };
        match read_task(&text, stem) {
            Ok(task) => tasks.push(TaskFile { file, task }),
            Err(line) => problems.push(ConfigProblem::new(&file, line)),
        }
    }
    Loaded {
        value: tasks,
        problems,
    }
}

/// The task as a TOML table, its absent keys left out.
fn table_of(task: &TaskConfig, stem: &str) -> Result<toml::Table, String> {
    match toml::Value::try_from(task) {
        Ok(toml::Value::Table(table)) => Ok(table),
        Ok(_) => Err(format!("Task {stem} not saved: it is not a table.")),
        Err(error) => Err(format!("Task {stem} not saved: {error}.")),
    }
}

/// Every value that differs between two tables, by dotted key: a table
/// is walked into, anything else is one value; `None` removes the key.
fn changes_between(
    before: &toml::Table,
    after: &toml::Table,
    prefix: &str,
    out: &mut Vec<(String, Option<toml::Value>)>,
) {
    let dotted = |key: &str| {
        if prefix.is_empty() {
            key.to_owned()
        } else {
            format!("{prefix}.{key}")
        }
    };
    for (key, value) in after {
        match (before.get(key), value) {
            (Some(toml::Value::Table(old)), toml::Value::Table(new)) => {
                changes_between(old, new, &dotted(key), out);
            }
            (Some(old), new) if old == new => {}
            (_, toml::Value::Table(new)) => {
                changes_between(&toml::Table::new(), new, &dotted(key), out);
            }
            (_, new) => out.push((dotted(key), Some(new.clone()))),
        }
    }
    for key in before.keys() {
        if !after.contains_key(key) {
            out.push((dotted(key), None));
        }
    }
}

/// Saves a task to `tasks/NAME.toml`, `NAME` the task's name, and gives
/// the file's path (alpha 6, ruling R3). Every refusal is a sentence that
/// names the task first, and nothing is written:
///
/// - a name that is not a plain stem (letters, digits, `-` and `_`);
/// - with `was` as `None`, a new task: any file of that name, which
///   holds another task ("Task photos-to-nas exists already; nothing was
///   saved.");
/// - with `was` as the task this caller read, an edit: a file that is
///   gone, cannot be read, or no longer holds that task ("Task
///   photos-to-nas changed on disk; nothing was saved.").
///
/// A new file holds only the keys that differ from a task's defaults,
/// with `name` and `kind` always. An edit changes only the values that
/// changed, so the owner's comments, blank lines and order survive.
pub fn save_task(
    paths: &Paths,
    task: &TaskConfig,
    was: Option<&TaskConfig>,
) -> Result<PathBuf, String> {
    let stem = task.name.trim();
    if !is_plain(stem) {
        return Err(format!(
            "Task {stem} not saved: a task's name may hold only letters, digits, - and _."
        ));
    }
    let path = task_path(paths, stem);
    let file = format!("{}/{stem}.toml", Paths::TASKS);
    let mut named = task.clone();
    named.name = stem.to_owned();
    let after = table_of(&named, stem)?;
    match was {
        None => {
            let mut changes = Vec::new();
            changes_between(
                &table_of(&TaskConfig::default(), stem)?,
                &after,
                "",
                &mut changes,
            );
            let mut document = DocumentMut::new();
            for key in ["name", "kind"] {
                if let Some(value) = after.get(key) {
                    set_in_document(&mut document, key, Some(value));
                }
            }
            for (key, value) in &changes {
                set_in_document(&mut document, key, value.as_ref());
            }
            if let Some(folder) = path.parent() {
                fs::create_dir_all(folder)
                    .map_err(|error| format!("Task {stem} not saved: {error}."))?;
            }
            let mut out = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map_err(|error| match error.kind() {
                    io::ErrorKind::AlreadyExists => {
                        format!("Task {stem} exists already; nothing was saved.")
                    }
                    _ => format!("Task {stem} not saved: {error}."),
                })?;
            out.write_all(document.to_string().as_bytes())
                .and_then(|()| out.sync_all())
                .map_err(|error| format!("Task {stem} not saved: {error}."))?;
        }
        Some(was) => {
            let changed = || format!("Task {stem} changed on disk; nothing was saved.");
            let text = match read_text(&path, &file) {
                ReadText::Text(text) => text,
                ReadText::Missing | ReadText::Failed(_) => return Err(changed()),
            };
            match read_task(&text, stem) {
                Ok(on_disk) if on_disk == *was => {}
                _ => return Err(changed()),
            }
            let mut document: DocumentMut = text.parse().map_err(|_| changed())?;
            let mut changes = Vec::new();
            changes_between(&table_of(was, stem)?, &after, "", &mut changes);
            if changes.is_empty() {
                return Ok(path);
            }
            for (key, value) in &changes {
                set_in_document(&mut document, key, value.as_ref());
            }
            write_atomic(&path, &document.to_string())
                .map_err(|error| format!("Task {stem} not saved: {error}."))?;
        }
    }
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tasks::{TaskConflicts, TaskKind};

    const SCANS: &str = "name = \"scans\"\nrecipe = \"pdf-to-text\"\n\n[trigger]\nhome = '/srv/scans'\nmatch = [\"*.pdf\"]\n\n[run]\nconflicts = \"keep-both\"\n";

    #[test]
    fn a_task_file_reads_and_its_name_comes_from_the_file() {
        let task = read_task(SCANS, "scans").unwrap();
        assert_eq!(task.name, "scans");
        assert_eq!(task.kind, TaskKind::Convert);
        assert_eq!(task.run.conflicts, TaskConflicts::KeepBoth);
        let nameless = SCANS.replace("name = \"scans\"\n", "");
        assert_eq!(read_task(&nameless, "scans").unwrap().name, "scans");
        assert_eq!(
            read_task(SCANS, "photos").unwrap_err(),
            "Task photos: its name is scans; it must be photos."
        );
    }

    #[test]
    fn each_mistake_is_said_with_its_line() {
        let say = |text: &str| read_task(text, "scans").unwrap_err();
        assert_eq!(
            say(&SCANS.replace("match", "mtach")),
            "Task scans: mtach is not a task key, line 6."
        );
        assert_eq!(
            say(&format!("colour = \"red\"\n{SCANS}")),
            "Task scans: colour is not a task key, line 1."
        );
        assert_eq!(
            say(&SCANS.replace("keep-both", "ask")),
            "Task scans: ask is refused, line 9; a task never asks."
        );
        assert_eq!(
            say(&SCANS.replace("keep-both", "overwrite")),
            "Task scans: overwrite is refused, line 9; a task never replaces a file."
        );
        assert_eq!(
            say(&SCANS.replace("[run]", "[run")),
            "Task scans could not be read: line 8 is not valid TOML."
        );
        assert!(
            say(&SCANS.replace("\"pdf-to-text\"", "3"))
                .starts_with("Task scans: line 2: invalid type"),
            "{}",
            say(&SCANS.replace("\"pdf-to-text\"", "3"))
        );
        assert_eq!(say("run = 3\n"), "Task scans: run must be a [run] table.");
        // The meaning is in the first 40 cells.
        let line = say(&SCANS.replace("keep-both", "ask"));
        assert!(diroxide_core::format::within_cells(
            &line,
            "ask is refused, line 9"
        ));
    }

    /// A scratch folder under the build's own folder, never the system's
    /// temporary folder.
    fn scratch() -> tempfile::TempDir {
        let exe = std::env::current_exe().unwrap();
        let base = exe
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("tasks-unit-tmp");
        fs::create_dir_all(&base).unwrap();
        tempfile::Builder::new()
            .prefix("tasks-")
            .tempdir_in(&base)
            .unwrap()
    }

    #[test]
    fn the_folder_is_read_in_name_order_and_bad_files_are_left_out() {
        let dir = scratch();
        let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
        assert_eq!(load_tasks(&paths), Loaded::clean(Vec::new()));
        let folder = paths.config_dir.join(Paths::TASKS);
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("scans.toml"), SCANS).unwrap();
        fs::write(
            folder.join("inbox.toml"),
            "kind = \"tell\"\n[trigger]\nhome = '/srv/inbox'\n",
        )
        .unwrap();
        fs::write(folder.join("broken.toml"), "kind = \n").unwrap();
        fs::write(folder.join("notes.txt"), "not a task").unwrap();
        fs::create_dir_all(folder.join("old.toml")).unwrap();
        let loaded = load_tasks(&paths);
        let files: Vec<&str> = loaded.value.iter().map(|t| t.file.as_str()).collect();
        assert_eq!(files, ["tasks/inbox.toml", "tasks/scans.toml"]);
        assert_eq!(loaded.value[0].task.name, "inbox");
        let said: Vec<&str> = loaded.problems.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(
            said,
            ["Task broken could not be read: line 1 is not valid TOML."]
        );
        assert_eq!(loaded.problems[0].file, "tasks/broken.toml");
        assert_eq!(
            task_path(&paths, "scans"),
            paths.config_dir.join("tasks").join("scans.toml")
        );
    }

    /// Alpha 5's demo task, as `cargo xtask demo-tools` writes it.
    const ALPHA5_SCANS: &str = "# The demo's watched folder (cargo xtask demo-tools): a PNG that\n# arrives in in and stops changing for 2 seconds becomes a JPEG in\n# out; the PNG moves to processed, or to failed when it fails.\nname = \"scans\"\nabout = \"Scans become JPEG pictures.\"\nkind = \"convert\"\nrecipe = \"image-to-jpeg\"\n\n[trigger]\nkind = \"folder\"\nhome = 'D:\\dirocheck5\\hot\\scans'\nmatch = [\"*.png\"]\nsettle = \"2s\"\n\n[run]\nafter = \"move\"\nconflicts = \"keep-both\"\n";

    /// A synchronize task as alpha 6 writes one.
    const PHOTOS: &str = "# Kept in step by hand.\nname = \"photos-to-nas\"\nkind = \"synchronize\"\nhere = 'D:\\photos'\nthere = 'E:\\nas\\photos'\nmode = \"update-there\"\non-question = \"stop\"\n\n[trigger]\nkind = \"manual\"\n";

    /// Alpha 6's task file: the new kinds and keys read, alpha 5's file
    /// reads as it did, an unknown word still names the file and the
    /// line, and only a folder's per-file task is a watched folder.
    #[test]
    fn alpha_6_tasks_read_and_alpha_5_files_are_unchanged() {
        use crate::tasks::{OnQuestion, TaskPlaces, TaskSyncMode, TriggerKind};
        let old = read_task(ALPHA5_SCANS, "scans").unwrap();
        assert_eq!(old.kind, TaskKind::Convert);
        assert_eq!(old.here, None);
        assert_eq!(old.mode, None);
        assert!(old.is_watched_folder());
        // Nothing new is written for an alpha 5 task (ruling R1).
        let written = toml::to_string(&old).unwrap();
        for key in [
            "places",
            "here",
            "there",
            "mode",
            "preset",
            "rename",
            "filter",
            "on-question",
        ] {
            assert!(
                !written.lines().any(|line| line.starts_with(key)),
                "{key} in {written}"
            );
        }

        let photos = read_task(PHOTOS, "photos-to-nas").unwrap();
        assert_eq!(photos.kind, TaskKind::Synchronize);
        assert_eq!(photos.trigger.kind, TriggerKind::Manual);
        assert_eq!(photos.here.as_deref(), Some("D:\\photos"));
        assert_eq!(photos.mode, Some(TaskSyncMode::UpdateThere));
        assert_eq!(photos.on_question, Some(OnQuestion::Stop));
        assert!(!photos.is_watched_folder());
        let panels = read_task(
            "kind = \"trash\"\nplaces = \"panels\"\nfilter = \"name *.tmp\"\n",
            "tidy",
        )
        .unwrap();
        assert_eq!(panels.places, Some(TaskPlaces::Panels));
        // A trash task with no trigger table is still not a watched folder.
        assert!(!panels.is_watched_folder());
        let tidy = read_task(
            "kind = \"rename\"\n[trigger]\nkind = \"manual\"\n\n[rename]\ncompound_extensions = true\n\n[[rename.pass]]\n[[rename.pass.rule]]\nkind = \"replace\"\nfind = \" \"\nwith = \"-\"\n",
            "tidy-names",
        )
        .unwrap();
        assert_eq!(tidy.kind, TaskKind::Rename);
        // The engine's spelling, the presets file's: `pass`, `rule` and
        // `compound_extensions` (the engine ignores any other key).
        let recipe = &tidy.rename.as_ref().unwrap().0;
        let mut keys: Vec<&str> = recipe.keys().map(String::as_str).collect();
        keys.sort_unstable();
        assert_eq!(keys, ["compound_extensions", "pass"]);
        let pass = recipe["pass"].as_array().unwrap()[0].as_table().unwrap();
        let rule = pass["rule"].as_array().unwrap()[0].as_table().unwrap();
        assert_eq!(rule["kind"].as_str(), Some("replace"));

        let say = |text: &str| read_task(text, "photos-to-nas").unwrap_err();
        assert_eq!(
            say(&PHOTOS.replace("update-there", "update-everything"))
                .split(':')
                .next(),
            Some("Task photos-to-nas")
        );
        assert!(
            say(&PHOTOS.replace("update-there", "update-everything")).contains("line 6"),
            "{}",
            say(&PHOTOS.replace("update-there", "update-everything"))
        );
        assert!(
            say(&PHOTOS.replace("\"stop\"", "\"ask\"")).contains("line 7"),
            "{}",
            say(&PHOTOS.replace("\"stop\"", "\"ask\""))
        );
        assert_eq!(
            say(&PHOTOS.replace("there =", "thier =")),
            "Task photos-to-nas: thier is not a task key, line 5."
        );
    }

    /// Ruling R3: the writer takes a plain stem, never writes over a file
    /// that holds a different task, round-trips a new task, and keeps the
    /// owner's comments on an edit.
    #[test]
    fn the_writer_keeps_comments_and_never_overwrites_another_task() {
        let dir = scratch();
        let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
        let photos = read_task(PHOTOS, "photos-to-nas").unwrap();

        // A new task round-trips, the defaults left out.
        let path = save_task(&paths, &photos, None).unwrap();
        assert_eq!(path, task_path(&paths, "photos-to-nas"));
        let text = fs::read_to_string(&path).unwrap();
        assert!(
            text.starts_with("name = \"photos-to-nas\"\nkind = \"synchronize\"\n"),
            "{text}"
        );
        assert!(!text.contains("settle"), "{text}");
        assert!(!text.contains("[run]"), "{text}");
        assert_eq!(read_task(&text, "photos-to-nas").unwrap(), photos);
        assert_eq!(load_tasks(&paths).value[0].task, photos);

        // Never over a file that is there.
        assert_eq!(
            save_task(&paths, &photos, None).unwrap_err(),
            "Task photos-to-nas exists already; nothing was saved."
        );

        // An edit keeps the owner's comment and changes one value.
        let commented = format!("# Mine, by hand.\n{text}");
        fs::write(&path, &commented).unwrap();
        let mut changed = photos.clone();
        changed.mode = Some(crate::tasks::TaskSyncMode::BothWays);
        save_task(&paths, &changed, Some(&photos)).unwrap();
        let after = fs::read_to_string(&path).unwrap();
        assert!(after.starts_with("# Mine, by hand.\n"), "{after}");
        assert!(after.contains("mode = \"both-ways\""), "{after}");
        assert_eq!(read_task(&after, "photos-to-nas").unwrap(), changed);

        // An edit over a file that changed since it was read is refused.
        let refused = save_task(&paths, &photos, Some(&photos)).unwrap_err();
        assert_eq!(
            refused,
            "Task photos-to-nas changed on disk; nothing was saved."
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), after);

        // A name that is not plain.
        let mut odd = photos.clone();
        odd.name = "Photos to nas".to_owned();
        assert!(
            save_task(&paths, &odd, None)
                .unwrap_err()
                .starts_with("Task Photos to nas not saved: a task's name may hold only")
        );
    }
}
