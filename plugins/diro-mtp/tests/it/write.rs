//! Writing to a phone: whole files through the write session, a replace in
//! the lead's order with a test for each step that fails and each that
//! wedges, cancelled and partial uploads, new folders, renames and
//! removes.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;

use crate::phones::{Bench, Fault, Op, Rigged, Shape, words};
use diro_mtp::lines;
use diro_mtp::phone::Kind;

const ROOT: &str = "mtp://pixel-7/internal-shared-storage";

fn bench() -> (Bench, Arc<Rigged>, PathBuf) {
    let bench = Bench::new();
    let shape = Shape::new("Pixel 7", "made-up-serial-0301");
    let dirs = bench.prepare(&shape);
    std::fs::write(dirs[0].join("old.txt"), b"the old words").unwrap();
    std::fs::create_dir_all(dirs[0].join("Full")).unwrap();
    std::fs::write(dirs[0].join("Full").join("inside.txt"), b"x").unwrap();
    std::fs::create_dir_all(dirs[0].join("Empty")).unwrap();
    let (rigged, dirs) = bench.plug(1, &shape);
    bench.names(ROOT);
    (bench, rigged, dirs[0].clone())
}

fn names_on_disk(dir: &std::path::Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

const NEW: &[u8] = b"the new words, longer than the old";

#[test]
fn a_new_file_goes_to_the_phone_whole_and_the_spool_is_emptied() {
    let (bench, _, dir) = bench();
    let body: Vec<u8> = (0..300_000).map(|i| (i % 13) as u8).collect();
    bench
        .write(&format!("{ROOT}/new.bin"), "fail", &body, true)
        .unwrap();
    assert_eq!(std::fs::read(dir.join("new.bin")).unwrap(), body);
    assert!(bench.spool_files().is_empty());
    assert_eq!(bench.read_all(&format!("{ROOT}/new.bin")).unwrap(), body);
}

#[test]
fn a_name_that_exists_is_refused_with_nothing_sent() {
    let (bench, rigged, dir) = bench();
    let error = bench
        .write(&format!("{ROOT}/OLD.TXT"), "fail", NEW, true)
        .unwrap_err();
    assert_eq!(error.code, -32011, "the protocol's exists error");
    assert_eq!(rigged.count(Op::Upload), 0);
    assert_eq!(
        std::fs::read(dir.join("old.txt")).unwrap(),
        b"the old words"
    );
}

#[test]
fn a_cancelled_write_leaves_nothing_on_the_phone_or_in_the_spool() {
    let (bench, rigged, dir) = bench();
    let before = names_on_disk(&dir);
    bench
        .write(&format!("{ROOT}/never.txt"), "fail", NEW, false)
        .unwrap();
    assert_eq!(rigged.count(Op::Upload), 0);
    assert_eq!(names_on_disk(&dir), before);
    assert!(bench.spool_files().is_empty());
}

#[test]
fn chunks_out_of_order_are_refused_in_words() {
    let (bench, rigged, _) = bench();
    let begun = bench
        .call(
            "provider/write_begin",
            json!({"place": format!("{ROOT}/x.txt"), "conflict": "fail", "transfer": "inline"}),
        )
        .unwrap();
    let id = begun["write_id"].as_str().unwrap();
    assert_eq!(begun["offset"], 0);
    let error = bench
        .call(
            "provider/write_chunk",
            json!({"write_id": id, "offset": 5, "data": "YWJj", "final": false}),
        )
        .unwrap_err();
    assert_eq!(words(&error), lines::OUT_OF_ORDER);
    assert!(bench.spool_files().is_empty());
    assert!(
        bench
            .call(
                "provider/write_end",
                json!({"write_id": id, "commit": true})
            )
            .is_err()
    );
    assert_eq!(rigged.count(Op::Upload), 0);
}

#[test]
fn a_name_too_long_is_refused_before_any_byte() {
    let (bench, rigged, _) = bench();
    let long = "a".repeat(255);
    let error = bench
        .write(&format!("{ROOT}/{long}"), "fail", NEW, true)
        .unwrap_err();
    assert_eq!(words(&error), lines::NAME_TOO_LONG);
    assert_eq!(rigged.count(Op::Upload), 0);
    let error = bench
        .call(
            "provider/create_dir",
            json!({"place": format!("{ROOT}/{long}"), "parents": false}),
        )
        .unwrap_err();
    assert_eq!(words(&error), lines::NAME_TOO_LONG);
}

#[test]
fn a_partial_upload_is_removed_by_its_handle_or_said_by_name() {
    let (bench, rigged, dir) = bench();
    rigged.rig(Op::Upload, 1, Fault::Partial(Kind::Io));
    let error = bench
        .write(&format!("{ROOT}/part.txt"), "fail", NEW, true)
        .unwrap_err();
    assert_eq!(words(&error), lines::UPLOAD_STOPPED_REMOVED);
    assert!(!dir.join("part.txt").exists());
    rigged.rig(Op::Upload, 1, Fault::Partial(Kind::Io));
    rigged.rig(Op::Delete, 1, Fault::Error(Kind::Refused));
    let error = bench
        .write(&format!("{ROOT}/part2.txt"), "fail", NEW, true)
        .unwrap_err();
    assert_eq!(words(&error), lines::partial_left("part2.txt"));
    assert_eq!(lines::cells(lines::PARTIAL_LEFT), 28);
}

#[test]
fn a_cancelled_upload_removes_its_partial_and_says_so() {
    let (bench, rigged, dir) = bench();
    rigged.rig(Op::Upload, 1, Fault::Partial(Kind::Cancelled));
    let error = bench
        .write(&format!("{ROOT}/c.txt"), "fail", NEW, true)
        .unwrap_err();
    assert_eq!(error.code, -32800);
    assert!(!dir.join("c.txt").exists());
    let said: Vec<String> = bench
        .out
        .notes("ui/announce")
        .iter()
        .map(|n| n["text"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(said, [lines::UPLOAD_CANCELLED_REMOVED]);
}

#[test]
fn the_hosts_cancel_during_the_send_stops_it_and_its_partial_is_removed() {
    let (bench, rigged, dir) = bench();
    // The send moves a while, then the phone keeps a partial file.
    rigged.rig(
        Op::Upload,
        1,
        Fault::SlowPartial(10, std::time::Duration::from_millis(20), Kind::Cancelled),
    );
    let begun = bench
        .call(
            "provider/write_begin",
            json!({"place": format!("{ROOT}/sent.txt"), "conflict": "fail", "transfer": "inline"}),
        )
        .unwrap();
    let id = begun["write_id"].as_str().unwrap().to_owned();
    bench
        .call(
            "provider/write_chunk",
            json!({"write_id": id, "offset": 0, "data": diroxide_plugins::base64::encode(NEW), "final": true}),
        )
        .unwrap();
    let cancel = diro_mtp::rpc::Cancel::new();
    let error = std::thread::scope(|s| {
        let flag = cancel.clone();
        s.spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(30));
            flag.cancel();
        });
        bench
            .call_with(
                "provider/write_end",
                json!({"write_id": id, "commit": true}),
                &cancel,
            )
            .unwrap_err()
    });
    assert_eq!(error.code, -32800);
    assert!(
        !dir.join("sent.txt").exists(),
        "the removal went out after the cancel"
    );
    assert!(bench.spool_files().is_empty());
}

#[test]
fn a_wedged_upload_sends_no_cleanup_and_says_the_name() {
    let (bench, rigged, _) = bench();
    let _hold = rigged.hold(Op::Upload, 1);
    let error = bench
        .write(&format!("{ROOT}/w.txt"), "fail", NEW, true)
        .unwrap_err();
    assert_eq!(words(&error), lines::upload_not_confirmed("w.txt"));
    assert_eq!(rigged.count(Op::Delete), 0);
    assert!(bench.spool_files().is_empty());
}

#[test]
fn a_replace_puts_the_new_file_in_place_and_leaves_no_temporary_name() {
    let (bench, rigged, dir) = bench();
    bench
        .write(&format!("{ROOT}/old.txt"), "overwrite", NEW, true)
        .unwrap();
    assert_eq!(std::fs::read(dir.join("old.txt")).unwrap(), NEW);
    assert_eq!(names_on_disk(&dir), ["Empty", "Full", "old.txt"]);
    assert_eq!(rigged.count(Op::Rename), 2);
    assert_eq!(rigged.count(Op::Delete), 1);
    assert_eq!(bench.read_all(&format!("{ROOT}/old.txt")).unwrap(), NEW);
}

#[test]
fn a_phone_that_cannot_rename_refuses_a_replace_before_any_byte() {
    let (bench, rigged, dir) = bench();
    let mut caps = rigged.caps();
    caps.rename = false;
    rigged.set_caps(caps);
    let error = bench
        .write(&format!("{ROOT}/old.txt"), "overwrite", NEW, true)
        .unwrap_err();
    assert_eq!(words(&error), lines::CANNOT_REPLACE);
    assert_eq!(rigged.count(Op::Upload), 0);
    assert!(bench.spool_files().is_empty());
    assert_eq!(
        std::fs::read(dir.join("old.txt")).unwrap(),
        b"the old words"
    );
}

use diro_mtp::phone::Phone as _;

fn replace(bench: &Bench) -> Result<serde_json::Value, diroxide_plugins::protocol::RpcError> {
    bench.write(&format!("{ROOT}/old.txt"), "overwrite", NEW, true)
}

fn old_is_whole(dir: &std::path::Path) -> bool {
    std::fs::read(dir.join("old.txt")).is_ok_and(|b| b == b"the old words")
}

#[test]
fn replace_step_one_the_upload_fails_or_wedges() {
    let (bench, rigged, dir) = bench();
    rigged.rig(Op::Upload, 1, Fault::Partial(Kind::Io));
    let error = replace(&bench).unwrap_err();
    assert_eq!(words(&error), lines::REPLACE_STOPPED);
    assert!(old_is_whole(&dir));
    assert!(!dir.join("old.txt.diro-new").exists());

    let _hold = rigged.hold(Op::Upload, 1);
    let error = replace(&bench).unwrap_err();
    assert_eq!(
        words(&error),
        lines::replace_not_confirmed(&["old.txt", "old.txt.diro-new"])
    );
    assert_eq!(rigged.count(Op::Rename), 0, "nothing more was sent");
    assert!(old_is_whole(&dir));
}

#[test]
fn replace_step_two_the_size_check_fails_or_wedges() {
    let (bench, rigged, dir) = bench();
    rigged.rig(Op::Object, 1, Fault::Error(Kind::BadAnswer));
    let error = replace(&bench).unwrap_err();
    assert_eq!(words(&error), lines::REPLACE_STOPPED);
    assert!(old_is_whole(&dir));
    assert!(!dir.join("old.txt.diro-new").exists());

    let _hold = rigged.hold(Op::Object, 1);
    let error = replace(&bench).unwrap_err();
    assert_eq!(
        words(&error),
        lines::replace_not_confirmed(&["old.txt", "old.txt.diro-new"])
    );
    assert_eq!(rigged.count(Op::Rename), 0);
    assert!(old_is_whole(&dir));
}

#[test]
fn replace_step_three_the_rename_aside_fails_or_wedges() {
    let (bench, rigged, dir) = bench();
    rigged.rig(Op::Rename, 1, Fault::Error(Kind::Refused));
    let error = replace(&bench).unwrap_err();
    assert_eq!(words(&error), lines::REPLACE_STOPPED);
    assert!(old_is_whole(&dir));
    assert!(!dir.join("old.txt.diro-new").exists());

    let renames = rigged.count(Op::Rename);
    let deletes = rigged.count(Op::Delete);
    let _hold = rigged.hold(Op::Rename, 1);
    let error = replace(&bench).unwrap_err();
    assert_eq!(
        words(&error),
        lines::replace_not_confirmed(&["old.txt", "old.txt.diro-old", "old.txt.diro-new"])
    );
    assert_eq!(rigged.count(Op::Rename), renames + 1);
    assert_eq!(rigged.count(Op::Delete), deletes, "no cleanup was sent");
}

#[test]
fn replace_step_four_the_rename_into_place_fails_and_the_old_file_goes_back() {
    let (bench, rigged, dir) = bench();
    rigged.rig(Op::Rename, 2, Fault::Error(Kind::Refused));
    let error = replace(&bench).unwrap_err();
    assert_eq!(words(&error), lines::REPLACE_STOPPED);
    assert!(old_is_whole(&dir));
    assert_eq!(names_on_disk(&dir), ["Empty", "Full", "old.txt"]);
}

#[test]
fn replace_step_four_with_the_rename_back_failing_keeps_both_files() {
    let (bench, rigged, dir) = bench();
    rigged.rig(Op::Rename, 2, Fault::Error(Kind::Refused));
    rigged.rig(Op::Rename, 3, Fault::Error(Kind::Refused));
    let error = replace(&bench).unwrap_err();
    assert_eq!(
        words(&error),
        lines::replace_both_kept("old.txt.diro-old", "old.txt.diro-new")
    );
    assert_eq!(
        std::fs::read(dir.join("old.txt.diro-old")).unwrap(),
        b"the old words"
    );
    assert_eq!(std::fs::read(dir.join("old.txt.diro-new")).unwrap(), NEW);
}

#[test]
fn replace_step_four_wedges_and_nothing_more_is_sent() {
    let (bench, rigged, dir) = bench();
    let _hold = rigged.hold(Op::Rename, 2);
    let error = replace(&bench).unwrap_err();
    assert_eq!(
        words(&error),
        lines::replace_not_confirmed(&["old.txt.diro-old", "old.txt.diro-new", "old.txt"])
    );
    assert_eq!(rigged.count(Op::Rename), 2);
    assert_eq!(rigged.count(Op::Delete), 0);
    // Between the two renames the old file is whole under its aside name.
    assert_eq!(
        std::fs::read(dir.join("old.txt.diro-old")).unwrap(),
        b"the old words"
    );
}

#[test]
fn a_phone_lost_between_the_renames_names_both_temporary_names() {
    let (bench, rigged, _) = bench();
    rigged.rig(Op::Rename, 2, Fault::Error(Kind::Disconnected));
    let error = replace(&bench).unwrap_err();
    let both = lines::lost_mid_replace(&["old.txt.diro-old", "old.txt.diro-new"]);
    assert_eq!(words(&error), both);
    let lost = bench.out.notes("provider/lost");
    assert_eq!(lost.len(), 1);
    assert_eq!(lost[0]["reason"], both.as_str());
}

#[test]
fn replace_step_five_the_last_removal_fails_or_wedges_and_the_new_file_is_in_place() {
    let (bench, rigged, dir) = bench();
    rigged.rig(Op::Delete, 1, Fault::Error(Kind::Refused));
    replace(&bench).unwrap();
    assert_eq!(std::fs::read(dir.join("old.txt")).unwrap(), NEW);
    assert_eq!(
        std::fs::read(dir.join("old.txt.diro-old")).unwrap(),
        b"the old words"
    );
    let said: Vec<String> = bench
        .out
        .notes("ui/announce")
        .iter()
        .map(|n| n["text"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(said, [lines::replaced_old_left("old.txt.diro-old")]);
}

#[test]
fn replace_step_five_wedges_and_says_the_old_copy_may_stay() {
    let (bench, rigged, dir) = bench();
    let _hold = rigged.hold(Op::Delete, 1);
    replace(&bench).unwrap();
    assert_eq!(std::fs::read(dir.join("old.txt")).unwrap(), NEW);
    let said: Vec<String> = bench
        .out
        .notes("ui/announce")
        .iter()
        .map(|n| n["text"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(said, [lines::replaced_old_may_stay("old.txt.diro-old")]);
}

#[test]
fn a_leftover_temporary_name_stops_a_replace_before_any_byte() {
    let (bench, rigged, _) = bench();
    bench
        .write(&format!("{ROOT}/old.txt.diro-new"), "fail", b"left", true)
        .unwrap();
    let uploads = rigged.count(Op::Upload);
    let error = replace(&bench).unwrap_err();
    assert_eq!(words(&error), lines::REPLACE_LEFTOVER);
    assert_eq!(rigged.count(Op::Upload), uploads);
}

#[test]
fn folders_are_made_renamed_and_removed_as_asked_and_no_further() {
    let (bench, rigged, dir) = bench();
    bench
        .call(
            "provider/create_dir",
            json!({"place": format!("{ROOT}/Music"), "parents": false}),
        )
        .unwrap();
    assert!(dir.join("Music").is_dir());
    let error = bench
        .call(
            "provider/create_dir",
            json!({"place": format!("{ROOT}/Nowhere/Deep"), "parents": false}),
        )
        .unwrap_err();
    assert_eq!(error.code, -32010);
    // A rename in one folder.
    bench
        .call("provider/rename", json!({"from": format!("{ROOT}/old.txt"), "to": format!("{ROOT}/renamed.txt"), "overwrite": false}))
        .unwrap();
    assert!(dir.join("renamed.txt").exists());
    // Onto a name that exists: refused.
    let error = bench
        .call("provider/rename", json!({"from": format!("{ROOT}/renamed.txt"), "to": format!("{ROOT}/Music"), "overwrite": false}))
        .unwrap_err();
    assert_eq!(error.code, -32011);
    // To another folder: unsupported, so the engine copies and removes.
    let error = bench
        .call("provider/rename", json!({"from": format!("{ROOT}/renamed.txt"), "to": format!("{ROOT}/Music/renamed.txt"), "overwrite": false}))
        .unwrap_err();
    assert_eq!(error.code, -32017);
    assert!(error.message.is_empty(), "the host words it");
    // A folder with a file inside: not empty, and nothing changes.
    let deletes = rigged.count(Op::Delete);
    let error = bench
        .call(
            "provider/remove",
            json!({"place": format!("{ROOT}/Full"), "recursive": false}),
        )
        .unwrap_err();
    assert_eq!(error.code, -32015);
    assert_eq!(rigged.count(Op::Delete), deletes);
    assert!(dir.join("Full").join("inside.txt").exists());
    // An empty folder and a file go.
    bench
        .call(
            "provider/remove",
            json!({"place": format!("{ROOT}/Empty"), "recursive": false}),
        )
        .unwrap();
    bench
        .call(
            "provider/remove",
            json!({"place": format!("{ROOT}/renamed.txt"), "recursive": false}),
        )
        .unwrap();
    assert_eq!(names_on_disk(&dir), ["Full", "Music"]);
}
