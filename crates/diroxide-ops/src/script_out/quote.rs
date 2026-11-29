//! The quoting module, refusal first (plan commit 22; spike S6).
//!
//! Every path a script holds is checked before it is quoted. A name that
//! cannot be seen or heard (everything the core's
//! [`has_hidden`](diroxide_core::names::has_hidden) reports: control
//! characters, NUL and line breaks among them, format, direction and
//! private-use characters), an empty name, `.` and `..` are refused in
//! words, the path spelled out by the core's own
//! [`spell_out`](diroxide_core::names::spell_out). Then:
//!
//! - **POSIX shells** (`sh`, `dash`, `bash`): the whole text in single
//!   quotes, each single quote inside written as the five characters
//!   `'"'"'` (close, a double-quoted quote, reopen). No backslash is ever
//!   written. Carried 71 of 72 names in S6; NUL, the one it lost, is
//!   refused.
//! - **Windows PowerShell 5.1**: a single-quoted literal in which every
//!   character PowerShell reads as a single quote is doubled: the plain
//!   quote and U+2018, U+2019, U+201A, U+201B. Doubling only the plain
//!   quote let a curly quote end the literal (S6: an injection). The
//!   names Windows cannot hold are refused as well: the reserved
//!   characters, a trailing dot or space, device names, names over 255
//!   characters.
//! - **A native program from PowerShell** (`diro` itself, in the `diro`
//!   form of a Windows plan): 5.1 strips double quotes and loses a
//!   backslash before a quote, so a text with a double quote or ending in
//!   a backslash is refused.
//!
//! A place's text is always Unicode (a [`Place`] holds a `String`), so
//! bytes that are not UTF-8 never reach this module: they are refused
//! where the place is read.

use diroxide_core::names::{has_hidden, spell_out};
use diroxide_core::{Place, PlaceKind};
use diroxide_vfs::{NameRules, check_name_with};

use super::ScriptRefusal;

/// The characters Windows PowerShell reads as a single quote.
const POWERSHELL_QUOTES: [char; 5] = ['\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'];

/// Whether PowerShell reads this character as a single quote.
pub(crate) fn is_powershell_quote(c: char) -> bool {
    POWERSHELL_QUOTES.contains(&c)
}

/// The text as one POSIX shell word: single quotes, each quote inside
/// written `'"'"'`. Never a backslash. The text is not checked: call
/// [`posix_word`] for a checked one.
pub fn quote_posix(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for c in text.chars() {
        if c == '\'' {
            out.push_str("'\"'\"'");
        } else {
            out.push(c);
        }
    }
    out.push('\'');
    out
}

/// The text as one PowerShell single-quoted literal, every single quote
/// PowerShell knows doubled. The text is not checked: call
/// [`powershell_word`] for a checked one.
pub fn quote_powershell(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for c in text.chars() {
        if is_powershell_quote(c) {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
    out
}

/// One text checked and quoted for a POSIX shell, or refused in words: a
/// hidden character (NUL and line breaks among them) or an empty text.
/// For a lane that writes one word of a command line, such as a schedule
/// line's program path (lane TK).
pub fn posix_word(text: &str) -> Result<String, ScriptRefusal> {
    check_text(text)?;
    Ok(quote_posix(text))
}

/// One text checked and quoted for PowerShell, or refused in words, as
/// [`posix_word`].
pub fn powershell_word(text: &str) -> Result<String, ScriptRefusal> {
    check_text(text)?;
    Ok(quote_powershell(text))
}

/// One text given to a native program from PowerShell (a Task Scheduler
/// line, the `diro` form): checked as [`powershell_word`], and refused
/// with a double quote or a backslash at its end, which 5.1 does not pass
/// through whole (S6).
pub fn powershell_native_word(text: &str) -> Result<String, ScriptRefusal> {
    check_text(text)?;
    if let Some(why) = native_problem(text) {
        return Err(Problems::one(why, text).refusal());
    }
    Ok(quote_powershell(text))
}

fn check_text(text: &str) -> Result<(), ScriptRefusal> {
    let why = if text.is_empty() {
        Some(Why::Dot)
    } else if has_hidden(text) {
        Some(Why::Hidden)
    } else {
        None
    };
    match why {
        Some(why) => Err(Problems::one(why, text).refusal()),
        None => Ok(()),
    }
}

/// Why a name is refused. The order is the order the refusal says them:
/// the first kind found decides the line, the rest are said after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Why {
    /// A character that cannot be seen or heard.
    Hidden,
    /// An empty name, `.` or `..`.
    Dot,
    /// A name Windows cannot hold.
    Windows,
    /// A double quote, for a native program from PowerShell.
    DoubleQuote,
    /// A backslash at the end, for a native program from PowerShell.
    TrailingBackslash,
}

impl Why {
    /// The refusal's first line: "No script: 1 name has a hidden
    /// character" (40), "No script: hidden characters in 3 names" (39).
    fn line(self, names: usize) -> String {
        let n = diroxide_core::format::grouped(names as u64);
        match (self, names) {
            (Why::Hidden, 1) => "No script: 1 name has a hidden character".to_owned(),
            (Why::Hidden, _) => format!("No script: hidden characters in {n} names"),
            (Why::Dot, 1) => "No script: 1 name is empty or a dot".to_owned(),
            (Why::Dot, _) => format!("No script: {n} names are empty or a dot"),
            (Why::Windows, 1) => "No script: 1 name Windows cannot hold".to_owned(),
            (Why::Windows, _) => format!("No script: {n} names Windows cannot hold"),
            (Why::DoubleQuote, 1) => "No script: 1 name has a double quote".to_owned(),
            (Why::DoubleQuote, _) => format!("No script: {n} names have a double quote"),
            (Why::TrailingBackslash, 1) => "No script: 1 name ends in a backslash".to_owned(),
            (Why::TrailingBackslash, _) => format!("No script: {n} names end in a backslash"),
        }
    }
}

/// The problems found in a script's names, gathered before any refusal.
#[derive(Debug, Default)]
pub(crate) struct Problems {
    found: Vec<(Why, String)>,
}

impl Problems {
    fn one(why: Why, text: &str) -> Self {
        let mut problems = Self::default();
        problems.add(why, text, None);
        problems
    }

    fn add(&mut self, why: Why, path: &str, detail: Option<String>) {
        let mut line = spell_out(path).into_owned();
        if let Some(detail) = detail {
            line.push_str(", ");
            line.push_str(&detail);
        }
        if !self.found.iter().any(|(w, l)| *w == why && *l == line) {
            self.found.push((why, line));
        }
    }

    /// Whether nothing was found.
    pub(crate) fn is_empty(&self) -> bool {
        self.found.is_empty()
    }

    /// The refusal: the line of the first kind of problem, counted, then
    /// every name of that kind spelled out, then the others.
    pub(crate) fn refusal(mut self) -> ScriptRefusal {
        self.found.sort_by_key(|(why, _)| *why);
        let first = self.found.first().map_or(Why::Hidden, |(why, _)| *why);
        let count = self.found.iter().filter(|(why, _)| *why == first).count();
        ScriptRefusal::new(
            first.line(count),
            self.found.into_iter().map(|(_, line)| line).collect(),
        )
    }
}

/// How a script's paths are written: the shell family they belong to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Style {
    /// A `/` path, for `sh` and `bash`.
    Posix,
    /// A drive letter or a share, for PowerShell.
    Windows,
}

impl Style {
    /// The text quoted for this style.
    pub(crate) fn quote(self, text: &str) -> String {
        match self {
            Style::Posix => quote_posix(text),
            Style::Windows => quote_powershell(text),
        }
    }
}

/// The local path of a place and its style, or the refusal's line for a
/// place that is not on this computer or whose root no script can name
/// safely (`\\?\` and `\\.\` skip Windows's own checks).
pub(crate) fn local_text(place: &Place) -> Result<(&str, Style), ScriptRefusal> {
    match place.kind() {
        PlaceKind::Local => {}
        PlaceKind::Archive => {
            return Err(ScriptRefusal::new(
                "No script: the plan is inside an archive".to_owned(),
                vec![spell_out(&place.to_string()).into_owned()],
            ));
        }
        PlaceKind::Remote => {
            return Err(ScriptRefusal::new(
                "No script: the plan has a remote folder".to_owned(),
                vec![spell_out(&place.to_string()).into_owned()],
            ));
        }
    }
    let Some(path) = place.local_path() else {
        return Err(ScriptRefusal::new(
            "No script: the plan has a remote folder".to_owned(),
            vec![spell_out(&place.to_string()).into_owned()],
        ));
    };
    if path.starts_with('/') {
        return Ok((path, Style::Posix));
    }
    if path.starts_with("\\\\?\\") || path.starts_with("\\\\.\\") || path.starts_with("//") {
        return Err(ScriptRefusal::new(
            "No script: a path skips Windows checks".to_owned(),
            vec![spell_out(path).into_owned()],
        ));
    }
    let bytes = path.as_bytes();
    let drive = bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == b":\\";
    if drive || path.starts_with("\\\\") {
        return Ok((path, Style::Windows));
    }
    Err(ScriptRefusal::new(
        "No script: a path has no root".to_owned(),
        vec![spell_out(path).into_owned()],
    ))
}

/// The names in a place, from its top down, and the top's own text: the
/// parts every check walks.
pub(crate) fn names_of(place: &Place) -> (String, Vec<String>) {
    let mut names = Vec::new();
    let mut at = place.clone();
    while let Some(name) = at.name() {
        names.push(name.to_owned());
        match at.parent() {
            Some(parent) => at = parent,
            None => break,
        }
    }
    names.reverse();
    (at.to_string(), names)
}

/// What a script asks of its paths.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Need {
    /// Only what every shell needs: no hidden character, no empty or dot
    /// name.
    Shell,
    /// PowerShell's cmdlets and .NET calls: and a name Windows can hold.
    PowerShell,
    /// A native program from PowerShell: and no double quote, no
    /// backslash at the end.
    PowerShellNative,
}

/// Checks one place for a script, adding what is wrong to `problems`.
pub(crate) fn check_place(place: &Place, need: Need, problems: &mut Problems) {
    let full = place.to_string();
    let (top, names) = names_of(place);
    if has_hidden(&top) {
        problems.add(Why::Hidden, &full, None);
    }
    for name in &names {
        if let Some((why, detail)) = name_problem(name, need) {
            problems.add(why, &full, detail);
        }
    }
    if need == Need::PowerShellNative
        && let Some(why) = native_problem(&full)
    {
        problems.add(why, &full, None);
    }
}

/// Checks a name given on its own (a rename's old or new name, as a
/// `diro rename` argument), adding a problem under the path it is about.
pub(crate) fn check_name(name: &str, full: &str, need: Need, problems: &mut Problems) {
    if let Some((why, detail)) = name_problem(name, need) {
        problems.add(why, full, detail);
    } else if need == Need::PowerShellNative
        && let Some(why) = native_problem(name)
    {
        problems.add(why, full, None);
    }
}

/// What is wrong with one name for a script that needs `need`, with the
/// file system's reason in words for a name Windows cannot hold.
pub(crate) fn name_problem(name: &str, need: Need) -> Option<(Why, Option<String>)> {
    if has_hidden(name) {
        return Some((Why::Hidden, None));
    }
    if name.is_empty() || name == "." || name == ".." {
        return Some((Why::Dot, None));
    }
    if need == Need::Shell {
        return None;
    }
    let windows = NameRules {
        windows: true,
        max_length: Some(255),
        length_in_utf16: true,
    };
    check_name_with(name, &[], &windows)
        .into_iter()
        .find(|issue| issue.refused(&windows))
        .map(|issue| (Why::Windows, Some(issue.describe())))
}

fn native_problem(text: &str) -> Option<Why> {
    if text.contains('"') {
        Some(Why::DoubleQuote)
    } else if text.ends_with('\\') {
        Some(Why::TrailingBackslash)
    } else {
        None
    }
}
