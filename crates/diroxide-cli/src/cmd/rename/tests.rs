//! `diro rename`'s tests, on made folders under the target folder's
//! temporary folder only; nothing asks a terminal.

use std::fs;
use std::path::Path;

use diroxide_core::format::{BRAILLE_CELLS, within_cells};
use diroxide_core::{FixedClock, JobOrigin, UtcOffset};

use super::*;
use crate::cmd::archive::tests::{args, now, session_in};
use crate::cmd::archive::{Asker, NoAsker, Script};

/// A folder of photos and one note: `IMG_0001.jpg` to `IMG_0003.jpg`,
/// `trip-0003.jpg` already there, `notes.txt`.
fn photos() -> (tempfile::TempDir, Place) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("photos");
    fs::create_dir(&folder).unwrap();
    for name in [
        "IMG_0001.jpg",
        "IMG_0002.jpg",
        "IMG_0003.jpg",
        "trip-0003.jpg",
        "notes.txt",
    ] {
        fs::write(folder.join(name), name.as_bytes()).unwrap();
    }
    let here = Place::parse(dir.path().to_str().unwrap()).unwrap();
    (dir, here)
}

fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

/// The test's own config and state folders, inside its folder.
fn paths_in(here: &Place) -> Paths {
    let dir = Path::new(&here.to_string()).to_path_buf();
    Paths::new(dir.join("config"), dir.join("state"))
}

/// The journal files in the test's state folder.
fn journals(here: &Place) -> usize {
    fs::read_dir(paths_in(here).state_dir.join("journal"))
        .map(|items| items.count())
        .unwrap_or(0)
}

/// Runs `diro rename` there: the code, standard output and standard
/// error.
fn run_both(
    here: &Place,
    asker: &dyn Asker,
    list: &[&str],
    input: &[u8],
) -> (i32, Vec<u8>, String) {
    let clock = FixedClock::new(now(), UtcOffset::UTC);
    let session = session_in(&clock, here, asker);
    let parsed = parse(&args(list)).unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let paths = paths_in(here);
    let code = run_with(
        &parsed,
        &mut &input[..],
        &mut out,
        &mut err,
        &session,
        Some(&paths),
    );
    let err = String::from_utf8(err).unwrap();
    match code {
        Ok(code) => (code, out, err),
        Err(error) => (-1, out, format!("{err}{error}")),
    }
}

fn run_in(here: &Place, asker: &dyn Asker, list: &[&str], input: &[u8]) -> (i32, String) {
    let (code, out, err) = run_both(here, asker, list, input);
    assert!(err.is_empty(), "{err}");
    (code, String::from_utf8(out).unwrap())
}

#[test]
fn arguments_are_read_and_wrong_use_is_refused() {
    let parsed = parse(&args(&[
        "--in",
        "photos",
        "--filter",
        "*.jpg",
        "--find",
        "IMG_",
        "--replace",
        "trip-",
        "-n",
    ]))
    .unwrap();
    assert_eq!(parsed.names, Names::InFolder("photos".into()));
    assert_eq!(parsed.filter.as_deref(), Some("*.jpg"));
    assert!(parsed.dry_run);
    // An empty replacement removes the text.
    let parsed = parse(&args(&["a.txt", "--find", "x", "--replace="])).unwrap();
    assert_eq!(parsed.replace.as_deref(), Some(""));
    let parsed = parse(&args(&[
        "--stdin",
        "-0",
        "--template",
        "{counter}",
        "--start",
        "5",
        "--width",
        "3",
    ]))
    .unwrap();
    assert_eq!(parsed.names, Names::Stdin);
    assert_eq!(
        parsed.counter,
        Some(Counter {
            start: 5,
            step: 1,
            width: 3,
            per_folder: false
        })
    );
    assert_eq!(parse(&args(&[])), Err(CliError::Missing("rename".into())));
    assert_eq!(
        parse(&args(&["a.txt", "--find", "x"])),
        Err(CliError::Missing("--replace".into()))
    );
    assert_eq!(
        parse(&args(&["a.txt", "--bogus"])),
        Err(CliError::UnknownOption("--bogus".into()))
    );
    let refused = [
        &["a.txt"][..],
        &["a.txt", "--in", "f", "--case", "lower"],
        &["a.txt", "--filter", "*.txt", "--case", "lower"],
        &["a.txt", "--null", "--case", "lower"],
        &["a.txt", "--find", "a", "--regex", "b", "--replace", "c"],
        &["a.txt", "--start", "2", "--case", "lower"],
        &["a.txt", "--case", "shouty"],
        &["a.txt", "--preset", "x", "--case", "lower"],
        &["--from-pairs", "--case", "lower"],
        &["--in", "f", "--filter", "size over", "--case", "lower"],
        &["a.txt", "--template", "{counter}", "--width", "99"],
    ];
    for list in refused {
        assert!(
            matches!(parse(&args(list)), Err(CliError::Failed(_))),
            "{list:?}"
        );
    }
    // Wrong use exits 2.
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = crate::main_with(
        vec!["rename".into(), "a.txt".into()],
        &mut std::io::empty(),
        &mut out,
        &mut err,
    );
    assert_eq!(code, 2);
}

#[test]
fn a_dry_run_in_a_folder_prints_the_preview_problems_first() {
    let (dir, here) = photos();
    let (code, text) = run_in(
        &here,
        &NoAsker,
        &[
            "--in",
            "photos",
            "--filter",
            "*.jpg",
            "--find",
            "IMG_",
            "--replace",
            "trip-",
            "--dry-run",
        ],
        b"",
    );
    let folder = dir.path().join("photos");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(code, 1, "{text}");
    assert_eq!(lines[0], format!("Rename preview in {}.", folder.display()));
    assert_eq!(lines[1], "1 problem. 2 of 4 files will change.");
    assert_eq!(
        lines[2],
        "Problem, name taken: IMG_0003.jpg becomes trip-0003.jpg"
    );
    assert_eq!(lines[3], "IMG_0001.jpg becomes trip-0001.jpg");
    assert_eq!(lines[4], "IMG_0002.jpg becomes trip-0002.jpg");
    assert_eq!(lines[5], "Same name: trip-0003.jpg");
    assert_eq!(lines.last(), Some(&NOTHING_RENAMED));
    assert_eq!(lines.len(), 7);
    // Nothing moved.
    assert!(folder.join("IMG_0001.jpg").exists());
}

#[test]
fn a_clean_dry_run_exits_zero_and_yes_renames_the_batch() {
    let (dir, here) = photos();
    let folder = dir.path().join("photos");
    let rule = [
        "--in",
        "photos",
        "--filter",
        "IMG_000[12]*",
        "--find",
        "IMG_",
        "--replace",
        "trip-",
    ];
    let mut dry: Vec<&str> = rule.to_vec();
    dry.push("--dry-run");
    let (code, text) = run_in(&here, &NoAsker, &dry, b"");
    assert_eq!(code, 0, "{text}");
    assert!(
        text.contains("2 of 2 files will change. No problems.\n"),
        "{text}"
    );
    // Nobody to ask: the question, then why nothing happened.
    let (code, text) = run_in(&here, &NoAsker, &rule, b"");
    assert_eq!(code, 1, "{text}");
    // The folder's own name (lane AS).
    let question = "Rename 2 files in photos? y or n";
    assert!(text.contains(&format!("{question}\n")), "{text}");
    assert!(text.ends_with(&format!(
        "Answered no: there is no terminal to ask.\n{ADD_YES}\n"
    )));
    assert!(folder.join("IMG_0001.jpg").exists());
    // A person who says No: the question asked, nothing renamed.
    let no = Script::answering(&[false], &[]);
    let (code, text) = run_in(&here, &no, &rule, b"");
    assert_eq!(code, 1);
    assert_eq!(no.asked(), std::slice::from_ref(&question));
    assert!(text.ends_with("Nothing was renamed.\n"));
    // y renames them.
    let yes = Script::answering(&[true], &[]);
    let (code, text) = run_in(&here, &yes, &rule, b"");
    assert_eq!(code, 0, "{text}");
    assert!(text.ends_with("Renamed 2 files.\n"), "{text}");
    assert_eq!(
        names_in(&folder),
        [
            "IMG_0003.jpg",
            "notes.txt",
            "trip-0001.jpg",
            "trip-0002.jpg",
            "trip-0003.jpg"
        ]
    );
}

#[test]
fn problems_refuse_the_run_whole() {
    let (dir, here) = photos();
    let (code, text) = run_in(
        &here,
        &NoAsker,
        &[
            "--in",
            "photos",
            "--find",
            "IMG_",
            "--replace",
            "trip-",
            "--yes",
        ],
        b"",
    );
    assert_eq!(code, 1, "{text}");
    assert!(
        text.ends_with(
            "Cannot rename: 1 problem. First: name taken, IMG_0003.jpg becomes trip-0003.jpg.\nNothing was renamed.\n"
        ),
        "{text}"
    );
    assert!(dir.path().join("photos").join("IMG_0001.jpg").exists());
}

#[test]
fn paths_on_standard_input_and_a_template_with_a_counter() {
    let (dir, here) = photos();
    let folder = dir.path().join("photos");
    let input = format!(
        "{}\nphotos/IMG_0002.jpg\r\nphotos/gone.jpg\n",
        folder.join("IMG_0001.jpg").display()
    );
    let (code, text) = run_in(
        &here,
        &NoAsker,
        &[
            "--stdin",
            "--template",
            "trip-{counter}",
            "--start",
            "7",
            "--width",
            "2",
            "-n",
        ],
        input.as_bytes(),
    );
    // The path that is not there is said first, and keeps the exit at 1.
    assert_eq!(code, 1, "{text}");
    let lines: Vec<&str> = text.lines().collect();
    assert!(
        lines[0].starts_with("Could not rename photos/gone.jpg: "),
        "{text}"
    );
    assert!(lines[0].ends_with("Check the path."), "{text}");
    assert!(
        text.contains("IMG_0001.jpg becomes trip-07.jpg\n"),
        "{text}"
    );
    assert!(
        text.contains("IMG_0002.jpg becomes trip-08.jpg\n"),
        "{text}"
    );
    // Without the missing one, and --yes, the batch runs.
    let input = "photos/IMG_0001.jpg\0photos/IMG_0002.jpg\0";
    let (code, text) = run_in(
        &here,
        &NoAsker,
        &[
            "--stdin",
            "--null",
            "--case",
            "upper",
            "--apply-to",
            "ext",
            "-y",
        ],
        input.as_bytes(),
    );
    assert_eq!(code, 0, "{text}");
    assert!(
        folder.join("IMG_0001.JPG").exists()
            || names_in(&folder).contains(&"IMG_0001.JPG".to_owned())
    );
}

#[test]
fn pairs_swap_two_names_in_one_job() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("a.txt"), "was a").unwrap();
    fs::write(dir.path().join("b.txt"), "was b").unwrap();
    let here = Place::parse(dir.path().to_str().unwrap()).unwrap();
    let pairs = b"a.txt\tb.txt\nb.txt\ta.txt\n";
    let (code, text) = run_in(&here, &NoAsker, &["--from-pairs", "--dry-run"], pairs);
    assert_eq!(code, 0, "{text}");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[1], "2 of 2 files will change. No problems.");
    assert_eq!(lines[2], "Swap with b.txt: a.txt becomes b.txt");
    assert_eq!(lines[3], "Swap with a.txt: b.txt becomes a.txt");
    let (code, text) = run_in(&here, &NoAsker, &["--from-pairs", "--yes"], pairs);
    assert_eq!(code, 0, "{text}");
    assert!(text.ends_with("Renamed 2 files.\n"), "{text}");
    assert_eq!(
        fs::read_to_string(dir.path().join("a.txt")).unwrap(),
        "was b"
    );
    // A line with no tab is wrong use.
    let (code, text) = run_in(&here, &NoAsker, &["--from-pairs", "-n"], b"a.txt b.txt\n");
    assert_eq!(code, 2);
    assert_eq!(
        text,
        "Line 1 has no tab between the names.\nNothing was renamed.\n"
    );
}

#[test]
fn a_pattern_that_cannot_be_read_exits_two_in_words() {
    let (_dir, here) = photos();
    let (code, text) = run_in(
        &here,
        &NoAsker,
        &["--in", "photos", "--regex", "(", "--replace", "x", "-n"],
        b"",
    );
    assert_eq!(code, 2, "{text}");
    assert!(text.ends_with("\nNothing was renamed.\n"), "{text}");
    assert!(!text.contains("panicked"));
}

#[test]
fn a_recipe_file_renames_in_its_shape() {
    let (dir, here) = photos();
    let recipe = Recipe::of(vec![Rule::case(CaseForm::Upper)]);
    fs::write(dir.path().join("upper.toml"), recipe.to_toml().unwrap()).unwrap();
    let (code, text) = run_in(
        &here,
        &NoAsker,
        &["photos/notes.txt", "--recipe", "upper.toml", "-n"],
        b"",
    );
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("notes.txt becomes NOTES.txt\n"), "{text}");
}

const TRIP: [&str; 8] = [
    "--in",
    "photos",
    "--filter",
    "IMG_000[12]*",
    "--find",
    "IMG_",
    "--replace",
    "trip-",
];

#[test]
fn a_run_is_journaled_and_undo_takes_back_the_newest_rename_after_a_question() {
    let (dir, here) = photos();
    let folder = dir.path().join("photos");
    // Nothing to undo yet.
    let (code, text) = run_in(&here, &NoAsker, &["--undo"], b"");
    assert_eq!(code, 1);
    assert_eq!(text, format!("{NO_RENAME_TO_UNDO}\n"));
    let mut yes: Vec<&str> = TRIP.to_vec();
    yes.push("--yes");
    let (code, text) = run_in(&here, &NoAsker, &yes, b"");
    assert_eq!(code, 0, "{text}");
    assert_eq!(journals(&here), 1);
    let records = Journal::new(paths_in(&here).state_dir).records();
    assert_eq!(records[0].origin, JobOrigin::CommandLine);
    // The listing, present name first; nobody to ask: nothing undone.
    let (code, text) = run_in(&here, &NoAsker, &["--undo"], b"");
    assert_eq!(code, 1, "{text}");
    assert_eq!(
        text,
        "Undo rename of 2 files\nMade by diro rename\ntrip-0001.jpg back to IMG_0001.jpg\ntrip-0002.jpg back to IMG_0002.jpg\nUndo rename of 2 files? y or n\nAnswered no: there is no terminal to ask.\nNothing was undone.\n"
    );
    assert!(folder.join("trip-0001.jpg").exists());
    // A dry run lists and changes nothing; a No changes nothing.
    let (code, text) = run_in(&here, &NoAsker, &["--undo", "-n"], b"");
    assert_eq!(code, 0);
    assert!(text.ends_with("Nothing was undone.\n"), "{text}");
    let no = Script::answering(&[false], &[]);
    let (code, _) = run_in(&here, &no, &["--undo"], b"");
    assert_eq!(code, 1);
    assert_eq!(no.asked(), ["Undo rename of 2 files? y or n"]);
    assert_eq!(journals(&here), 1);
    // Yes: the names come back, on a journaled job of its own.
    let yes = Script::answering(&[true], &[]);
    let (code, text) = run_in(&here, &yes, &["--undo"], b"");
    assert_eq!(code, 0, "{text}");
    assert!(text.ends_with("Undone: 2 names back.\n"), "{text}");
    assert!(folder.join("IMG_0001.jpg").exists());
    assert!(folder.join("IMG_0002.jpg").exists());
    assert_eq!(journals(&here), 2);
    // A second undo pairs with the first and never repeats it.
    let (code, text) = run_in(&here, &NoAsker, &["--undo", "--yes"], b"");
    assert_eq!(code, 1);
    assert_eq!(text, format!("{NO_RENAME_TO_UNDO}\n"));
}

#[test]
fn undo_never_undoes_a_job_that_is_not_a_rename_and_stands_alone() {
    let (dir, here) = photos();
    fs::create_dir(dir.path().join("copy")).unwrap();
    // A synchronize, journaled in the same state folder, is the newest.
    let clock = FixedClock::new(now(), UtcOffset::UTC);
    let session = session_in(&clock, &here, &NoAsker);
    let paths = paths_in(&here);
    let sync = crate::cmd::sync::parse(&args(&["photos", "copy", "--yes"])).unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = crate::cmd::sync::run_with(
        &sync,
        &mut out,
        &mut err,
        &session,
        Some(&paths),
        &JobControl::new(),
    )
    .unwrap();
    assert_eq!(code, 0, "{}", String::from_utf8_lossy(&out));
    let (code, text) = run_in(&here, &NoAsker, &["--undo", "--yes"], b"");
    assert_eq!(code, 1);
    assert_eq!(
        text,
        format!("{NOT_A_RENAME}\n{UNDO_IN_THE_APP}\n{NOTHING_UNDONE}\n")
    );
    assert!(dir.path().join("copy").join("notes.txt").exists());
    for list in [
        &["--undo", "a.txt"][..],
        &["--undo", "--case", "lower"],
        &["--undo", "--script", "diro"],
        &["--undo", "--in", "photos"],
        &["--undo", "--skip-problems"],
    ] {
        assert!(
            matches!(parse(&args(list)), Err(CliError::Failed(_))),
            "{list:?}"
        );
    }
}

#[test]
fn skip_problems_renames_the_rest_lists_the_skipped_and_exits_three() {
    let (dir, here) = photos();
    let folder = dir.path().join("photos");
    let rule = [
        "--in",
        "photos",
        "--filter",
        "*.jpg",
        "--find",
        "IMG_",
        "--replace",
        "trip-",
    ];
    let mut dry: Vec<&str> = rule.to_vec();
    dry.extend(["--skip-problems", "-n"]);
    let (code, text) = run_in(&here, &NoAsker, &dry, b"");
    assert_eq!(code, 0, "{text}");
    assert!(text.contains("\nSkipped, with problems: 1\n"), "{text}");
    assert!(
        text.contains("Problem, name taken: IMG_0003.jpg becomes trip-0003.jpg\n"),
        "{text}"
    );
    // Never runs by itself: nobody to ask, nothing renamed.
    let mut run: Vec<&str> = rule.to_vec();
    run.push("--skip-problems");
    let (code, _) = run_in(&here, &NoAsker, &run, b"");
    assert_eq!(code, 1);
    assert!(folder.join("IMG_0001.jpg").exists());
    run.push("--yes");
    let (code, text) = run_in(&here, &NoAsker, &run, b"");
    assert_eq!(code, 3, "{text}");
    assert!(text.contains("Renamed 2 files.\n"), "{text}");
    assert!(folder.join("trip-0001.jpg").exists());
    assert!(folder.join("IMG_0003.jpg").exists());
}

/// A session whose local places are the engine's fake, in memory.
fn fake_run(
    fake: &diroxide_ops::FakeProvider,
    here: &Place,
    asker: &dyn Asker,
    list: &[&str],
) -> (i32, String, String) {
    let clock = FixedClock::new(now(), UtcOffset::UTC);
    let mut session = session_in(&clock, here, asker);
    let mut registry = diroxide_vfs::Registry::new();
    registry.set_local(std::sync::Arc::new(fake.clone()));
    session.registry = std::sync::Arc::new(registry);
    let parsed = parse(&args(list)).unwrap();
    let mut out = Vec::new();
    let mut err = Vec::new();
    let code = run_with(&parsed, &mut &b""[..], &mut out, &mut err, &session, None).unwrap();
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn rows_marked_care_are_renamed_only_with_accept_care() {
    // In memory only: a name that starts with a space is never made on
    // disk.
    let dir = tempfile::tempdir().unwrap();
    let here = Place::parse(dir.path().to_str().unwrap()).unwrap();
    let fake = diroxide_ops::FakeProvider::new();
    let note = here.join("notes").unwrap().join("a.txt").unwrap();
    fake.add_file(&note, b"a");
    let rule = ["notes/a.txt", "--template", " {stem}"];
    let mut yes: Vec<&str> = rule.to_vec();
    yes.push("--yes");
    let (code, text, _) = fake_run(&fake, &here, &NoAsker, &yes);
    assert_eq!(code, 1, "{text}");
    assert!(
        text.ends_with(&format!("{}\n{NOTHING_RENAMED}\n", care_refusal(1))),
        "{text}"
    );
    assert!(fake.exists(&note));
    yes.push("--accept-care");
    let (code, text, _) = fake_run(&fake, &here, &NoAsker, &yes);
    assert_eq!(code, 0, "{text}");
    assert!(fake.exists(&here.join("notes").unwrap().join(" a.txt").unwrap()));
    assert!(!fake.exists(&note));
}

#[test]
fn sort_orders_the_counter_and_format_writes_the_rows_for_a_program() {
    let (_dir, here) = photos();
    let given = [
        "photos/IMG_0002.jpg",
        "photos/IMG_0001.jpg",
        "--template",
        "n{counter}",
        "-n",
    ];
    let (_, text) = run_in(&here, &NoAsker, &given, b"");
    assert!(text.contains("IMG_0002.jpg becomes n1.jpg\n"), "{text}");
    let mut sorted: Vec<&str> = given.to_vec();
    sorted.extend(["--sort", "name"]);
    let (_, text) = run_in(&here, &NoAsker, &sorted, b"");
    assert!(text.contains("IMG_0001.jpg becomes n1.jpg\n"), "{text}");
    // tsv: the rows alone on standard output, problems first.
    let mut tsv: Vec<&str> = [
        "--in",
        "photos",
        "--filter",
        "*.jpg",
        "--find",
        "IMG_",
        "--replace",
        "trip-",
        "-n",
    ]
    .to_vec();
    tsv.extend(["--format", "tsv"]);
    let (code, out, err) = run_both(&here, &NoAsker, &tsv, b"");
    assert_eq!(code, 1);
    let out = String::from_utf8(out).unwrap();
    let rows: Vec<&str> = out.lines().collect();
    assert_eq!(
        rows[0],
        "problem-name-taken\tIMG_0003.jpg\ttrip-0003.jpg\tname taken"
    );
    assert_eq!(rows[1], "renames\tIMG_0001.jpg\ttrip-0001.jpg\t");
    assert_eq!(rows[3], "same-name\ttrip-0003.jpg\ttrip-0003.jpg\t");
    assert_eq!(rows.len(), 4);
    assert_eq!(err, format!("{NOTHING_RENAMED}\n"));
    let json = &["--format", "json"];
    let mut asked: Vec<&str> = tsv[..tsv.len() - 2].to_vec();
    asked.extend(json);
    let (_, out, _) = run_both(&here, &NoAsker, &asked, b"");
    let first: serde_json::Value =
        serde_json::from_str(String::from_utf8(out).unwrap().lines().next().unwrap()).unwrap();
    assert_eq!(first["status"], "problem-name-taken");
    assert_eq!(first["old"], "IMG_0003.jpg");
    assert!(first["folder"].as_str().unwrap().ends_with("photos"));
    for list in [
        &["a.txt", "--case", "lower", "--sort", "sideways"][..],
        &["a.txt", "--case", "lower", "--format", "xml"],
        &["--from-pairs", "--sort", "name"],
        &[
            "a.txt", "--case", "lower", "--script", "diro", "--format", "tsv",
        ],
    ] {
        assert!(
            matches!(parse(&args(list)), Err(CliError::Failed(_))),
            "{list:?}"
        );
    }
}

#[test]
fn script_writes_the_bytes_renames_nothing_and_refuses_what_the_command_would() {
    let (dir, here) = photos();
    let mut list: Vec<&str> = TRIP.to_vec();
    list.extend(["--script", "diro"]);
    let (code, out, err) = run_both(&here, &NoAsker, &list, b"");
    assert_eq!(code, 0, "{err}");
    assert!(err.is_empty(), "{err}");
    let text = String::from_utf8(out).unwrap();
    assert!(text.contains("diro rename"), "{text}");
    assert!(dir.path().join("photos").join("IMG_0001.jpg").exists());
    assert_eq!(journals(&here), 0);
    // A plan with a problem: the command's own refusal, before any script.
    let (code, out, err) = run_both(
        &here,
        &NoAsker,
        &[
            "--in",
            "photos",
            "--find",
            "IMG_",
            "--replace",
            "trip-",
            "--script",
            "sh",
        ],
        b"",
    );
    assert_eq!(code, 1);
    assert!(out.is_empty());
    assert!(err.starts_with("Cannot rename: 1 problem."), "{err}");
    assert!(err.ends_with("Nothing was renamed.\n"), "{err}");
    for list in [
        &["a.txt", "--case", "lower", "--script", "diro", "--yes"][..],
        &["a.txt", "--case", "lower", "--script", "diro", "-n"],
        &["a.txt", "--case", "lower", "--script", "bash"],
    ] {
        assert!(
            matches!(parse(&args(list)), Err(CliError::Failed(_))),
            "{list:?}"
        );
    }
}

#[test]
fn every_new_line_says_its_meaning_in_40_cells() {
    let cells = |line: &str, meaning: &str, n: usize| {
        assert!(within_cells(line, meaning), "{line}");
        assert_eq!(line.chars().count(), n, "{line}");
    };
    cells(NOTHING_UNDONE, "Nothing was undone.", 19);
    cells(NO_RENAME_TO_UNDO, "Nothing to undo: no rename found.", 33);
    cells(NOT_A_RENAME, "Not undone: newest job is not a rename", 38);
    cells(UNDO_IN_THE_APP, "Undo it in the app.", 19);
    cells(&undo_heading(2), "Undo rename of 2 files", 22);
    cells(
        &format!("{}? y or n", undo_heading(2)),
        "Undo rename of 2 files?",
        30,
    );
    cells(
        &undo_origin_line(&JobOrigin::CommandLine),
        "Made by diro rename",
        19,
    );
    cells(
        &undo_origin_line(&JobOrigin::Task("tidy-names".into())),
        "Made by task Tidy names",
        23,
    );
    cells(&undone_line(2, 2), "Undone: 2 names back.", 21);
    cells(&undone_line(1, 2), "Undone: 1 of 2 names back.", 26);
    cells(&skipped_heading(1), "Skipped, with problems: 1", 25);
    cells(&care_refusal(1), "Not renamed: 1 needs care.", 45);
}

#[test]
fn every_fixed_sentence_says_its_meaning_in_40_cells() {
    for sentence in [NOTHING_RENAMED, ADD_YES, &renamed_line(50)] {
        assert!(sentence.chars().count() <= BRAILLE_CELLS, "{sentence}");
    }
    // 20 and 17 cells, as the owner's check quotes them.
    assert_eq!(NOTHING_RENAMED.chars().count(), 20);
    assert_eq!(renamed_line(50), "Renamed 50 files.");
    assert!(within_cells(
        help_text().lines().next().unwrap(),
        "diro rename: rename many names by a rule"
    ));
    for line in help_text()
        .lines()
        .filter(|l| l.starts_with("diro rename "))
    {
        assert!(within_cells(line, "diro rename "), "{line}");
    }
}
