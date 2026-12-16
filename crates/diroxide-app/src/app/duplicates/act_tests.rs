//! Link duplicates and delete them for good, in the app, over the fake
//! provider serving the local places, so nothing a test does reaches the
//! owner's files (alpha 6, lane FA). Every safety rule of the lane's brief
//! is a test here: the trash first and the default, every question on No,
//! the plan run exactly as listed, the typed count, the kept copy never
//! removed, and no cache read by an act.

use std::sync::Arc;

use diroxide_core::{
    Command, CommandId, ConflictAnswer, Effect, ErrorAction, FixedClock, Timestamp, UtcOffset,
};
use diroxide_ops::{Conflict, Engine, FakeProvider, ItemError, JobControl, JobProgress, JobSink};
use diroxide_vfs::Registry;

use super::*;
use crate::app::{AppEvent, AppOptions};
use crate::dups_ui::{NOT_A_NUMBER, NOTHING_TYPED, NUMBER_TOO_LONG};
use crate::runtime::Runtime;

fn local(path: &str) -> Place {
    if cfg!(windows) {
        Place::parse(&format!("D:{}", path.replace('/', "\\"))).unwrap()
    } else {
        Place::parse(path).unwrap()
    }
}

/// Three copies of one text: one in keep, two marked by the keep rule
/// "the copies in keep"; and one other text.
fn folder() -> FakeProvider {
    let fake = FakeProvider::new();
    fake.add_folder(&local("/docs"));
    fake.add_folder(&local("/docs/keep"));
    fake.add_folder(&local("/docs/copies"));
    fake.add_file(&local("/docs/keep/a.txt"), b"alpha bytes");
    fake.add_file(&local("/docs/copies/a.txt"), b"alpha bytes");
    fake.add_file(&local("/docs/copies/b.txt"), b"alpha bytes");
    fake.add_file(&local("/docs/other.txt"), b"something else");
    fake
}

fn started(fake: &FakeProvider) -> (App, Runtime) {
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    let mut options = AppOptions::new(local("/docs"), local("/docs/keep"));
    options.clock = Arc::new(FixedClock::new(
        Timestamp::from_civil(2026, 11, 28, 19, 0, 0, UtcOffset::UTC).unwrap(),
        UtcOffset::UTC,
    ));
    options.settings.dialog_settle_ms = 0;
    let mut app = App::new(options);
    let mut runtime =
        crate::test_doors::runtime(Arc::new(registry)).with_trash_bin(Arc::new(fake.trash_list()));
    let start = app.start();
    runtime.run_until_idle(&mut app, start);
    (app, runtime)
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

fn key(app: &mut App, runtime: &mut Runtime, name: &str) -> Vec<String> {
    let effects = app.handle(AppEvent::Key(Key::parse(name).unwrap()));
    said(runtime.run_until_idle(app, effects))
}

fn command(app: &mut App, runtime: &mut Runtime, id: CommandId) -> Vec<String> {
    let effects = app.dispatch(&Command::new(id));
    said(runtime.run_until_idle(app, effects))
}

fn rows(app: &App) -> Vec<String> {
    match app.dialogs.last() {
        Some((_, Dialog::Choose { list, .. })) => {
            list.rows().iter().map(|r| r.label.clone()).collect()
        }
        _ => Vec::new(),
    }
}

/// Focuses the top list's row with this id.
fn focus_id(app: &mut App, id: &str) {
    let at = match app.dialogs.last() {
        Some((_, Dialog::Choose { list, .. })) => list.rows().iter().position(|r| r.id == id),
        _ => None,
    };
    let at = at.unwrap_or_else(|| panic!("no row {id}: {:?}", rows(app)));
    assert!(app.focus_dialog_row(at));
}

/// The groups open over the fake, the copies outside keep marked.
fn marked_groups(app: &mut App, runtime: &mut Runtime) {
    let mut setup = app.dups_setup(Side::Left, DupScope::ThisFolder).unwrap();
    setup.ask_above = None;
    let effects = app.start_dups(setup);
    runtime.run_until_idle(app, effects);
    assert_eq!(app.dialog_purpose(), Some("DupsGroups"));
    let marked = command(app, runtime, ids::DUPS_KEEP);
    assert_eq!(app.dialog_purpose(), Some("DupsRules"), "{marked:?}");
    // The shortest path keeps keep/a.txt and marks both copies.
    focus_id(app, "shortest");
    let chosen = key(app, runtime, "enter");
    assert!(chosen[0].starts_with("Marked 2 files"), "{chosen:?}");
    assert_eq!(app.dialog_purpose(), Some("DupsGroups"));
    // After a keep rule the focus is on the trash, the default.
    assert_eq!(app.top_row_id().as_deref(), Some(TRASH));
}

/// The plan of the question on top.
fn asked_plan(app: &App) -> Plan {
    match app.organize_top() {
        Some(Wants::Dups(DupsWants::Link { plan, .. })) => *plan,
        other => panic!("not the link question: {other:?}"),
    }
}

fn question(app: &App) -> (String, Vec<String>) {
    match app.dialogs.last() {
        Some((
            _,
            Dialog::Confirm {
                question, listing, ..
            },
        )) => (question.text.clone(), listing.clone()),
        other => panic!("no question: {other:?}"),
    }
}

fn whole(fake: &FakeProvider) {
    for copy in [
        "/docs/keep/a.txt",
        "/docs/copies/a.txt",
        "/docs/copies/b.txt",
    ] {
        assert_eq!(
            fake.contents(&local(copy)).as_deref(),
            Some(&b"alpha bytes"[..]),
            "{copy}"
        );
    }
}

fn no_extra_names(fake: &FakeProvider) {
    let extra: Vec<String> = fake
        .snapshot()
        .into_keys()
        .filter(|name| name.contains("diro-dedup"))
        .collect();
    assert!(extra.is_empty(), "{extra:?}");
}

struct Quiet;

impl JobSink for Quiet {
    fn progress(&self, _progress: &JobProgress) {}
    fn conflict(&self, _conflict: &Conflict) -> ConflictAnswer {
        ConflictAnswer::skip()
    }
    fn error(&self, _error: &ItemError) -> ErrorAction {
        ErrorAction::Skip
    }
}

fn fake_engine(fake: &FakeProvider) -> Engine {
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    Engine::new(Arc::new(registry))
}

#[test]
fn the_trash_stays_first_and_every_act_needs_open_groups() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    // With no groups open, the acts say so and open nothing.
    for id in [ids::DUPS_LINK, ids::DUPS_DELETE_FOR_GOOD, ids::DUPS_KEEP] {
        assert_eq!(
            command(&mut app, &mut runtime, id.clone()),
            [NO_GROUPS_OPEN],
            "{id}"
        );
        assert_eq!(app.dialog_purpose(), None);
    }
    assert_eq!(NO_GROUPS_OPEN.chars().count(), 36);
    marked_groups(&mut app, &mut runtime);
    let all = rows(&app);
    let actions = &all[all.len() - 5..];
    assert_eq!(
        actions,
        [
            "Choose copies to keep",
            "Move the marked to the trash",
            "Replace the marked with hard links",
            "Replace the marked with symbolic links",
            "Delete the marked for good",
        ]
    );
}

#[test]
fn a_hard_link_is_asked_on_no_and_yes_runs_the_plan_listed() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    marked_groups(&mut app, &mut runtime);
    // The command shows which kind, hard links first.
    let kinds = command(&mut app, &mut runtime, ids::DUPS_LINK);
    assert_eq!(app.dialog_purpose(), Some("DupsLinkKind"), "{kinds:?}");
    assert_eq!(rows(&app), ["Hard links", "Symbolic links"]);
    assert_eq!(kinds[0], "Which kind of link, Hard links, 1 of 2");
    // Escape links nothing, and the groups come back.
    assert_eq!(key(&mut app, &mut runtime, "escape"), [NOTHING_LINKED]);
    assert_eq!(app.dialog_purpose(), Some("DupsGroups"));
    focus_id(&mut app, LINK_HARD);
    let asked = key(&mut app, &mut runtime, "enter");
    assert_eq!(asked[0], "Checking 2 copies before the link.");
    assert_eq!(app.dialog_purpose(), Some("DupsLink"));
    let (text, listing) = question(&app);
    let spoken = "Link 2 copies to the ones kept? No is the default. y or n";
    assert_eq!(text, spoken);
    assert!(asked.iter().any(|s| s == spoken), "{asked:?}");
    assert!(
        listing
            .iter()
            .any(|l| l.starts_with("link in place: a.txt"))
    );
    let plan = asked_plan(&app);
    assert_eq!(plan.kind, JobKind::Deduplicate);
    assert_eq!(plan.steps.len(), 2);
    // No: nothing is linked, and it is said.
    let no = key(&mut app, &mut runtime, "n");
    assert!(no.iter().any(|s| s == NOTHING_LINKED), "{no:?}");
    assert_eq!(app.dialog_purpose(), Some("DupsGroups"));
    whole(&fake);
    assert_eq!(fake.trashed(), 0);
    // Yes runs exactly the plan listed.
    focus_id(&mut app, LINK_HARD);
    key(&mut app, &mut runtime, "enter");
    let listed = asked_plan(&app);
    let job = listed.job;
    let ran = key(&mut app, &mut runtime, "y");
    let kept = fake.entry(&local("/docs/keep/a.txt")).unwrap().inode;
    for copy in ["/docs/copies/a.txt", "/docs/copies/b.txt"] {
        assert_eq!(fake.entry(&local(copy)).unwrap().inode, kept, "{copy}");
    }
    assert_eq!(fake.trashed(), 2, "the copies are in the trash");
    no_extra_names(&fake);
    // Through the shared job_finished: the start line, then the lane's
    // result line in place of the report's summary, each said once.
    said_once_in_order(
        &ran,
        "Duplicates job started: 2 items",
        "Linked 2 copies, 22 bytes freed",
    );
    // The job's record is taken when its words are said.
    assert!(!app.dups.runs.contains_key(&job));
}

/// The start line and the result line are each said once, in that order.
fn said_once_in_order(heard: &[String], start: &str, result: &str) {
    let at = |line: &str| {
        let found: Vec<usize> = heard
            .iter()
            .enumerate()
            .filter(|(_, s)| s.as_str() == line || s.strip_suffix('.') == Some(line))
            .map(|(at, _)| at)
            .collect();
        assert_eq!(found.len(), 1, "{line:?} once: {heard:?}");
        found[0]
    };
    assert!(at(start) < at(result), "{heard:?}");
    assert!(
        !heard
            .iter()
            .any(|s| s.starts_with("Deduplicat") && s.contains("finished")),
        "no summary beside the result line: {heard:?}"
    );
}

#[test]
fn a_link_refused_in_the_run_leaves_both_files_whole() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    marked_groups(&mut app, &mut runtime);
    focus_id(&mut app, LINK_HARD);
    key(&mut app, &mut runtime, "enter");
    let plan = asked_plan(&app);
    // The link fails at the run, every copy the same way.
    fake.switches_mut().no_links = true;
    let report = fake_engine(&fake).run(&plan, &JobControl::new(), &Quiet);
    assert!(report.done.is_empty());
    assert_eq!(report.failed.len(), 2, "{:?}", report.failed);
    whole(&fake);
    assert_eq!(fake.trashed(), 0, "nothing in the trash");
    no_extra_names(&fake);
    // The words: never "Linked 0 copies", the cause once.
    app.dups.runs.insert(
        plan.job,
        ActRun {
            act: DupAct::Link(LinkKind::Hard),
            copies: 2,
            sizes: Vec::new(),
        },
    );
    let lines = app.dups_job_lines(&report).unwrap();
    assert_eq!(lines[0], "Nothing linked. 2 copies failed.");
    assert_eq!(lines[0].chars().count(), 32);
    assert_eq!(lines.len(), 2, "the cause once: {lines:?}");
    assert!(!lines[1].starts_with("Not linked"), "{lines:?}");
    // Said once: the job's record is gone, and another job is not ours.
    assert_eq!(app.dups_job_lines(&report), None);
}

#[test]
fn the_result_words_count_the_copies_done_and_their_bytes() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    marked_groups(&mut app, &mut runtime);
    focus_id(&mut app, LINK_HARD);
    key(&mut app, &mut runtime, "enter");
    let plan = asked_plan(&app);
    let view = app.open_dups_view();
    assert!(view.is_none(), "the question is on top");
    let report = fake_engine(&fake).run(&plan, &JobControl::new(), &Quiet);
    assert_eq!(report.done.len(), 2, "{:?}", report.failed);
    let sizes = report.done.iter().map(|p| (p.clone(), 11)).collect();
    app.dups.runs.insert(
        plan.job,
        ActRun {
            act: DupAct::Link(LinkKind::Hard),
            copies: 2,
            sizes,
        },
    );
    let lines = app.dups_job_lines(&report).unwrap();
    assert_eq!(lines, ["Linked 2 copies, 22 bytes freed"]);
    assert_eq!(lines[0].chars().count(), 31);
}

#[test]
fn nothing_left_to_link_asks_nothing_and_says_why() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    marked_groups(&mut app, &mut runtime);
    fake.switches_mut().no_links = true;
    focus_id(&mut app, LINK_HARD);
    let said = key(&mut app, &mut runtime, "enter");
    assert_eq!(app.dialog_purpose(), Some("DupsGroups"), "{said:?}");
    let line = "Not linked, no links there: 2 copies. Nothing linked.";
    assert!(said.iter().any(|s| s == line), "{said:?}");
    whole(&fake);
}

/// From the groups to the typed field of a delete for good.
fn to_the_count(app: &mut App, runtime: &mut Runtime) -> Vec<String> {
    let asked = command(app, runtime, ids::DUPS_DELETE_FOR_GOOD);
    assert_eq!(asked[0], "Checking 2 copies to delete for good.");
    assert_eq!(app.dialog_purpose(), Some("DupsForGood"));
    let (text, listing) = question(app);
    let spoken = "Delete 2 files for good? No is the default. y or n";
    assert_eq!(text, spoken);
    assert!(asked.iter().any(|s| s == spoken), "{asked:?}");
    // Each file by name, its folder, then the copy kept for it.
    let files: Vec<&String> = listing.iter().filter(|l| l.contains(", kept: ")).collect();
    assert_eq!(files.len(), 2, "{listing:?}");
    assert!(files.iter().any(|l| l.starts_with("a.txt, in ")));
    assert!(files.iter().any(|l| l.starts_with("b.txt, in ")));
    let opened = key(app, runtime, "y");
    assert_eq!(app.dialog_purpose(), Some("DupsForGoodCount"));
    assert!(
        matches!(
            app.dialogs.last(),
            Some((
                _,
                Dialog::Edit {
                    candidates: None,
                    ..
                }
            ))
        ),
        "a plain field with no list"
    );
    opened
}

fn type_text(app: &mut App, runtime: &mut Runtime, text: &str) -> Vec<String> {
    let mut heard = Vec::new();
    for c in text.chars() {
        let name = if c == ' ' {
            "space".to_owned()
        } else {
            c.to_string()
        };
        heard.extend(key(app, runtime, &name));
    }
    heard.extend(key(app, runtime, "enter"));
    heard
}

#[test]
fn delete_for_good_lists_asks_on_no_and_wants_the_count_typed() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    marked_groups(&mut app, &mut runtime);
    // No on the question deletes nothing.
    command(&mut app, &mut runtime, ids::DUPS_DELETE_FOR_GOOD);
    assert_eq!(app.dialog_purpose(), Some("DupsForGood"));
    let no = key(&mut app, &mut runtime, "n");
    assert!(no.iter().any(|s| s == NOTHING_DELETED), "{no:?}");
    assert_eq!(app.dialog_purpose(), Some("DupsGroups"));
    // Each wrong answer deletes nothing, says so, and the groups return.
    for (text, line) in [
        ("", NOTHING_TYPED.to_owned()),
        ("two", NOT_A_NUMBER.to_owned()),
        ("99999999999999999999999", NUMBER_TOO_LONG.to_owned()),
        ("5", typed_wrong(5)),
        ("1", typed_wrong(1)),
    ] {
        let opened = to_the_count(&mut app, &mut runtime);
        assert!(
            opened
                .iter()
                .any(|s| s.starts_with("Type 2 to delete 2 files for good")),
            "{opened:?}"
        );
        let heard = type_text(&mut app, &mut runtime, text);
        assert!(heard.contains(&line), "{text:?}: {heard:?}");
        assert_eq!(app.dialog_purpose(), Some("DupsGroups"), "{text:?}");
        whole(&fake);
    }
    // Escape on the field deletes nothing.
    to_the_count(&mut app, &mut runtime);
    let escaped = key(&mut app, &mut runtime, "escape");
    assert!(escaped.iter().any(|s| s == NOTHING_DELETED), "{escaped:?}");
    whole(&fake);
    // The count, with spaces around it: the two copies go, the kept one
    // stays, and nothing goes to the trash.
    to_the_count(&mut app, &mut runtime);
    let heard = type_text(&mut app, &mut runtime, " 2 ");
    assert!(
        heard
            .iter()
            .any(|s| s == "Checking 2 copies to delete for good."),
        "{heard:?}"
    );
    assert!(
        fake.exists(&local("/docs/keep/a.txt")),
        "the kept copy stays"
    );
    assert!(!fake.exists(&local("/docs/copies/a.txt")));
    assert!(!fake.exists(&local("/docs/copies/b.txt")));
    assert_eq!(fake.trashed(), 0, "for good: nothing in the trash");
    // Through the shared job_finished, each line once, and the record
    // gone with it.
    said_once_in_order(
        &heard,
        "Duplicates job started: 2 items",
        "Deleted 2 files for good. 22 bytes freed.",
    );
    assert!(app.dups.runs.is_empty());
}

#[test]
fn a_copy_changed_after_the_listing_runs_nothing() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    marked_groups(&mut app, &mut runtime);
    to_the_count(&mut app, &mut runtime);
    // A copy goes after the listing: the engine's plan differs from it.
    fake.vanish(&local("/docs/copies/b.txt"));
    let heard = type_text(&mut app, &mut runtime, "2");
    let refused = "Typed 2, but 1 copy would go. Nothing deleted for good.";
    assert!(heard.iter().any(|s| s == refused), "{heard:?}");
    assert_eq!(app.dialog_purpose(), Some("DupsGroups"));
    assert!(fake.exists(&local("/docs/copies/a.txt")), "nothing ran");
    assert!(app.dups.runs.is_empty());
}

#[test]
fn a_plan_that_differs_from_the_listing_is_never_run() {
    let step = |place: &str, kept: &str| Step::Deduplicate {
        place: local(place),
        kept: local(kept),
        request: None,
    };
    let listed = vec![(local("/docs/copies/a.txt"), local("/docs/keep/a.txt"))];
    let plan = |steps| {
        Plan::new(
            JobId::new(77),
            JobKind::Deduplicate,
            steps,
            ConflictPolicy::Skip,
        )
    };
    let selection = diroxide_ops::dups::Selection {
        rule: KeepRule::default(),
        choices: Vec::new(),
        marked: Vec::new(),
        bytes: 0,
    };
    let same = plan(vec![step("/docs/copies/a.txt", "/docs/keep/a.txt")]);
    assert_eq!(for_good_plan_check(&same, &listed, &selection), Ok(()));
    let other = plan(vec![step("/docs/copies/b.txt", "/docs/keep/a.txt")]);
    assert_eq!(
        for_good_plan_check(&other, &listed, &selection),
        Err(COPIES_CHANGED.to_owned())
    );
    let more = plan(vec![
        step("/docs/copies/a.txt", "/docs/keep/a.txt"),
        step("/docs/copies/b.txt", "/docs/keep/a.txt"),
    ]);
    assert!(for_good_plan_check(&more, &listed, &selection).is_err());
    // Its own kept copy as the place removed is refused too.
    let itself = vec![(local("/docs/keep/a.txt"), local("/docs/keep/a.txt"))];
    let own = plan(vec![step("/docs/keep/a.txt", "/docs/keep/a.txt")]);
    assert_eq!(
        for_good_plan_check(&own, &itself, &selection),
        Err(crate::dups_ui::KEPT_WOULD_GO.to_owned())
    );
}

#[test]
fn nothing_marked_asks_nothing() {
    let fake = folder();
    let (mut app, mut runtime) = started(&fake);
    let mut setup = app.dups_setup(Side::Left, DupScope::ThisFolder).unwrap();
    setup.ask_above = None;
    let effects = app.start_dups(setup);
    runtime.run_until_idle(&mut app, effects);
    assert_eq!(app.dialog_purpose(), Some("DupsGroups"));
    for row in [LINK_HARD, LINK_SYMBOLIC, FOR_GOOD] {
        focus_id(&mut app, row);
        assert_eq!(
            key(&mut app, &mut runtime, "enter"),
            [NOTHING_MARKED],
            "{row}"
        );
        assert_eq!(app.dialog_purpose(), Some("DupsGroups"));
    }
    assert!(app.dups.runs.is_empty());
}
