//! The three forms' tests (plan commits 24 to 26): what each writes for a
//! plan, what each refuses and the words, ruling R10, the run switch and
//! the header. The scripts are checked as text; nothing here starts a
//! shell, and no file is written.

use std::sync::Arc;

use diroxide_core::place::PathStyle;
use diroxide_core::{ConflictPolicy, FixedClock, JobId, JobKind, Place, Timestamp, UtcOffset};
use diroxide_vfs::Registry;

use super::build::{act_of, prefix};
use super::quote_tests::{cells, read_posix, read_powershell};
use super::*;
use crate::engine::JobControl;
use crate::fake::FakeProvider;
use crate::plan::Step;
use crate::sync::{CompareCriteria, CompareProgress, SyncMode, compare_dirs, plan_sync};
use crate::testing::p;

fn posix(path: &str) -> Place {
    Place::parse_with(path, PathStyle::Unix).unwrap()
}

fn windows(path: &str) -> Place {
    Place::parse_with(path, PathStyle::Windows).unwrap()
}

/// Saturday, November 28, 2026, 3:00 PM at UTC minus 8.
fn clock() -> FixedClock {
    let offset = UtcOffset::from_hours(-8);
    FixedClock::new(
        Timestamp::from_civil(2026, 11, 28, 15, 0, 0, offset).unwrap(),
        offset,
    )
}

fn write(source: &ScriptSource<'_>, form: ScriptForm, file_name: &str) -> Script {
    let clock = clock();
    let header = ScriptHeader {
        file_name,
        clock: &clock,
    };
    write_script_as(source, form, &header).unwrap()
}

fn refuse(source: &ScriptSource<'_>, form: ScriptForm) -> ScriptRefusal {
    let clock = clock();
    let header = ScriptHeader {
        file_name: "plan.txt",
        clock: &clock,
    };
    write_script_as(source, form, &header).unwrap_err()
}

fn plan(steps: Vec<Step>) -> Plan {
    Plan::new(JobId::new(1), JobKind::Copy, steps, ConflictPolicy::Skip)
}

/// The forms' words fit 40 cells, and the saved line is the plan's.
#[test]
fn the_forms_and_the_saved_line_are_words() {
    for (form, length) in ScriptForm::ALL.iter().zip([19, 31, 19]) {
        cells(form.words(), form.words(), length);
    }
    let copy = plan(vec![Step::MakeFolder {
        place: posix("/backup/photos"),
    }]);
    let script = write(&ScriptSource::Plan(&copy), ScriptForm::Posix, "photos.sh");
    cells(
        &script.saved_line("photos.sh"),
        "Script saved: photos.sh, 1 step",
        31,
    );
}

/// A copy plan as a POSIX script: the header says what it does with the
/// counts, the date from the clock and the version; strict modes; the
/// listing and its dry-run line; then each act, every path quoted, `--`
/// before the paths, a taken name stopping it.
#[test]
fn a_copy_plan_is_a_posix_script_that_lists_first() {
    let copy = plan(vec![
        Step::MakeFolder {
            place: posix("/backup/it's here"),
        },
        Step::Copy {
            from: posix("/data/$(id) `x`.txt"),
            to: posix("/backup/it's here/$(id) `x`.txt"),
        },
    ]);
    let script = write(&ScriptSource::Plan(&copy), ScriptForm::Posix, "photos.sh");
    assert_eq!(script.form, ScriptForm::Posix);
    assert_eq!(script.steps, 2);
    let lines: Vec<&str> = script.text.lines().collect();
    assert_eq!(lines[0], "#!/bin/sh");
    assert_eq!(lines[1], "# 2 steps: copy 1, make 1 folder.");
    cells(&lines[1][2..], "2 steps: copy 1, make 1 folder.", 31);
    assert_eq!(lines[2], "# The plan: A copy plan of 2 steps.");
    assert_eq!(
        lines[3],
        format!(
            "# Written Saturday, November 28, 2026 by diroxide {}.",
            env!("CARGO_PKG_VERSION")
        )
    );
    assert_eq!(lines[4], "# It changes nothing unless started with --run:");
    assert_eq!(lines[5], "#   sh photos.sh  lists the steps");
    assert_eq!(lines[6], "#   sh photos.sh --run  does them");
    for strict in ["set -eu", "set -f", "set -C"] {
        assert!(lines.contains(&strict), "{strict}");
    }
    assert!(!script.text.contains("Deletes for good."));
    assert!(!script.text.contains("rm "));
    // The listing, before anything runs; the run switch after it.
    let dry = lines
        .iter()
        .position(|l| *l == "Dry run: 2 steps, nothing changed.");
    let switch = lines
        .iter()
        .position(|l| *l == "if [ \"$#\" -ne 1 ] || [ \"$1\" != '--run' ]; then");
    assert!(dry.unwrap() < switch.unwrap());
    cells(
        "Dry run: 2 steps, nothing changed.",
        "Dry run: 2 steps, nothing changed.",
        34,
    );
    assert!(lines.contains(&"Step 1 of 2: make the folder /backup/it's here"));
    // The acts, every path one quoted word.
    let to = quote_posix("/backup/it's here/$(id) `x`.txt");
    assert_eq!(read_posix(&to), "/backup/it's here/$(id) `x`.txt");
    assert!(script.text.contains(&format!(
        "cp -P -R -p -- {} {to}",
        quote_posix("/data/$(id) `x`.txt")
    )));
    assert!(
        script
            .text
            .contains(&format!("mkdir -- {}", quote_posix("/backup/it's here")))
    );
    assert!(lines.contains(&"Stopped at step 2 of 2: name taken"));
    cells(
        "Stopped at step 2 of 2: name taken",
        "Stopped at step 2 of 2: name taken",
        34,
    );
    assert_eq!(lines.last(), Some(&"DIROXIDE_END"));
    assert!(lines.contains(&"Done: 2 steps."));
    // No escape sequence, no variable in a path, no backslash at all.
    assert!(!script.text.contains('\\'));
    assert!(!script.text.contains("$HOME"));
    assert!(!script.text.contains("printf"));
}

/// Ruling R10: a delete for good says so on its first comment line, and
/// each entry is listed, its folder checked, its path printed, then
/// removed by its own path, never recursively.
#[test]
fn a_delete_for_good_says_so_first_and_never_recurses() {
    let delete = Plan::new(
        JobId::new(2),
        JobKind::DeletePermanently,
        vec![
            Step::Remove {
                place: posix("/old/a b.txt"),
            },
            Step::Remove {
                place: posix("/old"),
            },
        ],
        ConflictPolicy::Skip,
    );
    let script = write(&ScriptSource::Plan(&delete), ScriptForm::Posix, "old.sh");
    let lines: Vec<&str> = script.text.lines().collect();
    assert_eq!(lines[1], "# Deletes for good.");
    assert_eq!(lines[2], "# 2 steps: delete 2 for good.");
    assert!(lines.contains(&"Step 1 of 2: delete /old/a b.txt for good"));
    assert!(script.text.contains("rm -f -- '/old/a b.txt'"));
    assert!(script.text.contains("rmdir -- '/old'"));
    assert!(!script.text.contains("rm -r"));
    assert!(!script.text.contains("rm -R"));
    assert!(
        script
            .text
            .contains("if [ \"$(cd -P -- '/old' && pwd -P)\" != '/old' ]; then")
    );
    assert!(lines.contains(&"Deleting for good: /old/a b.txt"));
    assert!(lines.contains(&"Stopped at step 1 of 2: folder moved"));
    cells(
        "Stopped at step 1 of 2: folder moved",
        "Stopped at step 1 of 2: folder moved",
        36,
    );
    cells(
        "Nothing changed: use --run, or nothing.",
        "Nothing changed: use --run, or nothing.",
        39,
    );

    let windows_delete = Plan::new(
        JobId::new(3),
        JobKind::DeletePermanently,
        vec![Step::Remove {
            place: windows("D:\\old\\inner\\a.txt"),
        }],
        ConflictPolicy::Skip,
    );
    let script = write(
        &ScriptSource::Plan(&windows_delete),
        ScriptForm::PowerShell,
        "old.ps1",
    );
    let lines: Vec<&str> = script.text.split("\r\n").collect();
    assert_eq!(lines[0], "\u{FEFF}#Requires -Version 5.1");
    assert_eq!(lines[1], "# Deletes for good.");
    assert!(
        script
            .text
            .contains("[System.IO.File]::Delete('D:\\old\\inner\\a.txt')")
    );
    assert!(
        script
            .text
            .contains("Get-Item -LiteralPath 'D:\\old\\inner' -Force")
    );
    assert!(
        script
            .text
            .contains("Get-Item -LiteralPath 'D:\\old' -Force")
    );
    assert!(!script.text.contains("Remove-Item"));
    assert!(lines.contains(&"    Write-Output 'Stopped at step 1 of 1: folder is a link'"));
    cells(
        "Stopped at step 1 of 1: folder is a link",
        "Stopped at step 1 of 1: folder is a link",
        40,
    );
}

/// Ruling R10: a trash plan is never written as a delete, and no `diro`
/// command trashes yet, so every form refuses it in words.
#[test]
fn a_trash_plan_is_never_saved_as_a_delete() {
    let trash = Plan::new(
        JobId::new(4),
        JobKind::Trash,
        vec![Step::Trash {
            place: posix("/data/a.txt"),
        }],
        ConflictPolicy::Skip,
    );
    for form in ScriptForm::ALL {
        let refusal = refuse(&ScriptSource::Plan(&trash), form);
        cells(&refusal.line, "No script: no diro command trashes yet", 38);
        assert_eq!(
            refusal.details,
            ["A trash plan is never saved as a delete."]
        );
    }
}

/// The PowerShell form: a byte order mark, CRLF line ends, the spike's
/// three first lines, every quote PowerShell knows doubled, `-LiteralPath`
/// on every cmdlet, .NET's calls for the acts, and no native program.
#[test]
fn a_windows_plan_is_a_powershell_script_as_the_spike_says() {
    let name = "D:\\data\\\u{2019}$(id)\u{2019} it's.txt";
    let copy = plan(vec![Step::Copy {
        from: windows(name),
        to: windows("E:\\backup\\\u{2019}$(id)\u{2019} it's.txt"),
    }]);
    let script = write(
        &ScriptSource::Plan(&copy),
        ScriptForm::PowerShell,
        "backup.ps1",
    );
    assert!(script.bytes().starts_with(&[0xEF, 0xBB, 0xBF]));
    assert!(!script.text.replace("\r\n", "").contains('\n'));
    let lines: Vec<&str> = script
        .text
        .trim_start_matches('\u{FEFF}')
        .split("\r\n")
        .collect();
    assert_eq!(
        &lines[..3],
        [
            "#Requires -Version 5.1",
            "Set-StrictMode -Version Latest",
            "$ErrorActionPreference = 'Stop'"
        ]
    );
    assert_eq!(lines[3], "# 1 step: copy 1.");
    assert!(lines.contains(&"#   powershell -NoProfile -File backup.ps1 -Run  does them"));
    assert!(lines.contains(&"# -ExecutionPolicy Bypass after -NoProfile; it changes no setting."));
    let from = quote_powershell(name);
    assert_eq!(read_powershell(&from), name);
    assert!(
        script
            .text
            .contains(&format!("[System.IO.File]::Copy({from}, "))
    );
    assert!(script.text.contains("$false)"));
    for line in &lines {
        for cmdlet in ["Test-Path", "Get-Item"] {
            if line.contains(cmdlet) {
                assert!(line.contains(&format!("{cmdlet} -LiteralPath")), "{line}");
            }
        }
        assert!(!line.trim_start().starts_with('&'), "{line}");
    }
    assert!(lines.contains(&"  Write-Output 'Dry run: 1 step, nothing changed.'"));
    assert!(lines.contains(&"if ($args.Count -ne 1 -or $args[0] -ne '-Run') {"));
    assert!(lines.contains(&"  Write-Output 'Nothing changed: use -Run, or nothing.'"));
    cells(
        "Nothing changed: use -Run, or nothing.",
        "Nothing changed: use -Run, or nothing.",
        38,
    );
}

/// Each form takes only its own paths, in words inside 40 cells.
#[test]
fn a_form_takes_only_its_own_paths() {
    let on_windows = plan(vec![Step::MakeFolder {
        place: windows("D:\\a"),
    }]);
    let refusal = refuse(&ScriptSource::Plan(&on_windows), ScriptForm::Posix);
    cells(
        &refusal.line,
        "No shell script: these are Windows paths",
        40,
    );
    let on_posix = plan(vec![Step::MakeFolder { place: posix("/a") }]);
    let refusal = refuse(&ScriptSource::Plan(&on_posix), ScriptForm::PowerShell);
    cells(&refusal.line, "No PowerShell script: not Windows paths", 39);
    let mixed = plan(vec![
        Step::MakeFolder { place: posix("/a") },
        Step::MakeFolder {
            place: windows("D:\\a"),
        },
    ]);
    let refusal = refuse(&ScriptSource::Plan(&mixed), ScriptForm::Posix);
    cells(
        &refusal.line,
        "No script: Windows and other paths mixed",
        40,
    );
    let empty = plan(Vec::new());
    let refusal = refuse(&ScriptSource::Plan(&empty), ScriptForm::Posix);
    cells(&refusal.line, "No script: the plan has no steps", 32);
}

/// A name the spike refuses is refused in words and the script is not
/// written at all: the plan's line, then the name spelled out.
#[test]
fn a_hidden_name_writes_no_script() {
    let copy = plan(vec![
        Step::Copy {
            from: posix("/data/C\u{F03A}"),
            to: posix("/backup/C\u{F03A}"),
        },
        Step::MakeFolder {
            place: posix("/backup/plain"),
        },
    ]);
    let refusal = refuse(&ScriptSource::Plan(&copy), ScriptForm::Posix);
    cells(&refusal.line, "No script: hidden characters in 2 names", 39);
    assert_eq!(refusal.details, ["/data/C[U+F03A]", "/backup/C[U+F03A]"]);
    let one = plan(vec![Step::MakeFolder {
        place: posix("/backup/a\u{200B}b"),
    }]);
    let refusal = refuse(&ScriptSource::Plan(&one), ScriptForm::Posix);
    cells(
        &refusal.line,
        "No script: 1 name has a hidden character",
        40,
    );
    assert_eq!(
        refusal.lines(),
        [
            "No script: 1 name has a hidden character",
            "/backup/a[U+200B]b"
        ]
    );
    let windows_plan = plan(vec![Step::MakeFolder {
        place: windows("D:\\backup\\nul.txt"),
    }]);
    let refusal = refuse(&ScriptSource::Plan(&windows_plan), ScriptForm::PowerShell);
    cells(&refusal.line, "No script: 1 name Windows cannot hold", 37);
    // The engine's own refusal carries every line.
    let error = write_script(&ScriptSource::Plan(&one), ScriptForm::Posix).unwrap_err();
    assert_eq!(
        error.to_string(),
        "No script: 1 name has a hidden character /backup/a[U+200B]b"
    );
}

/// What no script does is refused whole, in words inside 40 cells, never
/// skipped.
#[test]
fn a_step_no_script_does_is_refused_whole() {
    let restore = plan(vec![
        Step::MakeFolder { place: posix("/a") },
        Step::Restore {
            place: posix("/a/b"),
        },
    ]);
    let refusal = refuse(&ScriptSource::Plan(&restore), ScriptForm::Posix);
    cells(&refusal.line, "No shell script: it restores items", 34);
    assert_eq!(refusal.details, ["Run the plan in diroxide instead."]);
    for form in [ScriptForm::Posix, ScriptForm::PowerShell] {
        for what in [
            "makes links",
            "sets attributes",
            "edits metadata",
            "splits files",
            "joins files",
            "restores items",
            "purges items",
        ] {
            let line = format!("{}: it {what}", prefix(form));
            assert!(line.chars().count() <= 40, "{line}");
        }
    }
    let (_, line) = act_of(
        &Step::RemoveEmptyFolder {
            place: posix("/a/b"),
        },
        ScriptForm::Posix,
    )
    .unwrap();
    assert_eq!(line, "remove the empty folder /a/b");
}

/// A file name that is not plain is refused before anything is written.
#[test]
fn the_file_name_must_be_plain() {
    let copy = plan(vec![Step::MakeFolder { place: posix("/a") }]);
    let clock = clock();
    for name in ["my script.sh", "", "-x.sh", "a$b.sh"] {
        let header = ScriptHeader {
            file_name: name,
            clock: &clock,
        };
        let refusal =
            write_script_as(&ScriptSource::Plan(&copy), ScriptForm::Posix, &header).unwrap_err();
        cells(&refusal.line, "No script: the file name is not plain", 37);
    }
}

/// The `diro` form of a task: `diro task run`, its dry run first as a
/// comment; the shell forms refuse a task; a task's name must be plain.
#[test]
fn a_task_is_its_diro_command_line() {
    let task = ScriptSource::Task("photos-to-nas");
    let script = write(&task, ScriptForm::Diro, "photos.txt");
    let lines: Vec<&str> = script.text.lines().collect();
    assert_eq!(
        lines[0],
        "# Runs the saved task photos-to-nas in diro: 1 step."
    );
    assert!(lines.contains(&"# Dry run first, to read the plan:"));
    assert!(lines.contains(&"# diro task run photos-to-nas --dry-run"));
    assert_eq!(lines.last(), Some(&"diro task run photos-to-nas"));
    assert_eq!(script.steps, 1);
    for form in [ScriptForm::Posix, ScriptForm::PowerShell] {
        let refusal = refuse(&task, form);
        cells(&refusal.line, "Diro form only: a task runs in diro", 35);
    }
    let refusal = refuse(&ScriptSource::Task("photos to nas"), ScriptForm::Diro);
    cells(&refusal.line, "No script: the task name is not plain", 37);
    let copy = plan(vec![Step::MakeFolder { place: posix("/a") }]);
    let refusal = refuse(&ScriptSource::Plan(&copy), ScriptForm::Diro);
    cells(&refusal.line, "No diro form for a copy or move plan", 36);
}

/// A deduplicate plan has no script in any form (ruling R20), and no form
/// sends the owner to another form that would refuse it too.
#[test]
fn a_deduplicate_plan_has_no_script_in_any_form() {
    let dedup = plan(vec![Step::Deduplicate {
        place: posix("/a/copy"),
        kept: posix("/a/kept"),
        request: None,
    }]);
    let refusal = refuse(&ScriptSource::Plan(&dedup), ScriptForm::Diro);
    cells(&refusal.line, "No script: the plan replaces copies", 35);
    assert_eq!(refusal.details, ["Run the plan in diroxide instead."]);
    for form in [ScriptForm::Posix, ScriptForm::PowerShell] {
        let refusal = refuse(&ScriptSource::Plan(&dedup), form);
        let line = format!("{}: it replaces copies", prefix(form));
        assert_eq!(refusal.line, line);
        assert!(line.chars().count() <= 40, "{line}");
        assert_eq!(refusal.details, ["Run the plan in diroxide instead."]);
    }
}

fn fake_tree(no_trash: bool) -> FakeProvider {
    let fake = FakeProvider::new();
    fake.switches_mut().no_trash = no_trash;
    fake.add_folder(&p("/left"));
    fake.add_folder(&p("/right"));
    fake.add_file(&p("/left/new it's.txt"), b"new");
    fake.add_folder(&p("/left/sub"));
    fake.add_file(&p("/left/sub/b.txt"), b"b");
    fake.add_file(&p("/right/gone.txt"), b"gone");
    fake
}

fn sync_plan(fake: &FakeProvider, mode: SyncMode) -> SyncPlan {
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    let quiet = |_: &CompareProgress| {};
    let result = compare_dirs(
        &registry,
        &p("/left"),
        &p("/right"),
        &CompareCriteria::default(),
        &JobControl::new(),
        &quiet,
    )
    .unwrap();
    plan_sync(&result, mode)
}

/// The native shell form of this system, and its quoting.
fn native_form() -> (ScriptForm, fn(&str) -> String) {
    if cfg!(windows) {
        (ScriptForm::PowerShell, quote_powershell)
    } else {
        (ScriptForm::Posix, quote_posix)
    }
}

/// A synchronize: the `diro` form is `diro sync` with its mode and
/// places; an update is a shell script of copies; a mirror's removals go
/// to the trash, so it is the `diro` form's only (R10); with no trash
/// there, the removals are for good, a shell script says so first, and
/// the `diro` form refuses, since `diro sync` never deletes for good.
#[test]
fn a_synchronize_is_diro_sync_or_a_script_of_its_steps() {
    let (form, quote) = native_form();
    let fake = fake_tree(false);
    let update = sync_plan(&fake, SyncMode::UpdateThere);
    let script = write(&ScriptSource::Sync(&update), ScriptForm::Diro, "sync.txt");
    let command = format!(
        "diro sync --mode update {} {}",
        quote(&p("/left").to_string()),
        quote(&p("/right").to_string())
    );
    let lines: Vec<&str> = script.text.trim_start_matches('\u{FEFF}').lines().collect();
    assert_eq!(lines.last(), Some(&command.as_str()));
    assert!(lines.contains(&format!("# {command} --dry-run").as_str()));
    assert!(lines[0].starts_with("# Update the other panel: "));
    assert!(lines.contains(&"# It compares again when it runs."));
    assert!(lines.contains(&"# Each command asks before it changes anything."));
    assert!(!script.text.contains("--yes"));

    let shell = write(&ScriptSource::Sync(&update), form, "sync.txt");
    assert_eq!(shell.steps, 3);
    assert!(!shell.text.contains("Deletes for good."));

    // Update this panel reads as diro sync with the places the other way.
    let here = sync_plan(&fake, SyncMode::UpdateHere);
    let script = write(&ScriptSource::Sync(&here), ScriptForm::Diro, "sync.txt");
    assert!(script.text.contains(&format!(
        "diro sync --mode update {} {}",
        quote(&p("/right").to_string()),
        quote(&p("/left").to_string())
    )));

    let mirror = sync_plan(&fake, SyncMode::MirrorThere);
    let refusal = refuse(&ScriptSource::Sync(&mirror), form);
    cells(
        &refusal.line,
        "Diro form only: removals go to the trash",
        40,
    );
    let script = write(&ScriptSource::Sync(&mirror), ScriptForm::Diro, "sync.txt");
    assert!(script.text.contains("diro sync --mode mirror "));

    let bare = fake_tree(true);
    let mirror = sync_plan(&bare, SyncMode::MirrorThere);
    let shell = write(&ScriptSource::Sync(&mirror), form, "sync.txt");
    let first_comment = shell
        .text
        .trim_start_matches('\u{FEFF}')
        .lines()
        .find(|line| line.starts_with("# "))
        .unwrap();
    assert_eq!(first_comment, "# Deletes for good.");
    let refusal = refuse(&ScriptSource::Sync(&mirror), ScriptForm::Diro);
    cells(&refusal.line, "No diro form: no trash there", 28);
}

/// A synchronize that would replace a file is the `diro` form's only: a
/// script never writes over a file, and the old one goes to the trash.
#[test]
fn a_synchronize_that_replaces_is_diro_only() {
    let (form, _) = native_form();
    let fake = fake_tree(false);
    fake.add_file(&p("/left/both.txt"), b"longer");
    fake.add_file(&p("/right/both.txt"), b"s");
    fake.set_modified(&p("/left/both.txt"), Timestamp::from_unix(1_700_000_100, 0));
    fake.set_modified(
        &p("/right/both.txt"),
        Timestamp::from_unix(1_700_000_000, 0),
    );
    let update = sync_plan(&fake, SyncMode::UpdateThere);
    let refusal = refuse(&ScriptSource::Sync(&update), form);
    cells(&refusal.line, "Diro form only: 1 file is replaced", 34);
    assert_eq!(
        refusal.details,
        [
            "A script never writes over a file.",
            "Choose A diro command line instead."
        ]
    );
}

fn rename_plan(names: &[&str], find: &str, with: &str) -> RenamePlan {
    use crate::rename_rules::{
        FindMode, FolderFacts, Part, Recipe, RenameContext, RenameSource, Rule, plan_rename,
    };
    let folder = posix("/photos");
    let sources: Vec<RenameSource> = names
        .iter()
        .map(|name| {
            RenameSource::new(
                folder.join(name).unwrap(),
                diroxide_core::Entry::new(*name, diroxide_core::EntryKind::File),
            )
        })
        .collect();
    let facts = FolderFacts {
        names: names.iter().map(|n| (*n).to_owned()).collect(),
        case_sensitive: true,
        rules: diroxide_vfs::NameRules {
            windows: false,
            max_length: Some(255),
            length_in_utf16: false,
        },
    };
    let context = RenameContext::new().with_folder(folder, facts);
    let recipe = Recipe::of(vec![Rule::Replace {
        find: find.to_owned(),
        with: with.to_owned(),
        mode: FindMode::Text,
        all: false,
        ignore_case: false,
        part: Part::Stem,
    }]);
    plan_rename(&sources, &recipe, &context).unwrap()
}

/// A rename: one `diro rename` a name, literal and whole; or a shell
/// script of renames, each stopping on a taken name.
#[test]
fn a_rename_is_one_literal_diro_rename_a_name() {
    let plan = rename_plan(&["IMG_1.jpg", "it's IMG.jpg", "keep.txt"], "IMG", "trip");
    let script = write(&ScriptSource::Rename(&plan), ScriptForm::Diro, "names.txt");
    let lines: Vec<&str> = script.text.lines().collect();
    assert_eq!(script.steps, 2);
    assert!(lines[0].starts_with("# 2 of 3 files will change. No problems."));
    let first =
        "diro rename --apply-to name '--find=IMG_1.jpg' '--replace=trip_1.jpg' '/photos/IMG_1.jpg'";
    assert!(lines.contains(&first));
    assert!(lines.contains(&format!("# {first} --dry-run").as_str()));
    assert!(script.text.contains(&quote_posix("--find=it's IMG.jpg")));

    let shell = write(&ScriptSource::Rename(&plan), ScriptForm::Posix, "names.sh");
    assert!(
        shell
            .text
            .contains("mv -- '/photos/IMG_1.jpg' '/photos/trip_1.jpg'")
    );
    assert!(
        shell
            .text
            .contains("if [ -e '/photos/trip_1.jpg' ] || [ -L '/photos/trip_1.jpg' ]; then")
    );

    let nothing = rename_plan(&["keep.txt"], "IMG", "trip");
    for form in ScriptForm::ALL {
        let refusal = refuse(&ScriptSource::Rename(&nothing), form);
        cells(&refusal.line, "No script: no name would change", 31);
    }
    let taken = rename_plan(&["IMG.txt", "trip.txt"], "IMG", "trip");
    let refusal = refuse(&ScriptSource::Rename(&taken), ScriptForm::Diro);
    cells(&refusal.line, "No script: the rename has 1 problem", 35);
}

/// The compare's options are carried: by size, and a tolerance.
#[test]
fn the_compare_options_are_carried() {
    let fake = fake_tree(false);
    let mut update = sync_plan(&fake, SyncMode::BothWays);
    update.verified = crate::sync::CompareBy::Size.line(crate::sync::TOLERANCE);
    let script = write(&ScriptSource::Sync(&update), ScriptForm::Diro, "sync.txt");
    assert!(script.text.contains("diro sync --mode both --by size "));
    update.verified = crate::sync::CompareBy::SizeAndTime.line(std::time::Duration::from_secs(5));
    let script = write(&ScriptSource::Sync(&update), ScriptForm::Diro, "sync.txt");
    assert!(script.text.contains("diro sync --mode both --tolerance 5 "));
}
