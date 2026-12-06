//! The bodies of the plugin fuzz targets, as plain functions, so the
//! libFuzzer entry points in `fuzz/fuzz_targets/` and the ordinary tests
//! call the same code: the seeds under `fixtures/plugins/seeds/` and the
//! seeds built here replay on every system in normal CI, with no fuzzer.
//! Each body panics only when a property fails; bad input is an error,
//! never a panic.

use crate::framing::{Frame, LineReader, STRAY_PREVIEW_CHARS, classify};
use crate::manifest::{MAX_NAME_CHARS, Manifest, Os, Severity, is_plain_id};
use crate::protocol::{Incoming, parse_line, to_line};
use serde_json::Value;

/// `manifest_toml`: any text as `plugin.toml`, read for each system. The
/// properties: a manifest comes back exactly when there is no error; every
/// problem names its field and ends its fix with a period; an accepted
/// manifest has a plain id and a name of at most 40 characters.
pub fn manifest_toml(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    for os in [Os::Windows, Os::Linux, Os::Macos] {
        let report = Manifest::check_for(text, os);
        let errors = report
            .problems
            .iter()
            .any(|p| p.severity == Severity::Error);
        assert_eq!(report.manifest.is_some(), !errors, "{}", report.text());
        for problem in &report.problems {
            assert!(!problem.field.is_empty(), "{problem}");
            assert!(problem.fix.ends_with('.'), "{problem}");
        }
        if let Some(manifest) = &report.manifest {
            assert!(is_plain_id(&manifest.id), "{}", manifest.id);
            assert!(manifest.name.chars().count() <= MAX_NAME_CHARS);
        }
    }
}

/// `plugin_framing`: any byte stream through the bounded reader, the
/// sorting and the message parser. The properties: no line holds more
/// than the limit; a stray or invalid preview is cut; when no line is over
/// the limit the lines join back into the input; and every message that
/// parses writes back to a line that parses again, with no error, to the
/// same message. A float (a fraction, an exponent, or a whole number no
/// 64-bit integer holds) is the one part not compared exactly: it must
/// come back finite and within a few rounding steps, since the JSON reader
/// does not promise to read every float exactly. See `nearly_same`.
pub fn framing(data: &[u8]) {
    // A small limit, chosen by the first byte, so the fuzzer reaches the
    // over-limit path as often as the others.
    let limit = 16 + usize::from(data.first().copied().unwrap_or(0));
    let mut reader = LineReader::with_limit(data, limit);
    let mut joined = Vec::with_capacity(data.len());
    let mut over = false;
    while let Ok(Some(line)) = reader.read_raw() {
        assert!(
            line.bytes.len() <= limit,
            "a line holds more than the limit"
        );
        over |= line.over_limit();
        joined.extend_from_slice(&line.bytes);
        if line.terminated {
            joined.push(b'\n');
        }
        match classify(&line) {
            Frame::Message(text) => round_trip(&text),
            Frame::Stray(text) | Frame::NotUtf8(text) => {
                assert!(text.chars().count() <= STRAY_PREVIEW_CHARS);
            }
            Frame::TooLong { length, .. } => assert!(length > limit as u64),
            Frame::Blank => {}
        }
    }
    if !over {
        assert_eq!(joined, data, "the lines do not join back into the input");
    }
}

fn round_trip(text: &str) {
    let Ok(message) = parse_line(text) else {
        return;
    };
    let line = match &message {
        Incoming::Request(m) => to_line(m),
        Incoming::Notification(m) => to_line(m),
        Incoming::Response(m) => to_line(m),
    };
    let Ok(line) = line else {
        return;
    };
    assert!(!line.contains('\n'), "a written message holds a line break");
    match parse_line(&line) {
        Ok(back) => {
            if back != message {
                assert!(
                    nearly_same(&message, &back),
                    "a message changed on the way back: {message:?} became {back:?}"
                );
            }
        }
        Err(e) => panic!("a written message does not parse: {}", e.message),
    }
}

/// Whether a message read back is the one first read, allowing only the
/// one change the protocol does not rule out: a number read as a float
/// (a fraction, an exponent, or a whole number no 64-bit integer holds)
/// may come back one rounding step away, since serde_json, built without
/// its `float_roundtrip` feature, does not always read a float exactly.
/// Every other part must be equal: the kind of message, ids, methods,
/// text, booleans, nulls, the fields present, and every whole number that
/// fits 64 bits, digit for digit.
fn nearly_same(first: &Incoming, back: &Incoming) -> bool {
    fn value(message: &Incoming) -> Option<Value> {
        match message {
            Incoming::Request(m) => serde_json::to_value(m).ok(),
            Incoming::Notification(m) => serde_json::to_value(m).ok(),
            Incoming::Response(m) => serde_json::to_value(m).ok(),
        }
    }
    std::mem::discriminant(first) == std::mem::discriminant(back)
        && matches!((value(first), value(back)), (Some(a), Some(b)) if near(&a, &b))
}

/// Equal, except that two floats need only be finite and within a few
/// rounding steps of each other.
fn near(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) if x.is_f64() && y.is_f64() => {
            match (x.as_f64(), y.as_f64()) {
                (Some(x), Some(y)) => {
                    x.is_finite()
                        && y.is_finite()
                        && (x - y).abs() <= 4.0 * f64::EPSILON * x.abs().max(y.abs())
                }
                _ => false,
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(x, y)| near(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(key, x)| y.get(key).is_some_and(|y| near(x, y)))
        }
        _ => a == b,
    }
}

/// Seeds for `plugin_framing` that cannot live in a text file: line
/// endings, bytes that are not UTF-8, a byte-order mark and long lines.
pub fn framing_seeds() -> Vec<(&'static str, Vec<u8>)> {
    let mut long = vec![b'{'];
    long.extend(std::iter::repeat_n(b'a', 600));
    long.extend_from_slice(b"\n{\"jsonrpc\":\"2.0\",\"method\":\"log\"}\n");
    vec![
        (
            "crlf",
            b"{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":null}\r\nstray\r\n".to_vec(),
        ),
        (
            "not-utf8",
            vec![
                b'c', b'a', b'f', 0xE9, b'\n', b'{', b'"', 0xFF, b'"', b'}', b'\n',
            ],
        ),
        (
            "bom",
            [
                &[0xEF, 0xBB, 0xBF][..],
                b"{\"jsonrpc\":\"2.0\",\"method\":\"exit\"}\n",
            ]
            .concat(),
        ),
        ("long", long),
        (
            "partial",
            b"{\"jsonrpc\":\"2.0\",\"id\":\"a\",\"result\":true}".to_vec(),
        ),
        ("empty", Vec::new()),
        (
            "batch",
            b"[{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"x\"}]\n".to_vec(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    fn seed_folder(target: &str) -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/plugins/seeds")
            .join(target)
    }

    #[test]
    fn the_framing_seeds_replay() {
        for (name, data) in framing_seeds() {
            framing(&data);
            assert!(!name.is_empty());
        }
        let folder = seed_folder("plugin_framing");
        let mut count = 0;
        for item in fs::read_dir(&folder).unwrap() {
            let path = item.unwrap().path();
            framing(&fs::read(&path).unwrap());
            count += 1;
        }
        assert!(count > 0, "no seeds in {}", folder.display());
    }

    #[test]
    fn the_manifests_replay_as_manifest_seeds() {
        let manifests =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/plugins/manifests");
        let mut count = 0;
        for group in ["good", "bad"] {
            for item in fs::read_dir(manifests.join(group)).unwrap() {
                let path = item.unwrap().path();
                manifest_toml(&fs::read(&path).unwrap());
                count += 1;
            }
        }
        assert!(count >= 40);
        // Text that is not UTF-8, and truncations of a good manifest.
        manifest_toml(&[0xFF, 0xFE, b'[']);
        let good = fs::read(manifests.join("good").join("r3-sample.toml")).unwrap();
        for cut in (0..good.len()).step_by(37) {
            manifest_toml(&good[..cut]);
        }
    }
}
