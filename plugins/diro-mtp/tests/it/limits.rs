//! The limits on a phone's stillness, over the rigged phone that holds a
//! chosen call: a wedged list, read and delete each answered in words
//! within the limit, the phone busy afterwards, and the late answer
//! changing nothing.

use std::time::{Duration, Instant};

use serde_json::json;

use crate::phones::{Bench, Fault, Op, Shape, words};
use diro_mtp::lines;

const ROOT: &str = "mtp://pixel-7/internal-shared-storage";

fn bench() -> (
    Bench,
    std::sync::Arc<crate::phones::Rigged>,
    Vec<std::path::PathBuf>,
) {
    let bench = Bench::new();
    let shape = Shape::new("Pixel 7", "made-up-serial-0101");
    let dirs = bench.prepare(&shape);
    std::fs::write(dirs[0].join("a.txt"), b"alpha").unwrap();
    std::fs::create_dir_all(dirs[0].join("DCIM")).unwrap();
    let (rigged, dirs) = bench.plug(1, &shape);
    // Open the phone and list the root first, so the wedge hits the call
    // the test means.
    bench.names(ROOT);
    (bench, rigged, dirs)
}

/// The fast limit and some room for the machine's load.
const WITHIN: Duration = Duration::from_millis(3000);

#[test]
fn a_wedged_listing_is_given_up_in_words() {
    let (bench, rigged, _) = bench();
    let release = rigged.hold(Op::List, 1);
    let began = Instant::now();
    let error = bench.names_result(&format!("{ROOT}/DCIM")).unwrap_err();
    assert!(began.elapsed() < WITHIN);
    assert_eq!(words(&error), lines::LISTING_STOPPED);
    drop(release);
}

#[test]
fn a_wedged_read_is_given_up_in_words_and_the_phone_is_busy_until_it_ends() {
    let (bench, rigged, _) = bench();
    let release = rigged.hold(Op::ReadRange, 1);
    let error = bench.read_all(&format!("{ROOT}/a.txt")).unwrap_err();
    assert_eq!(words(&error), lines::READING_STOPPED);
    assert_eq!(error.code, -32034, "the protocol's timed-out kind");
    // The next call is answered at once with the busy line.
    let began = Instant::now();
    let busy = bench.names_result(ROOT).unwrap_err();
    assert!(began.elapsed() < Duration::from_millis(500));
    assert_eq!(words(&busy), lines::BUSY);
    let places = bench.call("provider/places", json!({})).unwrap();
    assert_eq!(places["places"][0]["state"], lines::STATE_BUSY);
    // Released late, the stuck call ends; the mark clears.
    release.send(()).unwrap();
    let mut answered = false;
    for _ in 0..300 {
        if bench.names_result(ROOT).is_ok() {
            answered = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(answered);
}

#[test]
fn a_wedged_delete_never_says_it_failed_and_its_late_answer_changes_nothing() {
    let (bench, rigged, dirs) = bench();
    let release = rigged.hold(Op::Delete, 1);
    let began = Instant::now();
    let error = bench
        .call(
            "provider/remove",
            json!({"place": format!("{ROOT}/a.txt"), "recursive": false}),
        )
        .unwrap_err();
    assert!(began.elapsed() < WITHIN);
    assert_eq!(words(&error), lines::DELETE_MAY_FINISH);
    assert_eq!(lines::cells(&words(&error)), 39);
    let busy = bench
        .call(
            "provider/remove",
            json!({"place": format!("{ROOT}/a.txt"), "recursive": false}),
        )
        .unwrap_err();
    assert_eq!(words(&busy), lines::BUSY);
    assert_eq!(rigged.count(Op::Delete), 1, "nothing more was sent");
    release.send(()).unwrap();
    for _ in 0..300 {
        if !dirs[0].join("a.txt").exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // The stuck delete really finished late; the next listing says so,
    // from the phone, not from a cache.
    let mut names = Vec::new();
    for _ in 0..300 {
        if let Ok(found) = bench.names_result(ROOT) {
            names = found;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(names, ["DCIM"]);
}

#[test]
fn a_call_that_moves_is_never_cut_and_says_its_count() {
    let (bench, rigged, _) = bench();
    // Moves for longer than the stillness limit, a little at a time.
    rigged.rig(Op::List, 1, Fault::Drip(40, Duration::from_millis(20)));
    let names = bench.names(&format!("{ROOT}/DCIM"));
    assert!(names.is_empty());
    let said = bench.out.progress();
    assert!(
        said.iter()
            .any(|m| m.starts_with("Listing DCIM: ") && m.ends_with("so far")),
        "{said:?}"
    );
    for line in &said {
        assert!(lines::cells(line) <= 40, "{line}");
    }
}

#[test]
fn a_second_call_waits_its_turn_while_the_first_moves() {
    let (bench, rigged, _) = bench();
    rigged.rig(Op::List, 1, Fault::Drip(20, Duration::from_millis(20)));
    let bench = std::sync::Arc::new(bench);
    let first = {
        let bench = std::sync::Arc::clone(&bench);
        std::thread::spawn(move || bench.names_result(&format!("{ROOT}/DCIM")))
    };
    std::thread::sleep(Duration::from_millis(60));
    assert!(bench.names_result(ROOT).is_ok());
    assert!(first.join().unwrap().is_ok());
    assert!(
        bench
            .out
            .progress()
            .iter()
            .any(|m| m == lines::WAITING_TURN)
    );
}
