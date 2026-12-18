//! The switch that closes the program's doors to the system: with
//! `DIRO_NO_START` set to exactly `1` in its environment, the program
//! opens no file or address through the system, starts no program through
//! its launchers, and shows no system dialog or message box. Every such
//! door asks [`refusal`] first and, when it answers, returns the words in
//! its own error type and starts nothing (lane PG, the owner's answer 180).
//!
//! The repository's `.cargo/config.toml` sets the variable for every
//! `cargo test`, `cargo nextest` and `cargo run`, so a test run can never
//! open a window, even when a test's own quiet set-up is missing. A
//! release build and a person's run of the built program do not have it,
//! and behave as before. `docs/dev/building.md` says how to turn it off
//! for one run.
//!
//! This is the one place the core model reads the environment: on every
//! call, with no cache, so a change to the variable takes effect at once.
//! The inner forms ([`closed_by`], [`refusal_by`], [`test_run_by`]) take
//! the variable's value as an argument, so their tests never change the
//! process's environment.

use std::ffi::OsStr;

/// The variable's name.
pub const VARIABLE: &str = "DIRO_NO_START";

/// How every refusal begins, the meaning first on a 40-cell line.
const PREFIX: &str = "Nothing was started: ";

/// Whether the doors are closed now: the variable is exactly `1`.
pub fn closed() -> bool {
    closed_by(std::env::var_os(VARIABLE).as_deref())
}

/// Whether this value of the variable closes the doors: only exactly
/// `1` does. Unset, empty, `0` and anything else leave them open.
pub fn closed_by(value: Option<&OsStr>) -> bool {
    value.is_some_and(|value| value == OsStr::new("1"))
}

/// The refusal's words for what was tried ("opening a file"): "Nothing
/// was started: opening a file is refused while DIRO_NO_START is 1, as it
/// is in test runs." One wording for every door.
pub fn words(tried: &str) -> String {
    format!("{PREFIX}{tried} is refused while {VARIABLE} is 1, as it is in test runs.")
}

/// The guard every door calls as its first statement: the refusal's
/// words when the doors are closed, else `None` and the door goes on.
pub fn refusal(tried: &str) -> Option<String> {
    refusal_by(std::env::var_os(VARIABLE).as_deref(), tried)
}

/// [`refusal`] for this value of the variable.
pub fn refusal_by(value: Option<&OsStr>, tried: &str) -> Option<String> {
    closed_by(value).then(|| words(tried))
}

/// Whether a cause a door gave is its refusal, in any case (some callers
/// lower a cause's first letter): the app then says it whole, so a person
/// hears the variable's name.
pub fn is_refusal(text: &str) -> bool {
    text.trim_start()
        .get(..PREFIX.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(PREFIX))
}

/// A cause that is a refusal, as a sentence to say: its first letter
/// upper case. `None` for any other cause.
pub fn said(text: &str) -> Option<String> {
    if !is_refusal(text) {
        return None;
    }
    let text = text.trim();
    let mut chars = text.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// The tripwire of every quiet test set-up: `Ok` when the variable is
/// `1` in this process, else the words that stop the test before it
/// reaches any door.
pub fn test_run() -> Result<(), String> {
    test_run_by(std::env::var_os(VARIABLE).as_deref())
}

/// [`test_run`] for this value of the variable.
pub fn test_run_by(value: Option<&OsStr>) -> Result<(), String> {
    if closed_by(value) {
        return Ok(());
    }
    Err(format!(
        "Fail: {VARIABLE} is not 1 in this test run. The repository's \
         .cargo/config.toml sets it for cargo test, cargo nextest and cargo \
         run; a run that goes round it, or sets it to 0, could open a window \
         through a door the test did not close. Run the tests through cargo \
         from the repository, without {VARIABLE}=0 (docs/dev/building.md)."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn value(text: &str) -> Option<&OsStr> {
        Some(OsStr::new(text))
    }

    /// Only exactly `1` closes the doors.
    #[test]
    fn only_exactly_one_closes_the_doors() {
        assert!(!closed_by(None), "unset");
        assert!(!closed_by(value("")), "empty");
        assert!(!closed_by(value("0")), "0");
        assert!(closed_by(value("1")), "1");
        assert!(!closed_by(value("true")), "true");
        assert!(!closed_by(value("1 ")), "1 with a space after");
        assert!(!closed_by(value(" 1")), "1 with a space before");
        assert!(!closed_by(value("yes")), "yes");
        assert_eq!(refusal_by(value("0"), "opening a file"), None);
        assert_eq!(
            refusal_by(value("1"), "opening a file"),
            Some(words("opening a file"))
        );
    }

    /// The meaning is in the first 40 characters, in words: nothing was
    /// started, and what was tried; the variable is named after.
    #[test]
    fn the_words_carry_their_meaning_first() {
        let line = words("opening a file");
        let first: String = line.chars().take(40).collect();
        assert_eq!(first, "Nothing was started: opening a file is r");
        assert_eq!(
            line,
            "Nothing was started: opening a file is refused while \
             DIRO_NO_START is 1, as it is in test runs."
        );
        assert!(line.is_ascii());
        assert!(!line.contains(['=', '!', '*', '#']));
        for tried in [
            "opening an address",
            "starting a program",
            "opening the Security dialog",
            "opening the Open with dialog",
        ] {
            let first: String = words(tried).chars().take(40).collect();
            assert!(first.starts_with(PREFIX), "{first}");
            assert!(first.contains(&tried[..10]), "{first}");
        }
    }

    /// A refusal is known in any case, and said with a capital first.
    #[test]
    fn a_refusal_is_known_and_said_whole() {
        let line = words("starting a program");
        assert!(is_refusal(&line));
        assert!(is_refusal(&line.to_lowercase()));
        assert_eq!(
            said(&line.to_lowercase()).unwrap().chars().next(),
            Some('N')
        );
        assert_eq!(said(&line), Some(line.clone()));
        assert!(!is_refusal("the program was not found"));
        assert!(!is_refusal("Nothing"));
        assert_eq!(said("the program was not found"), None);
    }

    /// The tripwire passes only when the variable is `1`, and fails in
    /// words that name it first.
    #[test]
    fn the_tripwire_fails_in_words_unless_the_variable_is_one() {
        assert_eq!(test_run_by(value("1")), Ok(()));
        for wrong in [None, value(""), value("0"), value("true")] {
            let words = test_run_by(wrong).unwrap_err();
            assert!(
                words.starts_with("Fail: DIRO_NO_START is not 1 in this test run."),
                "{words}"
            );
        }
    }
}
