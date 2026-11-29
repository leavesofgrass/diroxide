//! Waiting for the owner and losing the phone: the permission screen as
//! the host's waiting state, the lost line, and a phone another program
//! holds.

use serde_json::json;

use crate::phones::{Bench, Fault, Op, Shape, words};
use diro_mtp::lines;
use diro_mtp::phone::Kind;

#[test]
fn a_locked_phone_asks_the_owner_once_and_goes_on_when_unlocked() {
    let bench = Bench::new();
    let shape = Shape::new("Pixel 7", "made-up-serial-0201");
    let (rigged, _) = bench.plug(1, &shape);
    // A locked phone shows no storage, three times over.
    for n in 1..=3 {
        rigged.rig(Op::Storages, n, Fault::Empty);
    }
    bench
        .call(
            "provider/connect",
            json!({"place": "mtp://pixel-7/", "interactive": true}),
        )
        .unwrap();
    let states: Vec<(String, String)> = bench
        .out
        .notes("$/progress")
        .iter()
        .filter_map(|p| {
            p["value"]["state"].as_str().map(|s| {
                (
                    s.to_owned(),
                    p["value"]["message"].as_str().unwrap_or("").to_owned(),
                )
            })
        })
        .collect();
    assert_eq!(
        states,
        [
            ("waiting_for_user".to_owned(), lines::UNLOCK.to_owned()),
            ("running".to_owned(), String::new()),
        ]
    );
    assert_eq!(lines::cells(lines::UNLOCK), 40);
    assert_eq!(bench.names("mtp://pixel-7/"), ["internal-shared-storage"]);
}

#[test]
fn a_phone_that_stays_locked_is_said_in_words() {
    let bench = Bench::new();
    let shape = Shape::new("Pixel 7", "made-up-serial-0202");
    let (rigged, _) = bench.plug(1, &shape);
    for n in 1..=200 {
        rigged.rig(Op::Storages, n, Fault::Empty);
    }
    let error = bench
        .call("provider/connect", json!({"place": "mtp://pixel-7/"}))
        .unwrap_err();
    assert_eq!(words(&error), lines::STILL_LOCKED);
}

#[test]
fn an_unplugged_phone_is_lost_with_its_reason_and_opens_again() {
    let bench = Bench::new();
    let shape = Shape::new("Pixel 7", "made-up-serial-0203");
    let (rigged, _) = bench.plug(1, &shape);
    bench.names("mtp://pixel-7/internal-shared-storage");
    rigged.rig(Op::List, 1, Fault::Error(Kind::Disconnected));
    assert!(
        bench
            .names_result("mtp://pixel-7/internal-shared-storage")
            .is_err()
    );
    let lost = bench.out.notes("provider/lost");
    assert_eq!(lost.len(), 1);
    assert_eq!(lost[0]["authority"], "mtp://pixel-7");
    assert_eq!(lost[0]["reason"], lines::LOST_UNPLUGGED);
    assert_eq!(lost[0]["final"], true);
    // Plugged in again: the next call opens it anew.
    let opened = bench.source.opened.lock().unwrap().len();
    bench.names("mtp://pixel-7/internal-shared-storage");
    assert_eq!(bench.source.opened.lock().unwrap().len(), opened + 1);
}

#[test]
fn another_program_holding_the_phone_is_said_in_words() {
    let bench = Bench::new();
    let shape = Shape::new("Pixel 7", "made-up-serial-0204");
    bench.plug(1, &shape);
    bench.source.devices.lock().unwrap()[0].open_error = Some(Kind::Exclusive);
    let error = bench.names_result("mtp://pixel-7/").unwrap_err();
    assert_eq!(words(&error), lines::EXCLUSIVE);
    assert_eq!(lines::cells(lines::EXCLUSIVE), 31);
}
