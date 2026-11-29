//! The guard: only `src/real.rs` may list or open real hardware, and only
//! `main.rs` and `lib.rs` may name it. The names are every public function
//! of mtp-rs 0.38.1 that lists, opens, resets or watches a real device
//! (read from the crate's source: `MtpDevice`, `MtpDeviceBuilder`,
//! `PtpDevice` and the hot-plug watcher), the Windows route among them,
//! which the crate reaches through `open_first`, `open_by_serial` and
//! `open_by_location`. `open_virtual` is allowed. Comments are skipped.

use std::path::Path;

/// Calls that reach real hardware.
const HARDWARE: &[&str] = &[
    "list_devices",
    "list_devices_with_known",
    "open_first",
    "open_first_with_timeout",
    "open_by_location",
    "open_by_location_with_timeout",
    "open_by_serial",
    "open_by_serial_with_timeout",
    "open_nusb_device",
    "reset_by_serial",
    "reset_by_location",
    "reset_first",
    "reset_device",
    "watch_devices",
    "DeviceWatchBuilder",
    "PtpDevice",
    "NusbTransport",
];

/// A file's code without its comments.
fn code_of(text: &str) -> String {
    text.lines()
        .map(|line| match line.find("//") {
            Some(at) => &line[..at],
            None => line,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn only_real_rs_reaches_hardware_and_only_main_and_lib_name_it() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut seen = 0;
    for entry in std::fs::read_dir(&src).unwrap().flatten() {
        let path = entry.path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if !name.ends_with(".rs") {
            continue;
        }
        seen += 1;
        let code = code_of(&std::fs::read_to_string(&path).unwrap());
        if name != "real.rs" {
            for call in HARDWARE {
                assert!(!code.contains(call), "{name} names {call}");
            }
        }
        if name != "main.rs" && name != "lib.rs" && name != "real.rs" {
            assert!(!code.contains("real::"), "{name} names the real source");
            assert!(!code.contains("RealSource"), "{name} names the real source");
            assert!(!code.contains("mod real"), "{name} names the real source");
        }
    }
    assert!(seen >= 10, "the source folder was read");
    // The guard itself sees the calls it looks for.
    let real = code_of(&std::fs::read_to_string(src.join("real.rs")).unwrap());
    assert!(real.contains("list_devices") && real.contains("open_by_location"));
}

#[test]
fn no_test_but_this_one_starts_the_built_program() {
    let tests = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("it");
    for entry in std::fs::read_dir(&tests).unwrap().flatten() {
        let path = entry.path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if name == "guard.rs" {
            continue;
        }
        let code = code_of(&std::fs::read_to_string(&path).unwrap());
        if name != "main.rs" {
            assert!(!code.contains("CARGO_BIN_EXE"), "{name} starts the program");
        }
        assert!(
            !code.contains("RealSource"),
            "{name} builds the real source"
        );
        for call in HARDWARE {
            assert!(!code.contains(call), "{name} names {call}");
        }
    }
}
