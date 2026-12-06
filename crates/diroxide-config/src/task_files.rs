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
use std::path::{Path, PathBuf};

use toml_edit::DocumentMut;

use crate::paths::Paths;
use crate::store::{
    ConfigProblem, Loaded, ReadText, line_of, read_text, set_in_document, when_held_briefly,
    write_atomic,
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

/// Whether a stem is a name Windows keeps for a device (`con`, `nul`,
/// `com1`), in any case: `tasks/con.toml` would be a device on older
/// Windows, so the writer never makes one.
fn is_device_name(stem: &str) -> bool {
    let lower = stem.to_ascii_lowercase();
    matches!(lower.as_str(), "con" | "prn" | "aux" | "nul")
        || ["com", "lpt"].iter().any(|prefix| {
            lower
                .strip_prefix(prefix)
                .is_some_and(|n| n.len() == 1 && (b'1'..=b'9').contains(&n.as_bytes()[0]))
        })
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

/// A task saved by [`save_task`].
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SavedTask {
    /// The task's file.
    pub path: PathBuf,
    /// A line to say beside the save, meaning first: today only
    /// "Replaced an unfinished save of task NAME.", when an earlier save
    /// of a new task under this name ended before it was whole.
    pub note: Option<String>,
}

/// Saves a task to `tasks/NAME.toml`, `NAME` the task's name, and gives
/// the file's path (alpha 6, ruling R3). Every refusal is a sentence that
/// names the task first, and nothing is written:
///
/// - a name that is not a plain stem (letters, digits, `-` and `_`), or
///   is one Windows keeps for a device (`con`, `nul`, `com1`);
/// - with `was` as `None`, a new task: any file of that name, which
///   holds another task ("Task photos-to-nas exists already; nothing was
///   saved.");
/// - with `was` as the task this caller read, an edit: a file that is
///   gone, cannot be read, or no longer holds that task ("Task
///   photos-to-nas changed on disk; nothing was saved."), or a new name,
///   since an edit never renames a task ("Task photos-to-nas not saved: a
///   name cannot change; save it as a new task.").
///
/// A new file holds only the keys that differ from a task's defaults,
/// with `name` and `kind` always, and is written whole under a temporary
/// name beside it before it is put in place, so a save cut off partway
/// (the program's end, a full disk) never leaves a half-written task that
/// blocks the name. An unfinished file such a save left is replaced, and
/// [`SavedTask::note`] says so. An edit changes only the values that
/// changed, so the owner's comments, blank lines and order survive, and
/// is written atomically.
pub fn save_task(
    paths: &Paths,
    task: &TaskConfig,
    was: Option<&TaskConfig>,
) -> Result<SavedTask, String> {
    let stem = task.name.trim();
    if !is_plain(stem) {
        return Err(format!(
            "Task {stem} not saved: a task's name may hold only letters, digits, - and _."
        ));
    }
    if is_device_name(stem) {
        return Err(format!(
            "Task {stem} not saved: Windows keeps that name for a device."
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
            let leftover = put_new(&path, &document.to_string(), &mut |file, bytes| {
                file.write_all(bytes)
            })
            .map_err(|error| match error.kind() {
                io::ErrorKind::AlreadyExists => {
                    format!("Task {stem} exists already; nothing was saved.")
                }
                _ => format!("Task {stem} not saved: {error}."),
            })?;
            return Ok(SavedTask {
                path,
                note: leftover.then(|| format!("Replaced an unfinished save of task {stem}.")),
            });
        }
        Some(was) => {
            let old = was.name.trim();
            if old != stem {
                return Err(format!(
                    "Task {old} not saved: a name cannot change; save it as a new task."
                ));
            }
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
                return Ok(SavedTask { path, note: None });
            }
            for (key, value) in &changes {
                set_in_document(&mut document, key, value.as_ref());
            }
            write_atomic(&path, &document.to_string())
                .map_err(|error| format!("Task {stem} not saved: {error}."))?;
        }
    }
    Ok(SavedTask { path, note: None })
}

/// The temporary name a new task file is written under before it is put
/// in place: `NAME.toml.new` beside it, the name the settings store's
/// atomic writer uses, which the task loader never reads.
fn unfinished_name(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".new");
    PathBuf::from(name)
}

/// Puts a new file at `path` whole or not at all, never over a file that
/// is there: the text goes to the unfinished name beside it through
/// `write`, is flushed to the disk, and is then hard-linked to `path`,
/// which fails when `path` exists; the unfinished name is then removed. A
/// volume with no hard links gets an existence check and a rename instead.
///
/// Returns whether an unfinished file of an earlier save that ended early
/// was found there and replaced. A write that fails removes its own
/// unfinished file; one cut off by the program's end leaves it, and the
/// next save replaces it. `write` is the file's write, a parameter so a
/// test can cut it off after a counted number of bytes.
fn put_new(
    path: &Path,
    text: &str,
    write: &mut dyn FnMut(&mut fs::File, &[u8]) -> io::Result<()>,
) -> io::Result<bool> {
    if let Some(folder) = path.parent()
        && !folder.as_os_str().is_empty()
    {
        fs::create_dir_all(folder)?;
    }
    if fs::symlink_metadata(path).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let unfinished = unfinished_name(path);
    let leftover = fs::symlink_metadata(&unfinished).is_ok_and(|meta| meta.is_file());
    // On Windows a file another program holds for a moment refuses the
    // create or the link; each is tried again briefly, by the error's
    // code, before the fallbacks below (so "exists already" is never
    // tried again, and a refused link is not taken for no hard links).
    let mut waited = std::time::Duration::ZERO;
    let written =
        when_held_briefly(&mut waited, || fs::File::create(&unfinished)).and_then(|mut file| {
            write(&mut file, text.as_bytes())?;
            file.sync_all()
        });
    let placed = written.and_then(|()| {
        match when_held_briefly(&mut waited, || fs::hard_link(&unfinished, path)) {
            Ok(()) => {
                // The task is in place; a second name left here is replaced
                // by the next save under it.
                let _ = fs::remove_file(&unfinished);
                Ok(())
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Err(error),
            // Still held after the wait: said, never taken for a volume with
            // no hard links.
            Err(error) if cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33)) => {
                Err(error)
            }
            Err(_) if fs::symlink_metadata(path).is_ok() => {
                Err(io::ErrorKind::AlreadyExists.into())
            }
            Err(_) => fs::rename(&unfinished, path),
        }
    });
    if placed.is_err() {
        // Only this save's own unfinished file, never the task's.
        let _ = fs::remove_file(&unfinished);
    }
    placed.map(|()| leftover)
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
        let saved = save_task(&paths, &photos, None).unwrap();
        assert_eq!(saved.note, None);
        let path = saved.path;
        assert_eq!(path, task_path(&paths, "photos-to-nas"));
        assert!(!unfinished_name(&path).exists(), "no temporary left");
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

    /// The review's finding 13: a name Windows keeps for a device is
    /// refused in words, in any case; a name that only starts like one
    /// is not.
    #[test]
    fn a_device_name_is_never_written() {
        let dir = scratch();
        let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
        let photos = read_task(PHOTOS, "photos-to-nas").unwrap();
        for name in ["con", "NUL", "Aux", "prn", "com1", "LPT9"] {
            let mut task = photos.clone();
            task.name = name.to_owned();
            let said = save_task(&paths, &task, None).unwrap_err();
            assert_eq!(
                said,
                format!("Task {name} not saved: Windows keeps that name for a device.")
            );
            assert!(!task_path(&paths, name).exists());
        }
        for name in ["console", "com10", "com0", "nul-scans", "lpt"] {
            let mut task = photos.clone();
            task.name = name.to_owned();
            assert!(save_task(&paths, &task, None).is_ok(), "{name}");
        }
    }

    /// The review's finding 14: an edit that changes the name is refused
    /// in its own words, and neither file is touched.
    #[test]
    fn an_edit_never_renames_a_task() {
        let dir = scratch();
        let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
        let photos = read_task(PHOTOS, "photos-to-nas").unwrap();
        let path = save_task(&paths, &photos, None).unwrap().path;
        let before = fs::read_to_string(&path).unwrap();
        let mut renamed = photos.clone();
        renamed.name = "photos-to-usb".to_owned();
        assert_eq!(
            save_task(&paths, &renamed, Some(&photos)).unwrap_err(),
            "Task photos-to-nas not saved: a name cannot change; save it as a new task."
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        assert!(!task_path(&paths, "photos-to-usb").exists());
    }

    /// A new task's text, as the writer makes it.
    fn new_text(task: &TaskConfig) -> String {
        let dir = scratch();
        let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
        fs::read_to_string(save_task(&paths, task, None).unwrap().path).unwrap()
    }

    /// A save cut off after every count of bytes, by a failed write (a
    /// full disk): nothing is at the task's name, nothing is left beside
    /// it, the folder loads with no problem, and the next save of the name
    /// is whole and says nothing.
    #[test]
    fn a_write_cut_off_partway_leaves_no_task_and_no_leftover() {
        let photos = read_task(PHOTOS, "photos-to-nas").unwrap();
        let text = new_text(&photos);
        let mut cuts = 0;
        for cut in 0..=text.len() {
            let dir = scratch();
            let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
            let path = task_path(&paths, "photos-to-nas");
            let failed = put_new(&path, &text, &mut |file, bytes| {
                file.write_all(&bytes[..cut.min(bytes.len())])?;
                Err(io::Error::other("the disk is full"))
            });
            assert_eq!(failed.unwrap_err().to_string(), "the disk is full");
            assert!(!path.exists(), "cut at {cut}: no task");
            assert!(
                !unfinished_name(&path).exists(),
                "cut at {cut}: no leftover"
            );
            let loaded = load_tasks(&paths);
            assert!(loaded.value.is_empty() && loaded.problems.is_empty());
            let saved = save_task(&paths, &photos, None).unwrap();
            assert_eq!(saved.note, None, "cut at {cut}");
            assert_eq!(fs::read_to_string(&saved.path).unwrap(), text);
            cuts += 1;
        }
        assert_eq!(cuts, text.len() + 1);
    }

    /// A save the program's end cut off after every count of bytes leaves
    /// only its unfinished file: the task's name is free, the folder loads
    /// with no problem, and the next save replaces the leftover and says
    /// so.
    #[test]
    fn a_leftover_of_an_ended_save_is_said_and_replaced() {
        let photos = read_task(PHOTOS, "photos-to-nas").unwrap();
        let text = new_text(&photos);
        let mut cuts = 0;
        for cut in 0..=text.len() {
            let dir = scratch();
            let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
            let path = task_path(&paths, "photos-to-nas");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(unfinished_name(&path), &text.as_bytes()[..cut]).unwrap();
            let loaded = load_tasks(&paths);
            assert!(loaded.value.is_empty(), "cut at {cut}");
            assert!(loaded.problems.is_empty(), "cut at {cut}");
            let saved = save_task(&paths, &photos, None).unwrap();
            assert_eq!(
                saved.note.as_deref(),
                Some("Replaced an unfinished save of task photos-to-nas."),
                "cut at {cut}"
            );
            assert_eq!(fs::read_to_string(&saved.path).unwrap(), text);
            assert!(!unfinished_name(&path).exists(), "cut at {cut}");
            assert_eq!(load_tasks(&paths).value[0].task, photos);
            cuts += 1;
        }
        assert_eq!(cuts, text.len() + 1);
    }

    // -----------------------------------------------------------------
    // A save over a task file another program holds (lane LF2, item 8).

    /// The task saved new, then the same task with one value changed.
    fn saved_and_changed(paths: &Paths) -> (PathBuf, TaskConfig, TaskConfig) {
        let photos = read_task(PHOTOS, "photos-to-nas").unwrap();
        let path = save_task(paths, &photos, None).unwrap().path;
        let mut changed = photos.clone();
        changed.mode = Some(crate::tasks::TaskSyncMode::BothWays);
        (path, photos, changed)
    }

    /// The task file opened as a scanner might: sharing reads and writes,
    /// not delete, so a rename over it is refused while it is open.
    #[cfg(windows)]
    fn held_without_delete(path: &Path) -> fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_READ_AND_WRITE: u32 = 1 | 2;
        fs::OpenOptions::new()
            .read(true)
            .share_mode(SHARE_READ_AND_WRITE)
            .open(path)
            .unwrap()
    }

    /// The step 1 proof, turned into the test of the fix: an edit while
    /// the task file is held is refused by the system (os error 5 or 32
    /// before the fix); a hold let go from another thread after a few
    /// tens of milliseconds is waited out.
    #[cfg(windows)]
    #[test]
    fn an_edit_waits_out_a_short_hold_on_the_task_file() {
        let dir = scratch();
        let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
        let (path, photos, changed) = saved_and_changed(&paths);
        let held = held_without_delete(&path);
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(40));
            drop(held);
        });
        let saved = save_task(&paths, &changed, Some(&photos));
        release.join().unwrap();
        saved.unwrap();
        let after = fs::read_to_string(&path).unwrap();
        assert!(after.contains("mode = \"both-ways\""), "{after}");
        assert!(!unfinished_name(&path).exists());
    }

    /// A hold that lasts still gives the error after the bounded wait,
    /// in diroxide's words with the system's after them; the task file
    /// is as it was.
    #[cfg(windows)]
    #[test]
    fn a_hold_that_lasts_is_said_after_a_bounded_wait() {
        let dir = scratch();
        let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
        let (path, photos, changed) = saved_and_changed(&paths);
        let before = fs::read_to_string(&path).unwrap();
        let held = held_without_delete(&path);
        let started = std::time::Instant::now();
        let refused = save_task(&paths, &changed, Some(&photos)).unwrap_err();
        let waited = started.elapsed();
        drop(held);
        assert!(
            refused.starts_with("Task photos-to-nas not saved: "),
            "{refused}"
        );
        assert!(
            waited >= std::time::Duration::from_millis(200),
            "{waited:?}"
        );
        assert!(waited < std::time::Duration::from_secs(2), "{waited:?}");
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
    }

    /// The other reading, ruled out: a removed name whose file is still
    /// open (sharing everything) can be made again at once.
    #[cfg(windows)]
    #[test]
    fn a_removed_temporary_name_can_be_made_again_at_once() {
        use std::os::windows::fs::OpenOptionsExt;
        const SHARE_ALL: u32 = 1 | 2 | 4;
        let dir = scratch();
        let name = dir.path().join("task.toml.new");
        fs::write(&name, "first").unwrap();
        let open = fs::OpenOptions::new()
            .read(true)
            .share_mode(SHARE_ALL)
            .open(&name)
            .unwrap();
        fs::remove_file(&name).unwrap();
        fs::write(&name, "second").unwrap();
        drop(open);
        assert_eq!(fs::read_to_string(&name).unwrap(), "second");
    }

    /// Many new saves, each followed by an edit, each in its own folder:
    /// on every system. Each save flushes to the disk twice, so on
    /// Windows 200 took about 1.9 seconds here; 100 are checked within a
    /// bound that load cannot break.
    #[test]
    fn many_saves_each_followed_by_an_edit_pass() {
        let started = std::time::Instant::now();
        for _ in 0..SAVES_THEN_EDITS {
            let dir = scratch();
            let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
            let (path, photos, changed) = saved_and_changed(&paths);
            save_task(&paths, &changed, Some(&photos)).unwrap();
            assert!(!unfinished_name(&path).exists());
        }
        let took = started.elapsed();
        assert!(
            took < std::time::Duration::from_secs(SAVES_LIMIT_SECS),
            "{took:?}"
        );
    }

    const SAVES_THEN_EDITS: usize = 100;
    const SAVES_LIMIT_SECS: u64 = 5;
}
