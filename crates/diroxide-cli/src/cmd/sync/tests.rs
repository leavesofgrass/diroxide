//! `diro sync`'s tests, on made folders under the target folder's
//! temporary folder only. No test runs a plan that sends anything to the
//! trash: a mirror and a replace are tried as dry runs only, so the
//! computer's own trash is never touched.

use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};

use diroxide_core::format::BRAILLE_CELLS;
use diroxide_core::{FixedClock, JobKind, Place, UtcOffset};

use super::*;
use crate::cmd::archive::tests::{args, now, session_in};
use crate::cmd::archive::{Asker, NoAsker, Script, Session};

fn write_at(path: &Path, bytes: &[u8], at: SystemTime) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
    let file = fs::File::options().write(true).open(path).unwrap();
    file.set_modified(at).unwrap();
}

/// `here` and `there`: `same.txt` on both, `new.txt` only here,
/// `old.txt` only there, `notes.txt` newer here.
fn fixture() -> (tempfile::TempDir, Place) {
    made(true)
}

/// The fixture, `notes.txt` on both sides or on neither.
fn made(notes: bool) -> (tempfile::TempDir, Place) {
    let dir = tempfile::tempdir().unwrap();
    let then = SystemTime::now() - Duration::from_secs(86_400);
    let later = then + Duration::from_secs(3_600);
    let here = dir.path().join("here");
    let there = dir.path().join("there");
    write_at(&here.join("same.txt"), b"same", then);
    write_at(&there.join("same.txt"), b"same", then);
    write_at(&here.join("new.txt"), b"new here", then);
    write_at(&there.join("old.txt"), b"old there", then);
    if notes {
        write_at(&here.join("notes.txt"), b"notes, newer", later);
        write_at(&there.join("notes.txt"), b"notes", then);
    }
    let place = Place::parse(dir.path().to_str().unwrap()).unwrap();
    (dir, place)
}

/// The test's own config and state folders, beside the places.
fn paths_in(here: &Place) -> Paths {
    let dir = Path::new(&here.to_string()).to_path_buf();
    Paths::new(dir.join("config"), dir.join("state"))
}

/// The journal files in the test's state folder.
fn journals(here: &Place) -> Vec<std::path::PathBuf> {
    fs::read_dir(paths_in(here).state_dir.join("journal"))
        .map(|items| items.map(|item| item.unwrap().path()).collect())
        .unwrap_or_default()
}

/// Runs `diro sync` there: standard output, then standard error after.
fn run_both(here: &Place, session: &Session<'_>, list: &[&str]) -> (i32, Vec<u8>, String) {
    let parsed = parse(&args(list)).unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let paths = paths_in(here);
    let code = run_with(
        &parsed,
        &mut out,
        &mut err,
        session,
        Some(&paths),
        &JobControl::new(),
    );
    let err = String::from_utf8(err).unwrap();
    match code {
        Ok(code) => (code, out, err),
        Err(error) => (-1, out, format!("{err}{error}")),
    }
}

fn run_in(here: &Place, asker: &dyn Asker, list: &[&str]) -> (i32, String) {
    let clock = FixedClock::new(now(), UtcOffset::UTC);
    let session = session_in(&clock, here, asker);
    let (code, out, err) = run_both(here, &session, list);
    assert!(err.is_empty(), "{err}");
    (code, String::from_utf8(out).unwrap())
}

#[test]
fn arguments_are_read_and_wrong_use_is_refused() {
    let parsed = parse(&args(&[
        "a",
        "b",
        "--mode",
        "mirror",
        "--by=content",
        "--tolerance",
        "1.5",
        "-n",
    ]))
    .unwrap();
    assert_eq!(parsed.mode, SyncMode::MirrorThere);
    assert_eq!(parsed.by, CompareBy::Content);
    assert_eq!(parsed.tolerance, Duration::from_millis(1_500));
    assert!(parsed.dry_run);
    assert_eq!(parse(&args(&["a"])), Err(CliError::Missing("sync".into())));
    assert_eq!(
        parse(&args(&["a", "b", "c"])),
        Err(CliError::TooMany("sync".into()))
    );
    for list in [
        &["a", "b", "--mode", "sideways"][..],
        &["a", "b", "--by", "smell"],
        &["a", "b", "--tolerance", "-1"],
    ] {
        assert!(
            matches!(parse(&args(list)), Err(CliError::Failed(_))),
            "{list:?}"
        );
    }
}

#[test]
fn a_dry_run_says_here_and_there_then_the_plan() {
    let (dir, place) = fixture();
    let (code, text) = run_in(&place, &NoAsker, &["here", "there", "--dry-run"]);
    assert_eq!(code, 0, "{text}");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[0],
        format!("Here: {}", dir.path().join("here").display())
    );
    assert_eq!(
        lines[1],
        format!("There: {}", dir.path().join("there").display())
    );
    assert!(lines[2].starts_with("Update the other panel: "), "{text}");
    assert!(text.contains("Copy there: new.txt, only here\n"), "{text}");
    assert!(text.contains("Skip: old.txt, only there, kept\n"), "{text}");
    // Question 135's short words, as the window says them (lane AS).
    assert!(text.contains("Replace there: notes.txt"), "{text}");
    assert!(text.ends_with("Nothing was synchronized.\n"));
    assert!(!dir.path().join("there").join("new.txt").exists());
    // A mirror lists its removal and still changes nothing.
    let (code, text) = run_in(
        &place,
        &NoAsker,
        &["here", "there", "--mode", "mirror", "-n"],
    );
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("old.txt"), "{text}");
    assert!(dir.path().join("there").join("old.txt").exists());
}

#[test]
fn nobody_to_ask_runs_nothing_and_yes_copies() {
    // Only the copy of a file that is not there: nothing is replaced.
    let (dir, place) = made(false);
    let (code, text) = run_in(&place, &NoAsker, &["here", "there"]);
    assert_eq!(code, 1, "{text}");
    assert!(text.contains("Synchronize 1 item? y or n\n"), "{text}");
    assert!(text.ends_with(&format!(
        "Answered no: there is no terminal to ask.\n{ADD_YES}\n"
    )));
    let no = Script::answering(&[false], &[]);
    let (code, _) = run_in(&place, &no, &["here", "there"]);
    assert_eq!(code, 1);
    assert_eq!(no.asked(), ["Synchronize 1 item? y or n"]);
    assert!(!dir.path().join("there").join("new.txt").exists());
    let (code, text) = run_in(&place, &NoAsker, &["here", "there", "--yes"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("Synchronize finished: 1 done\n"), "{text}");
    assert_eq!(
        fs::read_to_string(dir.path().join("there").join("new.txt")).unwrap(),
        "new here"
    );
    // The same again: nothing to do.
    let (code, text) = run_in(&place, &NoAsker, &["here", "there", "--yes"]);
    assert_eq!(code, 0, "{text}");
    assert!(text.ends_with("Nothing was synchronized.\n"), "{text}");
}

#[test]
fn a_run_is_journaled_from_the_command_line_and_a_dry_run_claims_nothing() {
    let (_dir, place) = made(false);
    let (code, _) = run_in(&place, &NoAsker, &["here", "there", "--dry-run"]);
    assert_eq!(code, 0);
    let (code, _) = run_in(&place, &NoAsker, &["here", "there"]);
    assert_eq!(code, 1);
    // Neither a dry run nor a No claims a journal id.
    assert!(journals(&place).is_empty());
    let (code, text) = run_in(&place, &NoAsker, &["here", "there", "--yes"]);
    assert_eq!(code, 0, "{text}");
    assert_eq!(journals(&place).len(), 1);
    let records = Journal::new(paths_in(&place).state_dir).records();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].origin, JobOrigin::CommandLine);
    assert_eq!(records[0].kind, Some(JobKind::Synchronize));
}

#[test]
fn script_writes_the_bytes_and_runs_nothing() {
    let (dir, place) = fixture();
    let clock = FixedClock::new(now(), UtcOffset::UTC);
    let session = session_in(&clock, &place, &NoAsker);
    let (code, out, err) = run_both(
        &place,
        &session,
        &["here", "there", "--mode", "mirror", "--script", "diro"],
    );
    assert_eq!(code, 0, "{err}");
    assert!(err.is_empty(), "{err}");
    let text = String::from_utf8(out.clone()).unwrap();
    assert!(text.contains("diro sync --mode mirror"), "{text}");
    // Exactly the writer's bytes: no line added.
    let plan = {
        let here = session.resolve("synchronize", "here").unwrap();
        let there = session.resolve("synchronize", "there").unwrap();
        let comparison = compare_dirs(
            &session.registry,
            &here,
            &there,
            &CompareCriteria::default(),
            &JobControl::new(),
            &|_: &CompareProgress| {},
        )
        .unwrap();
        plan_sync(&comparison, SyncMode::MirrorThere)
    };
    let header = ScriptHeader {
        file_name: default_file_name(ScriptForm::Diro),
        clock: &clock,
    };
    let script = write_script_as(&ScriptSource::Sync(&plan), ScriptForm::Diro, &header).unwrap();
    assert_eq!(out, script.bytes());
    assert!(dir.path().join("there").join("old.txt").exists());
    assert!(!dir.path().join("there").join("new.txt").exists());
    assert!(journals(&place).is_empty());
    // A shell form of a mirror is refused whole on standard error, no
    // other form tried, nothing on standard output.
    let (code, out, err) = run_both(
        &place,
        &session,
        &["here", "there", "--mode", "mirror", "--script", "sh"],
    );
    assert_eq!(code, 1);
    assert!(out.is_empty());
    assert!(
        err.starts_with("No ") || err.starts_with("Diro form only"),
        "{err}"
    );
    // Wrong use: another word, or with --yes or --dry-run.
    for list in [
        &["a", "b", "--script", "ruby"][..],
        &["a", "b", "--script", "diro", "--yes"],
        &["a", "b", "--script", "sh", "-n"],
    ] {
        assert!(
            matches!(parse(&args(list)), Err(CliError::Failed(_))),
            "{list:?}"
        );
    }
}

#[test]
fn script_refuses_what_the_command_would_refuse() {
    // A place with no trash: the mirror's removal would be for good.
    let (_dir, place) = fixture();
    let fake = diroxide_ops::FakeProvider::with_switches(diroxide_ops::FakeSwitches {
        no_trash: true,
        ..Default::default()
    });
    let at = |rel: &str| place.join(rel).unwrap();
    fake.add_file(&at("here").join("a.txt").unwrap(), b"a");
    fake.add_file(&at("there").join("gone.txt").unwrap(), b"gone");
    let clock = FixedClock::new(now(), UtcOffset::UTC);
    let mut session = session_in(&clock, &place, &NoAsker);
    let mut registry = diroxide_vfs::Registry::new();
    registry.set_local(std::sync::Arc::new(fake.clone()));
    session.registry = std::sync::Arc::new(registry);
    let (code, out, err) = run_both(
        &place,
        &session,
        &["here", "there", "--mode", "mirror", "--script", "diro"],
    );
    assert_eq!(code, 1);
    assert!(out.is_empty());
    assert_eq!(err, format!("{NO_TRASH_THERE}\n{NOTHING_SYNCHRONIZED}\n"));
    assert!(fake.exists(&at("there").join("gone.txt").unwrap()));
}

#[test]
fn one_folder_inside_the_other_is_refused_in_words() {
    let (_dir, place) = fixture();
    fs::create_dir_all(place.to_string() + "/here/inner").unwrap();
    let inner = Path::new(&place.to_string()).join("here").join("inner");
    let (code, text) = run_in(
        &place,
        &NoAsker,
        &["here", inner.to_str().unwrap(), "--dry-run"],
    );
    assert_eq!(code, 1, "{text}");
    assert!(
        text.starts_with("Cannot compare: one folder is inside the other"),
        "{text}"
    );
}

#[test]
fn every_fixed_sentence_says_its_meaning_in_40_cells() {
    for sentence in [
        NOTHING_SYNCHRONIZED,
        NO_TRASH_THERE,
        ADD_YES,
        &question(2),
        "Synchronize finished: 2 done",
    ] {
        assert!(sentence.chars().count() <= BRAILLE_CELLS, "{sentence}");
    }
    assert_eq!(question(2), "Synchronize 2 items? y or n");
    assert_eq!(question(2).chars().count(), 27);
    for line in help_text().lines().filter(|l| l.starts_with("diro sync")) {
        assert!(
            diroxide_core::format::within_cells(line, "diro sync"),
            "{line}"
        );
    }
}
