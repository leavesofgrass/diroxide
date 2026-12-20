//! The step helper's own tests (`steps.rs`): the decision of which
//! threads are due a report and its words, driven with made-up times, and
//! a real watcher with a short threshold and a sink the test reads. A test
//! that waits for a report polls with a long deadline and ends as soon as
//! it comes; a test that asserts silence uses a limit far above any stall,
//! or starts the watcher only after the thread has ended. In the usual
//! case each test ends within half a second.

use std::sync::{Arc, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use crate::steps::{Board, TIMING, Timing, step, step_on, watch};

const QUIET: Duration = Duration::from_secs(30);
const REPEAT: Duration = Duration::from_secs(30);

fn named(name: &str) -> impl FnOnce() -> String + '_ {
    move || name.to_owned()
}

#[test]
fn nothing_is_due_before_the_threshold_and_a_thread_is_due_at_it() {
    let start = Instant::now();
    let mut board = Board::default();
    board.step(1, named("a_test"), "settle begins", start);
    let early = start + QUIET - Duration::from_millis(1);
    assert!(board.due(early, QUIET, REPEAT).is_empty());
    let reports = board.due(start + QUIET, QUIET, REPEAT);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert!(
        reports[0].starts_with("No new step for 30 s. Last: step 1, settle begins.\n"),
        "{}",
        reports[0]
    );
}

#[test]
fn a_new_step_resets_the_wait() {
    let start = Instant::now();
    let mut board = Board::default();
    board.step(1, named("a_test"), "start", start);
    let later = start + Duration::from_secs(20);
    board.step(1, named("a_test"), "settle begins", later);
    assert!(board.due(start + QUIET, QUIET, REPEAT).is_empty());
    let reports = board.due(later + QUIET, QUIET, REPEAT);
    assert_eq!(reports.len(), 1);
    assert!(reports[0].contains("Last: step 2, settle begins."));
}

#[test]
fn the_repeat_comes_after_the_repeat_time_and_not_before() {
    let start = Instant::now();
    let mut board = Board::default();
    board.step(1, named("a_test"), "press down", start);
    let first = start + QUIET;
    assert_eq!(board.due(first, QUIET, REPEAT).len(), 1);
    assert!(board.due(first, QUIET, REPEAT).is_empty());
    let almost = first + REPEAT - Duration::from_millis(1);
    assert!(board.due(almost, QUIET, REPEAT).is_empty());
    let again = board.due(first + REPEAT, QUIET, REPEAT);
    assert_eq!(again.len(), 1);
    assert!(
        again[0].starts_with("No new step for 60 s."),
        "{}",
        again[0]
    );
    // A new step after a report starts the wait again.
    let moved = first + REPEAT + Duration::from_secs(1);
    board.step(1, named("a_test"), "settle after", moved);
    assert!(
        board
            .due(moved + Duration::from_secs(1), QUIET, REPEAT)
            .is_empty()
    );
}

#[test]
fn the_first_line_carries_its_meaning_in_forty_characters() {
    let start = Instant::now();
    let mut board = Board::default();
    for words in ["temp", "app", "start", "settle begins"] {
        board.step(7, named("group_colors::a_test"), words, start);
    }
    let reports = board.due(start + QUIET, QUIET, REPEAT);
    let report = &reports[0];
    let lines: Vec<&str> = report.lines().collect();
    assert!(lines.len() <= 3, "{report}");
    let head: String = lines[0].chars().take(40).collect();
    // The meaning, the stillness and the last step's number, inside the
    // 40 cells of one Braille line.
    assert!(
        head.starts_with("No new step for 30 s. Last: step 4,"),
        "{head}"
    );
    assert!(lines[0].is_ascii());
}

#[test]
fn the_report_names_the_test_and_the_two_steps_before_the_last_in_order() {
    let start = Instant::now();
    let mut board = Board::default();
    for words in ["temp", "app", "start", "settle begins"] {
        board.step(7, named("group_colors::a_test"), words, start);
    }
    let reports = board.due(start + QUIET, QUIET, REPEAT);
    let lines: Vec<&str> = reports[0].lines().collect();
    assert_eq!(
        lines,
        [
            "No new step for 30 s. Last: step 4, settle begins.",
            "Test: group_colors::a_test.",
            "Before it: step 2, app; step 3, start.",
        ]
    );
}

#[test]
fn a_first_step_has_no_step_before_it_and_an_ended_thread_is_forgotten() {
    let start = Instant::now();
    let mut board = Board::default();
    assert!(board.step(3, named("main thread"), "temp", start));
    assert!(!board.step(3, named("never asked"), "app", start));
    board.step(4, named("other"), "temp", start);
    let reports = board.due(start + QUIET, QUIET, REPEAT);
    assert_eq!(reports.len(), 2);
    assert!(reports[0].contains("Test: main thread."), "{}", reports[0]);
    assert!(
        reports[1].ends_with("No step before it.\n"),
        "{}",
        reports[1]
    );
    board.end(3);
    assert_eq!(board.threads(), 1);
}

/// A board, a real watcher on it that looks every 10 ms and reports a
/// thread still for `quiet`, and what the watcher wrote.
fn watched(quiet: Duration) -> (Arc<Mutex<Board>>, Arc<Mutex<Vec<String>>>) {
    let board = Arc::new(Mutex::new(Board::default()));
    let seen = watcher_on(&board, quiet);
    (board, seen)
}

/// Starts a real watcher on `board` that looks every 10 ms and reports a
/// thread still for `quiet`; what it writes lands in the returned list.
fn watcher_on(board: &Arc<Mutex<Board>>, quiet: Duration) -> Arc<Mutex<Vec<String>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&seen);
    watch(
        Arc::downgrade(board),
        Timing {
            every: Duration::from_millis(10),
            quiet,
            repeat: quiet,
        },
        Box::new(move |report| {
            sink.lock().unwrap().push(report.to_owned());
            true
        }),
    );
    seen
}

#[test]
fn a_real_watcher_reports_a_thread_that_names_a_step_and_then_sleeps() {
    let (board, seen) = watched(Duration::from_millis(100));
    let on = Arc::clone(&board);
    // The stuck thread waits until the test has seen the report, however
    // late a loaded machine wakes the watcher.
    let (release, wait) = mpsc::channel::<()>();
    let stuck = thread::Builder::new()
        .name("a_sleeping_test".to_owned())
        .spawn(move || {
            step_on(&on, "settle begins");
            let _ = wait.recv();
        })
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    let first = loop {
        if let Some(report) = seen.lock().unwrap().first() {
            break report.clone();
        }
        assert!(
            Instant::now() < deadline,
            "no report from the watcher within 10 seconds"
        );
        thread::sleep(Duration::from_millis(10));
    };
    release.send(()).unwrap();
    stuck.join().unwrap();
    assert!(first.starts_with("No new step for "), "{first}");
    assert!(first.contains("Last: step 1, settle begins."), "{first}");
    assert!(first.contains("Test: a_sleeping_test."), "{first}");
}

#[test]
fn a_real_watcher_stays_silent_for_a_thread_that_keeps_naming_steps() {
    // A quiet limit far above any stall a loaded machine makes between two
    // steps: a false report would need one of 5 seconds.
    let (board, seen) = watched(Duration::from_secs(5));
    let on = Arc::clone(&board);
    thread::spawn(move || {
        for _ in 0..20 {
            step_on(&on, "press down");
            thread::sleep(Duration::from_millis(10));
        }
    })
    .join()
    .unwrap();
    let seen = seen.lock().unwrap();
    assert!(seen.is_empty(), "{seen:?}");
}

#[test]
fn a_real_watcher_stays_silent_after_the_thread_has_ended() {
    // The thread names its step and ends before any watcher looks, so how
    // fast it ends cannot matter: its record must be gone at the join, and
    // a real watcher started after it, with a short limit, says nothing.
    let board = Arc::new(Mutex::new(Board::default()));
    let on = Arc::clone(&board);
    thread::spawn(move || step_on(&on, "temp")).join().unwrap();
    assert_eq!(board.lock().unwrap().threads(), 0);
    let seen = watcher_on(&board, Duration::from_millis(50));
    thread::sleep(Duration::from_millis(200));
    let seen = seen.lock().unwrap();
    assert!(seen.is_empty(), "{seen:?}");
}

#[test]
fn the_process_watcher_waits_thirty_seconds_and_a_step_prints_nothing() {
    assert_eq!(TIMING.every, Duration::from_secs(5));
    assert_eq!(TIMING.quiet, Duration::from_secs(30));
    assert_eq!(TIMING.repeat, Duration::from_secs(30));
    // The process's own board and watcher: naming steps returns at once
    // and writes nothing, here and on a thread of its own.
    step("first");
    step("second");
    thread::spawn(|| step("on a thread")).join().unwrap();
}
