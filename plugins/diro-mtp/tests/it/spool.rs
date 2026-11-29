//! The spool: only a real folder counts, the start-up cleanup removes the
//! plugin's own leftovers and nothing else, 2 GiB stay free, and one file
//! is held at a time.

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use crate::phones::{Bench, Shape, scratch, words};
use diro_mtp::lines;
use diro_mtp::spool::{KEEP_FREE, Spool, is_ours};

#[test]
fn the_name_pattern_is_exact() {
    assert!(is_ours("diro-mtp-12345.spool"));
    for name in [
        "diro-mtp-.spool",
        "diro-mtp-12a.spool",
        "diro-mtp-1.spool.txt",
        "x-diro-mtp-1.spool",
        "diro-mtp-1",
        "diro-disk-1-part.img",
    ] {
        assert!(!is_ours(name), "{name}");
    }
}

#[test]
fn the_cleanup_removes_only_the_plugins_own_leftovers() {
    let root = scratch();
    let dir = root.path().join("spool");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("diro-mtp-77.spool"), b"ours").unwrap();
    std::fs::write(dir.join("someone-else.txt"), b"theirs").unwrap();
    std::fs::create_dir_all(dir.join("diro-mtp-78.spool")).unwrap();
    std::fs::write(dir.join("diro-mtp-78.spool").join("inside"), b"x").unwrap();
    let target = root.path().join("outside.txt");
    std::fs::write(&target, b"outside").unwrap();
    // A link with our pattern: kept, never followed. Making one may need a
    // privilege on Windows; without it, the rest still holds.
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&target, dir.join("diro-mtp-79.spool")).is_ok();
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&target, dir.join("diro-mtp-79.spool")).is_ok();
    let spool = Spool::new(
        &dir.display().to_string(),
        Arc::new(|_| Some(u64::MAX)),
        Duration::from_secs(1),
    );
    assert_eq!(spool.remove_leftovers(), 1);
    assert!(!dir.join("diro-mtp-77.spool").exists());
    assert!(dir.join("someone-else.txt").exists());
    assert!(dir.join("diro-mtp-78.spool").join("inside").exists());
    assert_eq!(std::fs::read(&target).unwrap(), b"outside");
    if linked {
        assert!(std::fs::symlink_metadata(dir.join("diro-mtp-79.spool")).is_ok());
    }
}

#[test]
fn an_empty_or_relative_spool_is_no_spool_at_all() {
    let root = scratch();
    // A leftover of ours in the folder a relative or empty value would
    // name: it stays.
    let here = std::env::current_dir().unwrap();
    for text in ["", "spool", "./spool", "diro-mtp-1.spool"] {
        let spool = Spool::new(text, Arc::new(|_| Some(u64::MAX)), Duration::from_secs(1));
        assert!(spool.dir().is_none(), "{text}");
        assert_eq!(spool.remove_leftovers(), 0);
        assert_eq!(spool.copy((1, 1, 1), 10).err(), Some(lines::NO_SPOOL));
        assert_eq!(spool.begin_upload("w1").err(), Some(lines::NO_SPOOL));
    }
    assert_eq!(std::env::current_dir().unwrap(), here);
    // A path that does not exist is no spool either.
    let missing = root.path().join("not-made");
    let spool = Spool::new(
        &missing.display().to_string(),
        Arc::new(|_| Some(u64::MAX)),
        Duration::from_secs(1),
    );
    assert!(spool.dir().is_none());
}

#[test]
fn a_read_that_needs_a_missing_spool_is_refused_in_words() {
    let bench = Bench::new();
    bench.plugin.use_spool("");
    let mut shape = Shape::new("Pixel 7", "made-up-serial-0401");
    shape.ranged = false;
    let dirs = bench.prepare(&shape);
    std::fs::write(dirs[0].join("a.bin"), b"abc").unwrap();
    bench.plug(1, &shape);
    let error = bench
        .read_all("mtp://pixel-7/internal-shared-storage/a.bin")
        .unwrap_err();
    assert_eq!(words(&error), lines::NO_SPOOL);
    let error = bench
        .write(
            "mtp://pixel-7/internal-shared-storage/b.bin",
            "fail",
            b"x",
            true,
        )
        .unwrap_err();
    assert_eq!(words(&error), lines::NO_SPOOL);
}

#[test]
fn two_gib_stay_free_for_a_copy_and_an_upload() {
    let bench = Bench::new();
    let mut shape = Shape::new("Pixel 7", "made-up-serial-0402");
    shape.ranged = false;
    let dirs = bench.prepare(&shape);
    std::fs::write(dirs[0].join("a.bin"), vec![1u8; 1000]).unwrap();
    bench.plug(1, &shape);
    *bench.free.lock().unwrap() = Some(KEEP_FREE + 999);
    let error = bench
        .read_all("mtp://pixel-7/internal-shared-storage/a.bin")
        .unwrap_err();
    assert_eq!(words(&error), lines::SPOOL_ROOM);
    let error = bench
        .write(
            "mtp://pixel-7/internal-shared-storage/b.bin",
            "fail",
            &[2u8; 1000],
            true,
        )
        .unwrap_err();
    assert_eq!(words(&error), lines::SPOOL_ROOM);
    assert!(
        bench.spool_files().is_empty(),
        "the upload's file was removed"
    );
    *bench.free.lock().unwrap() = None;
    let error = bench
        .read_all("mtp://pixel-7/internal-shared-storage/a.bin")
        .unwrap_err();
    assert_eq!(words(&error), lines::SPOOL_FREE_UNKNOWN);
    *bench.free.lock().unwrap() = Some(KEEP_FREE + 1000);
    assert_eq!(
        bench
            .read_all("mtp://pixel-7/internal-shared-storage/a.bin")
            .unwrap()
            .len(),
        1000
    );
}

#[test]
fn one_file_at_a_time_and_an_upload_is_never_pushed_out() {
    let bench = Bench::new();
    let mut shape = Shape::new("Pixel 7", "made-up-serial-0403");
    shape.ranged = false;
    let dirs = bench.prepare(&shape);
    std::fs::write(dirs[0].join("a.bin"), b"aaa").unwrap();
    std::fs::write(dirs[0].join("b.bin"), b"bbb").unwrap();
    bench.plug(1, &shape);
    let begun = bench
        .call("provider/write_begin", json!({"place": "mtp://pixel-7/internal-shared-storage/up.bin", "conflict": "fail", "transfer": "inline"}))
        .unwrap();
    let error = bench
        .read_all("mtp://pixel-7/internal-shared-storage/a.bin")
        .unwrap_err();
    assert_eq!(words(&error), lines::SPOOL_HELD);
    bench
        .call(
            "provider/write_end",
            json!({"write_id": begun["write_id"], "commit": false}),
        )
        .unwrap();
    // An idle copy gives way to the next one.
    assert_eq!(
        bench
            .read_all("mtp://pixel-7/internal-shared-storage/a.bin")
            .unwrap(),
        b"aaa"
    );
    assert_eq!(
        bench
            .read_all("mtp://pixel-7/internal-shared-storage/b.bin")
            .unwrap(),
        b"bbb"
    );
    assert_eq!(bench.spool_files().len(), 1);
    bench.shutdown();
    assert!(bench.spool_files().is_empty(), "shutdown removes it");
}
