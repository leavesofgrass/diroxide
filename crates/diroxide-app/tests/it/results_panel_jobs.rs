//! Copy, Move and Move to the trash from search results in a panel (alpha
//! 7, lane RP4): they act on the rows he heard, by the dialog's own
//! guards; the list is looked at again when the check answers, when the
//! plan arrives and at Yes; the rows of what went leave the list; and the
//! folder hidden beneath keeps its cursor and its marks. Every file and
//! every trash here is in a folder of the test's own.

use std::fs;
use std::path::Path;

use diroxide_app::commands::ids;
use diroxide_app::{AppEvent, Dialog, Request};
use diroxide_config::Settings;
use diroxide_core::format::within_cells;
use diroxide_core::{ArgValue, Command, CommandId, JobId, JobKind, Place, Side};
use diroxide_ops::JobReport;
use diroxide_search::{Freshness, SearchHit};
use diroxide_vfs::{TrashId, TrashedItem};

use crate::archives::demo;
use crate::results_commands::{through_actions, through_palette};
use crate::results_panel::{Fixture, ROW, list, open_with, search, shows};
use crate::search_archives::search as search_inside;
use crate::support::{Session, Setup, place, registry_with_trash, settings, temp};

const CHANGED: &str = "The list changed. Nothing was done.";
const STOPPED: &str = "Check stopped. Nothing was done.";
const TRASHED: &str = "Moved 1 item to the trash. It can be restored.";
const NOTES: &str = "Changed since listed: notes.txt. Press again to go on.";
/// The keys of the three commands.
const KEYS: [&str; 3] = ["f5", "f6", "delete"];
const TEXTS: [&str; 4] = [
    "R\u{e9}sum\u{e9}.txt",
    "notes.txt",
    "raccoon \u{1f99d}.txt",
    "\u{65e5}\u{672c}\u{8a9e}.txt",
];

/// No question before a job: one press acts.
fn unasked() -> Settings {
    let mut settings = settings();
    settings.confirm.copy = false;
    settings.confirm.move_items = false;
    settings.confirm.trash = false;
    settings
}

/// The results of `expression` in the left panel; the folder beneath has
/// budget.xlsx marked and its cursor on report.pdf.
fn listed(settings: Settings, expression: &str) -> Fixture {
    let mut f = open_with(settings);
    search(&mut f.s, expression);
    f.s.key("escape");
    f.s.focus("budget.xlsx");
    f.s.key("space");
    f.s.focus("report.pdf");
    f.s.command(ids::SEARCH_RESULTS_HERE);
    assert!(shows(&f.s, Side::Left));
    f
}

fn go(s: &mut Session, name: &str) {
    s.key("home");
    for _ in 0..list(s).len() {
        if on(s) == name {
            return;
        }
        s.key("down");
    }
    panic!("no row {name}: {:?}", labels(s));
}

fn on(s: &Session) -> String {
    let row = list(s).focused();
    row.map(|r| r.label.clone()).unwrap_or_default()
}

fn labels(s: &Session) -> Vec<String> {
    list(s).rows().iter().map(|r| r.label.clone()).collect()
}

fn mark(s: &mut Session, names: &[&str]) {
    for name in names {
        go(s, name);
        s.key("space");
    }
    assert_eq!(list(s).selected_count(), names.len());
}

fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn question(s: &Session) -> Option<(String, Vec<String>)> {
    match s.dialog() {
        Some(Dialog::Confirm {
            question, listing, ..
        }) => Some((question.text.clone(), listing.clone())),
        _ => None,
    }
}

fn change(f: &Fixture, name: &str) {
    fs::write(f.work.join(name), b"other words, and more of them").unwrap();
}

fn out(f: &Fixture) -> Vec<String> {
    names_in(&f.dir.path().join("out"))
}

fn fits(line: &str, meaning: &str) {
    assert!(line.starts_with(meaning), "{line}");
    assert!(within_cells(line, meaning), "{line}");
}

type Check = (u64, u64, Vec<SearchHit>);

fn asked_check(s: &mut Session) -> Option<Check> {
    s.app.take_requests().into_iter().find_map(|r| match r {
        Request::CheckTargets {
            search,
            token,
            hits,
        } => Some((search, token, hits)),
        _ => None,
    })
}

/// A key pressed, its check asked for and not answered.
fn waiting(s: &mut Session, key: &str) -> Check {
    s.app.take_requests();
    let said = s.key_quiet(key);
    assert!(said.is_empty(), "{key}: {said:?}");
    asked_check(s).expect("a check")
}

fn answer_event(check: &Check, states: &[(&str, Freshness)]) -> AppEvent {
    let state = |place: &Place| {
        let name = place.name().unwrap_or_default();
        let found = states.iter().find(|(n, _)| *n == name);
        found.map_or(Freshness::Fresh, |(_, state)| *state)
    };
    AppEvent::TargetsChecked {
        search: check.0,
        token: check.1,
        results: check
            .2
            .iter()
            .map(|h| (h.place.clone(), state(&h.place)))
            .collect(),
    }
}

/// The check's answer, all the way on from there.
fn answered(s: &mut Session, check: &Check, states: &[(&str, Freshness)]) -> Vec<String> {
    let effects = s.app.handle(answer_event(check, states));
    s.run(effects)
}

/// A command that runs by itself, as a key does.
fn quiet(s: &mut Session, id: CommandId) -> Vec<String> {
    let effects = s.app.handle(AppEvent::Command(Command::new(id)));
    s.run_quiet(effects)
}

// ---- What they act on ----

#[test]
fn each_acts_on_the_focused_row_alone() {
    for key in KEYS {
        let mut f = listed(settings(), "*.txt");
        go(&mut f.s, "notes.txt");
        let before = f.beneath();
        f.s.key(key);
        let (text, _) = question(&f.s).expect("a question");
        let verb = ["Copy 1 item to out", "Move 1 item to out", "Move 1 item to"];
        let at = KEYS.iter().position(|k| *k == key).unwrap();
        assert!(text.starts_with(verb[at]), "{key}: {text}");
        f.no_file_touched();
        // No: nothing changed, and he is on his row.
        assert_eq!(f.s.key("n")[0], "Nothing changed.", "{key}");
        f.no_file_touched();
        assert_eq!(on(&f.s), "notes.txt");
        f.s.key(key);
        f.s.key("y");
        assert_eq!(f.work.join("notes.txt").exists(), key == "f5", "{key}");
        let copied: &[&str] = if key == "delete" { &[] } else { &["notes.txt"] };
        assert_eq!(out(&f), copied, "{key}");
        assert_eq!(f.trash.count(), usize::from(key == "delete"), "{key}");
        assert_eq!(names_in(&f.work).len(), if key == "f5" { 8 } else { 7 });
        // The folder beneath: its cursor and its mark as they were.
        let after = f.beneath();
        assert_eq!((after.0, after.1, after.2), (before.0, before.1, before.2));
    }
}

#[test]
fn each_acts_on_the_marked_rows_and_not_the_focused_one() {
    for key in KEYS {
        let mut f = listed(unasked(), "*.txt");
        mark(&mut f.s, &TEXTS[..3]);
        go(&mut f.s, TEXTS[3]);
        f.s.key(key);
        let mut three: Vec<String> = TEXTS[..3].iter().map(|n| (*n).to_owned()).collect();
        three.sort();
        let there = if key == "delete" { Vec::new() } else { three };
        assert_eq!(out(&f), there, "{key}");
        assert_eq!(f.trash.count(), if key == "delete" { 3 } else { 0 });
        assert!(f.work.join(TEXTS[3]).exists(), "{key}: not marked");
        assert!(f.work.join("report.pdf").exists(), "{key}: beneath");
        assert!(f.work.join("budget.xlsx").exists(), "{key}: beneath");
    }
}

#[test]
fn a_file_of_the_same_name_under_the_hidden_cursor_is_not_touched() {
    for key in KEYS {
        let mut f = listed(unasked(), "report.pdf");
        assert_eq!(f.beneath().1, "report.pdf");
        let own = place(&f.work.join("Backup").join("report.pdf")).to_string();
        f.s.key("home");
        let at = list(&f.s).rows().iter().position(|r| r.id.contains(&own));
        for _ in 0..at.expect("the one in Backup") {
            f.s.key("down");
        }
        fs::write(f.work.join("Backup").join("report.pdf"), b"backup").unwrap();
        f.s.key(key);
        if key != "f5" {
            // Changed since listed: heard, then pressed again.
            f.s.clock.advance(2);
            f.s.key(key);
        }
        assert!(f.work.join("report.pdf").exists(), "{key}: beneath");
        let backup = f.work.join("Backup").join("report.pdf").exists();
        assert_eq!(backup, key == "f5", "{key}");
        if key != "delete" {
            let moved = fs::read(f.dir.path().join("out").join("report.pdf"));
            assert_eq!(moved.unwrap(), b"backup", "{key}");
        }
    }
}

#[test]
fn every_door_does_what_the_key_does() {
    type Door = fn(&mut Session, &CommandId) -> Vec<String>;
    let doors: [(&str, Door); 3] = [
        ("Actions", through_actions),
        ("palette", through_palette),
        ("command", |s, id| s.command(id.clone())),
    ];
    for (what, door) in doors {
        for (id, key) in [ids::COPY, ids::MOVE, ids::TRASH].iter().zip(KEYS) {
            let mut by_key = listed(settings(), "*.txt");
            go(&mut by_key.s, "notes.txt");
            by_key.s.key(key);
            let mut f = listed(settings(), "*.txt");
            go(&mut f.s, "notes.txt");
            door(&mut f.s, id);
            let wanted = question(&by_key.s).unwrap().0;
            assert_eq!(question(&f.s).expect("a question").0, wanted, "{what} {id}");
            f.no_file_touched();
        }
    }
}

// ---- The check ----

#[test]
fn a_marked_file_that_is_gone_stops_the_whole_job_and_is_counted() {
    for key in KEYS {
        let mut f = listed(unasked(), "*.txt");
        f.s.key("ctrl+a");
        fs::rename(f.work.join("notes.txt"), f.dir.path().join("away.txt")).unwrap();
        let line = "1 of 4 is gone. Nothing was done. First: notes.txt.";
        assert_eq!(f.s.key(key), [line], "{key}");
        fits(line, "1 of 4 is gone. Nothing was done.");
        assert_eq!(f.trash.count(), 0);
        assert!(out(&f).is_empty());
        assert_eq!(names_in(&f.work).len(), 7, "{key}");
        assert_eq!(list(&f.s).selected_count(), 4, "{key}: the marks stay");
    }
}

#[test]
fn a_changed_file_is_named_first_and_a_quick_press_does_nothing() {
    for key in ["f6", "delete"] {
        let mut f = listed(unasked(), "*.txt");
        f.s.key("ctrl+a");
        change(&f, "notes.txt");
        let line = "1 of 4 changed since listed. Press again to go on. First: notes.txt.";
        assert_eq!(f.s.key(key), [line], "{key}");
        f.no_file_touched();
        // A held key: he has not heard it.
        for _ in 0..3 {
            assert!(f.s.key(key).is_empty(), "{key}");
        }
        f.s.clock.advance(1);
        assert!(f.s.key(key).is_empty(), "{key}: one second");
        f.no_file_touched();
        f.s.clock.advance(1);
        f.s.key(key);
        assert_eq!(names_in(&f.work).len(), 4, "{key}");
    }
    // Copy takes nothing away: it goes on at once, as in the dialog.
    let mut f = listed(unasked(), "*.txt");
    f.s.key("ctrl+a");
    change(&f, "notes.txt");
    f.s.key("f5");
    assert_eq!(out(&f).len(), 4);
}

#[test]
fn a_file_that_could_not_be_checked_is_named_first_too() {
    let unknown = [("notes.txt", Freshness::Unknown)];
    for key in ["f6", "delete"] {
        let mut f = listed(unasked(), "*.txt");
        f.s.key("ctrl+a");
        let check = waiting(&mut f.s, key);
        let said = answered(&mut f.s, &check, &unknown);
        assert_eq!(said.len(), 1, "{key}: {said:?}");
        assert!(said[0].contains("Press again to go on."), "{said:?}");
        assert!(said[0].contains("notes.txt"), "{said:?}");
        f.no_file_touched();
        f.s.clock.advance(2);
        let check = waiting(&mut f.s, key);
        answered(&mut f.s, &check, &unknown);
        assert_eq!(names_in(&f.work).len(), 4, "{key}");
    }
}

#[test]
fn a_second_press_while_the_check_waits_does_nothing() {
    for key in KEYS {
        let mut f = listed(settings(), "*.txt");
        let check = waiting(&mut f.s, key);
        assert!(f.s.key_quiet(key).is_empty(), "{key}");
        assert!(asked_check(&mut f.s).is_none(), "{key}: one check");
        answered(&mut f.s, &check, &[]);
        assert!(question(&f.s).is_some(), "{key}");
        f.s.key("n");
        assert_eq!(f.s.dialog(), None, "{key}: one question");
        f.no_file_touched();
    }
}

// ---- "Press again" is forgotten by every move away ----

/// Changed notes.txt under the cursor, its line heard.
fn heard(key: &str) -> Fixture {
    let mut f = listed(unasked(), "*.txt");
    change(&f, "notes.txt");
    go(&mut f.s, "notes.txt");
    assert_eq!(f.s.key(key), [NOTES], "{key}");
    f.s.clock.advance(2);
    f
}

#[test]
fn every_move_away_forgets_press_again() {
    type Away = fn(&mut Fixture);
    let ways: [(&str, Away); 14] = [
        ("another row and back", |f| {
            f.s.key("down");
            go(&mut f.s, "notes.txt");
        }),
        ("a click and back", |f| {
            let ids: Vec<String> = list(&f.s).rows().iter().map(|r| r.id.clone()).collect();
            let here = list(&f.s).focused().unwrap().id.clone();
            let other = ids.iter().find(|id| **id != here).unwrap();
            for id in [other, &here] {
                let effects = f.s.app.focus_shown_row(Side::Left, id).then(|| {
                    f.s.app
                        .handle(AppEvent::Command(Command::new(ids::SAY_STATUS)))
                });
                f.s.run(effects.expect("a row"));
            }
        }),
        ("refine", |f| {
            f.s.key("ctrl+s");
            f.s.type_text("notes*");
            f.s.key("enter");
        }),
        ("clear refine", |f| {
            f.s.command(ids::FILTER_CLEAR);
        }),
        ("remove", |f| {
            go(&mut f.s, "raccoon \u{1f99d}.txt");
            f.s.command(ids::SEARCH_REMOVE_ROW);
            go(&mut f.s, "notes.txt");
        }),
        ("view", |f| {
            f.s.key("f3");
            assert!(f.s.app.viewer_open());
            f.s.key("escape");
        }),
        ("the Actions list", |f| {
            f.s.key("shift+f10");
            f.s.key("escape");
        }),
        ("switching panels", |f| {
            f.s.key("tab");
            f.s.key("tab");
        }),
        ("swapping panels", |f| {
            f.s.command(ids::SWAP_PANELS);
            f.s.command(ids::SWAP_PANELS);
        }),
        // No tab command works over a list, so none can leave it so.
        ("a refused command", |f| {
            f.s.command(ids::TAB_NEXT);
        }),
        ("the palette", |f| {
            f.s.command(ids::PALETTE);
            f.s.key("escape");
        }),
        ("a mark and back", |f| {
            f.s.key("space");
            go(&mut f.s, "notes.txt");
            f.s.key("space");
            go(&mut f.s, "notes.txt");
        }),
        ("the dialog and back", |f| {
            f.s.command(ids::SEARCH_RESULTS);
            f.s.command(ids::SEARCH_RESULTS_HERE);
        }),
        ("leaving and a new search", |f| {
            f.s.key("escape");
            // Find files looks in what is marked, so the mark goes.
            f.s.focus("budget.xlsx");
            f.s.key("space");
            search(&mut f.s, "*.txt");
            f.s.command(ids::SEARCH_RESULTS_HERE);
            // The new search lists the file as it is now.
            change(f, "notes.txt");
            fs::write(f.work.join("notes.txt"), b"changed once more, longer").unwrap();
            go(&mut f.s, "notes.txt");
        }),
    ];
    for (what, away) in ways {
        for key in ["f6", "delete"] {
            let mut f = heard(key);
            away(&mut f);
            assert!(shows(&f.s, Side::Left), "{what}: the list is there");
            assert_eq!(on(&f.s), "notes.txt", "{what}");
            f.s.clock.advance(2);
            assert_eq!(f.s.key(key), [NOTES], "{what}, {key}: said again");
            assert!(f.work.join("notes.txt").exists(), "{what}, {key}");
            assert_eq!(f.trash.count(), 0, "{what}, {key}");
            assert!(out(&f).is_empty(), "{what}, {key}");
        }
    }
}

#[test]
fn a_press_in_the_dialog_never_counts_for_the_panel_nor_the_reverse() {
    let mut f = open_with(unasked());
    search(&mut f.s, "notes*");
    change(&f, "notes.txt");
    assert_eq!(f.s.key("delete"), [NOTES]);
    f.s.clock.advance(2);
    f.s.command(ids::SEARCH_RESULTS_HERE);
    assert_eq!(f.s.key("delete"), [NOTES], "the panel's first press");
    f.s.clock.advance(2);
    f.s.command(ids::SEARCH_RESULTS);
    assert!(f.s.app.results_shown());
    assert_eq!(f.s.key("delete"), [NOTES], "the dialog's first press");
    assert_eq!(f.trash.count(), 0);
}

#[test]
fn another_command_is_not_the_second_press() {
    let mut f = heard("f6");
    assert_eq!(f.s.key("delete"), [NOTES], "of its own");
    f.s.clock.advance(2);
    assert_eq!(f.s.key("f6"), [NOTES]);
    f.no_file_touched();
}

// ---- The list changes or is left meanwhile ----

#[test]
fn a_waiting_job_is_let_go_in_words_when_the_list_is_left_or_changes() {
    type Way = fn(&mut Session) -> Vec<String>;
    let ways: [(&str, Way, &str); 8] = [
        ("other panel", |s| quiet(s, ids::SWITCH_PANEL), STOPPED),
        ("swapped", |s| quiet(s, ids::SWAP_PANELS), STOPPED),
        ("left", |s| quiet(s, ids::UP), STOPPED),
        ("refused", |s| quiet(s, ids::TAB_NEXT), STOPPED),
        ("the dialog", |s| quiet(s, ids::SEARCH_RESULTS), STOPPED),
        ("Actions", |s| s.key_quiet("shift+f10"), STOPPED),
        ("a mark", |s| s.key_quiet("space"), STOPPED),
        ("removed", |s| quiet(s, ids::SEARCH_REMOVE_ROW), CHANGED),
    ];
    for key in KEYS {
        for (what, way, line) in ways {
            let mut f = listed(unasked(), "*.txt");
            go(&mut f.s, "notes.txt");
            let check = waiting(&mut f.s, key);
            let said = way(&mut f.s);
            let times = said.iter().filter(|l| *l == line).count();
            assert_eq!(times, 1, "{key}, {what}: {said:?}");
            let either = |l: &&String| *l == STOPPED || *l == CHANGED;
            assert_eq!(said.iter().filter(either).count(), 1, "{said:?}");
            // The answer comes late: nothing.
            f.s.app.take_requests();
            assert!(answered(&mut f.s, &check, &[]).is_empty(), "{key}, {what}");
            f.no_file_touched();
        }
    }
    fits(CHANGED, CHANGED);
}

#[test]
fn clearing_a_refine_lets_a_waiting_job_go() {
    for key in KEYS {
        let mut f = listed(unasked(), "*.txt");
        f.s.key("ctrl+s");
        f.s.type_text("notes*");
        f.s.key("enter");
        let check = waiting(&mut f.s, key);
        let said = quiet(&mut f.s, ids::FILTER_CLEAR);
        assert!(said.contains(&CHANGED.to_owned()), "{key}: {said:?}");
        f.s.app.take_requests();
        assert!(answered(&mut f.s, &check, &[]).is_empty(), "{key}");
        // Refine asks its question first: the check is stopped there.
        waiting(&mut f.s, key);
        let said = f.s.key_quiet("ctrl+s");
        assert!(said.contains(&STOPPED.to_owned()), "{key}: {said:?}");
        f.no_file_touched();
    }
}

#[test]
fn a_move_of_the_cursor_lets_a_waiting_job_go_and_says_the_row() {
    for key in KEYS {
        let mut f = listed(unasked(), "*.txt");
        f.s.key("home");
        let check = waiting(&mut f.s, key);
        let said = f.s.key_quiet("down");
        assert_eq!(said.len(), 1, "the row alone: {said:?}");
        assert!(answered(&mut f.s, &check, &[]).is_empty(), "{key}");
        f.no_file_touched();
    }
}

#[test]
fn escape_stops_a_waiting_job_and_the_list_stays() {
    for key in KEYS {
        let mut f = listed(unasked(), "*.txt");
        let check = waiting(&mut f.s, key);
        assert_eq!(f.s.key_quiet("escape"), [STOPPED], "{key}");
        assert!(shows(&f.s, Side::Left));
        assert!(answered(&mut f.s, &check, &[]).is_empty());
        f.no_file_touched();
    }
}

/// The check answered and the plan is asked for; then the list is left or
/// changes, and only then the plan arrives.
#[test]
fn the_list_is_looked_at_again_when_the_plan_arrives() {
    for key in KEYS {
        for (id, line) in [
            (ids::SWITCH_PANEL, STOPPED),
            (ids::UP, STOPPED),
            (ids::SWAP_PANELS, STOPPED),
            (ids::SEARCH_REMOVE_ROW, CHANGED),
        ] {
            for settings in [settings(), unasked()] {
                let mut f = listed(settings, "*.txt");
                go(&mut f.s, "notes.txt");
                let check = waiting(&mut f.s, key);
                let effects = f.s.app.handle(answer_event(&check, &[]));
                assert!(f.s.run_quiet(effects).is_empty(), "{key}");
                // The plan is still in the queue of requests here.
                let effects = f.s.app.handle(AppEvent::Command(Command::new(id.clone())));
                let said = f.s.run(effects);
                assert!(said.contains(&line.to_owned()), "{key}, {id}: {said:?}");
                assert_eq!(question(&f.s), None, "{key}, {id}");
                f.no_file_touched();
            }
        }
    }
}

/// The same with another search in place of the list.
#[test]
fn a_plan_for_the_list_of_an_earlier_search_is_let_go() {
    for key in KEYS {
        let mut f = listed(unasked(), "*.txt");
        go(&mut f.s, "notes.txt");
        let check = waiting(&mut f.s, key);
        let effects = f.s.app.handle(answer_event(&check, &[]));
        f.s.run_quiet(effects);
        for press in ["tab", "ctrl+f", "z"] {
            f.s.key_quiet(press);
        }
        let said = f.s.key("enter");
        assert!(said.contains(&CHANGED.to_owned()), "{key}: {said:?}");
        assert_eq!(question(&f.s), None, "{key}");
        f.no_file_touched();
    }
}

/// Two jobs on one row: the first ends while the second asks. Yes to the
/// second does nothing, since the row he asked about is gone.
#[test]
fn the_list_is_looked_at_again_at_yes() {
    for key in KEYS {
        let mut f = listed(settings(), "*.txt");
        mark(&mut f.s, &["notes.txt"]);
        go(&mut f.s, "notes.txt");
        f.s.key("delete");
        f.s.key_quiet("y");
        let running = ran(&mut f.s);
        f.s.key(key);
        assert!(question(&f.s).is_some(), "{key}");
        let said = finished(&mut f, running, JobKind::Trash, &["notes.txt"]);
        assert_eq!(said, [TRASHED], "{key}: no row said");
        let said = f.s.key("y");
        assert!(said.contains(&CHANGED.to_owned()), "{key}: {said:?}");
        f.no_file_touched();
    }
}

/// The job whose run the app asked for, not carried out.
fn ran(s: &mut Session) -> JobId {
    let asked = s.app.take_requests();
    let job = asked.into_iter().find_map(|r| match r {
        Request::Run(plan) => Some(plan.job),
        _ => None,
    });
    job.expect("a run")
}

/// Plays a job's end for these files of the work folder.
fn finished(f: &mut Fixture, job: JobId, kind: JobKind, done: &[&str]) -> Vec<String> {
    let mut report = JobReport::new(job, kind);
    report.done = done.iter().map(|n| place(&f.work.join(n))).collect();
    let effects = f.s.app.handle(AppEvent::JobFinished(Box::new(report)));
    f.s.run(effects)
}

#[test]
fn rows_taken_by_a_finished_job_let_a_waiting_check_go_in_words() {
    let mut f = listed(settings(), "*.txt");
    go(&mut f.s, "notes.txt");
    f.s.key("delete");
    f.s.key_quiet("y");
    let running = ran(&mut f.s);
    let check = waiting(&mut f.s, "f6");
    let said = finished(&mut f, running, JobKind::Trash, &["notes.txt"]);
    assert!(said[0].starts_with(&format!("{TRASHED} ")), "{said:?}");
    assert_eq!(said[1], CHANGED, "{said:?}");
    assert!(answered(&mut f.s, &check, &[]).is_empty());
    f.no_file_touched();
}

// ---- After the job ----

#[test]
fn the_rows_of_what_went_leave_and_the_row_after_them_is_said() {
    for key in ["f6", "delete"] {
        let mut f = listed(unasked(), "*.txt");
        let all = labels(&f.s);
        mark(&mut f.s, &[&all[0], &all[2]]);
        go(&mut f.s, &all[2]);
        let before = f.beneath();
        let said = f.s.key(key);
        let end = said.last().unwrap();
        let line = if key == "f6" {
            format!("Move finished: 2 done. {}, ", all[1])
        } else {
            format!(
                "Moved 2 items to the trash. They can be restored. {}, ",
                all[1]
            )
        };
        assert!(end.starts_with(&line), "{key}: {said:?}");
        assert!(end.ends_with("1 of 2"), "{key}: {said:?}");
        assert_eq!(labels(&f.s), [all[1].clone(), all[3].clone()], "{key}");
        assert_eq!(on(&f.s), all[1], "after the first that went");
        assert_eq!(list(&f.s).selected_count(), 0);
        // The folder beneath keeps its cursor and its mark.
        let after = f.beneath();
        assert_eq!((after.1, after.2), (before.1, before.2), "{key}");
        // The dialog shows the same set.
        f.s.command(ids::SEARCH_RESULTS);
        let Some(Dialog::Choose { list, .. }) = f.s.dialog() else {
            panic!("no dialog");
        };
        let left: Vec<String> = list.rows().iter().map(|r| r.label.clone()).collect();
        assert_eq!(left, [all[1].clone(), all[3].clone()], "{key}");
    }
}

#[test]
fn the_last_row_gone_puts_the_focus_before_it_and_an_empty_list_says_so() {
    let mut f = listed(unasked(), "*.txt");
    let all = labels(&f.s);
    f.s.key("end");
    let said = f.s.key("delete");
    assert_eq!(on(&f.s), all[2], "{said:?}");
    assert!(said.last().unwrap().ends_with("3 of 3"), "{said:?}");
    f.s.key("ctrl+a");
    let said = f.s.key("delete");
    let line = "Moved 3 items to the trash. They can be restored. List is empty.";
    assert_eq!(said.last().unwrap(), line);
    assert!(shows(&f.s, Side::Left), "the list stays");
    // The file commands on an empty list touch nothing beneath.
    for key in KEYS {
        assert_eq!(f.s.key(key).len(), 1, "{key}");
        assert_eq!(f.s.dialog(), None, "{key}");
    }
    assert!(f.work.join("report.pdf").exists());
    assert_eq!(f.trash.count(), 4);
}

#[test]
fn a_row_gone_from_the_middle_puts_the_focus_on_the_one_after_it() {
    let mut f = listed(unasked(), "*.txt");
    let all = labels(&f.s);
    go(&mut f.s, &all[1]);
    let said = f.s.key("delete");
    assert_eq!(on(&f.s), all[2], "{said:?}");
    assert!(said.last().unwrap().ends_with("2 of 3"), "{said:?}");
}

#[test]
fn a_row_he_went_to_meanwhile_keeps_the_focus() {
    let mut f = listed(settings(), "*.txt");
    let all = labels(&f.s);
    f.s.key("home");
    f.s.key("delete");
    f.s.key_quiet("y");
    let running = ran(&mut f.s);
    f.s.key("end");
    let said = finished(&mut f, running, JobKind::Trash, &[&all[0]]);
    assert_eq!(on(&f.s), all[3], "not taken from him: {said:?}");
    let line = format!("{TRASHED} {}, ", all[3]);
    assert!(said[0].starts_with(&line), "{said:?}");
}

#[test]
fn a_copy_removes_no_row() {
    let mut f = listed(unasked(), "*.txt");
    f.s.key("ctrl+a");
    let before = f.beneath();
    let said = f.s.key("f5");
    assert_eq!(said.last().unwrap(), "Copy finished: 4 done.");
    assert_eq!(list(&f.s).len(), 4);
    assert_eq!(f.beneath(), before);
    assert_eq!(out(&f).len(), 4);
}

#[test]
fn every_row_of_a_file_goes_with_it() {
    let mut f = open_with(unasked());
    fs::write(
        f.work.join("lines.txt"),
        "raven one\nraven two\nraven three\n",
    )
    .unwrap();
    fs::write(f.work.join("more.txt"), "raven four\n").unwrap();
    search_inside(&mut f.s, "*.txt", "raven", false);
    f.s.command(ids::SEARCH_RESULTS_HERE);
    let rows = list(&f.s).len();
    go(&mut f.s, "lines.txt");
    let of_file = labels(&f.s).iter().filter(|l| *l == "lines.txt").count();
    f.s.key("delete");
    assert!(!f.work.join("lines.txt").exists());
    assert_eq!(list(&f.s).len(), rows - of_file);
    assert!(!labels(&f.s).contains(&"lines.txt".to_owned()));
}

#[test]
fn a_file_that_failed_or_was_skipped_keeps_its_row() {
    let mut f = listed(settings(), "*.txt");
    let before = f.beneath();
    f.s.key("ctrl+a");
    f.s.key("delete");
    f.s.key_quiet("y");
    let job = ran(&mut f.s);
    let at = |name: &str| place(&f.work.join(name));
    let mut report = JobReport::new(job, JobKind::Trash);
    report.done = vec![at(TEXTS[0]), at(TEXTS[1])];
    report.failed = vec![(at(TEXTS[2]), "another program has it open".to_owned())];
    report.skipped = vec![(at(TEXTS[3]), "it is not there".to_owned())];
    let effects = f.s.app.handle(AppEvent::JobFinished(Box::new(report)));
    let said = f.s.run(effects);
    let mut left = labels(&f.s);
    left.sort();
    assert_eq!(left, [TEXTS[2], TEXTS[3]], "{said:?}");
    let after = f.beneath();
    assert_eq!((after.1, after.2), (before.1, before.2), "nothing marked");
}

/// Photos and notes.txt marked, the cursor on Photos, and their Move asked
/// for and not carried out.
fn moving_a_folder() -> (Fixture, JobReport) {
    let mut f = listed(settings(), "name Photos or name notes.txt");
    mark(&mut f.s, &["notes.txt", "Photos"]);
    go(&mut f.s, "Photos");
    f.s.key("f6");
    f.s.key_quiet("y");
    let job = ran(&mut f.s);
    (f, JobReport::new(job, JobKind::Move))
}

/// A Move cut short: its end line alone is said, and every row, mark and
/// the cursor stay.
fn every_row_stays(f: &mut Fixture, report: JobReport, line: &str) {
    let (rows, beneath) = (labels(&f.s), f.beneath());
    let effects = f.s.app.handle(AppEvent::JobFinished(Box::new(report)));
    let said = f.s.run(effects);
    assert_eq!(labels(&f.s), rows, "{said:?}");
    assert_eq!(said, [line]);
    assert_eq!(on(&f.s), "Photos");
    assert_eq!(list(&f.s).selected_count(), 2);
    let after = f.beneath();
    assert_eq!((after.1, after.2), (beneath.1, beneath.2));
}

/// A folder that goes to another drive, or onto a folder of its name, is
/// first made there, and that step says the folder is done. Cancelled
/// then, the folder is still in its place, so its row stays.
#[test]
fn a_cancelled_move_keeps_every_row() {
    let (mut f, mut report) = moving_a_folder();
    report.done = vec![place(&f.work.join("Photos"))];
    report.cancelled = true;
    every_row_stays(&mut f, report, "Move cancelled: 1 done.");
    f.no_file_touched();
}

#[test]
fn a_move_stopped_at_its_first_failure_keeps_every_row() {
    let (mut f, mut report) = moving_a_folder();
    report.done = vec![place(&f.work.join("Photos"))];
    let notes = place(&f.work.join("notes.txt"));
    report.failed = vec![(notes, "another program has it open".to_owned())];
    report.stopped = true;
    let line = "Move stopped at the first error: 1 done.";
    every_row_stays(&mut f, report, line);
    f.no_file_touched();
}

/// A file that did go before the cancel keeps its row and its mark: the
/// next command names it, and goes on once it is unmarked.
#[test]
fn a_file_that_went_before_the_cancel_is_named_by_the_next_command() {
    let (mut f, mut report) = moving_a_folder();
    let to = f.dir.path().join("out").join("notes.txt");
    fs::rename(f.work.join("notes.txt"), to).unwrap();
    report.done = ["notes.txt", "Photos"]
        .map(|n| place(&f.work.join(n)))
        .into();
    report.cancelled = true;
    every_row_stays(&mut f, report, "Move cancelled: 2 done.");
    let line = "1 of 2 is gone. Nothing was done. First: notes.txt.";
    assert_eq!(f.s.key("f6"), [line]);
    assert!(f.work.join("Photos").exists());
    go(&mut f.s, "notes.txt");
    f.s.key("space");
    f.s.key("f6");
    let (text, _) = question(&f.s).expect("a question");
    assert!(text.starts_with("Move 1 item to out"), "{text}");
}

/// A trash step is done only when its file is in the trash, so what went
/// before the cancel leaves the list, and the rest stays.
#[test]
fn a_cancelled_trash_takes_only_the_rows_of_what_went() {
    let mut f = listed(settings(), "*.txt");
    let all = labels(&f.s);
    f.s.key("ctrl+a");
    f.s.key("delete");
    f.s.key_quiet("y");
    let job = ran(&mut f.s);
    let mut report = JobReport::new(job, JobKind::Trash);
    report.done = all[..2].iter().map(|n| place(&f.work.join(n))).collect();
    report.cancelled = true;
    let effects = f.s.app.handle(AppEvent::JobFinished(Box::new(report)));
    let said = f.s.run(effects);
    assert_eq!(labels(&f.s), all[2..], "{said:?}");
    assert_eq!(said.len(), 1, "{said:?}");
    let line = format!("Move to the trash cancelled: 2 done. {}, ", all[2]);
    assert!(said[0].starts_with(&line), "{said:?}");
}

/// The failed file is in the folder beneath, whose marks a job clears and
/// sets when it began there: never one that began on the list, though he
/// left the list meanwhile.
#[test]
fn the_folder_beneath_keeps_its_marks_also_when_the_list_is_left() {
    for leave in [false, true] {
        for key in KEYS {
            let mut f = listed(settings(), "*.txt");
            let before = f.beneath();
            go(&mut f.s, "notes.txt");
            f.s.key(key);
            f.s.key_quiet("y");
            let job = ran(&mut f.s);
            if leave {
                f.s.key("backspace");
                assert!(!shows(&f.s, Side::Left));
            }
            let kind = [JobKind::Copy, JobKind::Move, JobKind::Trash]
                [KEYS.iter().position(|k| *k == key).unwrap()];
            let mut report = JobReport::new(job, kind);
            let notes = place(&f.work.join("notes.txt"));
            report.failed = vec![(notes, "another program has it open".to_owned())];
            let effects = f.s.app.handle(AppEvent::JobFinished(Box::new(report)));
            let said = f.s.run(effects);
            assert_eq!(said.len(), 1, "{key}, left {leave}: {said:?}");
            assert!(
                said[0].contains(" had 1 failure: 0 done."),
                "never silent: {said:?}"
            );
            assert_eq!(f.beneath(), before, "{key}, left {leave}");
        }
    }
}

/// Retry from the list, over the list: the marks beneath stay too.
#[test]
fn a_retry_over_the_list_keeps_the_marks_beneath() {
    let mut f = listed(settings(), "*.txt");
    let before = f.beneath();
    go(&mut f.s, "notes.txt");
    f.s.key("f5");
    f.s.key_quiet("y");
    let job = ran(&mut f.s);
    let mut report = JobReport::new(job, JobKind::Copy);
    let notes = place(&f.work.join("notes.txt"));
    report.failed = vec![(notes, "another program has it open".to_owned())];
    let effects = f.s.app.handle(AppEvent::JobFinished(Box::new(report)));
    f.s.run(effects);
    f.s.command(ids::JOBS_RETRY_FAILED);
    assert!(question(&f.s).is_some(), "a retry asks");
    let said = f.s.key("y");
    assert_eq!(said.last().unwrap(), "Copy finished: 1 done.");
    assert_eq!(f.beneath(), before);
}

#[test]
fn the_end_line_is_said_wherever_he_is() {
    type Where = fn(&mut Session);
    let places: [(&str, Where); 4] = [
        ("the other panel", |s| {
            s.key("tab");
        }),
        ("the folder", |s| {
            s.key("backspace");
        }),
        ("swapped, and in the other", |s| {
            s.command(ids::SWAP_PANELS);
            if shows(s, s.app.active_side()) {
                s.key("tab");
            }
        }),
        ("a new search", |s| {
            s.key("tab");
            search(s, "*.zzz");
        }),
    ];
    for (what, there) in places {
        let mut f = listed(settings(), "*.txt");
        go(&mut f.s, "notes.txt");
        f.s.key("delete");
        f.s.key_quiet("y");
        let job = ran(&mut f.s);
        there(&mut f.s);
        let said = finished(&mut f, job, JobKind::Trash, &["notes.txt"]);
        assert_eq!(said, [TRASHED], "{what}");
    }
}

/// The dialog's own jobs leave its rows as they did before this lane.
#[test]
fn a_job_from_the_dialog_removes_no_row() {
    let mut f = open_with(unasked());
    search(&mut f.s, "*.txt");
    f.s.key("ctrl+a");
    f.s.key("delete");
    assert_eq!(f.trash.count(), 4);
    let Some(Dialog::Choose { list, .. }) = f.s.dialog() else {
        panic!("the dialog stays");
    };
    assert_eq!(list.len(), 4);
}

// ---- No trash there ----

#[test]
fn files_with_no_trash_ask_to_be_deleted_and_their_rows_leave_too() {
    let mut f = listed(unasked(), "*.txt");
    f.trash.none_in(&f.work);
    let before = f.beneath();
    go(&mut f.s, "notes.txt");
    f.s.key("delete");
    let (text, _) = question(&f.s).expect("the gate's question");
    assert!(f.work.join("notes.txt").exists(), "{text}");
    let said = f.s.key("y");
    assert!(!f.work.join("notes.txt").exists(), "{said:?}");
    assert!(!labels(&f.s).contains(&"notes.txt".to_owned()), "{said:?}");
    let after = f.beneath();
    assert_eq!((after.1, after.2), (before.1, before.2));
    // No leaves the file and its row.
    let next = on(&f.s);
    f.s.key("delete");
    f.s.key("n");
    assert!(f.work.join(&next).exists());
    assert!(labels(&f.s).contains(&next));
}

/// The question for files with no trash comes before any other: the list
/// is looked at before it, too.
#[test]
fn files_with_no_trash_are_not_asked_about_once_the_list_is_left() {
    let mut f = listed(unasked(), "*.txt");
    f.trash.none_in(&f.work);
    go(&mut f.s, "notes.txt");
    let check = waiting(&mut f.s, "delete");
    let effects = f.s.app.handle(answer_event(&check, &[]));
    f.s.run_quiet(effects);
    let said = f.s.command(ids::SWITCH_PANEL);
    assert!(said.contains(&STOPPED.to_owned()), "{said:?}");
    assert_eq!(f.s.dialog(), None);
    f.no_file_touched();
}

/// A marked folder and a marked file in it, moved or trashed together.
#[test]
fn a_folder_and_a_file_in_it_go_together_and_nothing_is_lost() {
    for key in KEYS {
        let mut f = listed(unasked(), "name Photos or name crow.jpg");
        assert_eq!(list(&f.s).len(), 2, "{:?}", labels(&f.s));
        let crow = fs::read(f.work.join("Photos").join("crow.jpg")).unwrap();
        f.s.key("ctrl+a");
        let mut said = f.s.key(key);
        if f.s.dialog().is_some() {
            said.extend(f.s.key("escape"));
        }
        let there = f.dir.path().join("out").join("Photos").join("crow.jpg");
        match key {
            "delete" => assert!(f.trash.count() >= 1, "{said:?}"),
            _ => assert_eq!(fs::read(there).unwrap(), crow, "{key}: {said:?}"),
        }
        let here = f.work.join("Photos").join("crow.jpg").exists();
        assert_eq!(here, key == "f5", "{key}: {said:?}");
        // The file went with its folder, so its own step fails in words,
        // and both rows stay (docs/known-limits.md).
        assert_eq!(list(&f.s).len(), 2, "{key}: {said:?}");
        let failed = said.last().unwrap().contains(" had 1 failure: 1 done.");
        assert_eq!(failed, key != "f5", "{key}: {said:?}");
    }
}

// ---- Where a copy goes ----

/// Lists something in the right panel over `out`: a trash listing the test
/// makes up, so no trash is read.
fn list_on_the_right(f: &mut Fixture) {
    f.s.key("tab");
    quiet(&mut f.s, ids::TRASH_BROWSE_HERE);
    f.s.app.take_requests();
    let item = TrashedItem::new(TrashId::new("one"), place(&f.work.join("old.txt")), None);
    let effects = f.s.app.handle(AppEvent::TrashListed(Ok(vec![item])));
    f.s.run_quiet(effects);
    f.s.app.take_requests();
    assert!(f.s.app.panel(Side::Right).shows_list());
    f.s.key("tab");
    assert!(shows(&f.s, Side::Left));
}

#[test]
fn a_folder_hidden_under_the_other_list_is_named_and_asked_about() {
    for key in ["f5", "f6"] {
        // Also with the question turned off.
        for settings in [settings(), unasked()] {
            let mut f = listed(settings, "*.txt");
            list_on_the_right(&mut f);
            go(&mut f.s, "notes.txt");
            f.s.key(key);
            let (text, listing) = question(&f.s).expect("a question");
            let verb = if key == "f5" { "Copy" } else { "Move" };
            let start = format!("{verb} 1 item to out, under the list");
            fits(&text, &start);
            let row = format!("Under the list: {}", f.dir.path().join("out").display());
            assert_eq!(listing[0], row);
            f.no_file_touched();
            f.s.key("y");
            assert_eq!(out(&f), ["notes.txt"], "{key}");
        }
    }
}

/// Ruling N: the other panel shows the very folder the file is in.
#[test]
fn a_copy_or_a_move_into_a_files_own_folder_loses_nothing() {
    for key in ["f5", "f6"] {
        for (settings, asks) in [(settings(), true), (unasked(), false)] {
            let mut f = listed(settings, "*.txt");
            let work = place(&f.work);
            f.s.key("tab");
            let to = Command::new(ids::GO_PATH).with_arg("place", ArgValue::Place(work));
            f.s.run_command(to);
            f.s.key("tab");
            let words = fs::read(f.work.join("notes.txt")).unwrap();
            go(&mut f.s, "notes.txt");
            let mut said = f.s.key(key);
            if asks && question(&f.s).is_some() {
                said.extend(f.s.key("y"));
            }
            assert_eq!(fs::read(f.work.join("notes.txt")).unwrap(), words);
            assert_eq!(f.trash.count(), 0, "{key}: {said:?}");
            assert_eq!(names_in(&f.work).len(), 8, "{key}: {said:?}");
            assert!(!said.is_empty(), "{key}: never silent");
            let word = if key == "f5" { "copy" } else { "move" };
            let line = format!("Nothing to {word}: notes.txt, Same file: notes.txt.");
            assert!(said.last().unwrap().starts_with(&line), "{key}: {said:?}");
            assert!(
                labels(&f.s).contains(&"notes.txt".to_owned()),
                "{key}: the file is there, so its row stays: {said:?}"
            );
        }
    }
}

/// Two results of one name from two folders, moved or copied together:
/// the second is asked about, never written over the first.
#[test]
fn two_files_of_one_name_never_land_on_each_other() {
    for key in ["f5", "f6"] {
        let mut f = listed(unasked(), "report.pdf");
        fs::write(f.work.join("Backup").join("report.pdf"), b"backup, long").unwrap();
        assert_eq!(list(&f.s).len(), 2);
        f.s.key("ctrl+a");
        let mut said = f.s.key(key);
        if said.iter().any(|l| l.contains("Press again")) {
            f.s.clock.advance(2);
            said.extend(f.s.key(key));
        }
        let line = "Name taken: report.pdf";
        assert_eq!(said.last().unwrap(), line, "{key}: {said:?}");
        assert_eq!(out(&f), ["report.pdf"], "{key}: the first alone");
        let first = fs::read(f.dir.path().join("out").join("report.pdf")).unwrap();
        // Escape skips it: its file and its row stay.
        f.s.key("escape");
        let now = fs::read(f.dir.path().join("out").join("report.pdf")).unwrap();
        assert_eq!(now, first, "{key}");
        let here = f.work.join("report.pdf").exists();
        let backup = f.work.join("Backup").join("report.pdf").exists();
        assert_eq!((here && backup, here || backup), (key == "f5", true));
        let left = if key == "f5" { 2 } else { 1 };
        assert_eq!(list(&f.s).len(), left, "{key}: {:?}", labels(&f.s));
    }
}

// ---- Archives ----

/// The results of a search inside archives, in the left panel.
fn inside(expression: &str) -> (tempfile::TempDir, std::path::PathBuf, Session) {
    let dir = temp();
    let demo = demo(dir.path());
    let (registry, _) = registry_with_trash(&dir.path().join("bin"));
    let (left, right) = (place(&demo), place(&demo.join("out")));
    let mut s = Session::open(left, right, registry, Setup::default());
    search_inside(&mut s, expression, "", true);
    s.command(ids::SEARCH_RESULTS_HERE);
    assert!(shows(&s, Side::Left));
    (dir, demo, s)
}

#[test]
fn a_member_is_copied_out_and_never_moved() {
    let (_dir, demo, mut s) = inside("a.txt");
    let zip = fs::read(demo.join("course.zip")).unwrap();
    let line = "Archives are read only here. Use Pack to make a new one.";
    assert_eq!(s.key("f6"), [line]);
    assert_eq!(s.dialog(), None);
    s.key("f5");
    assert!(question(&s).unwrap().0.starts_with("Unpack "));
    let said = s.key("y");
    assert!(said.last().unwrap().starts_with("Unpack finished: 1 done"));
    assert_eq!(names_in(&demo.join("out")), ["a.txt"]);
    assert_eq!(list(&s).len(), 1, "a copy removes no row");
    assert_eq!(fs::read(demo.join("course.zip")).unwrap(), zip);
}

#[test]
fn a_member_moved_to_the_trash_takes_its_row_along() {
    let (_dir, demo, mut s) = inside("name a.txt or name d.txt");
    let zip = fs::read(demo.join("course.zip")).unwrap();
    go(&mut s, "a.txt");
    s.key("delete");
    assert!(question(&s).unwrap().0.starts_with("Remove a.txt from"));
    s.key("n");
    assert_eq!(fs::read(demo.join("course.zip")).unwrap(), zip);
    assert_eq!(list(&s).len(), 2, "No keeps the row");
    s.key("delete");
    let said = s.key("y");
    let end = said.last().unwrap();
    assert!(end.starts_with("Removed a.txt from course.zip"), "{end}");
    assert!(end.contains(" d.txt, "), "the row now focused: {end}");
    assert_eq!(labels(&s), ["d.txt"]);
    assert_ne!(fs::read(demo.join("course.zip")).unwrap(), zip);
}

#[test]
fn a_member_job_looks_at_the_list_when_its_plan_arrives() {
    for (key, id, line) in [
        ("f5", ids::SWITCH_PANEL, STOPPED),
        ("delete", ids::SWITCH_PANEL, STOPPED),
        ("delete", ids::SEARCH_REMOVE_ROW, CHANGED),
    ] {
        let (_dir, demo, mut s) = inside("name a.txt or name d.txt");
        let zip = fs::read(demo.join("course.zip")).unwrap();
        let check = waiting(&mut s, key);
        let effects = s.app.handle(answer_event(&check, &[]));
        s.run_quiet(effects);
        let said = s.command(id.clone());
        assert!(said.contains(&line.to_owned()), "{key}, {id}: {said:?}");
        assert_eq!(question(&s), None);
        assert!(names_in(&demo.join("out")).is_empty());
        assert_eq!(fs::read(demo.join("course.zip")).unwrap(), zip);
    }
}

/// The first Delete of a member ends while the second asks: Yes to the
/// second changes nothing.
#[test]
fn a_member_job_looks_at_the_list_at_yes() {
    for key in ["f5", "delete"] {
        let (_dir, demo, mut s) = inside("name a.txt or name d.txt");
        let zip = fs::read(demo.join("course.zip")).unwrap();
        mark(&mut s, &["a.txt"]);
        go(&mut s, "a.txt");
        s.key("delete");
        s.key_quiet("y");
        let asked = s.app.take_requests();
        let job = asked.into_iter().find_map(|r| match r {
            Request::RunArchive(plan) => Some(plan.job()),
            _ => None,
        });
        s.key(key);
        assert!(question(&s).is_some(), "{key}");
        let report = JobReport::new(job.expect("a run"), JobKind::Rewrite);
        let effects = s.app.handle(AppEvent::JobFinished(Box::new(report)));
        s.run(effects);
        let said = s.key("y");
        assert!(said.contains(&CHANGED.to_owned()), "{key}: {said:?}");
        assert!(names_in(&demo.join("out")).is_empty(), "{key}");
        assert_eq!(fs::read(demo.join("course.zip")).unwrap(), zip, "{key}");
    }
}

#[test]
fn a_copy_into_a_zip_removes_no_row_and_leaves_the_folder_beneath() {
    let mut f = listed(settings(), "*.txt");
    let demo = demo(f.dir.path());
    let zip = place(&demo.join("course.zip")).into_archive();
    f.s.key("tab");
    f.s.run_command(Command::new(ids::GO_PATH).with_arg("place", ArgValue::Place(zip)));
    f.s.key("tab");
    let before = f.beneath();
    go(&mut f.s, TEXTS[2]);
    // A move into an archive is refused before anything is read.
    let line = "Archives are read only here. Use Pack to make a new one.";
    assert_eq!(f.s.key("f6"), [line]);
    let said = f.s.key("f5");
    assert!(question(&f.s).is_some(), "{said:?} {:?}", f.s.dialog());
    f.s.key("y");
    assert_eq!(list(&f.s).len(), 4, "every row stays");
    assert_eq!(on(&f.s), TEXTS[2]);
    assert_eq!(f.beneath(), before);
    assert!(f.work.join(TEXTS[2]).exists());
}

// ---- Undo, and what stays refused ----

#[test]
fn undo_is_refused_over_the_list_and_runs_once_it_is_left() {
    let mut f = listed(unasked(), "*.txt");
    go(&mut f.s, "notes.txt");
    f.s.key("delete");
    assert_eq!(f.trash.count(), 1);
    let line = "Undo is not run over a list. Leave it first.";
    assert_eq!(f.s.command(ids::UNDO), [line]);
    assert_eq!(through_palette(&mut f.s, &ids::UNDO), [line]);
    fits(line, "Undo is not run over a list.");
    assert_eq!(f.trash.count(), 1, "nothing came back");
    // The list's job is undone as the dialog's is.
    f.s.key("escape");
    f.s.command(ids::UNDO);
    if question(&f.s).is_some() {
        f.s.key("y");
    }
    assert!(f.work.join("notes.txt").exists());
    assert_eq!(f.trash.count(), 0);
    assert_eq!(names_in(&f.work).len(), 8);
}

#[test]
fn a_job_from_the_list_records_the_undo_the_dialogs_job_records() {
    let undone = |panel: bool| {
        let mut f = open_with(unasked());
        search(&mut f.s, "notes*");
        if panel {
            f.s.command(ids::SEARCH_RESULTS_HERE);
        }
        f.s.key("f6");
        assert_eq!(out(&f), ["notes.txt"]);
        f.s.key("escape");
        let mut said = f.s.command(ids::UNDO);
        if question(&f.s).is_some() {
            said.extend(f.s.key("y"));
        }
        (said, out(&f), names_in(&f.work))
    };
    assert_eq!(undone(true), undone(false));
}

#[test]
fn what_has_no_guards_here_stays_refused_with_marks_set() {
    let mut f = listed(unasked(), "*.txt");
    f.s.key("ctrl+a");
    let before = f.beneath();
    for id in [
        ids::DELETE_PERMANENTLY,
        ids::EDIT,
        ids::SEARCH_LOCKED,
        ids::FIND,
        ids::SAVE_AS_COLLECTION,
        ids::COLLECT,
        ids::RENAME,
        ids::MAKE_FOLDER,
        ids::CLIPBOARD_PASTE,
        ids::RUN_COMMAND,
        ids::PACK,
        ids::UNPACK,
        ids::MAKE_LINK,
        ids::SPLIT,
        ids::JOIN,
        ids::CONVERT,
        ids::VIEWER_HEX,
        ids::VIEW_PICTURE,
        ids::COPY_TO,
        ids::MOVE_TO,
        ids::DUPLICATE,
    ] {
        f.s.app.take_requests();
        let said = quiet(&mut f.s, id.clone());
        assert_eq!(said.len(), 1, "{id}: {said:?}");
        assert_eq!(f.s.dialog(), None, "{id}");
        assert!(f.s.app.take_requests().is_empty(), "{id}");
    }
    for key in ["f4", "shift+delete"] {
        assert_eq!(f.s.key(key), [ROW], "{key}");
    }
    assert_eq!(f.beneath(), before);
    assert_eq!(list(&f.s).selected_count(), 4);
    f.no_file_touched();
}
