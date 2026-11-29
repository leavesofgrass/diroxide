//! Fuzzes a phone's place as text, `mtp://device/storage/path`: no text
//! panics, none climbs out with `.` or `..`, and every place reads back
//! from its own text. The body is `diro_mtp::fuzzing::place`, which the
//! plugin's own tests also replay.

#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    diro_mtp::fuzzing::place(data);
});
