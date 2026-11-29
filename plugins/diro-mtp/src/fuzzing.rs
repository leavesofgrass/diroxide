//! The fuzz target's body, a plain function the plugin's own tests replay
//! (`plugins/diro-mtp/fuzz`, target `place`): any text read as a phone's
//! place never panics, never climbs out with `.` or `..`, and writes back
//! to text that reads as the same place.

use crate::place::MtpPlace;

/// Reads any bytes as a place's text.
pub fn place(data: &[u8]) {
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let Ok(place) = MtpPlace::parse(text) else {
        return;
    };
    assert!(!place.device.is_empty());
    assert!(
        place
            .path
            .iter()
            .all(|p| !p.is_empty() && p != "." && p != ".." && !p.contains('/'))
    );
    let again = MtpPlace::parse(&place.to_string());
    assert_eq!(again.as_ref(), Ok(&place));
}
