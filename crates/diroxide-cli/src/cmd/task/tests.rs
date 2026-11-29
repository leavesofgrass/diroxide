//! `diro task`'s tests. Every task's places are served by the engine's
//! fake provider, in memory, so no test touches a disk's files, a trash or
//! a network; the config and state folders are the test's own temporary
//! folders under the build's temporary folder, never the owner's. Nothing
//! asks a terminal: a scripted asker answers, or nobody does.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use diroxide_core::format::{BRAILLE_CELLS, within_cells};
use diroxide_core::{FixedClock, Place, UtcOffset};
use diroxide_ops::FakeProvider;
use diroxide_ops::hot::EXIT_WRONG_USE;
use diroxide_vfs::Registry;

use super::*;
use crate::cmd::archive::tests::{args, now, session_in};
use crate::cmd::archive::{Asker, NoAsker, Script};

/// The first 40 cells hold `meaning`, and the line has `cells` in all.
fn cells(line: &str, meaning: &str, cells: usize) {
    assert!(within_cells(line, meaning), "{line}");
    assert_eq!(line.chars().count(), cells, "{line}");
}

/// A test's own folders: the config and state folders, a current folder
/// for a report file, and the fake places under `fake`.
struct Home {
    dir: tempfile::TempDir,
    paths: Paths,
    here: Place,
    fake: FakeProvider,
}

impl Home {
    fn new() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("cl-task-")
            .tempdir()
            .unwrap();
        let paths = Paths::new(dir.path().join("config"), dir.path().join("state"));
        fs::create_dir_all(paths.config_dir.join(Paths::TASKS)).unwrap();
        let here = Place::parse(dir.path().to_str().unwrap()).unwrap();
        Self {
            dir,
            paths,
            here,
            fake: FakeProvider::new(),
        }
    }

    /// A path in the fake, under the test's folder.
    fn path(&self, rel: &str) -> PathBuf {
        let mut path = self.dir.path().join("fake");
        for part in rel.split('/') {
            path = path.join(part);
        }
        path
    }

    fn place(&self, rel: &str) -> Place {
        Place::parse(self.path(rel).to_str().unwrap()).unwrap()
    }

    /// A file in the fake, its time the tests' fixed hour, so two copies
    /// of one size compare as the same.
    fn file(&self, rel: &str, bytes: &[u8]) {
        let place = self.place(rel);
        self.fake.add_file(&place, bytes);
        self.fake.set_modified(&place, now());
    }

    fn folder(&self, rel: &str) {
        self.fake.add_folder(&self.place(rel));
    }

    fn write_task(&self, name: &str, text: &str) {
        fs::write(
            self.paths
                .config_dir
                .join(Paths::TASKS)
                .join(format!("{name}.toml")),
            text,
        )
        .unwrap();
    }

    /// A synchronize task from `here` to `there` in this mode.
    fn sync_task(&self, name: &str, mode: &str) {
        self.write_task(
            name,
            &format!(
                "name = \"{name}\"\nkind = \"synchronize\"\nhere = '{}'\nthere = '{}'\nmode = \"{mode}\"\n",
                self.path("here").display(),
                self.path("there").display()
            ),
        );
    }

    /// The journal files in the state folder.
    fn journals(&self) -> usize {
        fs::read_dir(self.paths.state_dir.join("journal"))
            .map(|items| items.count())
            .unwrap_or(0)
    }

    fn run(&self, asker: &dyn Asker, stdin_terminal: bool, list: &[&str]) -> (i32, String) {
        let clock = FixedClock::new(now(), UtcOffset::UTC);
        let mut session = session_in(&clock, &self.here, asker);
        let mut registry = Registry::new();
        registry.set_local(Arc::new(self.fake.clone()));
        session.registry = Arc::new(registry);
        let host = TaskHost {
            paths: self.paths.clone(),
            stdin_terminal,
            program: Some("/opt/diroxide/bin/diro".to_owned()),
        };
        let parsed = parse(&args(list)).unwrap();
        let mut out = Vec::new();
        let code = run_with(&parsed, &mut out, &session, &host, &JobControl::new());
        let text = String::from_utf8(out).unwrap();
        match code {
            Ok(code) => (code, text),
            Err(error) => (-1, format!("{text}{error}")),
        }
    }
}

/// A mirror there: `a.txt` on both sides, `old.txt` only there.
fn mirror_home() -> Home {
    let home = Home::new();
    home.file("here/a.txt", b"same");
    home.file("there/a.txt", b"same");
    home.file("there/old.txt", b"old there");
    home.sync_task("photos-to-nas", "mirror-there");
    home
}

const RUN: &[&str] = &["run", "photos-to-nas"];

#[test]
fn the_arguments_are_read_and_wrong_use_is_refused() {
    let parsed = parse(&args(&["run", "photos", "--unattended", "--report=r.txt"])).unwrap();
    assert_eq!(parsed.what, TaskWhat::Run("photos".into()));
    assert!(parsed.unattended);
    assert_eq!(parsed.report.as_deref(), Some("r.txt"));
    let parsed = parse(&args(&["list", "--print0"])).unwrap();
    assert_eq!(parsed.what, TaskWhat::List);
    assert!(parsed.null);
    assert!(parse(&args(&["list", "-0"])).unwrap().null);
    assert!(parse(&args(&["list", "--null"])).unwrap().null);
    assert_eq!(parse(&args(&["--help"])).unwrap().what, TaskWhat::Help);
    assert_eq!(parse(&args(&[])), Err(CliError::Missing("task".into())));
    assert_eq!(
        parse(&args(&["run"])),
        Err(CliError::Missing("task run".into()))
    );
    assert_eq!(
        parse(&args(&["run", "a", "b"])),
        Err(CliError::TooMany("task run b".into()))
    );
    assert_eq!(
        parse(&args(&["run", "a", "--bogus"])),
        Err(CliError::UnknownOption("--bogus".into()))
    );
    for list in [
        &["sideways"][..],
        &["list", "--dry-run"],
        &["show", "a", "--yes"],
        &["schedule", "a", "--unattended"],
        &["show", "a", "--report", "r.txt"],
        &["run", "a", "-0"],
        &["run", "a", "--dry-run", "--yes"],
    ] {
        assert!(
            matches!(parse(&args(list)), Err(CliError::Failed(_))),
            "{list:?}"
        );
    }
    // Wrong use exits 2.
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = crate::main_with(
        vec!["task".into(), "list".into(), "--yes".into()],
        &mut std::io::empty(),
        &mut out,
        &mut err,
    );
    assert_eq!(code, EXIT_WRONG_USE);
}

#[test]
fn unattended_is_decided_once_from_four_facts() {
    // The four combinations: asked for, no terminal on standard input,
    // nobody to answer, and none of them (attended).
    assert!(task_run_unattended(true, true, true));
    assert!(task_run_unattended(false, false, true));
    assert!(task_run_unattended(false, true, false));
    assert!(!task_run_unattended(false, true, true));
    let home = mirror_home();
    // Each unattended form: nothing asked, the engine's refusal said.
    for (list, stdin_terminal, present) in [
        (&["run", "photos-to-nas", "--unattended"][..], true, true),
        (RUN, false, true),
        (RUN, true, false),
    ] {
        let mut asker = Script::answering(&[true], &[]);
        asker.present = present;
        let (code, text) = home.run(&asker, stdin_terminal, list);
        assert_eq!(code, EXIT_COULD_NOT_RUN, "{text}");
        assert!(asker.asked().is_empty(), "{list:?} asked");
        assert_eq!(text, "Refused: not approved yet\n");
        assert!(home.fake.exists(&home.place("there/old.txt")));
    }
    // --yes, unattended, changes nothing and approves nothing.
    let (code, text) = home.run(&NoAsker, false, &["run", "photos-to-nas", "--yes"]);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert_eq!(text, "Refused: not approved yet\n");
    // Attended: the question is asked.
    let no = Script::answering(&[false], &[]);
    let (code, _) = home.run(&no, true, RUN);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert_eq!(no.asked().len(), 1);
}

#[test]
fn a_dry_run_lists_every_removal_and_changes_nothing() {
    let home = mirror_home();
    for stdin_terminal in [true, false] {
        let asker = Script::answering(&[true], &[]);
        let (code, text) = home.run(&asker, stdin_terminal, &["run", "photos-to-nas", "-n"]);
        assert_eq!(code, EXIT_DONE, "{text}");
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "Task Photos to nas: dry run, 1 change");
        assert_eq!(lines[1], "Removes 1 item");
        assert!(text.contains("old.txt"), "{text}");
        assert_eq!(lines.last(), Some(&NOTHING_CHANGED));
        assert!(asker.asked().is_empty());
    }
    assert!(home.fake.exists(&home.place("there/old.txt")));
    // No journal id claimed, no ledger line, nothing in the state folder.
    assert!(!home.paths.state_dir.exists());
}

#[test]
fn a_mirror_never_approved_lists_its_removals_then_asks_and_no_changes_nothing() {
    let home = mirror_home();
    let no = Script::answering(&[false], &[]);
    let (code, text) = home.run(&no, true, RUN);
    assert_eq!(code, EXIT_COULD_NOT_RUN, "{text}");
    let question = "Removes files. Approve Photos to nas? y or n";
    assert_eq!(no.asked(), [question]);
    // Every removal is shown by name before the question, which comes
    // after the listing and before "Nothing was changed.".
    let removal = text.find("old.txt").expect("the removal is listed");
    let last = text.find(NOTHING_CHANGED).unwrap();
    assert!(removal < last, "{text}");
    assert!(text.ends_with("Nothing was changed.\n"), "{text}");
    assert!(home.fake.exists(&home.place("there/old.txt")));
    // A No leaves one claimed, empty journal file (ruling R41).
    assert_eq!(home.journals(), 1);
    // Yes approves what was shown and runs exactly that plan.
    let yes = Script::answering(&[true], &[]);
    let (code, text) = home.run(&yes, true, RUN);
    assert_eq!(code, EXIT_DONE, "{text}");
    assert_eq!(yes.asked(), [question]);
    assert!(
        text.ends_with("Task Photos to nas finished: 1 done\n"),
        "{text}"
    );
    assert!(!home.fake.exists(&home.place("there/old.txt")));
    assert!(home.fake.in_trash(&home.place("there/old.txt")));
    assert_eq!(home.journals(), 2);
    // Approved now, with nothing new: nothing to do, nothing asked.
    let again = Script::answering(&[], &[]);
    let (code, text) = home.run(&again, true, RUN);
    assert_eq!(code, EXIT_DONE, "{text}");
    assert!(again.asked().is_empty());
    assert!(
        text.ends_with("Task Photos to nas: nothing to do\n"),
        "{text}"
    );
}

#[test]
fn yes_never_approves_and_says_how_to() {
    let home = mirror_home();
    let asker = Script::answering(&[true], &[]);
    let (code, text) = home.run(&asker, true, &["run", "photos-to-nas", "--yes"]);
    assert_eq!(code, EXIT_COULD_NOT_RUN, "{text}");
    assert!(asker.asked().is_empty());
    assert!(
        text.ends_with(&format!(
            "{YES_NEVER_APPROVES}\n{HOW_TO_APPROVE}\n{NOTHING_CHANGED}\n"
        )),
        "{text}"
    );
    assert!(home.fake.exists(&home.place("there/old.txt")));
}

#[test]
fn an_approved_mirror_asks_again_for_new_removals_and_an_empty_source() {
    let home = mirror_home();
    let yes = Script::answering(&[true], &[]);
    assert_eq!(home.run(&yes, true, RUN).0, EXIT_DONE);
    // A removal the approved listing lacks.
    home.file("there/new-there.txt", b"new");
    let no = Script::answering(&[false], &[]);
    let (code, text) = home.run(&no, true, RUN);
    assert_eq!(code, EXIT_COULD_NOT_RUN, "{text}");
    assert_eq!(no.asked(), ["1 new removal. Approve Photos to nas? y or n"]);
    assert!(text.contains("new-there.txt"), "{text}");
    // --yes does not approve it; unattended refuses it in the engine's
    // words.
    let present = Script::answering(&[true], &[]);
    let (code, text) = home.run(&present, true, &["run", "photos-to-nas", "--yes"]);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert!(text.contains(YES_NEVER_APPROVES), "{text}");
    assert!(present.asked().is_empty());
    let (code, text) = home.run(&NoAsker, false, RUN);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert_eq!(text, "Refused: 1 new removal; approve again\n");
    assert!(home.fake.exists(&home.place("there/new-there.txt")));
    // The source lists nothing while the other side has entries.
    home.fake.vanish(&home.place("here/a.txt"));
    let no = Script::answering(&[false], &[]);
    let (code, text) = home.run(&no, true, RUN);
    assert_eq!(code, EXIT_COULD_NOT_RUN, "{text}");
    assert_eq!(no.asked(), ["Source empty. Approve Photos to nas? y or n"]);
    assert!(text.contains("Removes 2 items\n"), "{text}");
    let (code, text) = home.run(&NoAsker, false, RUN);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert_eq!(text, "Refused: source empty, 2 removals\n");
    assert!(home.fake.exists(&home.place("there/a.txt")));
}

#[test]
fn a_changed_task_asks_to_approve_again() {
    let home = Home::new();
    home.file("here/new.txt", b"new here");
    home.folder("there");
    home.sync_task("photos-to-nas", "update-there");
    let yes = Script::answering(&[true], &[]);
    let (code, text) = home.run(&yes, true, RUN);
    assert_eq!(code, EXIT_DONE, "{text}");
    assert_eq!(
        yes.asked(),
        ["Replaces files. Approve Photos to nas? y or n"]
    );
    assert!(home.fake.exists(&home.place("there/new.txt")));
    // The task changed: its approval no longer covers it.
    home.file("here/later.txt", b"later");
    home.sync_task("photos-to-nas", "both-ways");
    let no = Script::answering(&[false], &[]);
    let (code, _) = home.run(&no, true, RUN);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert_eq!(no.asked(), ["Changed. Approve Photos to nas again? y or n"]);
    let (code, text) = home.run(&NoAsker, false, RUN);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert_eq!(text, "Refused: task changed; approve again\n");
    assert!(!home.fake.exists(&home.place("there/later.txt")));
}

/// A rename task: `_` becomes `-` in the names of `names`.
fn rename_home() -> Home {
    let home = Home::new();
    home.file("names/a_b.txt", b"a");
    home.file("names/c_d.txt", b"c");
    home.write_task(
        "tidy-names",
        &format!(
            "name = \"tidy-names\"\nkind = \"rename\"\nhere = '{}'\n\n[[rename.pass]]\n[[rename.pass.rule]]\nkind = \"replace\"\nfind = \"_\"\nwith = \"-\"\nall = true\n",
            home.path("names").display()
        ),
    );
    home
}

#[test]
fn a_task_that_needs_no_approval_asks_the_run_question_and_yes_skips_only_it() {
    let home = rename_home();
    let list = &["run", "tidy-names"];
    let no = Script::answering(&[false], &[]);
    let (code, text) = home.run(&no, true, list);
    assert_eq!(code, EXIT_COULD_NOT_RUN, "{text}");
    assert_eq!(no.asked(), ["Run task Tidy names? y or n"]);
    assert!(
        text.starts_with("Task Tidy names: dry run, 2 changes\n"),
        "{text}"
    );
    assert!(home.fake.exists(&home.place("names/a_b.txt")));
    let asker = Script::answering(&[], &[]);
    let (code, text) = home.run(&asker, true, &["run", "tidy-names", "--yes"]);
    assert_eq!(code, EXIT_DONE, "{text}");
    assert!(asker.asked().is_empty());
    assert!(
        text.ends_with("Task Tidy names finished: 2 done\n"),
        "{text}"
    );
    assert!(home.fake.exists(&home.place("names/a-b.txt")));
    assert!(home.fake.exists(&home.place("names/c-d.txt")));
    // Unattended, a task that needs no approval runs as well.
    home.file("names/e_f.txt", b"e");
    let (code, text) = home.run(&NoAsker, false, list);
    assert_eq!(code, EXIT_DONE, "{text}");
    assert!(home.fake.exists(&home.place("names/e-f.txt")));
}

#[test]
fn list_and_show_say_the_tasks_and_change_nothing() {
    let home = mirror_home();
    let rename = rename_home();
    for (name, text) in [
        (
            "tidy-names",
            fs::read_to_string(
                rename
                    .paths
                    .config_dir
                    .join(Paths::TASKS)
                    .join("tidy-names.toml"),
            )
            .unwrap(),
        ),
        (
            "tidy",
            "name = \"tidy\"\nkind = \"trash\"\nplaces = \"panels\"\nfilter = \"*.tmp\"\n"
                .to_owned(),
        ),
        (
            "scans",
            format!(
                "name = \"scans\"\nkind = \"convert\"\nrecipe = \"markdown-to-org\"\n\n[trigger]\nkind = \"folder\"\nhome = '{}'\nmatch = [\"*.md\"]\n",
                home.path("scans").display()
            ),
        ),
    ] {
        home.write_task(name, &text);
    }
    let (code, text) = home.run(&NoAsker, true, &["list"]);
    assert_eq!(code, EXIT_DONE, "{text}");
    assert_eq!(
        text,
        "Photos to nas, synchronize, mirror there\nScans, watched folder\nTidy names, rename, 1 rule\nTidy, trash, *.tmp\n"
    );
    let (code, text) = home.run(&NoAsker, true, &["list", "-0"]);
    assert_eq!(code, EXIT_DONE);
    assert_eq!(text, "photos-to-nas\0scans\0tidy-names\0tidy\0");
    let (code, text) = home.run(&NoAsker, true, &["show", "photos-to-nas"]);
    assert_eq!(code, EXIT_DONE, "{text}");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "Photos to nas, synchronize, mirror there");
    assert_eq!(lines[1], format!("Here: {}", home.path("here").display()));
    assert_eq!(lines[2], format!("There: {}", home.path("there").display()));
    assert_eq!(
        &lines[3..],
        [
            "Removes: files, to the trash",
            "Replaces: older files, to the trash",
            "Approval: not yet",
            "Runs: none yet",
        ]
    );
    let (_, text) = home.run(&NoAsker, true, &["show", "tidy"]);
    assert!(text.contains(&format!("{PANELS_PLACES}\n")), "{text}");
    assert!(text.contains("Removes: files, to the trash\n"), "{text}");
    let (_, text) = home.run(&NoAsker, true, &["show", "tidy-names"]);
    assert!(text.contains("Approval: not needed\n"), "{text}");
    // Nothing was made: no journal, no ledger, no state folder at all.
    assert!(!home.paths.state_dir.exists());
    // After a refused unattended run, the list says so, the name first;
    // and show says the newest run.
    home.run(&NoAsker, false, RUN);
    let (_, text) = home.run(&NoAsker, true, &["list"]);
    assert!(
        text.starts_with("Photos to nas refused: not approved yet\n"),
        "{text}"
    );
    let (_, text) = home.run(&NoAsker, true, &["show", "photos-to-nas"]);
    assert!(
        text.ends_with("Newest run: Refused: not approved yet, today, 3:00 PM\n"),
        "{text}"
    );
}

#[test]
fn unknown_watched_and_broken_tasks_say_why_first() {
    let home = Home::new();
    let (code, text) = home.run(&NoAsker, true, &["run", "nope"]);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert_eq!(text, format!("No task is named nope.\n{LIST_HINT}\n"));
    let (code, text) = home.run(&NoAsker, true, &["list"]);
    assert_eq!(code, EXIT_DONE);
    assert!(text.starts_with("No tasks. Each is a file in "), "{text}");
    home.write_task(
        "scans",
        &format!(
            "name = \"scans\"\nkind = \"convert\"\nrecipe = \"markdown-to-org\"\n\n[trigger]\nkind = \"folder\"\nhome = '{}'\nmatch = [\"*.md\"]\n",
            home.path("scans").display()
        ),
    );
    let (code, text) = home.run(&NoAsker, true, &["run", "scans"]);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert!(
        text.starts_with("Task scans: a convert task is a watched folder; see Watched folders.\n"),
        "{text}"
    );
    assert!(
        text.ends_with("\ndiro watch --task scans runs it.\n"),
        "{text}"
    );
    home.write_task(
        "broken",
        "name = \"broken\"\nkind = \"synchronize\"\nhere = 'relative'\n",
    );
    let (code, text) = home.run(&NoAsker, true, &["run", "broken"]);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert!(text.starts_with("Task broken: "), "{text}");
    home.write_task("unread", "name = [");
    let (code, text) = home.run(&NoAsker, true, &["show", "unread"]);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert!(text.starts_with("Task unread could not be read"), "{text}");
    assert_eq!(home.journals(), 0);
}

#[test]
fn a_label_filter_and_a_rename_that_needs_file_details_are_refused_as_the_engine_says() {
    let home = Home::new();
    home.file("tmp/a.tmp", b"a");
    home.file("names/a.txt", b"a");
    home.write_task(
        "tidy",
        &format!(
            "name = \"tidy\"\nkind = \"trash\"\nhere = '{}'\nfilter = \"not label keep\"\n",
            home.path("tmp").display()
        ),
    );
    home.write_task(
        "dated",
        &format!(
            "name = \"dated\"\nkind = \"rename\"\nhere = '{}'\n\n[[rename.pass]]\n[[rename.pass.rule]]\nkind = \"template\"\ntext = \"{{meta:exif.date}} {{stem}}\"\n",
            home.path("names").display()
        ),
    );
    for (name, said) in [
        ("tidy", "Refused: the filter names a label"),
        ("dated", "Refused: this rename needs file details"),
    ] {
        for (list, stdin_terminal) in [
            (&["run", name][..], true),
            (&["run", name, "-n"], true),
            (&["run", name], false),
        ] {
            let asker = Script::answering(&[true], &[]);
            let (code, text) = home.run(&asker, stdin_terminal, list);
            assert_eq!(code, EXIT_COULD_NOT_RUN, "{list:?}: {text}");
            assert!(text.starts_with(&format!("{said}\n")), "{list:?}: {text}");
            assert!(asker.asked().is_empty(), "{list:?}");
        }
    }
    assert!(home.fake.exists(&home.place("tmp/a.tmp")));
    assert!(home.fake.exists(&home.place("names/a.txt")));
}

#[test]
fn a_task_that_uses_the_panels_is_refused_in_the_engine_s_words() {
    let home = Home::new();
    home.write_task(
        "tidy",
        "name = \"tidy\"\nkind = \"trash\"\nplaces = \"panels\"\nfilter = \"*.tmp\"\n",
    );
    for list in [&["run", "tidy"][..], &["run", "tidy", "-n"]] {
        let (code, text) = home.run(&NoAsker, true, list);
        assert_eq!(code, EXIT_COULD_NOT_RUN, "{list:?}");
        assert!(
            text.contains("Refused: this task uses the panels\n"),
            "{text}"
        );
    }
    let asker = Script::answering(&[true], &[]);
    let (code, text) = home.run(&asker, true, &["run", "tidy"]);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert_eq!(text, "Refused: this task uses the panels\n");
    assert!(asker.asked().is_empty());
}

#[test]
fn schedule_prints_the_lines_and_registers_nothing() {
    let home = mirror_home();
    let (code, text) = home.run(&NoAsker, true, &["schedule", "photos-to-nas"]);
    assert_eq!(code, EXIT_DONE, "{text}");
    assert!(
        text.ends_with("Nothing is scheduled by diroxide.\n"),
        "{text}"
    );
    assert!(
        text.contains("task run photos-to-nas --unattended"),
        "{text}"
    );
    let found = schedule_lines("photos-to-nas", &["/opt/diroxide/bin/diro".to_owned()]).unwrap();
    let windows = schedule_sections(&found, "windows");
    assert_eq!(windows[0], "Schedule: a Task Scheduler command");
    assert!(windows[1].starts_with("schtasks /Create "));
    assert_eq!(windows.len(), 3);
    let linux = schedule_sections(&found, "linux");
    assert_eq!(linux[0], "Schedule: a cron line");
    assert_eq!(linux[2], SYSTEMD_HEADING);
    assert_eq!(linux.len(), 5);
    let mac = schedule_sections(&found, "macos");
    assert_eq!(mac.len(), 3);
    assert_eq!(
        mac.last().map(String::as_str),
        Some("Nothing is scheduled by diroxide.")
    );
    // A path the lines cannot hold: the refusal, exit 1, no closing line.
    let mut host = TaskHost {
        paths: home.paths.clone(),
        stdin_terminal: true,
        program: Some("/opt/diroxide (x86)/diro".to_owned()),
    };
    let mut out = Vec::new();
    let code = schedule_saved_task("photos-to-nas", &mut out, &host, "linux").unwrap();
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "No schedule line: path has ( (U+0028)\n"
    );
    host.program = None;
    let mut out = Vec::new();
    assert_eq!(
        schedule_saved_task("nope", &mut out, &host, "linux").unwrap(),
        EXIT_COULD_NOT_RUN
    );
    // Nothing registered, nothing written.
    assert!(!home.paths.state_dir.exists());
}

#[test]
fn the_report_file_is_new_and_never_written_over() {
    let home = rename_home();
    let report = home.dir.path().join("report.txt");
    let list = &["run", "tidy-names", "--yes", "--report", "report.txt"];
    let (code, text) = home.run(&NoAsker, true, list);
    assert_eq!(code, EXIT_DONE, "{text}");
    assert_eq!(fs::read_to_string(&report).unwrap(), text);
    // A name that exists: refused before anything is planned or run.
    home.file("names/g_h.txt", b"g");
    let (code, text) = home.run(&NoAsker, true, list);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert_eq!(text, format!("{REPORT_EXISTS}\n{}\n", report.display()));
    assert!(home.fake.exists(&home.place("names/g_h.txt")));
    assert!(fs::read_to_string(&report).unwrap().ends_with("2 done\n"));
    // A refusal is written too; a dry run writes none.
    let (code, _) = home.run(&NoAsker, false, &["run", "nope", "--report", "refused.txt"]);
    assert_eq!(code, EXIT_COULD_NOT_RUN);
    assert_eq!(
        fs::read_to_string(home.dir.path().join("refused.txt")).unwrap(),
        format!("No task is named nope.\n{LIST_HINT}\n")
    );
    let (code, _) = home.run(
        &NoAsker,
        true,
        &["run", "tidy-names", "-n", "--report", "dry.txt"],
    );
    assert_eq!(code, EXIT_DONE);
    assert!(!home.dir.path().join("dry.txt").exists());
}

#[test]
fn every_fixed_line_says_its_meaning_in_40_cells() {
    cells(NOTHING_CHANGED, "Nothing was changed.", 20);
    cells(YES_NEVER_APPROVES, "Refused: --yes never approves", 36);
    assert!(within_cells(
        HOW_TO_APPROVE,
        "To approve, run it without --yes"
    ));
    cells(REPORT_EXISTS, "Not run: the report file exists", 31);
    cells(LIST_HINT, "diro task list lists the saved tasks.", 37);
    cells(NO_CONFIG, "Not run: the config folder is not found", 39);
    cells(PANELS_PLACES, "Places: the panels", 37);
    cells(SYSTEMD_HEADING, "Schedule: a systemd timer", 25);
    cells(&no_task_line("photos-to-nas"), "No task is named", 31);
    cells(
        &watched_hint("scans"),
        "diro watch --task scans runs it.",
        32,
    );
    cells(
        approval_line(true, Approval::Approved),
        "Approval: approved",
        18,
    );
    cells(
        approval_line(true, Approval::NotYet),
        "Approval: not yet",
        17,
    );
    cells(
        approval_line(true, Approval::Changed),
        "Approval: changed; approve again",
        32,
    );
    cells(
        approval_line(false, Approval::NotYet),
        "Approval: not needed",
        20,
    );
    cells("Removes: files, to the trash", "Removes: files", 28);
    cells(
        "Replaces: older files, to the trash",
        "Replaces: older files",
        35,
    );
    cells("Runs: none yet", "Runs: none yet", 14);
    cells(
        &task_question("Run task Photos to nas?"),
        "Run task Photos to nas?",
        30,
    );
    cells(
        &task_question("3 new removals. Approve Photos to nas?"),
        "3 new removals. Approve Photos to nas?",
        45,
    );
    for row in help_text().lines().filter(|l| l.starts_with("diro task ")) {
        assert!(within_cells(row, "diro task "), "{row}");
        assert!(row.chars().count() <= 90, "{row}");
    }
    assert!(help_text().lines().next().unwrap().chars().count() <= BRAILLE_CELLS + 30);
}
