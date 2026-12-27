//! Every dialog purpose (R27's commit 25, R30's commit 114): the app's
//! dialogs are 175 purposes drawn as seven shapes: the 77 variants of
//! `Purpose` in `crates/diroxide-app/src/app.rs`, and the 35 lists and
//! questions the alpha 4 lanes host under `Organize` and `RunArchive`,
//! each with its own name (`Wants::purpose` in `app/organize.rs`), and
//! since alpha 5 the tabs' 4 and the 37 dialogs the app lanes host in
//! their own files ([`HOSTED_FILES`]), and alpha 6's 22 in three more
//! such files (tasks, extended attributes, tags), 175 in all. This
//! test opens each one the app can open from a test through the window,
//! checking that the dialog has a name and that the keyboard focus is on
//! a named control inside it. The purposes it cannot open are listed
//! apart, each with the reason; the two lists together are held against
//! the names as the source declares them, so a purpose added later fails
//! here until it is opened or said. Each opened dialog's purpose is
//! checked by the app's own test hook (lane A5's `App::dialog_purpose`),
//! not only its title. The trash browser, a junction offered for a
//! refused link and an item that cannot be read are made with the file
//! system crate's doubles (`tests/it/doubles.rs`), so they open on every
//! system; every window runs its helper programs through a tools double
//! that starts none, and Open with lists two made-up programs.
//!
//! The purposes are opened in nine tests of about nineteen each, so a
//! loaded machine stretches nine short tests that run side by side rather
//! than one long one (the run of over eight minutes AE saw while another
//! lane built, Saturday, November 7, 2026). The extended-attribute
//! editor's six open over the engine's fake provider (`rig::over_fake`).

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use diroxide_app::config::Paths;
use diroxide_app::{Answer, AppEvent, AppOptions, AskId, Question};
use diroxide_core::{SecretKind, SecretRequest, Side};
use masonry::accesskit::Role;

use crate::doubles::{Doubles, OneItemBin, TwoPrograms, WindowTools};
use crate::rig::{HostOf, Rig, app_with, name_of};
use crate::steps::step;

/// The purposes no test can open, each with the reason, in words: none
/// since the file system crate's doubles (lane A5 removed JobHistory,
/// whose dialog the Jobs list had replaced).
const UNREACHABLE: &[(&str, &str)] = &[];

/// How many purposes the app declares: 77 variants of `Purpose`, the
/// 35 hosted lists and questions of alpha 4, the 4 of the tabs, and
/// alpha 5's 37: batch rename's 17, compare and synchronize's 6,
/// duplicates' 7 and the lists' 7 (lane AS added FlatCopy, the
/// keep-folders question); and alpha 6's 22: saved tasks and scripts'
/// 11, the extended-attribute editor's 6, tags and labels as text's 5,
/// and the duplicates' follow-ups' 4 (lane FA: the link's kind and
/// question, the delete for good's question and its typed count).
const PURPOSES: usize = 179;

/// The purposes whose scenario may say "not made on this system", each
/// for its reason: a symbolic link needs Developer Mode on Windows; the
/// outline needs the syntax set; the preview's three need the quick view
/// to take the focus; Change owner's three are Unix's (Windows hands off
/// to its Security dialog); the internet mark needs a disk that keeps
/// extended attributes or streams.
const MAY_BE_ABSENT: &[&str] = &[
    "Relink",
    "ViewerOutline",
    "PreviewFind",
    "PreviewLinks",
    "PreviewLink",
    "OwnerForm",
    "OwnerName",
    "GroupName",
    "MarkQuestion",
];

/// The names `dialog_purpose` can give, as the source declares them: the
/// string arms of `Purpose::name` in `app.rs` and of `Wants::purpose` in
/// `app/organize.rs`.
fn purpose_names() -> BTreeSet<String> {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../diroxide-app/src");
    let arms = |file: &str, start: &str| -> Vec<String> {
        let source = std::fs::read_to_string(src.join(file))
            .unwrap()
            .replace("\r\n", "\n");
        let body = source
            .split(start)
            .nth(1)
            .unwrap_or_else(|| panic!("{start} not in {file}"))
            .split("\n    }\n")
            .next()
            .unwrap()
            .to_owned();
        body.split("=> \"")
            .skip(1)
            .map(|rest| rest.split('"').next().unwrap().to_owned())
            .collect()
    };
    let mut names: BTreeSet<String> = BTreeSet::new();
    let mut found = arms("app.rs", "impl Purpose {");
    // The hosted lists' names: alpha 4's in `organize.rs`, and alpha 5's
    // in each app lane's own file, hosted under `Wants` there.
    for file in HOSTED_FILES {
        found.extend(arms(file, "fn purpose(&self) -> &'static str {"));
    }
    for name in found {
        assert!(names.insert(name.clone()), "{name} twice");
    }
    names
}

/// The app's files whose `purpose` function names hosted dialogs: alpha
/// 4's under `Organize`, and alpha 5's batch rename (RA), compare and
/// synchronize (SA), duplicates (DA) and lists (LA). A lane that hosts
/// dialogs in a new file adds it here, or its purposes go unopened.
const HOSTED_FILES: [&str; 8] = [
    "app/organize.rs",
    "app/renaming.rs",
    "app/syncing.rs",
    "app/duplicates.rs",
    "app/collections.rs",
    // Alpha 6: saved tasks and scripts (KA), the extended-attribute
    // editor (XA), tags and labels as text (GA).
    "app/tasks.rs",
    "app/extended.rs",
    "app/tags.rs",
];

#[test]
fn every_purpose_function_in_the_app_is_read() {
    // Any `fn purpose(&self) -> &'static str` in the app's source is in
    // HOSTED_FILES, so a later lane's hosted dialogs cannot be missed.
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("../diroxide-app/src");
    let mut stack = vec![src.clone()];
    let mut holders = BTreeSet::new();
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                if text.contains("fn purpose(&self) -> &'static str {") {
                    let rel = path.strip_prefix(&src).unwrap();
                    let rel = rel.to_string_lossy().replace('\\', "/");
                    holders.insert(rel);
                }
            }
        }
    }
    let listed: BTreeSet<String> = HOSTED_FILES.iter().map(|f| (*f).to_owned()).collect();
    assert_eq!(holders, listed);
}

/// The variants of `Purpose` as `app.rs` declares them.
fn purpose_variants() -> BTreeSet<String> {
    let source = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../diroxide-app/src/app.rs"),
    )
    .unwrap();
    let body = source
        .split("enum Purpose {")
        .nth(1)
        .unwrap()
        .split("\n}")
        .next()
        .unwrap();
    body.lines()
        .filter_map(|line| {
            let line = line.strip_prefix("    ")?;
            let first = line.chars().next()?;
            if !first.is_ascii_uppercase() {
                return None;
            }
            let name: String = line
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect();
            Some(name)
        })
        .collect()
}

/// A stored (uncompressed) zip archive of `files`, written by hand, so
/// the test needs no archive crate.
pub fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        let head = |sig: u32, out: &mut Vec<u8>, central: bool| {
            out.extend(sig.to_le_bytes());
            if central {
                out.extend(20u16.to_le_bytes());
            }
            out.extend(20u16.to_le_bytes());
            out.extend(0u16.to_le_bytes()); // flags
            out.extend(0u16.to_le_bytes()); // stored
            out.extend(0u16.to_le_bytes()); // time
            out.extend(0x21u16.to_le_bytes()); // January 1, 1980
            out.extend(crc.to_le_bytes());
            out.extend(size.to_le_bytes());
            out.extend(size.to_le_bytes());
            out.extend((name.len() as u16).to_le_bytes());
            out.extend(0u16.to_le_bytes()); // extra
        };
        head(0x0403_4b50, &mut out, false);
        out.extend(name.as_bytes());
        out.extend(*data);
        head(0x0201_4b50, &mut central, true);
        central.extend(0u16.to_le_bytes()); // comment
        central.extend(0u16.to_le_bytes()); // disk
        central.extend(0u16.to_le_bytes()); // internal
        central.extend(0u32.to_le_bytes()); // external
        central.extend(offset.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    let size = central.len() as u32;
    out.extend(central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend((files.len() as u16).to_le_bytes());
    out.extend(size.to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out
}

const NOTES_MD: &str = "# Crows\n\nCrows remember faces.\n\n## Jimothy\n\nSee [the wiki](https://example.org/jimothy).\n\n## Portland\n\nKeep it weird.\n";

/// The folder every scenario starts in: `work`, with `Backup` beside
/// its files as the right panel.
fn world(root: &Path) -> PathBuf {
    let work = root.join("work");
    std::fs::create_dir_all(work.join("Backup")).unwrap();
    std::fs::create_dir_all(work.join("Photos")).unwrap();
    std::fs::write(work.join("Photos").join("crow.jpg"), b"caw").unwrap();
    std::fs::write(work.join("report.pdf"), vec![b'r'; 2100]).unwrap();
    std::fs::write(work.join("notes.txt"), b"notes of the crows\n").unwrap();
    std::fs::write(work.join("a.txt"), b"one\ntwo\nthree\n").unwrap();
    std::fs::write(work.join("b.txt"), b"one\nTWO\nthree\n").unwrap();
    std::fs::write(work.join("notes.md"), NOTES_MD).unwrap();
    std::fs::write(
        work.join("course.zip"),
        stored_zip(&[("lesson.txt", b"lesson one\n"), ("quiz.txt", b"quiz\n")]),
    )
    .unwrap();
    std::fs::write(work.join("Backup").join("report.pdf"), b"old").unwrap();
    work
}

/// A window over `work` (left) and its Backup (right), with the
/// settings changed by `change`, its own config and state folders under
/// `root`, and no components fetched.
fn window(root: &Path, change: impl FnOnce(&mut AppOptions)) -> Rig {
    window_finding(root, change, &[])
}

/// The same window, its tools double finding `tools` (by registry id)
/// and starting none; Open with lists two made-up programs.
fn window_finding(
    root: &Path,
    change: impl FnOnce(&mut AppOptions),
    tools: &[&'static str],
) -> Rig {
    let work = world(root);
    let (mut app, runtime) = app_with(&work, &work.join("Backup"), change);
    let tools = Arc::new(WindowTools::finding(tools));
    app.set_tool_runner(tools.clone());
    let paths = Paths::new(root.join("config"), root.join("state"));
    let runtime = runtime
        .with_paths(paths)
        .with_components_offline()
        .with_tool_runner(tools)
        .with_open_with(Arc::new(TwoPrograms));
    Rig::new(app, runtime)
}

/// The same window over the file system crate's doubles: the local disk
/// with `doubles`' refusals, and the trash `bin` in place of the
/// owner's.
fn window_over(root: &Path, doubles: Doubles, bin: Option<OneItemBin>) -> Rig {
    let work = world(root);
    let (app, _) = app_with(&work, &work.join("Backup"), |_| {});
    let mut registry = diroxide_vfs::Registry::new();
    registry.set_local(Arc::new(doubles));
    let paths = Paths::new(root.join("config"), root.join("state"));
    let mut runtime = diroxide_app::test_doors::runtime(Arc::new(registry))
        .with_paths(paths)
        .with_components_offline();
    if let Some(bin) = bin {
        runtime = runtime.with_trash_bin(Arc::new(bin));
    }
    Rig::new(app, runtime)
}

fn focus(rig: &mut Rig, name: &str) {
    assert!(rig.f.app_mut().focus_name(Side::Left, name), "{name}");
    rig.refresh();
}

fn mark(rig: &mut Rig, names: &[&str]) {
    let names: Vec<String> = names.iter().map(|n| (*n).to_owned()).collect();
    rig.f.app_mut().mark_names(Side::Left, &names, true);
    rig.refresh();
}

/// Chooses the open dialog's row with `id`, as Enter on it does. With no
/// dialog open it does nothing, so the scenario's check names the
/// purpose that did not open rather than stopping its whole part.
fn answer(rig: &mut Rig, id: &str) {
    let Some((dialog, _)) = rig.f.app().dialog() else {
        eprintln!("no dialog to answer {id}; said {:?}", rig.spoken().last());
        return;
    };
    let now = rig.now;
    rig.f.event(
        &mut HostOf(&mut rig.h),
        AppEvent::Answer {
            dialog,
            answer: Answer::Chosen(id.to_owned()),
        },
        now,
    );
    rig.settle();
}

/// Sends the app a question as a worker would.
fn ask(rig: &mut Rig, question: Question) {
    let now = rig.now;
    rig.f.event(
        &mut HostOf(&mut rig.h),
        AppEvent::Asks {
            ask: AskId::new(1),
            question,
        },
        now,
    );
    rig.settle();
}

/// Waits for a dialog to open (one a worker's result opens).
fn wait(rig: &mut Rig) {
    rig.settle_until(|rig| rig.dialog_name().is_some());
}

/// Chooses the open list's row whose name starts with `start`, by keys.
fn choose(rig: &mut Rig, start: &str) {
    // The choices' options, not the lines of a question's message, which
    // is a list to read before them ("Message, 2 lines").
    let mut in_message = false;
    let mut names: Vec<String> = Vec::new();
    for (role, name) in rig.dialog_walk() {
        if role == Role::ListBox {
            in_message = name.starts_with("Message, ");
        } else if role == Role::ListBoxOption && !in_message {
            names.push(name);
        }
    }
    let at = names
        .iter()
        .position(|n| n.starts_with(start))
        .unwrap_or_else(|| panic!("no row {start} in {names:?}"));
    rig.press("home");
    for _ in 0..at {
        rig.press("down");
    }
    rig.press("enter");
}

/// A scenario: the purpose, the start of the dialog's name ("" for any),
/// and what opens it.
type Open = fn(&Path) -> Option<Rig>;

/// Each purpose a test can open, with what opens it. A scenario gives
/// `None` where this system cannot make the situation (said in the
/// report); the test then names it.
fn scenarios() -> Vec<(&'static str, &'static str, Open)> {
    let mut all = first_scenarios();
    all.extend(hosted_scenarios());
    all.extend(rename_scenarios());
    all.extend(sync_scenarios());
    all.extend(dups_scenarios());
    all.extend(lists_scenarios());
    all.extend(tasks_scenarios());
    all.extend(extended_scenarios());
    all.extend(tags_scenarios());
    all
}

/// A place as a TOML literal string, for a task file.
fn literal(path: &Path) -> String {
    format!("'{}'", path.display())
}

/// The mirror task: `work` mirrored to `copies`, never approved, so its
/// removal of `copies`' old.txt asks first.
fn mirror_task(root: &Path) -> String {
    format!(
        "name = \"photos-to-nas\"\nkind = \"synchronize\"\nhere = {}\nthere = {}\nmode = \"mirror-there\"\non-question = \"stop\"\n\n[trigger]\nkind = \"manual\"\n",
        literal(&root.join("work")),
        literal(&root.join("copies"))
    )
}

/// The rename task, the one kind that needs no approval: spaces to
/// hyphens, then lower case, over `work`, where `My Notes.TXT` changes.
fn rename_task(root: &Path) -> String {
    format!(
        "name = \"tidy-names\"\nkind = \"rename\"\nhere = {}\n\n[trigger]\nkind = \"manual\"\n\n[[rename.pass]]\n[[rename.pass.rule]]\nkind = \"replace\"\nfind = \" \"\nwith = \"-\"\n\n[[rename.pass.rule]]\nkind = \"case\"\nform = \"lower\"\n",
        literal(&root.join("work"))
    )
}

/// A window over `work` (here) and `copies` (there) with these task
/// files in the test's own config folder; its launcher starts nothing,
/// its helper programs go to the tools double, and Open with lists two
/// made-up programs, so one stray Enter can start nothing.
fn tasks_window(root: &Path, tasks: &[(&str, String)]) -> Rig {
    use diroxide_gui::spawn::{Planned, WindowLauncher};
    let work = world(root);
    std::fs::write(work.join("My Notes.TXT"), b"notes").unwrap();
    let there = root.join("copies");
    std::fs::create_dir_all(&there).unwrap();
    std::fs::write(there.join("old.txt"), b"only there").unwrap();
    let folder = root.join("config").join(Paths::TASKS);
    std::fs::create_dir_all(&folder).unwrap();
    for (name, text) in tasks {
        std::fs::write(folder.join(format!("{name}.toml")), text).unwrap();
    }
    let (mut app, runtime) = app_with(&work, &there, |_| {});
    let tools = Arc::new(WindowTools::finding(&[]));
    app.set_tool_runner(tools.clone());
    let paths = Paths::new(root.join("config"), root.join("state"));
    let launcher = WindowLauncher::with_starter(Box::new(|_: &Planned| Ok(())));
    let runtime = runtime
        .with_paths(paths)
        .with_components_offline()
        .with_tool_runner(tools)
        .with_open_with(Arc::new(TwoPrograms))
        .with_launcher(Arc::new(launcher));
    Rig::new(app, runtime)
}

/// The Tasks list with the mirror task saved.
fn tasks_list(root: &Path) -> Rig {
    let mut rig = tasks_window(root, &[("photos-to-nas", mirror_task(root))]);
    rig.run("app.tasks");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("TasksList"));
    rig
}

/// A task's actions: the mirror task's.
fn task_actions(root: &Path) -> Rig {
    let mut rig = tasks_list(root);
    answer(&mut rig, "photos-to-nas");
    rig
}

/// The new task's form.
fn task_form(root: &Path) -> Rig {
    let mut rig = tasks_window(root, &[]);
    rig.run("tasks.new");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("TaskForm"));
    rig
}

/// Saved tasks and scripts (alpha 6, lane KA): no scenario chooses Edit
/// file or Remove, answers Yes to a run, or presses Enter where a file
/// would be written (the task's places, Save task, a script's name).
fn tasks_scenarios() -> Vec<(&'static str, &'static str, Open)> {
    vec![
        ("TasksList", "Tasks: 1 saved", |root| Some(tasks_list(root))),
        ("TaskActions", "", |root| Some(task_actions(root))),
        ("TaskApprove", "", |root| {
            let mut rig = task_actions(root);
            answer(&mut rig, "run");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("TaskApprove"));
            Some(rig)
        }),
        ("TaskRun", "", |root| {
            let mut rig = tasks_window(root, &[("tidy-names", rename_task(root))]);
            rig.run("app.tasks");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("TasksList"));
            answer(&mut rig, "tidy-names");
            answer(&mut rig, "run");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("TaskRun"));
            Some(rig)
        }),
        ("TaskName", "", |root| {
            let mut rig = sync_plan(root);
            rig.run("tasks.save");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("TaskName"));
            Some(rig)
        }),
        ("TaskPlaces", "", |root| {
            let mut rig = sync_plan(root);
            rig.run("tasks.save");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("TaskName"));
            rig.type_text("photos-to-nas");
            rig.press("enter");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("TaskPlaces"));
            Some(rig)
        }),
        ("TaskForm", "New task", |root| Some(task_form(root))),
        ("TaskFormChoice", "", |root| {
            let mut rig = task_form(root);
            answer(&mut rig, "kind");
            Some(rig)
        }),
        ("TaskFormText", "", |root| {
            let mut rig = task_form(root);
            answer(&mut rig, "name");
            Some(rig)
        }),
        ("ScriptForms", "Save as script", |root| {
            let mut rig = task_actions(root);
            answer(&mut rig, "script");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("ScriptForms"));
            Some(rig)
        }),
        ("ScriptName", "", |root| {
            let mut rig = task_actions(root);
            answer(&mut rig, "script");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("ScriptForms"));
            choose(&mut rig, "");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("ScriptName"));
            Some(rig)
        }),
    ]
}

/// A window over the engine's fake provider, `f1.txt` focused, carrying
/// `user.note`, a short text value: the attributes live in memory, so
/// they open on every system and nothing touches the disk.
fn extended_items(_root: &Path) -> Rig {
    use crate::rig::{made_up, over_fake};
    let fake = diroxide_ops::fake::FakeProvider::new();
    let f1 = made_up("/set/attrs/work/f1.txt");
    fake.add_file(&f1, b"one");
    fake.add_folder(&made_up("/set/attrs/there"));
    fake.set_extended_now(&f1, "user.note", b"a short note");
    let mut rig = over_fake(
        &fake,
        &made_up("/set/attrs/work"),
        &made_up("/set/attrs/there"),
        |_| {},
    )
    .unwrap();
    focus(&mut rig, "f1.txt");
    rig.run("file.extended");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("ExtendedItems"));
    rig
}

/// The value of `user.note`.
fn extended_value(root: &Path) -> Rig {
    let mut rig = extended_items(root);
    answer(&mut rig, "item:user.note");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("ExtendedValue"));
    rig
}

/// The extended-attribute editor (alpha 6, lane XA), over the fake: no
/// scenario presses Enter on a value or answers Yes to a removal.
fn extended_scenarios() -> Vec<(&'static str, &'static str, Open)> {
    vec![
        ("ExtendedItems", "", |root| Some(extended_items(root))),
        ("ExtendedValue", "", |root| Some(extended_value(root))),
        ("ExtendedAddName", "", |root| {
            let mut rig = extended_items(root);
            answer(&mut rig, "add");
            Some(rig)
        }),
        ("ExtendedAddValue", "", |root| {
            let mut rig = extended_items(root);
            answer(&mut rig, "add");
            rig.type_text("user.added");
            rig.press("enter");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("ExtendedAddValue"));
            Some(rig)
        }),
        ("ExtendedEditValue", "", |root| {
            let mut rig = extended_value(root);
            answer(&mut rig, "edit");
            Some(rig)
        }),
        ("ExtendedRemove", "", |root| {
            let mut rig = extended_value(root);
            answer(&mut rig, "remove");
            Some(rig)
        }),
    ]
}

/// An ID3 version 2.3 tag of text frames (the app's tag tests' bytes).
fn id3v23(frames: &[(&str, &str)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (id, value) in frames {
        let mut text = vec![0];
        text.extend_from_slice(value.as_bytes());
        body.extend_from_slice(id.as_bytes());
        body.extend_from_slice(&u32::try_from(text.len()).unwrap().to_be_bytes());
        body.extend_from_slice(&[0, 0]);
        body.extend_from_slice(&text);
    }
    let size = u32::try_from(body.len()).unwrap();
    let mut out = b"ID3\x03\x00\x00".to_vec();
    out.extend_from_slice(&[
        ((size >> 21) & 0x7F) as u8,
        ((size >> 14) & 0x7F) as u8,
        ((size >> 7) & 0x7F) as u8,
        (size & 0x7F) as u8,
    ]);
    out.extend_from_slice(&body);
    out
}

/// A short silent song with a title, made from bytes in the test: 462
/// MPEG-1 Layer III frames at 128 kbps and 44.1 kHz.
fn song() -> Vec<u8> {
    let mut out = id3v23(&[
        ("TIT2", "Example Song"),
        ("TPE1", "Ada Example"),
        ("TALB", "Example Album"),
    ]);
    for _ in 0..462 {
        out.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        out.extend(std::iter::repeat_n(0u8, 417 - 4));
    }
    out
}

/// The tag form of song.mp3, a file the test made in its own folder.
fn tag_form(root: &Path) -> Rig {
    std::fs::create_dir_all(root.join("work")).unwrap();
    std::fs::write(root.join("work").join("song.mp3"), song()).unwrap();
    let mut rig = window_no_start(root);
    focus(&mut rig, "song.mp3");
    rig.run("file.edit-tags");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("TagForm"));
    rig
}

/// Edit labels as text on notes.txt: the buffer written into the test's
/// own state folder, the editor planned and dropped by the launcher that
/// starts nothing, then "Done editing?".
fn labels_done(root: &Path) -> Rig {
    let mut rig = window_no_start(root);
    focus(&mut rig, "notes.txt");
    rig.run("label.edit-as-text");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("LabelsEditorDone"));
    rig
}

/// Tags and labels as text (alpha 6, lane GA): no scenario answers Yes
/// to the tag write or the labels' change; the one Yes is "Done
/// editing?", which only reads the buffer back.
fn tags_scenarios() -> Vec<(&'static str, &'static str, Open)> {
    vec![
        ("TagForm", "Tags of song.mp3", |root| Some(tag_form(root))),
        ("TagField", "", |root| {
            let mut rig = tag_form(root);
            answer(&mut rig, "field-0");
            Some(rig)
        }),
        ("TagWrite", "", |root| {
            let mut rig = tag_form(root);
            answer(&mut rig, "field-0");
            rig.type_text(" Two");
            rig.press("enter");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("TagForm"));
            answer(&mut rig, "write");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("TagWrite"));
            Some(rig)
        }),
        ("LabelsEditorDone", "Done editing", |root| {
            Some(labels_done(root))
        }),
        ("LabelsChange", "", |root| {
            let mut rig = labels_done(root);
            // The test's own buffer gains a label for notes.txt.
            let state = root.join("state");
            let buffer = std::fs::read_dir(&state)
                .unwrap()
                .filter_map(Result::ok)
                .map(|e| e.path())
                .find(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("labels-"))
                })
                .unwrap();
            std::fs::write(&buffer, "notes.txt: Work\n").unwrap();
            let Some((dialog, _)) = rig.f.app().dialog() else {
                return Some(rig);
            };
            let now = rig.now;
            rig.f.event(
                &mut HostOf(&mut rig.h),
                AppEvent::Answer {
                    dialog,
                    answer: Answer::Yes,
                },
                now,
            );
            rig.settle();
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("LabelsChange"));
            Some(rig)
        }),
    ]
}

/// The window over `work` whose launcher starts nothing: the editor door
/// of batch rename plans its editor and the double drops it, so no test
/// starts a program.
fn window_no_start(root: &Path) -> Rig {
    use diroxide_gui::spawn::{Planned, WindowLauncher};
    let work = world(root);
    let (app, runtime) = app_with(&work, &work.join("Backup"), |_| {});
    let paths = Paths::new(root.join("config"), root.join("state"));
    let launcher = WindowLauncher::with_starter(Box::new(|_: &Planned| Ok(())));
    let runtime = runtime
        .with_paths(paths)
        .with_components_offline()
        .with_launcher(Arc::new(launcher));
    Rig::new(app, runtime)
}

/// Batch rename's rules list over two marked files (lane RA).
fn rename_rules(root: &Path) -> Rig {
    let mut rig = window_no_start(root);
    mark(&mut rig, &["a.txt", "b.txt"]);
    rig.run("rename.batch");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("RenameRules"));
    planned(&mut rig);
    rig
}

/// The same, with one rule added: Replace "a" with "c".
fn rename_with_rule(root: &Path) -> Rig {
    let mut rig = rename_rules(root);
    answer(&mut rig, "add");
    answer(&mut rig, "replace");
    rig.type_text("a");
    rig.press("enter");
    rig.type_text("c");
    rig.press("enter");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("RenameRules"));
    planned(&mut rig);
    rig
}

/// Settles until the batch rename's plan has arrived (lane SF: every
/// plan is made on a worker): no row and no name of the open dialog says
/// "Planning" any more.
fn planned(rig: &mut Rig) {
    rig.settle_until(|rig| {
        !rig.dialog_walk()
            .iter()
            .any(|(_, name)| name.starts_with("Planning"))
    });
}

/// The rename preview, its plan arrived.
fn preview(rig: &mut Rig) {
    answer(rig, "count");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("RenamePreview"));
    planned(rig);
}

/// Batch rename (alpha 5, lane RA): the rules list, its prompts and
/// lists, the preview and a row's actions, the question before the run,
/// the editor door's question and the presets.
fn rename_scenarios() -> Vec<(&'static str, &'static str, Open)> {
    vec![
        ("RenameRules", "", |root| Some(rename_rules(root))),
        ("RenameKinds", "", |root| {
            let mut rig = rename_rules(root);
            answer(&mut rig, "add");
            Some(rig)
        }),
        ("RenameRuleField", "", |root| {
            let mut rig = rename_rules(root);
            answer(&mut rig, "add");
            answer(&mut rig, "replace");
            Some(rig)
        }),
        ("RenamePlaceholders", "", |root| {
            let mut rig = rename_rules(root);
            answer(&mut rig, "add");
            answer(&mut rig, "template");
            Some(rig)
        }),
        ("RenameCases", "", |root| {
            let mut rig = rename_rules(root);
            answer(&mut rig, "add");
            answer(&mut rig, "case");
            Some(rig)
        }),
        ("RenameTidies", "", |root| {
            let mut rig = rename_rules(root);
            answer(&mut rig, "add");
            answer(&mut rig, "tidy");
            Some(rig)
        }),
        ("RenameRuleActions", "", |root| {
            let mut rig = rename_with_rule(root);
            answer(&mut rig, "rule-0");
            Some(rig)
        }),
        ("RenameCounter", "", |root| {
            let mut rig = rename_rules(root);
            answer(&mut rig, "counter");
            Some(rig)
        }),
        ("RenamePreview", "", |root| {
            let mut rig = rename_with_rule(root);
            preview(&mut rig);
            Some(rig)
        }),
        ("RenameRow", "", |root| {
            let mut rig = rename_with_rule(root);
            preview(&mut rig);
            answer(&mut rig, "0");
            Some(rig)
        }),
        ("RenameRowName", "", |root| {
            let mut rig = rename_with_rule(root);
            preview(&mut rig);
            answer(&mut rig, "0");
            answer(&mut rig, "edit");
            Some(rig)
        }),
        ("RenameConfirm", "", |root| {
            let mut rig = rename_with_rule(root);
            answer(&mut rig, "apply");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("RenameConfirm"));
            Some(rig)
        }),
        ("RenameEditorDone", "Done editing", |root| {
            let mut rig = rename_rules(root);
            answer(&mut rig, "editor");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("RenameEditorDone"));
            Some(rig)
        }),
        ("RenamePresets", "", |root| {
            let mut rig = rename_rules(root);
            answer(&mut rig, "presets");
            Some(rig)
        }),
        ("RenamePresetName", "", |root| {
            // A preset needs a rule to save.
            let mut rig = rename_with_rule(root);
            answer(&mut rig, "presets");
            answer(&mut rig, "save");
            Some(rig)
        }),
        ("RenamePresetActions", "", |root| {
            let mut rig = rename_preset_saved(root);
            answer(&mut rig, "preset-0");
            Some(rig)
        }),
        ("RenameDeletePreset", "", |root| {
            let mut rig = rename_preset_saved(root);
            answer(&mut rig, "preset-0");
            answer(&mut rig, "delete");
            Some(rig)
        }),
    ]
}

/// The presets list with one preset, Trip, saved in the config folder.
fn rename_preset_saved(root: &Path) -> Rig {
    let mut rig = rename_with_rule(root);
    answer(&mut rig, "presets");
    answer(&mut rig, "save");
    rig.type_text("Trip");
    rig.press("enter");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("RenameRules"));
    rig.run("rename.presets");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("RenamePresets"));
    rig
}

/// Compare folders' result: work here and Backup there, by size and
/// time (lane SA).
fn sync_result(root: &Path) -> Rig {
    let mut rig = sync_window(root);
    rig.run("compare.folders");
    answer(&mut rig, "by-time");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("SyncResult"));
    rig
}

/// A window over `work` (here) and `copies` (there), a folder beside it
/// with a smaller report.pdf and a file only there: compare refuses a
/// folder inside the other, as Backup is inside `work`.
fn sync_window(root: &Path) -> Rig {
    let work = world(root);
    let there = root.join("copies");
    std::fs::create_dir_all(&there).unwrap();
    std::fs::write(there.join("report.pdf"), b"old").unwrap();
    std::fs::write(there.join("old.txt"), b"only there").unwrap();
    let (app, runtime) = app_with(&work, &there, |_| {});
    let paths = Paths::new(root.join("config"), root.join("state"));
    Rig::new(app, runtime.with_paths(paths).with_components_offline())
}

/// The synchronize plan: Update the other panel.
fn sync_plan(root: &Path) -> Rig {
    let mut rig = sync_result(root);
    answer(&mut rig, "a:sync");
    answer(&mut rig, "m:UpdateThere");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("SyncPlan"));
    rig
}

/// Compare folders and synchronize (alpha 5, lane SA).
fn sync_scenarios() -> Vec<(&'static str, &'static str, Open)> {
    vec![
        ("SyncCriteria", "Compare folders", |root| {
            let mut rig = sync_window(root);
            rig.run("compare.folders");
            Some(rig)
        }),
        ("SyncResult", "", |root| Some(sync_result(root))),
        ("SyncModes", "Synchronize how", |root| {
            let mut rig = sync_result(root);
            answer(&mut rig, "a:sync");
            Some(rig)
        }),
        ("SyncPlan", "", |root| Some(sync_plan(root))),
        ("SyncRowActions", "", |root| {
            let mut rig = sync_plan(root);
            choose(&mut rig, "Copy there: ");
            Some(rig)
        }),
        ("SyncConfirm", "Synchronize ", |root| {
            let mut rig = sync_plan(root);
            answer(&mut rig, "a:run");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("SyncConfirm"));
            Some(rig)
        }),
    ]
}

/// A window over `work` with two copies of one file, one in Photos.
fn dups_window(root: &Path, change: impl FnOnce(&mut AppOptions)) -> Rig {
    let work = root.join("work");
    std::fs::create_dir_all(work.join("Photos")).unwrap();
    std::fs::write(work.join("copy-one.txt"), b"the same words").unwrap();
    std::fs::write(work.join("Photos").join("copy-two.txt"), b"the same words").unwrap();
    window(root, change)
}

/// The duplicates' groups, found in this folder (lane DA).
fn dups_groups(root: &Path) -> Rig {
    let mut rig = dups_window(root, |_| {});
    rig.run("dups.find");
    rig.press("enter");
    choose(&mut rig, "Find now");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("DupsGroups"));
    rig
}

/// Duplicates (alpha 5, lane DA): where, the options, the large read's
/// question, the groups, a group's copies, the keep rules, the trash.
fn dups_scenarios() -> Vec<(&'static str, &'static str, Open)> {
    vec![
        ("DupsScope", "Find duplicates where", |root| {
            let mut rig = dups_window(root, |_| {});
            rig.run("dups.find");
            Some(rig)
        }),
        ("DupsOptions", "Find duplicates options", |root| {
            let mut rig = dups_window(root, |_| {});
            rig.run("dups.find");
            rig.press("enter");
            Some(rig)
        }),
        ("DupsEstimate", "Read ", |root| {
            // Two files past the quick check go to the full hash, and
            // asking above 0 GB asks before any read.
            let work = root.join("work");
            std::fs::create_dir_all(&work).unwrap();
            let big = vec![7u8; 200_000];
            std::fs::write(work.join("one.bin"), &big).unwrap();
            std::fs::write(work.join("two.bin"), &big).unwrap();
            let mut rig = window(root, |options| {
                options.settings.duplicates.ask_above_gb = 0;
            });
            rig.run("dups.find");
            rig.press("enter");
            choose(&mut rig, "Find now");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("DupsEstimate"));
            Some(rig)
        }),
        ("DupsGroups", "", |root| Some(dups_groups(root))),
        ("DupsMembers", "", |root| {
            let mut rig = dups_groups(root);
            choose(&mut rig, "Group 1");
            Some(rig)
        }),
        ("DupsRules", "Choose copies to keep", |root| {
            let mut rig = dups_groups(root);
            rig.run("dups.keep");
            Some(rig)
        }),
        ("DupsTrash", "Trash 1 copy", |root| {
            let mut rig = dups_groups(root);
            rig.run("dups.keep");
            rig.press("enter");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("DupsGroups"));
            choose(&mut rig, "Move the marked to the trash");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("DupsTrash"));
            Some(rig)
        }),
        ("DupsLinkKind", "Which kind of link", |root| {
            let mut rig = dups_marked(root);
            rig.run("dups.link");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("DupsLinkKind"));
            Some(rig)
        }),
        // The question only: no scenario answers Yes to a link.
        ("DupsLink", "Link 1 copy", |root| {
            let mut rig = dups_marked(root);
            answer(&mut rig, "hard");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("DupsLink"));
            Some(rig)
        }),
        // The question only: no scenario answers Yes to it.
        ("DupsForGood", "Delete 1 file for good", |root| {
            let mut rig = dups_marked(root);
            answer(&mut rig, "for-good");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("DupsForGood"));
            Some(rig)
        }),
        // The field only: nothing is typed into it.
        ("DupsForGoodCount", "Type 1 to delete", |root| {
            Some(dups_for_good_count(root))
        }),
    ]
}

/// The delete for good's typed-count field (lane FA), on the lead's
/// ruling the one scenario that answers Yes to DupsForGood: that Yes
/// only opens the field. Over the test's own folder, the trash a double
/// that holds one made-up item, never the owner's. Nothing is typed.
fn dups_for_good_count(root: &Path) -> Rig {
    let work = root.join("work");
    std::fs::create_dir_all(work.join("Photos")).unwrap();
    std::fs::write(work.join("copy-one.txt"), b"the same words").unwrap();
    std::fs::write(work.join("Photos").join("copy-two.txt"), b"the same words").unwrap();
    let gone = diroxide_core::Place::parse(work.join("gone.txt").to_str().unwrap()).unwrap();
    let mut rig = window_over(root, Doubles::default(), Some(OneItemBin::holding(gone)));
    rig.run("dups.find");
    rig.press("enter");
    choose(&mut rig, "Find now");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("DupsGroups"));
    rig.run("dups.keep");
    rig.press("enter");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("DupsGroups"));
    answer(&mut rig, "for-good");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("DupsForGood"));
    let Some((dialog, _)) = rig.f.app().dialog() else {
        return rig;
    };
    let now = rig.now;
    rig.f.event(
        &mut HostOf(&mut rig.h),
        AppEvent::Answer {
            dialog,
            answer: Answer::Yes,
        },
        now,
    );
    // The window draws the field, as after any step.
    rig.settle();
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("DupsForGoodCount"));
    rig
}

/// The synchronize plan's and the rules list's new rows (lane SF) reach
/// lane KA's first prompts: "Save as task" the task's name, "Save as
/// script" the script's forms. Escape leaves each with nothing saved,
/// and the plan or list still open with the same rows.
#[test]
fn the_save_rows_reach_the_first_prompt_and_escape_saves_nothing() {
    type Make = fn(&Path) -> Rig;
    let cases: [(&str, &str, Make); 4] = [
        ("SyncPlan", "Save as task", |root| sync_plan(root)),
        ("SyncPlan", "Save as script", |root| sync_plan(root)),
        ("RenameRules", "Save as task", |root| rename_with_rule(root)),
        ("RenameRules", "Save as script", |root| {
            rename_with_rule(root)
        }),
    ];
    for (purpose, row, make) in cases {
        let root = tempfile::Builder::new()
            .prefix("gui-it-save-row-")
            .tempdir()
            .unwrap();
        let mut rig = make(root.path());
        assert_eq!(rig.f.app().dialog_purpose(), Some(purpose));
        let rows = |rig: &Rig| -> Vec<String> {
            rig.dialog_walk()
                .into_iter()
                .filter(|(role, _)| *role == Role::ListBoxOption)
                .map(|(_, name)| name)
                .collect()
        };
        let before = rows(&rig);
        choose(&mut rig, row);
        let first = if row == "Save as task" {
            "TaskName"
        } else {
            "ScriptForms"
        };
        rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some(first));
        assert_eq!(rig.f.app().dialog_purpose(), Some(first), "{purpose} {row}");
        rig.press("escape");
        rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some(purpose));
        assert_eq!(rig.f.app().dialog_purpose(), Some(purpose), "{row}");
        assert_eq!(rows(&rig), before, "{purpose} {row}: the rows changed");
        let tasks = root.path().join("config").join(Paths::TASKS);
        assert!(
            !tasks.exists() || std::fs::read_dir(&tasks).unwrap().next().is_none(),
            "a task was saved"
        );
    }
}

/// The typed-count field says what to type, takes nothing, and Escape
/// leaves it with both copies still on the disk.
#[test]
fn the_delete_for_good_count_field_deletes_nothing_on_escape() {
    let root = tempfile::Builder::new()
        .prefix("gui-it-for-good-")
        .tempdir()
        .unwrap();
    let mut rig = dups_for_good_count(root.path());
    assert_eq!(rig.f.app().dialog_purpose(), Some("DupsForGoodCount"));
    let (name, role, control) = checked(&rig).unwrap();
    assert_eq!(name, "Type 1 to delete 1 file for good");
    assert_eq!(control, name);
    assert_eq!(control.chars().count(), 32);
    assert_eq!(role, Role::TextInput);
    rig.press("escape");
    rig.settle();
    let work = root.path().join("work");
    assert!(work.join("copy-one.txt").exists());
    assert!(work.join("Photos").join("copy-two.txt").exists());
    assert!(
        rig.spoken()
            .iter()
            .any(|s| s.contains("Nothing deleted for good.")),
        "{:?}",
        rig.spoken()
    );
}

/// The duplicates' groups with the copies to go marked by the keep rule
/// (lane FA): the action rows act on them.
fn dups_marked(root: &Path) -> Rig {
    let mut rig = dups_groups(root);
    rig.run("dups.keep");
    rig.press("enter");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("DupsGroups"));
    rig
}

/// A collection, Trip, holding notes.txt (lane LA).
fn lists_collection(root: &Path) -> Rig {
    let mut rig = window(root, |_| {});
    focus(&mut rig, "notes.txt");
    rig.run("file.save-as-collection");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("CollectionName"));
    rig.type_text("Trip");
    rig.press("enter");
    rig.settle_until(|rig| rig.f.app().dialog().is_none());
    rig
}

/// The flat view of `work` on, its list in the lister.
fn flat_on(root: &Path) -> Rig {
    let mut rig = window(root, |_| {});
    rig.run("view.flat");
    answer(&mut rig, "start");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("Results"));
    rig
}

/// Lists that are not folders (alpha 5, lanes LA and AS): collections and
/// their name prompts, the removal question, the flat view's settings
/// and its keep-folders question.
fn lists_scenarios() -> Vec<(&'static str, &'static str, Open)> {
    vec![
        ("CollectionName", "Collection name", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.save-as-collection");
            wait(&mut rig);
            Some(rig)
        }),
        ("Collections", "Collections", |root| {
            let mut rig = lists_collection(root);
            rig.run("go.collections");
            wait(&mut rig);
            Some(rig)
        }),
        ("CollectionRename", "New name for Trip", |root| {
            let mut rig = lists_collection(root);
            rig.run("go.collections");
            wait(&mut rig);
            choose(&mut rig, "Rename a collection");
            rig.settle_until(|rig| {
                rig.dialog_name()
                    .is_some_and(|n| n.starts_with("Rename which"))
            });
            rig.press("home");
            rig.press("enter");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("CollectionRename"));
            Some(rig)
        }),
        ("CollectionRemove", "Remove collection Trip", |root| {
            let mut rig = lists_collection(root);
            rig.run("go.collections");
            wait(&mut rig);
            choose(&mut rig, "Remove a collection");
            rig.settle_until(|rig| {
                rig.dialog_name()
                    .is_some_and(|n| n.starts_with("Remove which"))
            });
            rig.press("home");
            rig.press("enter");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("CollectionRemove"));
            Some(rig)
        }),
        ("FlatView", "Flat view of work", |root| {
            let mut rig = window(root, |_| {});
            rig.run("view.flat");
            Some(rig)
        }),
        // Copy out of a flat view asks first (lane AS).
        ("FlatCopy", "Keep folders, or all in one folder?", |root| {
            let mut rig = flat_on(root);
            rig.press("f5");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("FlatCopy"));
            Some(rig)
        }),
        ("FlatViewDepth", "Depth", |root| {
            let mut rig = window(root, |_| {});
            rig.run("view.flat");
            answer(&mut rig, "depth");
            Some(rig)
        }),
    ]
}

/// The purposes of alpha 3 and before: the variants of `Purpose`.
fn first_scenarios() -> Vec<(&'static str, &'static str, Open)> {
    vec![
        ("RunPlan", "Copy 1 item to Backup", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.copy");
            Some(rig)
        }),
        ("TypedPlan", "", |root| {
            let mut rig = window(root, |_| {});
            let many = root.join("work").join("many");
            std::fs::create_dir_all(&many).unwrap();
            for n in 0..60 {
                std::fs::write(many.join(format!("f{n:02}.txt")), b"x").unwrap();
            }
            rig.run("panel.reload");
            focus(&mut rig, "many");
            rig.run("file.delete-permanently");
            wait(&mut rig);
            Some(rig)
        }),
        ("Quit", "Quit", |root| {
            let mut rig = window(root, |_| {});
            rig.run("go.path");
            rig.run("app.quit");
            Some(rig)
        }),
        ("RunProgram", "Run ", |root| {
            let mut rig = window(root, |_| {});
            let work = root.join("work");
            let name = if cfg!(windows) { "tool.bat" } else { "tool.sh" };
            std::fs::write(work.join(name), b"echo crow\n").unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(work.join(name), std::fs::Permissions::from_mode(0o755))
                    .unwrap();
            }
            rig.run("panel.reload");
            focus(&mut rig, name);
            rig.run("panel.enter");
            Some(rig)
        }),
        ("Conflict", "Name taken: report.pdf", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "report.pdf");
            rig.run("file.copy");
            rig.press("y");
            wait(&mut rig);
            Some(rig)
        }),
        ("ConflictName", "Rename the copy", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "report.pdf");
            rig.run("file.copy");
            rig.press("y");
            wait(&mut rig);
            choose(&mut rig, "Rename this copy");
            Some(rig)
        }),
        ("ItemError", "Could not", |root| item_error(root)),
        ("JunctionInstead", "Make a junction instead", |root| {
            junction(root)
        }),
        ("Trash", "Trash", |root| trash(root)),
        ("JobItems", "Copy finished", |root| job_items(root)),
        ("Secret", "Password for course.zip", |root| {
            let mut rig = window(root, |_| {});
            ask(
                &mut rig,
                Question::Secret {
                    job: None,
                    request: SecretRequest::new(SecretKind::ArchivePassword, "course.zip"),
                },
            );
            Some(rig)
        }),
        ("WrongPassword", "Wrong password", |root| {
            let mut rig = window(root, |_| {});
            ask(
                &mut rig,
                Question::Secret {
                    job: None,
                    request: SecretRequest::new(SecretKind::ArchivePassword, "course.zip")
                        .next_attempt(),
                },
            );
            Some(rig)
        }),
        ("Rename", "Rename notes.txt to", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.rename");
            Some(rig)
        }),
        ("Duplicate", "Duplicate notes.txt", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.duplicate");
            Some(rig)
        }),
        ("MakeFolder", "New folder", |root| {
            let mut rig = window(root, |_| {});
            rig.run("folder.make");
            Some(rig)
        }),
        ("GoPath", "Go to a path", |root| {
            let mut rig = window(root, |_| {});
            rig.run("go.path");
            Some(rig)
        }),
        ("Places", "Go to a place", |root| {
            let mut rig = window(root, |_| {});
            rig.run("go.places");
            Some(rig)
        }),
        ("History", "", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "Photos");
            rig.run("panel.enter");
            rig.run("go.history");
            Some(rig)
        }),
        ("Filter", "Filter", |root| {
            let mut rig = window(root, |_| {});
            rig.run("view.filter");
            Some(rig)
        }),
        ("FilterContents", "Read the contents", |root| {
            let mut rig = window(root, |_| {});
            rig.run("view.filter");
            rig.type_text("content:crows");
            rig.press("enter");
            wait(&mut rig);
            Some(rig)
        }),
        ("Pattern", "Select by pattern", |root| {
            let mut rig = window(root, |_| {});
            rig.run("select.pattern");
            Some(rig)
        }),
        ("SelectCount", "", |root| {
            let mut rig = window(root, |_| {});
            rig.run("select.pattern");
            rig.type_text("*.txt");
            rig.press("enter");
            Some(rig)
        }),
        ("SelectKind", "Select by kind", |root| {
            let mut rig = window(root, |_| {});
            rig.run("select.by-kind");
            Some(rig)
        }),
        ("NextRows", "Select the next rows", |root| {
            let mut rig = window(root, |_| {});
            rig.run("select.next-rows");
            Some(rig)
        }),
        ("SearchForm", "Search", |root| {
            let mut rig = window(root, |_| {});
            rig.run("search.find");
            Some(rig)
        }),
        ("SearchText", "", |root| {
            let mut rig = window(root, |_| {});
            rig.run("search.find");
            rig.press("enter");
            Some(rig)
        }),
        ("Results", "", |root| {
            let mut rig = window(root, |_| {});
            rig.run("search.largest");
            wait(&mut rig);
            Some(rig)
        }),
        ("Refine", "Refine", |root| {
            let mut rig = window(root, |_| {});
            rig.run("search.largest");
            wait(&mut rig);
            rig.press("ctrl+s");
            Some(rig)
        }),
        ("ResultsMenu", "Actions on the results", |root| {
            let mut rig = window(root, |_| {});
            rig.run("search.largest");
            wait(&mut rig);
            rig.press("shift+f10");
            Some(rig)
        }),
        ("ResultsHereMenu", "Actions on the results", |root| {
            let mut rig = window(root, |_| {});
            rig.run("search.largest");
            wait(&mut rig);
            rig.run("search.results-here");
            rig.press("shift+f10");
            Some(rig)
        }),
        ("SaveSearchName", "Save the search", |root| {
            let mut rig = window(root, |_| {});
            saved_search(&mut rig);
            rig.run("search.save");
            Some(rig)
        }),
        ("SavedList", "Saved searches", |root| {
            let mut rig = window(root, |_| {});
            rig.run("search.saved");
            wait(&mut rig);
            Some(rig)
        }),
        ("DeleteSaved", "Delete saved search", |root| {
            let mut rig = window(root, |_| {});
            saved_search(&mut rig);
            rig.run("search.save");
            rig.type_text("texts");
            rig.press("enter");
            while rig.dialog_name().is_some() {
                rig.press("escape");
            }
            rig.run("search.saved");
            wait(&mut rig);
            rig.press("delete");
            Some(rig)
        }),
        ("Space", "", |root| {
            let mut rig = window(root, |_| {});
            rig.run("search.space");
            wait(&mut rig);
            Some(rig)
        }),
        ("OfferSizeSort", "", |root| {
            let mut rig = window(root, |_| {});
            rig.run("dir.size-every-folder");
            wait(&mut rig);
            Some(rig)
        }),
        ("Compare", "", |root| {
            let mut rig = window(root, |_| {});
            mark(&mut rig, &["a.txt", "b.txt"]);
            rig.run("compare.files");
            wait(&mut rig);
            Some(rig)
        }),
        ("Unified", "Unified view", |root| {
            let mut rig = window(root, |_| {});
            mark(&mut rig, &["a.txt", "b.txt"]);
            rig.run("compare.files");
            wait(&mut rig);
            rig.press("u");
            Some(rig)
        }),
        ("CompareLarge", "Too large", |root| {
            let mut rig = window(root, |options| options.settings.compare.text_limit_mib = 0);
            mark(&mut rig, &["a.txt", "b.txt"]);
            rig.run("compare.files");
            wait(&mut rig);
            Some(rig)
        }),
        ("CompareMenu", "Actions on the compare", |root| {
            let mut rig = window(root, |_| {});
            mark(&mut rig, &["a.txt", "b.txt"]);
            rig.run("compare.files");
            wait(&mut rig);
            rig.press("shift+f10");
            Some(rig)
        }),
        ("PickDestination", "Copy 1 item to", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.copy-to");
            Some(rig)
        }),
        ("RunCommand", "Run in work", |root| {
            let mut rig = window(root, |_| {});
            rig.run("file.run-command");
            Some(rig)
        }),
        ("Palette", "Command palette", |root| {
            let mut rig = window(root, |_| {});
            rig.run("app.palette");
            Some(rig)
        }),
        ("MenuBar", "Menu bar", |root| {
            let mut rig = window(root, |_| {});
            rig.run("app.menu");
            Some(rig)
        }),
        ("Menu", "File", |root| {
            let mut rig = window(root, |_| {});
            rig.run("menu.file");
            Some(rig)
        }),
        ("ContextMenu", "Actions for notes.txt", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.context-menu");
            Some(rig)
        }),
        ("SortList", "Sort by", |root| {
            let mut rig = window(root, |_| {});
            rig.run("view.sort-list");
            Some(rig)
        }),
        ("Limit", "", |root| {
            let mut rig = window(root, |_| {});
            ask(
                &mut rig,
                Question::OnlineOnly {
                    name: "a.txt".to_owned(),
                    size: Some(1),
                },
            );
            Some(rig)
        }),
        ("ArchiveQuestion", "Expands to", |root| {
            let mut rig = window(root, |options| options.settings.archives.ask_total_gib = 0);
            focus(&mut rig, "course.zip");
            rig.run("archive.unpack");
            answer(&mut rig, "go");
            wait(&mut rig);
            Some(rig)
        }),
        ("RunArchive", "Unpack", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "course.zip");
            rig.run("archive.unpack");
            answer(&mut rig, "go");
            wait(&mut rig);
            Some(rig)
        }),
        ("PlanQuestion", "", |root| {
            let mut rig = window(root, |_| {});
            let work = root.join("work");
            std::fs::write(work.join("x.001"), vec![b'1'; 40_000]).unwrap();
            std::fs::write(work.join("x.002"), vec![b'2'; 10_000]).unwrap();
            std::fs::write(work.join("x.003"), vec![b'3'; 30_000]).unwrap();
            rig.run("panel.reload");
            focus(&mut rig, "x.001");
            rig.run("file.join");
            wait(&mut rig);
            Some(rig)
        }),
        ("PackForm", "Pack", |root| {
            let mut rig = window(root, |_| {});
            mark(&mut rig, &["notes.txt"]);
            rig.run("archive.pack");
            Some(rig)
        }),
        ("PackName", "Archive name", |root| {
            let mut rig = window(root, |_| {});
            mark(&mut rig, &["notes.txt"]);
            rig.run("archive.pack");
            answer(&mut rig, "name");
            Some(rig)
        }),
        ("PackChoice", "Format", |root| {
            let mut rig = window(root, |_| {});
            mark(&mut rig, &["notes.txt"]);
            rig.run("archive.pack");
            answer(&mut rig, "format");
            Some(rig)
        }),
        ("NewPassword", "New password", |root| {
            let mut rig = window(root, |_| {});
            mark(&mut rig, &["notes.txt"]);
            rig.run("archive.pack");
            answer(&mut rig, "password");
            Some(rig)
        }),
        ("UnpackForm", "Unpack", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "course.zip");
            rig.run("archive.unpack");
            Some(rig)
        }),
        ("SplitSize", "Split into", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "report.pdf");
            rig.run("file.split");
            Some(rig)
        }),
        ("SplitTyped", "Number of parts", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "report.pdf");
            rig.run("file.split");
            answer(&mut rig, "equal");
            Some(rig)
        }),
        ("TrashParts", "Move the 3 parts to the trash", |root| {
            trash_parts(root)
        }),
        ("LinkForm", "Make link", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.link");
            Some(rig)
        }),
        ("Relink", "Point ", |root| relink(root)),
        ("AccessForm", "Permissions", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.permissions");
            Some(rig)
        }),
        ("Details", "Details of notes.txt", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.details");
            wait(&mut rig);
            Some(rig)
        }),
        ("ViewerJump", "Go to line", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.view");
            rig.run("viewer.jump");
            Some(rig)
        }),
        ("ViewerSearch", "Search for", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.view");
            rig.run("viewer.search");
            Some(rig)
        }),
        ("ViewerOutline", "Outline", |root| viewer_outline(root)),
        ("PreviewFind", "Find in the preview", |root| {
            let mut rig = in_preview(root)?;
            rig.run("preview.find");
            Some(rig)
        }),
        ("PreviewLinks", "Links", |root| {
            let mut rig = in_preview(root)?;
            rig.run("preview.links");
            Some(rig)
        }),
        ("PreviewLink", "Open https://example.org/jimothy", |root| {
            let mut rig = in_preview(root)?;
            rig.run("preview.links");
            rig.press("enter");
            rig.run("preview.open-link");
            Some(rig)
        }),
        ("Settings", "Settings", |root| {
            let mut rig = window(root, |_| {});
            rig.run("app.settings");
            Some(rig)
        }),
        ("SettingValue", "Layout", |root| {
            let mut rig = window(root, |_| {});
            rig.run("app.settings");
            answer(&mut rig, "layout");
            Some(rig)
        }),
        ("SettingText", "Editor", |root| {
            let mut rig = window(root, |_| {});
            rig.run("app.settings");
            answer(&mut rig, "editor");
            Some(rig)
        }),
        ("Read", "Keyboard", |root| {
            let mut rig = window(root, |_| {});
            rig.run("app.help");
            Some(rig)
        }),
        ("Organize", "", |root| {
            let mut rig = window(root, |_| {});
            rig.run("label.list");
            Some(rig)
        }),
        ("Keys", "Keys", |root| {
            let mut rig = window(root, |_| {});
            rig.run("keys.list");
            Some(rig)
        }),
        ("Plugin", "Manage plugins", |root| {
            let mut rig = window(root, |_| {});
            rig.run("plugins.list");
            wait(&mut rig);
            Some(rig)
        }),
        ("Component", "", |root| {
            let mut rig = window(root, |_| {});
            rig.run("components.manage");
            wait(&mut rig);
            Some(rig)
        }),
        ("Jobs", "Jobs", |root| {
            let mut rig = window(root, |_| {});
            rig.run("jobs.pause-queue");
            focus(&mut rig, "notes.txt");
            rig.run("file.copy");
            rig.press("y");
            rig.run("jobs.list");
            Some(rig)
        }),
        ("Volumes", "Volumes", |root| {
            let mut rig = window(root, |_| {});
            rig.run("go.volumes");
            wait(&mut rig);
            Some(rig)
        }),
    ]
}

/// The lists and questions of alpha 4 (lanes TA, AW, MA, AE and AP),
/// each its own purpose since the fold lane (R30's commit 114).
fn hosted_scenarios() -> Vec<(&'static str, &'static str, Open)> {
    vec![
        // File types (lane TA).
        ("TypeActions", "Actions for notes.txt", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.actions");
            Some(rig)
        }),
        ("OpenWith", "Open report.pdf with", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "report.pdf");
            rig.run("file.open-with");
            wait(&mut rig);
            Some(rig)
        }),
        ("Encoding", "", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.view");
            rig.run("viewer.encoding");
            Some(rig)
        }),
        // Convert and the conversion reports (lane AW).
        ("ConvertRecipes", "Convert notes.md", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.md");
            rig.run("file.convert");
            wait(&mut rig);
            Some(rig)
        }),
        ("ConvertPlan", "Convert 1 file to ", |root| {
            convert_plan(root)
        }),
        ("ConvertReports", "Conversion reports", |root| {
            let mut rig = convert_plan(root)?;
            rig.press("y");
            rig.settle_until(|rig| rig.f.app().jobs().front().is_none());
            rig.run("file.convert-reports");
            wait(&mut rig);
            Some(rig)
        }),
        // The Watched folders list (lane AW).
        ("WatchedFolders", "Watched folders: 1 task", |root| {
            watched(root, None)
        }),
        ("WatchedActions", "Notes actions", |root| {
            let mut rig = watched(root, None)?;
            rig.press("enter");
            Some(rig)
        }),
        ("WatchedApprove", "Turn on Notes?", |root| {
            watched(root, Some("Turn on"))
        }),
        ("WatchedCatchUp", "Process the 2 files in Notes?", |root| {
            let mut rig = watched(root, Some("Turn on"))?;
            rig.press("y");
            wait(&mut rig);
            Some(rig)
        }),
        ("WatchedPutBack", "Put back 1 file from failed?", |root| {
            watched(root, Some("Put failed back"))
        }),
        // Notes, fields and the columns' question (lane MA).
        ("Note", "", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("label.note");
            Some(rig)
        }),
        ("Field", "", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("label.field");
            Some(rig)
        }),
        ("ReadColumns", "Read ", |root| {
            let mut rig = window(root, |options| {
                options.settings.columns = vec!["text.lines".to_owned()];
            });
            let work = root.join("work");
            for n in 0..230 {
                std::fs::write(work.join(format!("n{n:03}.txt")), b"a\n").unwrap();
            }
            rig.run("panel.reload");
            rig.run("view.sort-list");
            rig.press("end");
            rig.press("enter");
            Some(rig)
        }),
        // The metadata commands (lane MA).
        ("Checksums", "SHA-256 of report.pdf", |root| checksums(root)),
        ("ChecksumCompare", "Compare with the SHA-256", |root| {
            let mut rig = checksums(root)?;
            choose(&mut rig, "Compare");
            Some(rig)
        }),
        ("VerifyLists", "Checksum lists beside report.pdf", |root| {
            let mut rig = window(root, |_| {});
            let work = root.join("work");
            std::fs::write(work.join("report.pdf.sha256"), format!("{REPORT}\n")).unwrap();
            std::fs::write(work.join("SHA256SUMS"), format!("{REPORT}  report.pdf\n")).unwrap();
            rig.run("panel.reload");
            focus(&mut rig, "report.pdf");
            rig.run("file.verify-checksum");
            wait(&mut rig);
            Some(rig)
        }),
        ("VerifyReport", "1 differs, 1 missing, 1 match", |root| {
            verify_report(root)
        }),
        ("StripQuestion", "Strip ", |root| {
            let mut rig = window(root, |_| {});
            std::fs::write(root.join("work").join("beach.jpg"), beach_jpeg()).unwrap();
            rig.run("panel.reload");
            focus(&mut rig, "beach.jpg");
            rig.run("file.strip-metadata");
            Some(rig)
        }),
        (
            "MarkQuestion",
            "Remove the internet mark from setup.exe",
            |root| marked(root),
        ),
        ("MetaLines", "", |root| {
            let mut rig = window(root, |_| {});
            std::fs::write(root.join("work").join("beach.jpg"), beach_jpeg()).unwrap();
            rig.run("panel.reload");
            focus(&mut rig, "beach.jpg");
            rig.run("file.check-before-sharing");
            wait(&mut rig);
            Some(rig)
        }),
        // The Encryption submenu (lane AE), gpg found by the tools double.
        ("GpgRecipients", "Encrypt for gpg keys", |root| {
            let mut rig = window_finding(root, |_| {}, &["gpg"]);
            focus(&mut rig, "notes.txt");
            rig.run("file.gpg-encrypt");
            Some(rig)
        }),
        ("GpgSigner", "Sign with gpg key", |root| {
            let mut rig = window_finding(root, |_| {}, &["gpg"]);
            focus(&mut rig, "notes.txt");
            rig.run("file.sign");
            Some(rig)
        }),
        ("GpgPlan", "Encrypt 1 file for 1 recipient", |root| {
            gpg_plan(root)
        }),
        ("TrashOriginals", "Move the original to the trash", |root| {
            let mut rig = gpg_plan(root)?;
            rig.press("y");
            rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("TrashOriginals"));
            Some(rig)
        }),
        ("MinisignKey", "minisign public key", |root| {
            let mut rig = window(root, |_| {});
            std::fs::write(
                root.join("work").join("notes.txt.minisig"),
                "untrusted comment: x\n",
            )
            .unwrap();
            rig.run("panel.reload");
            focus(&mut rig, "notes.txt");
            rig.run("file.verify-signature");
            wait(&mut rig);
            Some(rig)
        }),
        // Change time and Change owner (lane AP).
        ("TimeForm", "Change time", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.change-time");
            wait(&mut rig);
            Some(rig)
        }),
        ("TypedTime", "Set to, as ", |root| {
            let mut rig = window(root, |_| {});
            focus(&mut rig, "notes.txt");
            rig.run("file.change-time");
            wait(&mut rig);
            choose(&mut rig, "Type a date and time");
            Some(rig)
        }),
        ("OwnerForm", "Change owner", |root| owner(root, None)),
        ("OwnerName", "New owner of notes.txt", |root| {
            owner(root, Some("Owner"))
        }),
        ("GroupName", "New group of notes.txt", |root| {
            owner(root, Some("Group"))
        }),
        // The photo helpers (lane AP).
        ("Review", "Review: 1 of 2", |root| review(root)),
        ("ReviewMove", "", |root| {
            let mut rig = review(root)?;
            rig.press("m");
            Some(rig)
        }),
        ("MonthFolders", "Move 2 pictures into ", |root| {
            let mut rig = window(root, |_| {});
            pictures(root);
            focus(&mut rig, "Photos");
            rig.run("panel.enter");
            rig.run("photo.month-folders");
            wait(&mut rig);
            Some(rig)
        }),
        // Editing inside a zip (lane AW): its question before the rewrite.
        (
            "RewriteArchive",
            "Remove lesson.txt from course.zip",
            |root| {
                let mut rig = window(root, |_| {});
                focus(&mut rig, "course.zip");
                rig.run("panel.enter");
                wait_listed(&mut rig, "lesson.txt");
                focus(&mut rig, "lesson.txt");
                rig.press("delete");
                wait(&mut rig);
                Some(rig)
            },
        ),
        // Tabs (alpha 5, lane TB): the tab list, the question before a
        // locked tab closes, Save tab set's name and the saved sets.
        ("TabList", "Tabs, left panel, 2 tabs", |root| {
            let mut rig = window(root, |_| {});
            rig.run("tab.new");
            rig.run("tab.list");
            Some(rig)
        }),
        ("TabCloseLocked", "Close locked tab work", |root| {
            let mut rig = window(root, |_| {});
            rig.run("tab.new");
            rig.run("tab.lock");
            rig.run("tab.close");
            Some(rig)
        }),
        ("TabSetName", "", |root| {
            let mut rig = window(root, |_| {});
            rig.run("tab.save-set");
            Some(rig)
        }),
        ("TabSets", "Tab sets, 1 set", |root| {
            let mut rig = window(root, |_| {});
            rig.run("tab.new");
            rig.run("tab.save-set");
            rig.type_text("Work");
            rig.press("enter");
            wait(&mut rig);
            rig.run("tab.load-set");
            Some(rig)
        }),
    ]
}

/// The SHA-256 of `report.pdf` as `world` writes it: 2,100 bytes of "r".
const REPORT: &str = "9a12407951304313f4f909d1efe5c01f6d54393b311fb3a148f53c26625535af";

/// Waits for the active panel to list `name`.
fn wait_listed(rig: &mut Rig, name: &str) {
    rig.settle_until(|rig| {
        rig.f
            .app()
            .active_panel()
            .list()
            .rows()
            .iter()
            .any(|r| r.id == name)
    });
}

/// Convert on notes.md, then its plain-text recipe: the plan's question.
fn convert_plan(root: &Path) -> Option<Rig> {
    let mut rig = window(root, |_| {});
    focus(&mut rig, "notes.md");
    rig.run("file.convert");
    wait(&mut rig);
    choose(&mut rig, "Markdown to plain text");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("ConvertPlan"));
    Some(rig)
}

/// The task `notes` in the config folder, two Markdown files waiting in
/// its `in` and one in `failed`; the Watched folders list open, and
/// `action` chosen from the task's actions when one is given. The task
/// stays off: no watcher runs.
fn watched(root: &Path, action: Option<&str>) -> Option<Rig> {
    let home = root.join("notes");
    for folder in ["in", "out", "processed", "failed"] {
        std::fs::create_dir_all(home.join(folder)).unwrap();
    }
    std::fs::write(home.join("in").join("a.md"), "# A\n\nOne.\n").unwrap();
    std::fs::write(home.join("in").join("b.md"), "# B\n\nTwo.\n").unwrap();
    std::fs::write(home.join("failed").join("c.md"), "# C\n").unwrap();
    let tasks = root.join("config").join(Paths::TASKS);
    std::fs::create_dir_all(&tasks).unwrap();
    let task = format!(
        "name = \"notes\"\nkind = \"convert\"\nrecipe = \"markdown-to-org\"\n\n[trigger]\nkind = \"folder\"\nhome = '{}'\nmatch = [\"*.md\"]\nsettle = \"2s\"\n",
        home.display()
    );
    std::fs::write(tasks.join("notes.toml"), task).unwrap();
    let mut rig = window(root, |_| {});
    rig.run("app.hot-folders");
    wait(&mut rig);
    if let Some(action) = action {
        rig.press("enter");
        choose(&mut rig, action);
        wait(&mut rig);
    }
    Some(rig)
}

/// The Checksum list of report.pdf, its value computed.
fn checksums(root: &Path) -> Option<Rig> {
    let mut rig = window(root, |_| {});
    focus(&mut rig, "report.pdf");
    rig.run("file.checksum");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("Checksums"));
    Some(rig)
}

/// Verify checksum on a list naming three files: one matches, one
/// differs, one is missing.
fn verify_report(root: &Path) -> Option<Rig> {
    // The list is there before the window lists the folder, so no
    // watcher's line joins the golden's tree.
    let work = root.join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(
        work.join("SHA256SUMS"),
        format!(
            "{REPORT}  report.pdf\n{}  notes.txt\n{REPORT}  gone.txt\n",
            "0".repeat(64)
        ),
    )
    .unwrap();
    let mut rig = window(root, |_| {});
    focus(&mut rig, "SHA256SUMS");
    rig.run("file.verify-checksum");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("VerifyReport"));
    Some(rig)
}

/// A small JPEG made in memory with a comment and XMP data, the app
/// test's beach picture.
pub fn beach_jpeg() -> Vec<u8> {
    let segments: [(u8, &[u8]); 2] = [
        (0xE1, b"http://ns.adobe.com/xap/1.0/\0<x/>"),
        (0xFE, b"from the beach"),
    ];
    let mut out = vec![0xFF, 0xD8];
    for (marker, body) in segments {
        out.extend_from_slice(&[0xFF, marker]);
        out.extend_from_slice(&u16::try_from(body.len() + 2).unwrap().to_be_bytes());
        out.extend_from_slice(body);
    }
    out.extend_from_slice(&[0xFF, 0xC0, 0, 11, 8, 0, 1, 0, 1, 1, 1, 0x11, 0]);
    out.extend_from_slice(&[0xFF, 0xDA, 0, 8, 1, 1, 0, 0, 63, 0]);
    out.extend_from_slice(&[0x12, 0x34, 0xFF, 0x00, 0x56]);
    out.extend_from_slice(&[0xFF, 0xD9]);
    out
}

/// setup.exe with an internet mark, written through the file system
/// crate: a Zone.Identifier stream on Windows, the quarantine attribute
/// on macOS, the origin attribute elsewhere. `None` where the disk keeps
/// no such thing.
fn marked(root: &Path) -> Option<Rig> {
    use diroxide_vfs::Provider;
    let work = world(root);
    let file = work.join("setup.exe");
    std::fs::write(&file, b"not really a program").unwrap();
    let place = diroxide_core::Place::parse(file.to_str().unwrap()).unwrap();
    let provider = diroxide_vfs::LocalProvider::new();
    if !provider.capabilities(&place).extended_attributes {
        return None;
    }
    // The names diroxide-meta's origin module reads (ZONE_STREAM,
    // QUARANTINE, XDG_ORIGIN), written out: the GUI does not depend on it.
    let (name, bytes): (&str, &[u8]) = if cfg!(windows) {
        (
            "Zone.Identifier",
            b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.org/setup.exe\r\n",
        )
    } else if cfg!(target_vendor = "apple") {
        ("com.apple.quarantine", b"0083;6542a1b2;Safari;0B7B4E1D")
    } else {
        ("user.xdg.origin.url", b"https://example.org/setup.exe")
    };
    let extended = provider.as_extended()?;
    extended
        .write_extended(&place, name, bytes, &diroxide_vfs::OpContext::new())
        .ok()?;
    let mut rig = window(root, |_| {});
    focus(&mut rig, "setup.exe");
    rig.run("file.remove-internet-mark");
    wait(&mut rig);
    Some(rig)
}

/// Encrypt with gpg on notes.txt for the key typed: the plan's question.
fn gpg_plan(root: &Path) -> Option<Rig> {
    let mut rig = window_finding(root, |_| {}, &["gpg"]);
    focus(&mut rig, "notes.txt");
    rig.run("file.gpg-encrypt");
    rig.type_text("4E7B");
    rig.press("enter");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("GpgPlan"));
    Some(rig)
}

/// Change owner of notes.txt, then `row` chosen; Unix only (Windows
/// hands the file to its Security dialog, which no test opens).
fn owner(root: &Path, row: Option<&str>) -> Option<Rig> {
    if !cfg!(unix) {
        return None;
    }
    let mut rig = window(root, |_| {});
    focus(&mut rig, "notes.txt");
    rig.run("file.change-owner");
    wait(&mut rig);
    if let Some(row) = row {
        choose(&mut rig, row);
    }
    Some(rig)
}

/// Two pictures in Photos, made in memory (one-pixel PNGs).
fn pictures(root: &Path) {
    let photos = root.join("work").join("Photos");
    std::fs::remove_file(photos.join("crow.jpg")).unwrap();
    std::fs::write(photos.join("crow.png"), one_pixel_png()).unwrap();
    std::fs::write(photos.join("raccoon.png"), one_pixel_png()).unwrap();
}

/// Review pictures from the first of two in Photos.
fn review(root: &Path) -> Option<Rig> {
    let mut rig = window(root, |_| {});
    pictures(root);
    focus(&mut rig, "Photos");
    rig.run("panel.enter");
    wait_listed(&mut rig, "crow.png");
    focus(&mut rig, "crow.png");
    rig.run("photo.review");
    wait(&mut rig);
    Some(rig)
}

/// A PNG of one gray pixel, written by hand.
pub fn one_pixel_png() -> Vec<u8> {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut crc = !0u32;
        for byte in bytes {
            crc ^= u32::from(*byte);
            for _ in 0..8 {
                crc = if crc & 1 == 1 {
                    (crc >> 1) ^ 0xEDB8_8320
                } else {
                    crc >> 1
                };
            }
        }
        !crc
    }
    fn adler32(bytes: &[u8]) -> u32 {
        let (mut a, mut b) = (1u32, 0u32);
        for byte in bytes {
            a = (a + u32::from(*byte)) % 65_521;
            b = (b + a) % 65_521;
        }
        (b << 16) | a
    }
    let chunk = |kind: &[u8; 4], data: &[u8], out: &mut Vec<u8>| {
        out.extend((data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend(&body);
        out.extend(crc32(&body).to_be_bytes());
    };
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend(1u32.to_be_bytes());
    header.extend(1u32.to_be_bytes());
    header.extend([8, 0, 0, 0, 0]);
    chunk(b"IHDR", &header, &mut out);
    // One row: the filter byte, then one gray byte, stored uncompressed.
    let raw = [0u8, 0x80];
    let mut data = vec![0x78, 0x01, 1, raw.len() as u8, 0, !(raw.len() as u8), 0xFF];
    data.extend(raw);
    data.extend(adler32(&raw).to_be_bytes());
    chunk(b"IDAT", &data, &mut out);
    chunk(b"IEND", &[], &mut out);
    out
}

/// A search for text files run from the search dialog, its results up.
fn saved_search(rig: &mut Rig) {
    rig.run("search.find");
    rig.press("enter");
    rig.type_text("*.txt");
    rig.press("enter");
    // Enter on the name starts the search, and its results may be open
    // already: "go" is the search form's row, and sent to the results it
    // chose the focused file, a.txt, and opened it through the system
    // (the Notepad of the native runs; lane NW). It goes to the form
    // alone, and the search is waited for until its results are open.
    if rig.f.app().dialog_purpose() == Some("SearchForm") {
        answer(rig, "go");
    }
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("Results"));
    assert_eq!(rig.f.app().dialog_purpose(), Some("Results"));
}

/// An item that cannot be read during a copy, on every system: the
/// provider double refuses notes.txt's reading, as a file another program
/// holds (root reads any file on Unix, so permissions cannot make it).
fn item_error(root: &Path) -> Option<Rig> {
    let file = root.join("work").join("notes.txt");
    let doubles = Doubles {
        unreadable: Some(file),
        ..Doubles::default()
    };
    let mut rig = window_over(root, doubles, None);
    focus(&mut rig, "notes.txt");
    rig.run("file.copy");
    rig.press("y");
    wait(&mut rig);
    Some(rig)
}

/// A folder link the system refuses for the privilege (Windows without
/// Developer Mode, made by the provider double on every system): a
/// junction is offered instead.
fn junction(root: &Path) -> Option<Rig> {
    let doubles = Doubles {
        refuse_links: true,
        ..Doubles::default()
    };
    let mut rig = window_over(root, doubles, None);
    focus(&mut rig, "Photos");
    rig.run("file.link");
    answer(&mut rig, "go");
    wait(&mut rig);
    rig.press("y");
    rig.settle_until(|rig| {
        rig.dialog_name()
            .is_some_and(|name| name.starts_with("Make a junction instead"))
    });
    Some(rig)
}

/// The trash browser over a trash of one item, never the owner's.
fn trash(root: &Path) -> Option<Rig> {
    let gone =
        diroxide_core::Place::parse(root.join("work").join("old.txt").to_str().unwrap()).unwrap();
    let mut rig = window_over(root, Doubles::default(), Some(OneItemBin::holding(gone)));
    rig.run("go.trash");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("Trash"));
    Some(rig)
}

/// A finished job's Show what failed (lane A5): a copy, then the job
/// history, the job's actions, and the first of them.
fn job_items(root: &Path) -> Option<Rig> {
    let mut rig = window(root, |_| {});
    focus(&mut rig, "notes.txt");
    rig.run("file.copy");
    rig.press("y");
    rig.settle_until(|rig| rig.f.app().jobs().front().is_none());
    rig.run("jobs.history");
    rig.press("enter");
    choose(&mut rig, "Show what failed");
    Some(rig)
}

/// A file split into three parts in the right panel, joined back into an
/// empty folder on the left: the offer to trash the parts.
fn trash_parts(root: &Path) -> Option<Rig> {
    let mut rig = window(root, |_| {});
    let parts = root.join("work").join("Backup");
    std::fs::remove_file(parts.join("report.pdf")).unwrap();
    rig.run("panel.reload");
    focus(&mut rig, "report.pdf");
    rig.run("file.split");
    answer(&mut rig, "equal");
    rig.type_text("3");
    rig.press("enter");
    wait(&mut rig);
    rig.press("y");
    rig.settle_until(|_| parts.join("report.pdf.003").exists());
    let out = root.join("out");
    std::fs::create_dir_all(&out).unwrap();
    // The left panel goes to the empty folder, as Go to a path takes it.
    let place = diroxide_core::Place::parse(out.to_str().unwrap()).unwrap();
    let go =
        diroxide_core::Command::new(diroxide_core::CommandId::new("go.path".to_owned()).unwrap())
            .with_arg("place", diroxide_core::ArgValue::Place(place));
    let now = rig.now;
    rig.f.command(&mut HostOf(&mut rig.h), go, now);
    rig.settle();
    rig.run("panel.switch");
    rig.run("panel.reload");
    assert!(rig.f.app_mut().focus_name(Side::Right, "report.pdf.001"));
    rig.refresh();
    rig.run("file.join");
    wait(&mut rig);
    rig.press("y");
    rig.settle_until(|rig| {
        rig.dialog_name()
            .is_some_and(|name| name.starts_with("Move the 3 parts"))
    });
    Some(rig)
}

/// A link to a folder, then Change link target on it. On Windows a
/// symbolic link needs Developer Mode or an administrator; without it
/// the scenario cannot be made here.
fn relink(root: &Path) -> Option<Rig> {
    let work = world(root);
    let link = work.join("to-photos");
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_dir(work.join("Photos"), &link).is_ok();
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(work.join("Photos"), &link).is_ok();
    if !made {
        return None;
    }
    let mut rig = window(root, |_| {});
    focus(&mut rig, "to-photos");
    rig.run("file.relink");
    Some(rig)
}

/// The outline of a Markdown file in the viewer, with the syntax set in
/// the build.
fn viewer_outline(root: &Path) -> Option<Rig> {
    if !cfg!(feature = "syntax-set") {
        return None;
    }
    let mut rig = window(root, |_| {});
    focus(&mut rig, "notes.md");
    rig.run("file.view");
    rig.settle_until(|rig| rig.f.app().viewer().is_some_and(|v| !v.is_highlighting()));
    rig.run("viewer.outline");
    Some(rig)
}

/// The quick view on notes.md, the focus in its region.
fn in_preview(root: &Path) -> Option<Rig> {
    let mut rig = window(root, |options| options.settings.quick_view.wait_ms = 0);
    focus(&mut rig, "notes.md");
    rig.run("view.quick-view");
    rig.settle_until(|rig| {
        rig.f
            .app()
            .quick_view()
            .is_some_and(|q| q.region().len() > 3)
    });
    rig.press("tab");
    rig.f.app().in_preview().then_some(rig)
}

/// The open dialog's name and the focused control's role and name,
/// checked: a named dialog, the focus inside it on a named control.
fn checked(rig: &Rig) -> Result<(String, Role, String), String> {
    let state = rig.h.access_tree().state();
    let mut stack = vec![state.root()];
    let mut dialog = None;
    while let Some(node) = stack.pop() {
        if node.role() == Role::Dialog && !node.is_hidden() {
            dialog = Some(node);
            break;
        }
        stack.extend(node.children());
    }
    let dialog = dialog.ok_or("no dialog is open")?;
    let name = name_of(&dialog);
    if name.trim().is_empty() {
        return Err("the dialog has no name".to_owned());
    }
    let focused = state.focus_in_tree();
    let node = focused.active_descendant().unwrap_or(focused);
    let mut inside = false;
    let mut at = node.parent();
    while let Some(parent) = at {
        if parent.id() == dialog.id() {
            inside = true;
            break;
        }
        at = parent.parent();
    }
    if !inside {
        return Err(format!(
            "the focus is outside the dialog, on {:?} {:?}",
            node.role(),
            name_of(&node)
        ));
    }
    let control = name_of(&node);
    if control.trim().is_empty() {
        return Err(format!("the focused {:?} has no name", node.role()));
    }
    Ok((name, node.role(), control))
}

#[test]
fn every_purpose_is_opened_or_said_why_not() {
    let variants = purpose_variants();
    assert_eq!(variants.len(), 77, "{variants:?}");
    let names = purpose_names();
    assert_eq!(names.len(), PURPOSES, "{names:?}");
    // Every variant has its name among them (Organize's from the hosted
    // lists' function, the others from `Purpose::name`).
    let missing: Vec<&String> = variants.difference(&names).collect();
    assert!(missing.is_empty(), "variants with no name: {missing:?}");
    let scenarios = scenarios();
    let mut listed = BTreeSet::new();
    for (purpose, _, _) in &scenarios {
        assert!(listed.insert((*purpose).to_owned()), "{purpose} twice");
    }
    for (purpose, _) in UNREACHABLE {
        assert!(listed.insert((*purpose).to_owned()), "{purpose} twice");
    }
    assert_eq!(listed, names, "every purpose is opened or said why not");
    for absent in MAY_BE_ABSENT {
        assert!(names.contains(*absent), "{absent} is no purpose");
    }
}

/// The new lists of alpha 4 as a screen reader's tree walk finds them,
/// held against golden files (R30's commit 114): the details list, the
/// Convert recipes, Verify checksum's report, the Watched folders list
/// and Open with; and alpha 5's batch rename preview, synchronize plan
/// and duplicates' groups. Each opens as its purpose's scenario does, on a clock
/// and file times fixed so the words are the same on every run.
#[test]
fn the_new_lists_dump_to_their_goldens() {
    let goldens: [(&str, &str); 9] = [
        // Alpha 6's Tasks list: one task, no run yet.
        ("TasksList", "tasks-list"),
        ("Details", "details-list"),
        ("ConvertRecipes", "convert-recipes"),
        ("VerifyReport", "verify-report"),
        ("WatchedFolders", "watched-folders"),
        ("OpenWith", "open-with"),
        // Alpha 5's lists (R34's commit 33): batch rename's preview, the
        // synchronize plan and the duplicates' groups.
        ("RenamePreview", "rename-preview"),
        ("SyncPlan", "sync-plan"),
        ("DupsGroups", "dups-groups"),
    ];
    let scenarios = scenarios();
    for (purpose, golden) in goldens {
        let root = tempfile::Builder::new()
            .prefix("gui-it-golden-")
            .tempdir()
            .unwrap();
        let open = scenarios
            .iter()
            .find(|(p, _, _)| *p == purpose)
            .map(|(_, _, open)| *open)
            .unwrap();
        let rig = if purpose == "Details" {
            fixed_details(root.path())
        } else {
            open(root.path()).unwrap()
        };
        assert_eq!(rig.f.app().dialog_purpose(), Some(purpose));
        let text = crate::goldens::dump(&rig, root.path());
        crate::goldens::check(golden, &text);
    }
}

/// The details of lesson.txt inside course.zip, on the app's clock fixed
/// (Saturday, October 10, 2026, 22:09 UTC): a member's facts come from
/// the archive, its time written in it, so the golden holds on every
/// system, with no owner, access list or account name of the machine's.
fn fixed_details(root: &Path) -> Rig {
    use diroxide_core::{FixedClock, Timestamp, UtcOffset};
    let at = Timestamp::from_civil(2026, 10, 10, 22, 9, 0, UtcOffset::UTC).unwrap();
    let mut rig = window(root, |options| {
        options.clock = Arc::new(FixedClock::new(at, UtcOffset::UTC));
    });
    focus(&mut rig, "course.zip");
    rig.run("panel.enter");
    wait_listed(&mut rig, "lesson.txt");
    focus(&mut rig, "lesson.txt");
    rig.run("file.details");
    wait(&mut rig);
    rig
}

/// Alpha 5's lists of places that are not a folder, in the general
/// results lister (P5's `ListKind`): the flat view, a collection, a
/// compare's differences, a duplicate group's copies, and the list of
/// places `diro -` opens. Each opens through the window as the Results
/// purpose with a name and the focus on a named row. Recent files is not
/// opened here: a file is kept only when Enter or F4 opens it, which
/// starts a program.
#[test]
fn the_lists_of_alpha_5_open_in_the_lister_with_a_name_and_a_focus() {
    type Make = fn(&Path) -> Rig;
    let lists: [(&str, &str, Make); 5] = [
        ("flat view", "Flat view", |root| {
            let mut rig = window(root, |_| {});
            rig.run("view.flat");
            answer(&mut rig, "start");
            rig
        }),
        ("collection", "Trip", |root| {
            let mut rig = lists_collection(root);
            rig.run("go.collections");
            wait(&mut rig);
            rig.press("home");
            rig.press("enter");
            rig
        }),
        ("differences", "Differences", |root| {
            let mut rig = sync_result(root);
            answer(&mut rig, "a:list");
            rig
        }),
        ("duplicate group", "Group 1 of 1", |root| {
            let mut rig = dups_groups(root);
            choose(&mut rig, "Group 1");
            choose(&mut rig, "Show these");
            rig
        }),
        ("standard input", "Standard input", |root| {
            let mut rig = window(root, |_| {});
            let work = root.join("work");
            let places = ["notes.txt", "a.txt"]
                .iter()
                .map(|n| diroxide_core::Place::parse(work.join(n).to_str().unwrap()).unwrap())
                .collect();
            let effects = rig.f.app_mut().open_place_list(
                "Standard input",
                "2 paths from standard input",
                places,
            );
            let now = rig.now;
            rig.f.carry_effects(&mut HostOf(&mut rig.h), effects, now);
            rig.settle();
            rig
        }),
    ];
    let mut failures = Vec::new();
    for (what, start, make) in lists {
        let root = tempfile::Builder::new()
            .prefix("gui-it-lister-")
            .tempdir()
            .unwrap();
        let mut rig = make(root.path());
        rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("Results"));
        match checked(&rig) {
            Ok((name, role, control)) if name.starts_with(start) => {
                eprintln!("{what}: {name} | {role:?} {control}");
            }
            Ok((name, _, _)) => failures.push(format!("{what}: named {name:?}, not {start:?}")),
            Err(why) => failures.push(format!(
                "{what}: {why}; purpose {:?}; last said {:?}",
                rig.f.app().dialog_purpose(),
                rig.spoken().last()
            )),
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A row whose words change when it is chosen is said once, never twice
/// (R34's commit 34). A duplicate's copy kept again: the app reopens the
/// copies with the focus on the changed row, so the focus says
/// "Kept: NAME" and the live region leaves the app's same line out (the
/// settled double). A synchronize row left out: the live region says the
/// new line once.
#[test]
fn a_changed_row_is_said_once() {
    let root = tempfile::Builder::new()
        .prefix("gui-it-once-")
        .tempdir()
        .unwrap();
    let mut rig = dups_groups(root.path());
    rig.run("dups.keep");
    rig.press("enter");
    rig.settle_until(|rig| rig.f.app().dialog_purpose() == Some("DupsGroups"));
    choose(&mut rig, "Group 1");
    let before = rig.spoken().len();
    let said_before = rig.said().len();
    let shown = rig.f.app().dialog().map(|(id, _)| id);
    choose(&mut rig, "Marked: ");
    // A new dialog: the screen reader follows the focus into it and says
    // its focused row, so the change is heard there.
    assert_ne!(rig.f.app().dialog().map(|(id, _)| id), shown);
    // The app said it: "Kept copy-two.txt".
    assert!(
        rig.said()[said_before..]
            .iter()
            .any(|m| m.text == "Kept copy-two.txt"),
        "{:?}",
        rig.said()
    );
    let heard: Vec<String> = rig.spoken()[before..].to_vec();
    assert!(
        !heard.iter().any(|s| s.contains("Kept copy-two.txt")),
        "said twice: {heard:?}"
    );
    let (_, row) = rig.focus_node();
    assert!(row.starts_with("Kept: copy-two.txt"), "{row}");

    let root = tempfile::Builder::new()
        .prefix("gui-it-once-")
        .tempdir()
        .unwrap();
    let mut rig = sync_plan(root.path());
    choose(&mut rig, "Copy there: a.txt");
    let before = rig.spoken().len();
    answer(&mut rig, "toggle");
    let heard: Vec<String> = rig.spoken()[before..].to_vec();
    let left: Vec<&String> = heard
        .iter()
        .filter(|s| s.starts_with("Left out: a.txt"))
        .collect();
    assert_eq!(left.len(), 1, "{heard:?}");
}

/// Presses `key` and checks the row's new words are heard once: through
/// the live region (`line`), or through the focus when the app reopens
/// the list with the focus on the changed row (`row`), never both and
/// never twice.
/// The focused node's id, as a debug string (a new node is a focus
/// event a screen reader follows).
fn focus_id(rig: &Rig) -> String {
    let state = rig.h.access_tree().state();
    let focused = state.focus_in_tree();
    format!("{:?}", focused.active_descendant().unwrap_or(focused).id())
}

fn heard_once(rig: &mut Rig, key: &str, line: &str, row: &str) {
    let before = rig.spoken().len();
    let shown = rig.f.app().dialog().map(|(id, _)| id);
    let node = focus_id(rig);
    rig.press(key);
    let heard: Vec<String> = rig.spoken()[before..].to_vec();
    let live = heard.iter().filter(|s| s.contains(line)).count();
    let (_, focused) = rig.focus_node();
    let reopened = rig.f.app().dialog().map(|(id, _)| id) != shown;
    let moved = reopened || focus_id(rig) != node;
    let by_focus = usize::from(moved && focused.starts_with(row));
    assert_eq!(
        live + by_focus,
        1,
        "{key}: heard {heard:?}, focus {focused:?}, reopened {reopened}"
    );
    assert!(
        focused.starts_with(row),
        "{key}: the focus is on {focused:?}"
    );
}

/// Space, now that lane AS wired it, changes a row in place and the
/// change is heard once (R34's commit 34): a copy in the duplicates'
/// copies list, a row of the synchronize plan, a row of the rename
/// preview, each twice so it goes and comes back.
#[test]
fn space_on_a_row_is_said_once() {
    let root = tempfile::Builder::new()
        .prefix("gui-it-space-")
        .tempdir()
        .unwrap();
    let mut rig = dups_groups(root.path());
    choose(&mut rig, "Group 1");
    rig.press("home");
    rig.press("down");
    heard_once(
        &mut rig,
        "space",
        "Marked copy-two.txt",
        "Marked: copy-two.txt",
    );
    heard_once(&mut rig, "space", "Kept copy-two.txt", "Kept: copy-two.txt");
    // The last kept copy stays, said in words.
    rig.press("home");
    let before = rig.spoken().len();
    rig.press("space");
    rig.press("down");
    rig.press("space");
    assert!(
        rig.spoken()[before..]
            .iter()
            .any(|s| s.contains("One copy must stay.")),
        "{:?}",
        rig.spoken()
    );

    let root = tempfile::Builder::new()
        .prefix("gui-it-space-")
        .tempdir()
        .unwrap();
    let mut rig = sync_plan(root.path());
    focus_dialog_row_starting(&mut rig, "Copy there: a.txt");
    heard_once(
        &mut rig,
        "space",
        "Left out: a.txt, would copy there",
        "Left out: a.txt",
    );
    heard_once(&mut rig, "space", "Copy there: a.txt", "Copy there: a.txt");

    let root = tempfile::Builder::new()
        .prefix("gui-it-space-")
        .tempdir()
        .unwrap();
    let mut rig = rename_with_rule(root.path());
    preview(&mut rig);
    rig.press("home");
    heard_once(
        &mut rig,
        "space",
        "Skipped by you: a.txt",
        "Skipped by you: a.txt",
    );
    heard_once(
        &mut rig,
        "space",
        "a.txt becomes c.txt",
        "a.txt becomes c.txt",
    );
}

/// Moves the open list's focus to the row whose name starts with
/// `start`, by its keys, without choosing it.
fn focus_dialog_row_starting(rig: &mut Rig, start: &str) {
    let names: Vec<String> = rig
        .dialog_walk()
        .into_iter()
        .filter(|(role, _)| *role == Role::ListBoxOption)
        .map(|(_, name)| name)
        .collect();
    let at = names
        .iter()
        .position(|n| n.starts_with(start))
        .unwrap_or_else(|| panic!("no row {start} in {names:?}"));
    rig.press("home");
    for _ in 0..at {
        rig.press("down");
    }
}

/// The synchronize plan when a folder changes (lane AS): "Result is old:
/// folders changed" (30 cells) is said once and shown first, and
/// Synchronize now refuses in words until Compare again.
#[test]
fn a_changed_folder_makes_the_plan_old_and_synchronize_now_refuses() {
    let root = tempfile::Builder::new()
        .prefix("gui-it-stale-")
        .tempdir()
        .unwrap();
    let mut rig = sync_plan(root.path());
    let copies = root.path().join("copies");
    let place = |path: &Path| diroxide_core::Place::parse(path.to_str().unwrap()).unwrap();
    let before = rig.spoken().len();
    let now = rig.now;
    rig.f.event(
        &mut HostOf(&mut rig.h),
        AppEvent::Watched {
            side: Side::Right,
            place: place(&copies),
            event: diroxide_vfs::WatchEvent::Changed(place(&copies.join("old.txt"))),
        },
        now,
    );
    rig.settle();
    let stale = "Result is old: folders changed";
    assert_eq!(stale.chars().count(), 30);
    let heard: Vec<String> = rig.spoken()[before..].to_vec();
    assert_eq!(
        heard.iter().filter(|s| s.contains(stale)).count(),
        1,
        "{heard:?}"
    );
    assert_eq!(rig.f.app().dialog_purpose(), Some("SyncPlan"));
    let rows: Vec<String> = rig
        .dialog_walk()
        .into_iter()
        .filter(|(role, _)| *role == Role::ListBoxOption)
        .map(|(_, name)| name)
        .collect();
    assert_eq!(rows[0], stale, "{rows:?}");
    let before = rig.spoken().len();
    answer(&mut rig, "a:run");
    let heard: Vec<String> = rig.spoken()[before..].to_vec();
    assert!(
        heard
            .iter()
            .any(|s| s.contains("Result is old: folders changed. Compare again first.")),
        "{heard:?}"
    );
    assert_eq!(rig.f.app().dialog_purpose(), Some("SyncPlan"));
}

/// The palette opens over a results list in the window too (lane AS's
/// item 1), and when it closes the focus is back on the list's row.
#[test]
fn the_palette_opens_over_a_results_list_and_gives_the_focus_back() {
    let root = tempfile::Builder::new()
        .prefix("gui-it-palette-")
        .tempdir()
        .unwrap();
    let mut rig = flat_on(root.path());
    let (role, row) = rig.focus_node();
    assert_eq!(role, Role::ListBoxOption);
    rig.press("ctrl+shift+p");
    assert_eq!(rig.f.app().dialog_purpose(), Some("Palette"));
    assert_eq!(rig.focus_key().0, Role::EditableComboBox);
    rig.press("escape");
    assert_eq!(rig.f.app().dialog_purpose(), Some("Results"));
    assert_eq!(rig.focus_node(), (Role::ListBoxOption, row));
}

/// The parts the purposes are opened in, each its own test.
const PARTS: usize = 9;

#[test]
fn every_dialog_purpose_opens_with_a_name_and_a_focus() {
    open_part(0);
}

#[test]
fn every_dialog_purpose_opens_part_two() {
    open_part(1);
}

#[test]
fn every_dialog_purpose_opens_part_three() {
    open_part(2);
}

#[test]
fn every_dialog_purpose_opens_part_four() {
    open_part(3);
}

#[test]
fn every_dialog_purpose_opens_part_five() {
    open_part(4);
}

#[test]
fn every_dialog_purpose_opens_part_six() {
    open_part(5);
}

#[test]
fn every_dialog_purpose_opens_part_seven() {
    open_part(6);
}

#[test]
fn every_dialog_purpose_opens_part_eight() {
    open_part(7);
}

#[test]
fn every_dialog_purpose_opens_part_nine() {
    open_part(8);
}

/// Opens the purposes of part `part` (every ninth, starting at it), each
/// in a window of its own: a named dialog, the focus on a named control
/// inside it, the app's own purpose the one meant. A scenario may say
/// "not made on this system" only for a purpose in [`MAY_BE_ABSENT`].
fn open_part(part: usize) {
    let scenarios: Vec<_> = scenarios()
        .into_iter()
        .enumerate()
        .filter(|(i, _)| i % PARTS == part)
        .map(|(_, s)| s)
        .collect();
    let mut failures = Vec::new();
    let mut opened = Vec::new();
    let mut not_here = Vec::new();
    for (purpose, title, open) in scenarios {
        let root = tempfile::Builder::new()
            .prefix("gui-it-purpose-")
            .tempdir()
            .unwrap();
        step(&format!("purpose {purpose}: open"));
        let Some(rig) = open(root.path()) else {
            not_here.push(purpose);
            drop(root);
            step(&format!("purpose {purpose}: temporary folder removed"));
            continue;
        };
        let shown = rig.f.app().dialog_purpose();
        match checked(&rig) {
            Ok(_) if shown != Some(purpose) => {
                failures.push(format!("{purpose}: the app's purpose is {shown:?}"))
            }
            Ok((name, role, control)) if name.starts_with(title) => {
                opened.push(format!("{purpose}: {name} | {role:?} {control}"));
            }
            Ok((name, _, _)) => failures.push(format!("{purpose}: named {name:?}, not {title:?}")),
            Err(why) => failures.push(format!(
                "{purpose}: {why}; last said {:?}",
                rig.said()
                    .iter()
                    .rev()
                    .take(3)
                    .map(|m| m.text.clone())
                    .collect::<Vec<_>>()
            )),
        }
        drop(rig);
        step(&format!("purpose {purpose}: window dropped"));
        drop(root);
        step(&format!("purpose {purpose}: temporary folder removed"));
    }
    for line in &opened {
        eprintln!("opened {line}");
    }
    for purpose in &not_here {
        eprintln!("not made on this system: {purpose}");
        if !MAY_BE_ABSENT.contains(purpose) {
            failures.push(format!("{purpose}: not made, and it always can be"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}
