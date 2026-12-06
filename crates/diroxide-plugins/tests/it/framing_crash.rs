//! The nightly `plugin_framing` failure of November 29 to December 5,
//! 2026: two responses whose `result` is a whole number too large for 64
//! bits. serde_json reads such a number as a float, and without its
//! `float_roundtrip` feature that reading is not always exact, so the
//! number written back can read as a float one step away. The fuzz
//! harness asserted that the message stays equal, which the protocol
//! does not promise for such a number. These tests replay the input, its
//! prefixes and bent copies, and state what the host does with the number.

use std::path::PathBuf;

use diroxide_plugins::base64;
use diroxide_plugins::fuzzing::framing;
use diroxide_plugins::protocol::{Incoming, parse_line, to_line};

/// The failing input, the `Base64:` line of the nightly run's log, whole.
const CRASH_BASE64: &str = concat!(
    "eyJ7Im5jIjoKeyJqc29ucnBjIjoiMi4wIiwiaWQiOjEsInJlc3VsdCI6Nzc3Nzc3Nzc3Nzc3",
    "Nzc3Nzc3Nzc3Nzc3MDJ9Cntub3RmbyJ9fWV4bmMiOgp7Impzb25ycGMiOiIyLjAiLCJpZCI6",
    "MSwicmVzdWx0Ijo3Nzc3Nzc3Nzc3NzAwMDAwMDAwMDQ0NjU2OTA1Nn0Ke25vdBAAAAAAIn19",
    "CnsganNvbnJw4yI6MiIsMCIiLml7InByb3RvY39sIjowLCIiMjp7InRva2UiJA9wcm9ncmU=",
);

/// The seed file that keeps the same input for the nightly run.
const SEED_FILE: &str = "nightly-2026-12-05-big-result.bin";

fn crash() -> Vec<u8> {
    base64::decode(CRASH_BASE64).expect("the constant is base64")
}

#[test]
fn the_crash_input_decodes_whole() {
    let data = crash();
    assert_eq!(data.len(), 215);
    assert!(data.starts_with(b"{\"{\"nc\":\n"));
    assert!(data.ends_with(b"progre"));
}

#[test]
fn the_crash_input_replays_with_no_panic() {
    framing(&crash());
}

#[test]
fn every_prefix_replays_with_no_panic() {
    let data = crash();
    for cut in 0..=data.len() {
        framing(&data[..cut]);
    }
}

#[test]
fn bent_copies_replay_with_no_panic() {
    let data = crash();
    for at in 0..data.len() {
        // A changed byte: each bit flipped in turn, and a digit put in.
        for bit in 0..8 {
            let mut bent = data.clone();
            bent[at] ^= 1 << bit;
            framing(&bent);
        }
        let mut digit = data.clone();
        digit[at] = b'0' + u8::try_from(at % 10).unwrap();
        framing(&digit);
        // A dropped byte.
        let mut dropped = data.clone();
        dropped.remove(at);
        framing(&dropped);
    }
    // A doubled line, for each line.
    let lines: Vec<&[u8]> = data.split_inclusive(|b| *b == b'\n').collect();
    for twice in 0..lines.len() {
        let mut bent = Vec::with_capacity(data.len() * 2);
        for (i, line) in lines.iter().enumerate() {
            bent.extend_from_slice(line);
            if i == twice {
                bent.extend_from_slice(line);
            }
        }
        framing(&bent);
    }
    // The two big numbers made bigger still, and negative.
    let text = String::from_utf8_lossy(&data).into_owned();
    for (from, to) in [
        ("77777777777777777777777702", "-77777777777777777777777702"),
        ("77777777777777777777777702", "1e400"),
        (
            "77777777777000000000446569056",
            "7777777777700000000044656905699999",
        ),
        ("77777777777000000000446569056", "18446744073709551616"),
    ] {
        framing(text.replace(from, to).as_bytes());
    }
}

#[test]
fn the_seed_file_holds_the_same_bytes() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/plugins/seeds/plugin_framing")
        .join(SEED_FILE);
    let bytes = std::fs::read(&path).unwrap();
    let data = crash();
    assert_eq!(bytes.len(), data.len());
    assert_eq!(bytes, data);
}

/// What the host does with a plugin's result that no 64-bit integer holds:
/// it reads it as a float, near the number sent, and nothing fails;
/// writing it back and reading it again keeps a finite float near the
/// first reading, though not always the same bits.
#[test]
fn a_result_too_large_for_64_bits_is_read_as_a_float() {
    for digits in [
        "77777777777777777777777702",
        "77777777777000000000446569056",
        "18446744073709551616",
        "-9223372036854775809",
    ] {
        let line = format!(r#"{{"jsonrpc":"2.0","id":1,"result":{digits}}}"#);
        let Incoming::Response(first) = parse_line(&line).unwrap() else {
            panic!("not a response");
        };
        let value = first.result.as_ref().unwrap();
        assert!(value.is_f64(), "{digits} was read as {value}");
        let number = value.as_f64().unwrap();
        let sent: f64 = digits.parse().unwrap();
        assert!(number.is_finite());
        assert!((number - sent).abs() <= sent.abs() * 1e-15, "{digits}");

        let written = to_line(&first).unwrap();
        let Incoming::Response(back) = parse_line(&written).unwrap() else {
            panic!("not a response");
        };
        assert_eq!(back.id, first.id);
        let again = back.result.unwrap().as_f64().unwrap();
        assert!((again - number).abs() <= number.abs() * 1e-15, "{digits}");
    }
}

/// The cause, pinned: at least one of the crash input's two numbers does
/// not come back with the same bits after one write and read, which is
/// what the old harness's strict `assert_eq!` caught.
#[test]
fn the_crash_numbers_do_not_read_back_bit_for_bit() {
    let mut changed = 0;
    for digits in [
        "77777777777777777777777702",
        "77777777777000000000446569056",
    ] {
        let line = format!(r#"{{"jsonrpc":"2.0","id":1,"result":{digits}}}"#);
        let first = parse_line(&line).unwrap();
        let Incoming::Response(response) = &first else {
            panic!("not a response");
        };
        let back = parse_line(&to_line(response).unwrap()).unwrap();
        if back != first {
            changed += 1;
        }
    }
    assert!(changed > 0, "both numbers read back exactly");
}

/// A whole number that fits 64 bits stays exact, digit for digit.
#[test]
fn a_result_that_fits_64_bits_stays_exact() {
    for digits in ["18446744073709551615", "-9223372036854775808", "0"] {
        let line = format!(r#"{{"jsonrpc":"2.0","id":1,"result":{digits}}}"#);
        let message = parse_line(&line).unwrap();
        let Incoming::Response(first) = &message else {
            panic!("not a response");
        };
        assert!(first.result.as_ref().unwrap().is_i64() || first.result.as_ref().unwrap().is_u64());
        let written = to_line(first).unwrap();
        assert!(written.contains(digits), "{written}");
        assert_eq!(parse_line(&written).unwrap(), message);
    }
}
