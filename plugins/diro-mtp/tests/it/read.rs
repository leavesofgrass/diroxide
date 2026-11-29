//! Reading a phone: the places, the volumes, listings, entries and files,
//! the words of phones and storages, the handle cache, and two files of
//! one name.

use serde_json::json;

use crate::phones::{Bench, Op, Shape, rekey, words};
use diro_mtp::lines;

const ROOT: &str = "mtp://pixel-7/internal-shared-storage";

fn bench_with_files() -> (Bench, Shape) {
    let bench = Bench::new();
    let shape = Shape::new("Pixel 7", "made-up-serial-0001");
    let dirs = bench.prepare(&shape);
    std::fs::create_dir_all(dirs[0].join("DCIM").join("Camera")).unwrap();
    std::fs::write(
        dirs[0].join("DCIM").join("Camera").join("a.jpg"),
        b"first photo",
    )
    .unwrap();
    std::fs::write(dirs[0].join("note.txt"), b"a note").unwrap();
    let big: Vec<u8> = (0..(3 * 1024 * 1024 + 17))
        .map(|i| (i % 251) as u8)
        .collect();
    std::fs::write(dirs[0].join("big.bin"), &big).unwrap();
    bench.plug(1, &shape);
    (bench, shape)
}

#[test]
fn places_list_the_phones_without_opening_them() {
    let (bench, _) = bench_with_files();
    let places = bench.call("provider/places", json!({})).unwrap();
    let rows = places["places"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["name"], "Pixel 7");
    assert_eq!(rows[0]["place"], "mtp://pixel-7/");
    assert_eq!(rows[0]["state"], lines::STATE_PLUGGED_IN);
    assert!(bench.source.opened.lock().unwrap().is_empty(), "not opened");
    bench
        .call("provider/connect", json!({"place": "mtp://pixel-7/"}))
        .unwrap();
    let places = bench.call("provider/places", json!({})).unwrap();
    assert_eq!(places["places"][0]["state"], lines::STATE_CONNECTED);
}

#[test]
fn no_phone_is_said_in_words() {
    let bench = Bench::new();
    let places = bench.call("provider/places", json!({})).unwrap();
    assert!(places["places"].as_array().unwrap().is_empty());
    let error = bench
        .call("provider/list", json!({"place": "mtp://pixel-7/"}))
        .unwrap_err();
    assert_eq!(words(&error), lines::NO_PHONE);
    let error = bench
        .call("provider/list", json!({"place": "mtp://pixel-7/../x"}))
        .unwrap_err();
    assert_eq!(words(&error), lines::BAD_PLACE);
}

#[test]
fn volumes_are_the_phones_storages() {
    let (bench, _) = bench_with_files();
    let answer = bench
        .call("provider/volumes", json!({"authority": "mtp://pixel-7"}))
        .unwrap();
    let volumes = answer["volumes"].as_array().unwrap();
    assert_eq!(volumes.len(), 1);
    assert_eq!(volumes[0]["name"], "Pixel 7 storage");
    assert_eq!(volumes[0]["place"], ROOT);
    assert!(volumes[0]["total"].as_u64().unwrap() > 0);
    assert!(volumes[0]["free"].is_u64());
    assert_eq!(volumes[0]["removable"], true);
    let one = bench
        .call("provider/volumes", json!({"place": format!("{ROOT}/DCIM")}))
        .unwrap();
    assert_eq!(one["volumes"].as_array().unwrap().len(), 1);
}

#[test]
fn several_storages_are_named_model_first_and_two_alike_get_a_tag() {
    let bench = Bench::new();
    let mut shape = Shape::new("Pixel 7", "made-up-serial-0002");
    shape.storages = vec!["Internal shared storage", "SD card", "SD card"];
    bench.plug(1, &shape);
    let answer = bench
        .call("provider/volumes", json!({"authority": "mtp://pixel-7"}))
        .unwrap();
    let names: Vec<&str> = answer["volumes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["name"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "Pixel 7, Internal shared storage",
            "Pixel 7, SD card",
            "Pixel 7, SD card"
        ]
    );
    let roots = bench.names("mtp://pixel-7/");
    assert_eq!(roots[0], "internal-shared-storage");
    assert!(roots[1].starts_with("sd-card-") && roots[2].starts_with("sd-card-"));
    assert_ne!(roots[1], roots[2]);
    let error = bench
        .call("provider/list", json!({"place": "mtp://pixel-7/sd-card"}))
        .unwrap_err();
    assert_eq!(words(&error), lines::TWO_STORAGES);
    assert!(
        bench
            .names(&format!("mtp://pixel-7/{}", roots[1]))
            .is_empty()
    );
}

#[test]
fn folders_and_files_list_and_stat() {
    let (bench, _) = bench_with_files();
    let mut names = bench.names(ROOT);
    names.sort();
    assert_eq!(names, ["DCIM", "big.bin", "note.txt"]);
    assert_eq!(bench.names(&format!("{ROOT}/DCIM/Camera")), ["a.jpg"]);
    let stat = bench
        .call(
            "provider/stat",
            json!({"place": format!("{ROOT}/note.txt"), "follow_links": false}),
        )
        .unwrap();
    assert_eq!(stat["entry"]["name"], "note.txt");
    assert_eq!(stat["entry"]["kind"], "file");
    assert_eq!(stat["entry"]["size"], 6);
    let stat = bench
        .call("provider/stat", json!({"place": format!("{ROOT}/DCIM")}))
        .unwrap();
    assert_eq!(stat["entry"]["kind"], "folder");
    assert!(
        stat["entry"].get("size").is_none(),
        "a size not known is left out"
    );
    let missing = bench
        .call(
            "provider/stat",
            json!({"place": format!("{ROOT}/nothing.txt")}),
        )
        .unwrap_err();
    assert_eq!(missing.code, -32010);
}

#[test]
fn a_file_reads_byte_for_byte_in_ranges() {
    let (bench, _) = bench_with_files();
    assert_eq!(
        bench.read_all(&format!("{ROOT}/note.txt")).unwrap(),
        b"a note"
    );
    let big = bench.read_all(&format!("{ROOT}/big.bin")).unwrap();
    assert_eq!(big.len(), 3 * 1024 * 1024 + 17);
    assert!(big.iter().enumerate().all(|(i, b)| *b == (i % 251) as u8));
    let middle = bench
        .call(
            "provider/read",
            json!({"place": format!("{ROOT}/big.bin"), "offset": 1_000_000, "length": 10}),
        )
        .unwrap();
    let data = diroxide_plugins::base64::decode(middle["data"].as_str().unwrap()).unwrap();
    assert_eq!(data.len(), 10);
    assert_eq!(data[0], (1_000_000 % 251) as u8);
    assert_eq!(middle["eof"], false);
    // A phone that reads ranges never fills the spool.
    assert!(bench.spool_files().is_empty());
}

#[test]
fn the_cache_holds_handles_and_a_stale_one_is_walked_again() {
    let (bench, shape) = bench_with_files();
    bench.names(&format!("{ROOT}/DCIM/Camera"));
    let lists = bench_phone(&bench).count(Op::List);
    // The second listing of a deep folder lists that folder alone.
    bench.names(&format!("{ROOT}/DCIM/Camera"));
    assert_eq!(bench_phone(&bench).count(Op::List), lists + 1);
    // The phone re-keys the folder: the old handle is dropped and the
    // path walked again, once.
    assert!(rekey(&shape.serial, std::path::Path::new("DCIM/Camera")));
    assert_eq!(bench.names(&format!("{ROOT}/DCIM/Camera")), ["a.jpg"]);
}

/// The rigged phone plugged in under key 1.
fn bench_phone(bench: &Bench) -> std::sync::Arc<crate::phones::Rigged> {
    bench.rigged(1)
}

#[test]
fn two_files_of_one_name_are_listed_read_and_never_changed() {
    let bench = Bench::new();
    let shape = Shape::new("Pixel 7", "made-up-serial-0003");
    let dirs = bench.prepare(&shape);
    std::fs::write(dirs[0].join("photo-a.jpg"), b"first").unwrap();
    std::fs::write(dirs[0].join("photo-b.jpg"), b"second").unwrap();
    let (rigged, _) = bench.plug(1, &shape);
    rigged.alias("photo-a.jpg", "photo.jpg");
    rigged.alias("photo-b.jpg", "photo.jpg");
    let answer = bench.call("provider/list", json!({"place": ROOT})).unwrap();
    let entries = answer["entries"].as_array().unwrap();
    let mut names: Vec<&str> = entries
        .iter()
        .map(|e| e["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["photo copy 1.jpg", "photo copy 2.jpg"]);
    assert!(
        entries
            .iter()
            .all(|e| e["extra"]["mtp.about"] == lines::SHARED_NAME)
    );
    let one = bench.read_all(&format!("{ROOT}/photo copy 1.jpg")).unwrap();
    let two = bench.read_all(&format!("{ROOT}/photo copy 2.jpg")).unwrap();
    let mut both = [one, two];
    both.sort();
    assert_eq!(both, [b"first".to_vec(), b"second".to_vec()]);
    let deletes = rigged.count(Op::Delete);
    for name in ["photo.jpg", "photo copy 1.jpg"] {
        let place = format!("{ROOT}/{name}");
        let e = bench
            .call(
                "provider/remove",
                json!({"place": place, "recursive": false}),
            )
            .unwrap_err();
        assert_eq!(words(&e), lines::SHARED_NAME);
        let e = bench
            .call(
                "provider/rename",
                json!({"from": place, "to": format!("{ROOT}/x.jpg"), "overwrite": false}),
            )
            .unwrap_err();
        assert_eq!(words(&e), lines::SHARED_NAME);
        let e = bench.write(&place, "overwrite", b"new", true).unwrap_err();
        assert_eq!(words(&e), lines::SHARED_NAME);
    }
    assert_eq!(rigged.count(Op::Delete), deletes);
    assert_eq!(rigged.count(Op::Rename), 0);
    assert_eq!(rigged.count(Op::Upload), 0);
    assert_eq!(
        std::fs::read(dirs[0].join("photo-a.jpg")).unwrap(),
        b"first"
    );
    assert_eq!(
        std::fs::read(dirs[0].join("photo-b.jpg")).unwrap(),
        b"second"
    );
}

#[test]
fn two_phones_of_one_model_keep_their_words_whatever_the_order() {
    let bench = Bench::new();
    let first = Shape::new("Pixel 7", "made-up-serial-1111");
    let second = Shape::new("Pixel 7", "made-up-serial-2222");
    let d1 = bench.prepare(&first);
    let d2 = bench.prepare(&second);
    std::fs::write(d1[0].join("one.txt"), b"1").unwrap();
    std::fs::write(d2[0].join("two.txt"), b"2").unwrap();
    bench.plug(1, &first);
    bench.plug(2, &second);
    let words_of = |bench: &Bench| -> Vec<(String, String)> {
        let places = bench.call("provider/places", json!({})).unwrap();
        let mut out: Vec<(String, String)> = places["places"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["place"].as_str().unwrap().to_owned(),
                    r["name"].as_str().unwrap().to_owned(),
                )
            })
            .collect();
        out.sort();
        out
    };
    let before = words_of(&bench);
    assert_eq!(before.len(), 2);
    for (place, name) in &before {
        assert!(place.starts_with("mtp://pixel-7-"), "{place}");
        assert!(name.starts_with("Pixel 7, tag "), "{name}");
        assert!(lines::cells(name) <= 40);
    }
    let file_of =
        |bench: &Bench, place: &str| bench.names(&format!("{place}internal-shared-storage"));
    let seen: Vec<Vec<String>> = before.iter().map(|(p, _)| file_of(&bench, p)).collect();
    bench.source.reverse();
    let after = words_of(&bench);
    assert_eq!(before, after);
    let again: Vec<Vec<String>> = after.iter().map(|(p, _)| file_of(&bench, p)).collect();
    assert_eq!(seen, again, "each place names the same phone");
    let error = bench
        .call(
            "provider/list",
            json!({"place": "mtp://pixel-7/internal-shared-storage"}),
        )
        .unwrap_err();
    assert_eq!(words(&error), lines::TWO_PHONES);
    // One unplugged: the bare word names the other again, and so does its
    // tagged word.
    bench.source.unplug(2);
    bench.call("provider/places", json!({})).unwrap();
    assert_eq!(
        bench.names("mtp://pixel-7/internal-shared-storage"),
        ["one.txt"]
    );
}

#[test]
fn two_phones_that_cannot_be_told_apart_are_refused() {
    let bench = Bench::new();
    let a = Shape::new("Pixel 7", "made-up-serial-3333");
    let (phone_a, _) = crate::phones::virtual_phone(bench.root.path(), &a);
    let b = Shape::new("Pixel 7", "made-up-serial-4444");
    let (phone_b, _) = crate::phones::virtual_phone(bench.root.path(), &b);
    // One gives no serial number at all.
    bench.source.add(1, "Pixel 7", Some(&a.serial), phone_a);
    bench.source.add(2, "Pixel 7", None, phone_b);
    let places = bench.call("provider/places", json!({})).unwrap();
    let rows = places["places"].as_array().unwrap();
    let alike = rows
        .iter()
        .filter(|r| r["state"] == lines::STATE_ALIKE)
        .count();
    assert_eq!(alike, 1);
    let error = bench
        .call("provider/list", json!({"place": "mtp://pixel-7/"}))
        .unwrap_err();
    assert_eq!(words(&error), lines::TWO_PHONES);
}

#[test]
fn a_phone_without_ranged_reads_is_copied_once_into_the_spool() {
    let bench = Bench::new();
    let mut shape = Shape::new("Pixel 7", "made-up-serial-0005");
    shape.ranged = false;
    let dirs = bench.prepare(&shape);
    let body: Vec<u8> = (0..(2 * 1024 * 1024 + 5)).map(|i| (i % 7) as u8).collect();
    std::fs::write(dirs[0].join("clip.mp4"), &body).unwrap();
    let (rigged, _) = bench.plug(1, &shape);
    assert_eq!(bench.read_all(&format!("{ROOT}/clip.mp4")).unwrap(), body);
    assert_eq!(rigged.count(Op::Download), 1, "fetched once");
    let files = bench.spool_files();
    assert_eq!(files.len(), 1);
    assert!(diro_mtp::spool::is_ours(&files[0]), "{files:?}");
    // Unread for the idle time, the copy goes.
    for _ in 0..200 {
        if bench.spool_files().is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(bench.spool_files().is_empty());
}

#[test]
fn no_serial_number_reaches_the_host() {
    let (bench, shape) = bench_with_files();
    bench.call("provider/places", json!({})).unwrap();
    bench.names(ROOT);
    bench.read_all(&format!("{ROOT}/note.txt")).unwrap();
    bench_phone(&bench).rig(
        Op::List,
        1,
        crate::phones::Fault::Error(diro_mtp::phone::Kind::BadAnswer),
    );
    let _ = bench.names_result(ROOT);
    bench_phone(&bench).rig(
        Op::List,
        1,
        crate::phones::Fault::Error(diro_mtp::phone::Kind::Disconnected),
    );
    let _ = bench.names_result(ROOT);
    let said = bench.out.text();
    assert!(!said.contains(&shape.serial), "{said}");
    assert!(!said.contains("serial"), "{said}");
    assert!(said.contains(lines::LOST_UNPLUGGED));
}
