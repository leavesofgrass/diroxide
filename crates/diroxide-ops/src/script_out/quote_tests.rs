//! The quoting module's tests (plan commit 22): spike S6's corpus, the
//! refusals' words with their cells, and property tests that read every
//! quoted word back as its shell would. Nothing here starts a shell: the
//! quoting is checked as text.

use diroxide_core::Place;
use diroxide_core::format::within_cells;
use diroxide_core::place::PathStyle;
use proptest::prelude::*;

use super::corpus::{Expect, corpus};
use super::quote::{
    Need, Problems, Style, check_place, is_powershell_quote, local_text, name_problem,
};
use super::*;

/// The line holds `meaning` in its first 40 cells and has `cells` in all.
pub(crate) fn cells(line: &str, meaning: &str, cells: usize) {
    assert!(within_cells(line, meaning), "{line}");
    assert_eq!(line.chars().count(), cells, "{line}");
}

/// Reads a POSIX shell word back as `sh` does, for the words this module
/// writes: single-quoted runs, and double-quoted runs that hold nothing a
/// double quote expands. Anything else fails the test.
pub(crate) fn read_posix(word: &str) -> String {
    let mut out = String::new();
    let mut chars = word.chars();
    while let Some(c) = chars.next() {
        match c {
            '\'' => loop {
                match chars.next() {
                    Some('\'') => break,
                    Some(c) => out.push(c),
                    None => panic!("an open single quote in {word:?}"),
                }
            },
            '"' => loop {
                match chars.next() {
                    Some('"') => break,
                    Some(c @ ('\\' | '$' | '`')) => panic!("{c} inside double quotes in {word:?}"),
                    Some(c) => out.push(c),
                    None => panic!("an open double quote in {word:?}"),
                }
            },
            other => panic!("{other:?} outside quotes in {word:?}"),
        }
    }
    out
}

/// Reads a PowerShell single-quoted literal back as PowerShell does: any
/// single quote it knows ends the literal unless another follows it.
pub(crate) fn read_powershell(word: &str) -> String {
    let inner: Vec<char> = word.chars().collect();
    assert!(inner.len() >= 2, "{word:?}");
    assert!(is_powershell_quote(inner[0]), "{word:?}");
    let mut out = String::new();
    let mut at = 1;
    loop {
        let Some(&c) = inner.get(at) else {
            panic!("an open literal in {word:?}");
        };
        if is_powershell_quote(c) {
            match inner.get(at + 1) {
                Some(&next) if is_powershell_quote(next) => {
                    out.push(c);
                    at += 2;
                }
                None => break,
                Some(_) => panic!("a quote ends the literal early in {word:?}"),
            }
        } else {
            out.push(c);
            at += 1;
        }
    }
    out
}

fn posix(path: &str) -> Place {
    Place::parse_with(path, PathStyle::Unix).unwrap()
}

fn windows(path: &str) -> Place {
    Place::parse_with(path, PathStyle::Windows).unwrap()
}

/// S6's rule for every name of the corpus: POSIX carries all but the
/// refused, PowerShell only those Windows can hold; and each quoted word
/// reads back as the name.
#[test]
fn the_corpus_is_refused_or_quoted_as_the_spike_found() {
    let mut written = [0usize; 2];
    for case in corpus() {
        let shell = name_problem(&case.name, Need::Shell);
        let windows = name_problem(&case.name, Need::PowerShell);
        match case.expect {
            Expect::Written => {
                assert_eq!(shell, None, "{}", case.label);
                assert_eq!(windows, None, "{}", case.label);
            }
            Expect::NotOnWindows => {
                assert_eq!(shell, None, "{}", case.label);
                assert!(windows.is_some(), "{}", case.label);
            }
            Expect::Refused => {
                assert!(shell.is_some(), "{}", case.label);
                assert!(windows.is_some(), "{}", case.label);
            }
        }
        if shell.is_none() {
            written[0] += 1;
            let word = quote_posix(&case.name);
            assert!(
                !word.contains('\\') || case.name.contains('\\'),
                "{}",
                case.label
            );
            assert_eq!(read_posix(&word), case.name, "{}", case.label);
        }
        if windows.is_none() {
            written[1] += 1;
            assert_eq!(
                read_powershell(&quote_powershell(&case.name)),
                case.name,
                "{}",
                case.label
            );
        }
    }
    // The spike's corpus less its bytes that are not UTF-8: 71 names, of
    // which the POSIX form writes 51 and the PowerShell form 41; the
    // other 20 are refused by both.
    assert_eq!(corpus().len(), 71);
    assert_eq!(written, [51, 41]);
}

/// The quote forms, by example: S6's five characters for a POSIX quote,
/// and all five PowerShell quotes doubled.
#[test]
fn the_quote_forms_are_the_spikes() {
    assert_eq!(quote_posix("it's"), "'it'\"'\"'s'");
    assert_eq!(quote_posix("'"), "''\"'\"''");
    assert_eq!(quote_posix("$(id) `x` \\"), "'$(id) `x` \\'");
    assert_eq!(quote_powershell("it's"), "'it''s'");
    assert_eq!(
        quote_powershell("\u{2018}a\u{2019}b\u{201a}c\u{201b}"),
        "'\u{2018}\u{2018}a\u{2019}\u{2019}b\u{201a}\u{201a}c\u{201b}\u{201b}'"
    );
    // The spike's injection: a curly quote must not end the literal.
    let word = quote_powershell("\u{2019}$(id)\u{2019}");
    assert_eq!(read_powershell(&word), "\u{2019}$(id)\u{2019}");
}

/// The refusal's words: the plan's line for one name (40 cells), the
/// counted lines for more, each inside 40 cells, then the names spelled
/// out by the core.
#[test]
fn refusals_say_the_reason_first_and_spell_the_name_out() {
    let refusal = posix_word("C\u{F03A}").unwrap_err();
    cells(
        &refusal.line,
        "No script: 1 name has a hidden character",
        40,
    );
    assert_eq!(refusal.details, ["C[U+F03A]"]);
    let refusal = powershell_word("a\nb").unwrap_err();
    assert_eq!(refusal.details, ["a[U+000A]b"]);
    cells(
        &posix_word("").unwrap_err().line,
        "No script: 1 name is empty or a dot",
        35,
    );
    cells(
        &powershell_native_word("D:\\").unwrap_err().line,
        "No script: 1 name ends in a backslash",
        37,
    );
    cells(
        &powershell_native_word("say \"hi\"").unwrap_err().line,
        "No script: 1 name has a double quote",
        36,
    );
    assert_eq!(posix_word("two words").unwrap(), "'two words'");

    let mut problems = Problems::default();
    for name in ["a\tb", "c\u{200B}d", "e\u{202E}f"] {
        check_place(&posix(&format!("/base/{name}")), Need::Shell, &mut problems);
    }
    check_place(&posix("/base/.hidden/ok"), Need::Shell, &mut problems);
    assert!(!problems.is_empty());
    let refusal = problems.refusal();
    cells(&refusal.line, "No script: hidden characters in 3 names", 39);
    assert_eq!(
        refusal.details,
        ["/base/a[U+0009]b", "/base/c[U+200B]d", "/base/e[U+202E]f"]
    );
    let mut problems = Problems::default();
    check_place(
        &windows("D:\\data\\CON.txt"),
        Need::PowerShell,
        &mut problems,
    );
    check_place(
        &windows("D:\\data\\ok.txt"),
        Need::PowerShell,
        &mut problems,
    );
    let refusal = problems.refusal();
    cells(&refusal.line, "No script: 1 name Windows cannot hold", 37);
    assert_eq!(refusal.details, ["D:\\data\\CON.txt, is a Windows device"]);
}

/// Every counted line fits 40 cells for up to 99 names, and keeps its
/// meaning in the first 40 cells for a thousand.
#[test]
fn counted_refusals_fit_the_display() {
    for (name, need, meaning) in [
        ("a\tb", Need::Shell, "No script: hidden characters in"),
        ("aux", Need::PowerShell, "No script: 1,000 names Windows"),
    ] {
        for (names, whole) in [(99, true), (1000, false)] {
            let mut problems = Problems::default();
            for n in 0..names {
                check_place(&posix(&format!("/base/{n}/{name}")), need, &mut problems);
            }
            let line = problems.refusal().line;
            if whole {
                assert!(line.chars().count() <= 40, "{line}");
            } else {
                assert!(within_cells(&line, meaning), "{line}");
            }
        }
    }
}

/// A place a script cannot name: an archive, a remote folder, a path
/// that skips Windows's checks. Words inside 40 cells.
#[test]
fn places_off_this_computer_are_refused_in_words() {
    let archive = posix("/base/course.zip").into_archive();
    cells(
        &local_text(&archive).unwrap_err().line,
        "No script: the plan is inside an archive",
        40,
    );
    let remote = Place::parse("sftp://host.invalid/srv").unwrap();
    cells(
        &local_text(&remote).unwrap_err().line,
        "No script: the plan has a remote folder",
        39,
    );
    assert_eq!(local_text(&posix("/srv/a")).unwrap().1, Style::Posix);
    assert_eq!(local_text(&windows("D:\\a")).unwrap().1, Style::Windows);
    assert_eq!(
        local_text(&windows("\\\\server\\share\\a")).unwrap().1,
        Style::Windows
    );
}

proptest! {
    /// Any text reads back from its POSIX word, and the word adds no
    /// backslash of its own.
    #[test]
    fn posix_words_read_back(text in any::<String>()) {
        let word = quote_posix(&text);
        prop_assert_eq!(read_posix(&word), text.clone());
        prop_assert_eq!(
            word.matches('\\').count(),
            text.matches('\\').count()
        );
    }

    /// Any text reads back from its PowerShell literal, and the literal
    /// holds an even count of quote characters, so no curly quote can
    /// end it early.
    #[test]
    fn powershell_literals_read_back(text in any::<String>()) {
        let word = quote_powershell(&text);
        prop_assert_eq!(read_powershell(&word), text.clone());
        prop_assert_eq!(word.chars().filter(|c| is_powershell_quote(*c)).count() % 2, 0);
    }

    /// Names made of quotes, the curly ones and the plain one, never give
    /// an odd count of quote characters.
    #[test]
    fn curly_quote_names_stay_even(
        text in "[\u{2018}\u{2019}\u{201a}\u{201b}'a$()` ]{0,24}"
    ) {
        let word = quote_powershell(&text);
        prop_assert_eq!(word.chars().filter(|c| is_powershell_quote(*c)).count() % 2, 0);
        prop_assert_eq!(read_powershell(&word), text.clone());
        prop_assert_eq!(read_posix(&quote_posix(&text)), text);
    }

    /// A text with a hidden character is always refused, by every word
    /// function.
    #[test]
    fn hidden_characters_are_always_refused(
        before in "[a-z ]{0,8}",
        hidden in prop::sample::select(vec!['\0', '\n', '\r', '\t', '\u{1b}', '\u{85}', '\u{2028}', '\u{200b}', '\u{202e}', '\u{feff}', '\u{f03a}']),
        after in "[a-z ]{0,8}",
    ) {
        let text = format!("{before}{hidden}{after}");
        prop_assert!(posix_word(&text).is_err());
        prop_assert!(powershell_word(&text).is_err());
        prop_assert!(powershell_native_word(&text).is_err());
    }
}
