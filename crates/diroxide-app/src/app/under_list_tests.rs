//! A folder hidden under a plugin's list is never used without saying so
//! (lane LF1): each command into the other panel's folder asks first, in
//! a question that names it, whatever the confirm settings say; each
//! command with no such question is refused in words, and so is each one
//! that would work in this panel's hidden folder. Every file is made in a
//! scratch folder under the build's own folder; no trash is used and no
//! program starts.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use diroxide_config::Paths;
use diroxide_core::format::within_cells;
use diroxide_core::{Command, CommandId, Effect, JobId, JobKind, Key, Place, Side};
use diroxide_ops::{Plan, Preflight};
use diroxide_plugins::listers::ListerView;
use diroxide_plugins::manifest::ListerSpec;
use diroxide_vfs::Registry;

use super::plugin_lists::{OTHER_SHOWS_LIST, THIS_SHOWS_LIST};
use super::*;
use crate::dialog::Answer;
use crate::plugins::lister::{Lister, PanelList};
use crate::runtime::Runtime;

struct Bench {
    app: App,
    runtime: Runtime,
    work: PathBuf,
    backup: PathBuf,
    paths: Paths,
    _dir: tempfile::TempDir,
}

fn place(path: &Path) -> Place {
    Place::parse(path.to_str().unwrap()).unwrap()
}

fn scratch() -> tempfile::TempDir {
    let exe = std::env::current_exe().unwrap();
    let base = exe
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("app-under-list-tmp");
    fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix("list-")
        .tempdir_in(&base)
        .unwrap()
}

/// A type whose first user action uses the other panel's folder, and its
/// second only this file; the tool is a file that is never run.
const TYPES: &str = r#"
[[type]]
id = "note"
name = "Note"
short = "Note"
group = "documents"
extensions = ["txt"]

[[type.actions]]
name = "Send there"
slot = "user1"
tool = "pandoc"
args = ["{file}", "--to={dest}"]

[[type.actions]]
name = "Read here"
slot = "user2"
tool = "pandoc"
args = ["{file}"]

[[type.actions]]
name = "Send beside"
slot = "user3"
tool = "pandoc"
args = ["{other}", "{file}"]
"#;

/// Here, work: a.txt, b.txt, big.bin, notes.md, sub/c.txt. There, backup:
/// a.txt of another size.
fn bench() -> Bench {
    bench_with(|_| {})
}

fn bench_with(change: impl FnOnce(&mut AppOptions)) -> Bench {
    let dir = scratch();
    let work = dir.path().join("work");
    let backup = dir.path().join("backup");
    fs::create_dir_all(work.join("sub")).unwrap();
    fs::create_dir_all(&backup).unwrap();
    fs::write(work.join("a.txt"), b"first").unwrap();
    fs::write(work.join("b.txt"), b"second").unwrap();
    fs::write(work.join("big.bin"), vec![7u8; 100_000]).unwrap();
    fs::write(work.join("notes.md"), b"# Notes\n\nA line.\n").unwrap();
    fs::write(work.join("sub").join("c.txt"), b"third").unwrap();
    fs::write(backup.join("old.txt"), b"old").unwrap();
    let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
    let stand_in = dir.path().join("pandoc-stand-in");
    fs::write(&stand_in, b"not a program").unwrap();
    let mut tools = diroxide_config::ToolsConfig::default();
    tools.tools.insert(
        "pandoc".to_owned(),
        diroxide_config::ToolOverride {
            path: Some(stand_in.display().to_string()),
            ..Default::default()
        },
    );
    let types = diroxide_config::FileTypesConfig::from_toml(TYPES).unwrap();
    let mut options = AppOptions::new(place(&work), place(&backup)).in_utc();
    options.settings.dialog_settle_ms = 0;
    options.settings.components_first_run_shown = true;
    options.types = TypeRegistry::builtin().with_config(&types);
    options.startup.type_slots = crate::typing::TypeSlots::from_config(&types);
    options.startup.tools = tools;
    change(&mut options);
    let mut app = App::new(options);
    app.set_tool_runner(Arc::new(diroxide_vfs::NoTools));
    let mut runtime =
        crate::test_doors::runtime(Arc::new(Registry::with_local())).with_paths(paths.clone());
    let start = app.start();
    runtime.run_until_idle(&mut app, start);
    Bench {
        app,
        runtime,
        work,
        backup,
        paths,
        _dir: dir,
    }
}

fn said(effects: Vec<Effect>) -> Vec<String> {
    effects
        .into_iter()
        .filter_map(|effect| match effect {
            Effect::Announce(message) => Some(message.text),
            _ => None,
        })
        .collect()
}

impl Bench {
    /// Shows a plugin's list over a panel's folder.
    fn list_over(&mut self, side: Side) {
        let view = ListerView {
            plugin_id: "demo".into(),
            plugin: "Demo".into(),
            spec: ListerSpec {
                id: "rows".into(),
                name: "Rows".into(),
                columns: Vec::new(),
                activate: None,
                actions: Vec::new(),
            },
            title: "Rows (Demo)".into(),
            rows: Vec::new(),
            panel: diroxide_plugins::panels::PanelChoice::Other,
            total: None,
            truncated: false,
        };
        let list = PanelList::new(Lister::new(view), "help", 10);
        self.app.panel_mut(side).show_plugin_list(list);
    }

    fn settle(&mut self, effects: Vec<Effect>) -> Vec<String> {
        said(self.runtime.run_until_idle(&mut self.app, effects))
    }

    fn run(&mut self, id: CommandId) -> Vec<String> {
        let effects = self.app.dispatch(&Command::new(id));
        self.settle(effects)
    }

    fn key(&mut self, key: &str) -> Vec<String> {
        let effects = self.app.handle(AppEvent::Key(Key::parse(key).unwrap()));
        self.settle(effects)
    }

    /// Focuses the top list's row with this id and presses Enter.
    fn enter(&mut self, row: &str) -> Vec<String> {
        match self.app.dialogs.last_mut() {
            Some((_, Dialog::Choose { list, .. })) => {
                assert!(list.focus_id(row), "no row {row}");
            }
            other => panic!("no list on top: {other:?}"),
        }
        self.run(ids::ACCEPT)
    }

    fn type_in(&mut self, text: &str) -> Vec<String> {
        match self.app.dialogs.last_mut() {
            Some((_, Dialog::Edit { field, .. })) => field.set_text(text),
            other => panic!("no field on top: {other:?}"),
        }
        self.run(ids::ACCEPT)
    }

    fn focus(&mut self, name: &str) {
        assert!(self.app.focus_name(Side::Left, name), "no {name}");
    }

    /// The question on top and its listing.
    fn asked(&self) -> (String, Vec<String>) {
        match self.app.dialogs.last() {
            Some((
                _,
                Dialog::Confirm {
                    question, listing, ..
                },
            )) => (question.text.clone(), listing.clone()),
            other => panic!("no question on top: {other:?}"),
        }
    }

    fn yes(&mut self) -> Vec<String> {
        let id = self.app.dialogs.last().expect("a question").0;
        let effects = self.app.answer(id, Answer::Yes);
        self.settle(effects)
    }

    /// The question on top was said and is `question`, and its first row
    /// names the folder under the list.
    fn asks_under_list(&self, said: &[String], question: &str, folder: &Path) {
        let (text, listing) = self.asked();
        assert_eq!(text, question);
        assert!(said.contains(&text), "the question is said: {said:?}");
        assert_eq!(
            listing[0],
            format!("Under the list: {}", folder.display()),
            "{listing:?}"
        );
        assert_eq!(&listing[0][..15], "Under the list:");
    }

    /// A refused command: the line alone, said as a warning, with no new
    /// dialog and nothing asked of the runtime.
    fn refuses(&mut self, id: CommandId, line: &str) {
        let dialogs = self.app.dialogs.len();
        let name = id.to_string();
        let effects = self.app.dispatch(&Command::new(id));
        self.refused(effects, dialogs, line, &name);
    }

    fn refused(&mut self, effects: Vec<Effect>, dialogs: usize, line: &str, name: &str) {
        let kinds: Vec<_> = effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::Announce(message) => Some(message.kind),
                _ => None,
            })
            .collect();
        assert_eq!(kinds, [diroxide_core::MessageKind::Warning], "{name}");
        assert_eq!(said(effects), [line], "{name}");
        assert_eq!(self.app.dialogs.len(), dialogs, "{name}: no dialog");
        let requests = self.app.take_requests();
        assert!(requests.is_empty(), "{name}: {requests:?}");
        assert!(self.app.jobs.front().is_none(), "{name}: no job");
    }

    fn write_task(&self, name: &str, places: &str) {
        let folder = self.paths.config_dir.join(Paths::TASKS);
        fs::create_dir_all(&folder).unwrap();
        let text = format!(
            "name = \"{name}\"\nkind = \"synchronize\"\n{places}\nmode = \"update-there\"\non-question = \"stop\"\n\n[trigger]\nkind = \"manual\"\n"
        );
        fs::write(folder.join(format!("{name}.toml")), text).unwrap();
    }
}

fn no_confirm(options: &mut AppOptions) {
    options.settings.confirm.copy = false;
    options.settings.confirm.move_items = false;
}

// ---- Asked, and named ----

#[test]
fn copy_and_move_name_the_folder_under_the_list_and_yes_goes_there() {
    let mut b = bench();
    b.list_over(Side::Right);
    b.focus("a.txt");
    let heard = b.run(ids::COPY);
    let backup = b.backup.clone();
    b.asks_under_list(
        &heard,
        "Copy 1 item to backup, under the list, 5 bytes? No is the default. y or n",
        &backup,
    );
    b.yes();
    assert_eq!(fs::read(backup.join("a.txt")).unwrap(), b"first");
    b.focus("b.txt");
    let heard = b.run(ids::MOVE);
    let (question, _) = b.asked();
    assert!(
        question.starts_with("Move 1 item to backup, under the list"),
        "{question}"
    );
    b.asks_under_list(&heard, &question, &backup);
    b.yes();
    assert!(backup.join("b.txt").exists());
    assert!(!b.work.join("b.txt").exists());
}

#[test]
fn copy_and_move_ask_with_the_confirm_settings_off_and_nothing_goes_before_yes() {
    let mut b = bench_with(no_confirm);
    b.list_over(Side::Right);
    let backup = b.backup.clone();
    for (id, name) in [(ids::COPY, "a.txt"), (ids::MOVE, "b.txt")] {
        b.focus(name);
        let heard = b.run(id.clone());
        let (question, _) = b.asked();
        assert!(
            question.contains(" 1 item to backup, under the list"),
            "{question}"
        );
        b.asks_under_list(&heard, &question, &backup);
        assert!(!backup.join(name).exists(), "nothing before Yes");
        // No changes nothing.
        let dialog = b.app.dialogs.last().unwrap().0;
        let effects = b.app.answer(dialog, Answer::No);
        assert!(b.settle(effects).contains(&"Nothing changed.".to_owned()));
        assert!(!backup.join(name).exists());
        assert!(b.work.join(name).exists());
        b.run(id);
        b.yes();
        assert!(backup.join(name).exists(), "Yes goes there");
    }
}

#[test]
fn a_folder_in_the_other_panel_is_copied_to_as_before() {
    let mut b = bench_with(no_confirm);
    b.focus("a.txt");
    b.run(ids::COPY);
    assert!(b.app.dialogs.is_empty(), "no question, as set");
    assert!(b.backup.join("a.txt").exists());
    let mut b = bench();
    b.focus("a.txt");
    b.run(ids::COPY);
    let (question, listing) = b.asked();
    assert_eq!(
        question,
        "Copy 1 item to backup, 5 bytes? No is the default. y or n"
    );
    assert!(listing.iter().all(|row| !row.contains("nder the list")));
}

/// The question is built when the plan comes back, so a list that opened
/// between the key and the question counts.
#[test]
fn a_list_that_opens_while_the_job_is_planned_is_named_too() {
    let mut b = bench_with(no_confirm);
    b.focus("a.txt");
    let effects = b.app.dispatch(&Command::new(ids::COPY));
    b.list_over(Side::Right);
    let heard = b.settle(effects);
    let backup = b.backup.clone();
    b.asks_under_list(
        &heard,
        "Copy 1 item to backup, under the list, 5 bytes? No is the default. y or n",
        &backup,
    );
}

#[test]
fn copy_out_of_a_flat_view_asks_and_names_the_folder() {
    for row in ["keep", "one"] {
        let mut b = bench_with(no_confirm);
        b.list_over(Side::Right);
        b.run(ids::FLAT_VIEW);
        b.enter("start");
        match b.app.dialogs.last_mut() {
            Some((_, Dialog::Choose { list, .. })) => list.select_all(),
            other => panic!("no results: {other:?}"),
        }
        b.key("f5");
        let heard = b.enter(row);
        let (question, _) = b.asked();
        assert!(
            question.contains(" to backup, under the list"),
            "{row}: {question}"
        );
        let backup = b.backup.clone();
        b.asks_under_list(&heard, &question, &backup);
        assert!(!backup.join("a.txt").exists());
        b.yes();
        assert!(backup.join("a.txt").exists());
        let deep = if row == "keep" { "sub/c.txt" } else { "c.txt" };
        assert!(backup.join(deep).exists(), "{row}");
    }
}

/// Packs a.txt and sub into work/packed.zip, for the archive tests.
fn with_zip(b: &mut Bench) {
    let file = fs::File::create(b.work.join("packed.zip")).unwrap();
    drop(file);
    fs::remove_file(b.work.join("packed.zip")).unwrap();
    // The pack goes to the other panel: work itself, for this once.
    let effects = b.app.open(Side::Right, place(&b.work.clone()), None);
    b.settle(effects);
    b.focus("a.txt");
    b.run(ids::PACK);
    b.enter("name");
    b.type_in("packed.zip");
    b.enter("go");
    b.yes();
    assert!(b.work.join("packed.zip").exists());
    let effects = b.app.open(Side::Right, place(&b.backup.clone()), None);
    b.settle(effects);
    b.run(ids::RELOAD);
}

#[test]
fn pack_names_the_folder_under_the_list() {
    let mut b = bench();
    b.list_over(Side::Right);
    b.focus("a.txt");
    b.run(ids::PACK);
    let heard = b.enter("go");
    let backup = b.backup.clone();
    b.asks_under_list(
        &heard,
        "Pack 1 item into a.zip, into backup under the list? No is the default. y or n",
        &backup,
    );
    b.yes();
    assert!(backup.join("a.zip").exists());
}

#[test]
fn an_add_to_a_zip_names_the_folder_under_the_list() {
    let mut b = bench_with(no_confirm);
    with_zip(&mut b);
    let zip = b.work.join("packed.zip");
    let inside = place(&zip).into_archive();
    let effects = b.app.open(Side::Right, inside.clone(), None);
    b.settle(effects);
    b.list_over(Side::Right);
    b.focus("b.txt");
    let heard = b.run(ids::COPY);
    let (question, listing) = b.asked();
    assert_eq!(
        question,
        "Copy b.txt into packed.zip, under the list? No is the default. y or n"
    );
    assert!(heard.contains(&question), "{heard:?}");
    let row = listing
        .iter()
        .position(|r| r.starts_with("Under the list: "));
    // Before every row but the one that says there is no Undo.
    let undo = usize::from(listing[0].starts_with("No Undo: "));
    assert_eq!(row, Some(undo), "{listing:?}");
}

#[test]
fn unpack_and_a_copy_out_of_an_archive_name_the_folder_under_the_list() {
    let mut b = bench_with(no_confirm);
    with_zip(&mut b);
    b.list_over(Side::Right);
    let backup = b.backup.clone();
    // One item at the top: no folder is made, and the question names the
    // folder under the list itself.
    b.focus("packed.zip");
    b.run(ids::UNPACK);
    let heard = b.enter("go");
    b.asks_under_list(
        &heard,
        "Unpack 1 member into backup, under the list? No is the default. y or n",
        &backup,
    );
    b.yes();
    assert_eq!(fs::read(backup.join("a.txt")).unwrap(), b"first");
    fs::write(backup.join("a.txt"), b"other").unwrap();
    // A folder made for the archive: the question names that one, so the
    // folder under the list is said after it.
    b.focus("packed.zip");
    b.run(ids::UNPACK);
    b.enter("folder");
    let heard = b.enter("go");
    b.asks_under_list(
        &heard,
        "Unpack 1 member into packed, into backup under the list? No is the default. y or n",
        &backup,
    );
    b.yes();
    assert!(backup.join("packed").join("a.txt").exists());
    // F5 inside the archive, with the confirm setting off.
    fs::remove_file(backup.join("a.txt")).unwrap();
    let inside = place(&b.work.join("packed.zip")).into_archive();
    let effects = b.app.open(Side::Left, inside, None);
    b.settle(effects);
    b.focus("a.txt");
    let heard = b.run(ids::COPY);
    b.asks_under_list(
        &heard,
        "Unpack 1 member into backup, under the list? No is the default. y or n",
        &backup,
    );
    assert!(!backup.join("a.txt").exists(), "nothing before Yes");
    b.yes();
    assert!(backup.join("a.txt").exists());
}

#[test]
fn make_link_names_the_folder_under_the_list() {
    let mut b = bench();
    b.list_over(Side::Right);
    b.focus("a.txt");
    b.run(ids::MAKE_LINK);
    // A hard link: no system asks a privilege for it.
    b.enter("kind");
    let heard = b.enter("go");
    let backup = b.backup.clone();
    let question = format!(
        "Make 1 link to {}, under the list? No is the default. y or n",
        backup.display()
    );
    b.asks_under_list(&heard, &question, &backup);
    b.yes();
    assert_eq!(fs::read(backup.join("a.txt")).unwrap(), b"first");
}

#[test]
fn split_and_join_name_the_folder_under_the_list() {
    let mut b = bench();
    b.list_over(Side::Right);
    let backup = b.backup.clone();
    b.focus("big.bin");
    b.run(ids::SPLIT);
    b.enter("custom");
    let heard = b.type_in("40KB");
    let (question, _) = b.asked();
    assert!(
        question.starts_with("Split big.bin into 3 parts")
            && question.ends_with(", into backup under the list? No is the default. y or n"),
        "{question}"
    );
    b.asks_under_list(&heard, &question, &backup);
    b.yes();
    assert!(backup.join("big.bin.003").exists());
    // The parts back in this panel, joined into the folder under the list.
    for part in ["big.bin.001", "big.bin.002", "big.bin.003", "big.bin.crc"] {
        fs::rename(backup.join(part), b.work.join(part)).unwrap();
    }
    b.run(ids::RELOAD);
    b.focus("big.bin.001");
    let heard = b.run(ids::JOIN);
    let (question, _) = b.asked();
    assert!(
        question.starts_with("Join 3 parts into big.bin")
            && question.ends_with(", into backup under the list? No is the default. y or n"),
        "{question}"
    );
    b.asks_under_list(&heard, &question, &backup);
    b.yes();
    assert_eq!(fs::read(backup.join("big.bin")).unwrap().len(), 100_000);
}

#[test]
fn convert_names_the_folder_under_the_list() {
    let mut b = bench();
    b.list_over(Side::Right);
    let backup = b.backup.clone();
    b.focus("notes.md");
    b.run(ids::CONVERT);
    let heard = b.enter("markdown-to-plain-text");
    let (question, _) = b.asked();
    assert!(
        question.starts_with("Convert 1 file to ")
            && question.ends_with(", into backup under the list? No is the default. y or n"),
        "{question}"
    );
    b.asks_under_list(&heard, &question, &backup);
    assert!(!backup.join("notes.txt").exists());
    b.yes();
    assert!(backup.join("notes.txt").exists());
    // A type's convert action takes the same question.
    let notes = place(&b.work.join("notes.md"));
    let effects = b.app.convert_with_recipe("markdown-to-org", notes);
    let heard = b.settle(effects);
    let (question, _) = b.asked();
    b.asks_under_list(&heard, &question, &backup);
}

#[test]
fn convert_into_a_folder_that_shows_is_asked_as_before() {
    let mut b = bench();
    b.focus("notes.md");
    b.run(ids::CONVERT);
    b.enter("markdown-to-plain-text");
    let (question, listing) = b.asked();
    assert!(!question.contains("under the list"), "{question}");
    assert!(listing.iter().all(|row| !row.contains("nder the list")));
}

#[test]
fn the_same_folder_twice_says_it_is_under_the_list() {
    let mut b = bench();
    let effects = b.app.open(Side::Right, place(&b.work.clone()), None);
    b.settle(effects);
    b.focus("a.txt");
    assert_eq!(
        b.run(ids::COPY),
        ["Copy needs another folder: both panels show work. Duplicate makes copies here."]
    );
    b.list_over(Side::Right);
    assert_eq!(
        b.run(ids::COPY),
        ["Copy needs another folder: work is under the list. Duplicate makes copies here."]
    );
    assert_eq!(
        b.run(ids::MOVE),
        ["Move needs another folder: work is under the list."]
    );
    assert!(b.app.dialogs.is_empty());
}

#[test]
fn copy_to_says_the_other_panel_is_under_the_list_and_a_typed_path_asks() {
    let mut b = bench_with(no_confirm);
    let backup = b.backup.clone();
    let kind = |b: &Bench| {
        let path = place(&b.backup).to_string();
        b.app
            .place_candidates(Side::Left, true)
            .into_iter()
            .find(|c| c.text == path)
            .map(|c| c.kind)
    };
    assert_eq!(kind(&b).as_deref(), Some("other panel"));
    b.list_over(Side::Right);
    assert_eq!(kind(&b).as_deref(), Some("other panel, under the list"));
    b.focus("a.txt");
    b.run(ids::COPY_TO);
    let heard = b.type_in(backup.to_str().unwrap());
    b.asks_under_list(
        &heard,
        "Copy 1 item to backup, under the list, 5 bytes? No is the default. y or n",
        &backup,
    );
}

/// A copy's plan into the folder under the list, as the engine makes it.
fn planned(b: &mut Bench, change: impl FnOnce(&mut Plan)) -> Vec<String> {
    let job = JobId::new(9_000);
    let from = place(&b.work.join("a.txt"));
    let to = place(&b.backup);
    let step = diroxide_ops::Step::Copy {
        from,
        to: to.join("a.txt").unwrap(),
    };
    let mut plan = Plan::new(
        job,
        JobKind::Copy,
        vec![step],
        diroxide_core::ConflictPolicy::Ask,
    );
    plan.facts.destination = Some(to);
    change(&mut plan);
    b.app.flows.insert(
        job,
        Flow {
            side: Side::Left,
            note: Some("Not the focused row: a.txt".to_owned()),
            then: Then::Report,
            confirm: false,
            kind: JobKind::Copy,
        },
    );
    let effects = b.app.planned(job, Ok(Box::new(plan)));
    said(effects)
}

#[test]
fn a_typed_confirmation_and_the_room_question_name_the_folder() {
    let mut b = bench();
    b.list_over(Side::Right);
    let row = format!("Under the list: {}", b.backup.display());
    let heard = planned(&mut b, |plan| plan.facts.typed = Some("40".to_owned()));
    let Some((
        _,
        Dialog::Edit {
            field, candidates, ..
        },
    )) = b.app.dialogs.last()
    else {
        panic!("no typed confirmation");
    };
    assert_eq!(
        field.label(),
        "Type 40 to go on, into backup under the list, or Escape"
    );
    assert!(heard[0].starts_with(field.label()), "{heard:?}");
    let rows = candidates.as_ref().unwrap().rows();
    assert_eq!(rows[0].label, row);
    assert_eq!(rows[1].label, "Not the focused row: a.txt");
    b.run(ids::CANCEL);

    let drive = place(&b.backup);
    planned(&mut b, |plan| {
        plan.facts.questions = vec![Preflight::NotEnoughRoom {
            drive,
            needed: 2,
            free: 1,
        }];
    });
    let (question, listing) = b.asked();
    assert_eq!(
        question,
        format!(
            "Copy 1 item to {}, under the list. Not enough room. Go on anyway? No is the default. y or n",
            b.backup.display()
        )
    );
    assert_eq!(listing[0], row);
}

// ---- Refused: the other panel's folder ----

#[test]
fn commands_with_no_question_refuse_the_other_panels_hidden_folder() {
    let mut b = bench();
    fs::write(b.backup.join("a.txt"), b"longer than here").unwrap();
    let effects = b.app.open(Side::Right, place(&b.backup.clone()), None);
    b.settle(effects);
    b.focus("a.txt");
    b.app.take_requests();
    b.list_over(Side::Right);
    let marked = b.app.panel(Side::Right).list().selected_count();
    for id in [
        ids::COMPARE_FILES,
        ids::COMPARE_PROPERTIES,
        ids::SELECT_DIFFERENCES,
        ids::TYPE_USER_1,
        ids::TYPE_USER_3,
    ] {
        b.refuses(id, OTHER_SHOWS_LIST);
    }
    assert_eq!(b.app.panel(Side::Left).list().selected_count(), 0);
    assert_eq!(b.app.panel(Side::Right).list().selected_count(), marked);
}

#[test]
fn two_marked_files_and_a_tool_on_this_file_still_run() {
    let mut b = bench();
    b.list_over(Side::Right);
    b.focus("a.txt");
    // Asked of the runtime, never started here.
    let effects = b.app.dispatch(&Command::new(ids::TYPE_USER_2));
    assert_eq!(said(effects), ["Running Read here on a.txt"]);
    assert!(
        b.app
            .take_requests()
            .iter()
            .any(|r| matches!(r, Request::Spawn(_)))
    );
    b.app
        .panel_mut(Side::Left)
        .list_mut()
        .select_matching(|row| row.id == "a.txt" || row.id == "b.txt");
    let effects = b.app.dispatch(&Command::new(ids::COMPARE_FILES));
    assert_eq!(said(effects), ["Comparing a.txt with b.txt"]);
}

fn tasks_bench() -> Bench {
    let mut b = bench();
    b.write_task("over-panels", "places = \"panels\"");
    let written = format!(
        "here = '{}'\nthere = '{}'",
        b.work.display(),
        b.backup.display()
    );
    b.write_task("written", &written);
    b.run(ids::TASKS_LIST);
    b
}

/// Focuses a task in the open Tasks list.
fn on_task(b: &mut Bench, name: &str) {
    match b.app.dialogs.last_mut() {
        Some((_, Dialog::Choose { list, .. })) => assert!(list.focus_id(name), "no {name}"),
        other => panic!("no Tasks list: {other:?}"),
    }
}

/// Run and Dry run of a task over the panels, from the list's keys and
/// from its actions, with this line and the list left open.
fn tasks_refuse(b: &mut Bench, line: &str) {
    on_task(b, "over-panels");
    b.refuses(ids::TASKS_RUN, line);
    b.refuses(ids::TASKS_DRY_RUN, line);
    b.refuses(ids::TASKS_NEW, line);
    b.run(ids::ACCEPT);
    assert_eq!(
        b.app.top_tasks().map(tasks::TasksWants::purpose),
        Some("TaskActions")
    );
    let dialogs = b.app.dialogs.len();
    for row in ["run", "dry-run"] {
        on_task(b, row);
        let effects = b.app.dispatch(&Command::new(ids::ACCEPT));
        b.refused(effects, dialogs, line, row);
    }
}

#[test]
fn a_task_over_the_panels_is_refused_and_one_with_written_folders_runs() {
    let mut b = tasks_bench();
    b.list_over(Side::Right);
    tasks_refuse(&mut b, OTHER_SHOWS_LIST);
    // Save as script reads only this panel: its forms open.
    on_task(&mut b, "script");
    b.run(ids::ACCEPT);
    assert_eq!(
        b.app.top_tasks().map(tasks::TasksWants::purpose),
        Some("ScriptForms")
    );
    for side in [Side::Right, Side::Left] {
        let mut b = tasks_bench();
        b.list_over(side);
        on_task(&mut b, "written");
        let heard = b.run(ids::TASKS_DRY_RUN);
        assert!(
            heard
                .iter()
                .all(|l| l != OTHER_SHOWS_LIST && l != THIS_SHOWS_LIST),
            "{heard:?}"
        );
        assert!(
            matches!(b.app.dialogs.last(), Some((_, Dialog::Read { .. }))),
            "{heard:?}"
        );
    }
}

// ---- Refused: this panel's folder ----

#[test]
fn commands_that_work_in_this_panels_hidden_folder_are_refused() {
    let mut b = bench();
    b.list_over(Side::Left);
    b.refuses(ids::SHELL_HERE, THIS_SHOWS_LIST);
    b.refuses(ids::THIS_IN_OTHER, THIS_SHOWS_LIST);
    assert_eq!(b.app.panel(Side::Right).place(), &place(&b.backup));
    // With no task list open, the task commands keep their line.
    for id in [ids::TASKS_RUN, ids::TASKS_NEW, ids::MAKE_FOLDER] {
        b.refuses(id, "This row is not a file.");
    }
}

#[test]
fn the_tasks_commands_refuse_this_panels_hidden_folder_first() {
    // Both panels show a list: this panel's line is the one said.
    for both in [false, true] {
        let mut b = tasks_bench();
        b.list_over(Side::Left);
        if both {
            b.list_over(Side::Right);
        }
        on_task(&mut b, "over-panels");
        b.refuses(ids::SCRIPT_SAVE, THIS_SHOWS_LIST);
        tasks_refuse(&mut b, THIS_SHOWS_LIST);
        let dialogs = b.app.dialogs.len();
        on_task(&mut b, "script");
        let effects = b.app.dispatch(&Command::new(ids::ACCEPT));
        b.refused(effects, dialogs, THIS_SHOWS_LIST, "script");
    }
}

#[test]
fn shell_here_and_this_in_other_run_when_this_folder_shows() {
    let mut b = bench();
    b.list_over(Side::Right);
    let effects = b.app.dispatch(&Command::new(ids::SHELL_HERE));
    assert_eq!(said(effects), ["Shell here: exit the shell to come back."]);
    // The request is taken here, so no shell starts.
    assert!(
        b.app
            .take_requests()
            .iter()
            .any(|r| matches!(r, Request::Spawn(_)))
    );
    let heard = b.run(ids::THIS_IN_OTHER);
    assert!(heard.contains(&"Other panel: work".to_owned()), "{heard:?}");
}

/// The point of each line is whole on a 40-cell display.
#[test]
fn the_refusals_say_the_point_in_forty_cells() {
    assert!(within_cells(OTHER_SHOWS_LIST, "Other panel shows a list."));
    assert_eq!(OTHER_SHOWS_LIST.chars().count(), 52);
    assert!(within_cells(THIS_SHOWS_LIST, "This panel shows a list."));
    assert_eq!(THIS_SHOWS_LIST.chars().count(), 45);
}
