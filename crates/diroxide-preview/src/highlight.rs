//! Highlighting as a tokenizer (research/syntax-highlighting.md, R17):
//! syntect with its pure-Rust regex engine and bat's grammars (two-face)
//! reads a file's lines into token classes, words such as "keyword" and
//! "function name", never colors. Each frontend's theme turns a class
//! into a style with an attribute; the viewer's words-first commands say
//! the class ("Function name: parse_args, line 40"). Color is decoration,
//! never the only way to learn anything.
//!
//! The guardrails are part of the feature (R17): only the nine languages
//! of the allow-list ([`Language`]); only a file of at most 512 KiB,
//! 10,000 lines and no line over 2,000 characters ([`Caps`]), said in
//! words when it is over ("Highlighting off: over 512 KiB"); the parse on
//! a worker thread, with the cancel and a deadline checked before every
//! line ([`Session::start`]); the same limits kept again inside the
//! parse, so no caller can give the grammar a line longer than
//! [`MAX_FED_LINE_CHARS`] or more than the caps (FZ6: the bound holds by
//! construction); at most one highlighter thread at a time; and a parse
//! that overruns its deadline pauses highlighting for the session
//! ("Highlighting stopped: took too long"), since a hang inside one line
//! cannot be cancelled in Rust. The syntax set loads on first use, on
//! the worker.
//!
//! The syntax set is the `syntax-set` feature of this crate, on by
//! default; without it, highlighting says "Highlighting off: not in this
//! build" and the classes are never filled.

#[cfg(feature = "syntax-set")]
mod engine;
mod language;
mod scopes;
mod structured;
mod symbols;
mod worker;

#[cfg(feature = "syntax-set")]
use std::borrow::Cow;
use std::time::{Duration, Instant};

pub use language::Language;
pub use scopes::{class_of_scopes, rule_of};
pub use structured::{Validity, validity};
pub use symbols::{Symbol, SymbolKind, markdown_headings, structure_symbols};
pub use worker::{Job, Session};

use crate::classes::ClassRun;

/// The limits highlighting keeps (the `[viewer]` settings `highlight_*`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Caps {
    /// The largest file, in bytes.
    pub max_bytes: u64,
    /// The most lines.
    pub max_lines: u64,
    /// The longest line, in characters.
    pub max_line_chars: u64,
    /// How long the parse may take before highlighting stops for the
    /// session.
    pub deadline: Duration,
}

impl Default for Caps {
    fn default() -> Self {
        Self {
            max_bytes: 512 * 1024,
            max_lines: 10_000,
            max_line_chars: 2_000,
            deadline: Duration::from_secs(2),
        }
    }
}

impl Caps {
    /// Whether lines of a file `bytes` long may be highlighted; the
    /// refusal says why not.
    pub fn check(&self, bytes: u64, lines: &[String]) -> Result<(), Refusal> {
        if bytes > self.max_bytes {
            return Err(Refusal::TooLarge {
                max_bytes: self.max_bytes,
            });
        }
        if lines.len() as u64 > self.max_lines {
            return Err(Refusal::TooManyLines {
                max: self.max_lines,
            });
        }
        if lines.iter().any(|l| {
            l.len() as u64 > self.max_line_chars && l.chars().count() as u64 > self.max_line_chars
        }) {
            return Err(Refusal::LineTooLong {
                max: self.max_line_chars,
            });
        }
        Ok(())
    }
}

/// Why a file is not highlighted. Each says so once, in words, inside 40
/// cells ([`Refusal::line`]); a language off the allow-list is plain text
/// and says nothing.
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The file is larger than the cap.
    TooLarge {
        /// The cap, in bytes.
        max_bytes: u64,
    },
    /// The file has more lines than the cap.
    TooManyLines {
        /// The cap.
        max: u64,
    },
    /// A line is longer than the cap.
    LineTooLong {
        /// The cap, in characters.
        max: u64,
    },
    /// An earlier parse overran its deadline; highlighting waits for the
    /// next session.
    Paused,
    /// The parse overran its deadline now.
    TookTooLong,
    /// The build has no syntax set.
    NotInBuild,
    /// The syntax set has no grammar for the language.
    NoGrammar,
}

impl Refusal {
    /// The line to say, once, meaning first: "Highlighting off: over 512
    /// KiB", "Highlighting stopped: took too long".
    pub fn line(&self) -> String {
        match self {
            Refusal::TooLarge { max_bytes } => {
                format!("Highlighting off: over {}", kib_words(*max_bytes))
            }
            Refusal::TooManyLines { max } => format!(
                "Highlighting off: over {} lines",
                diroxide_core::format::grouped(*max)
            ),
            Refusal::LineTooLong { .. } => "Highlighting off: a line is too long".to_owned(),
            Refusal::Paused => "Highlighting paused for this session".to_owned(),
            Refusal::TookTooLong => "Highlighting stopped: took too long".to_owned(),
            Refusal::NotInBuild => "Highlighting off: not in this build".to_owned(),
            Refusal::NoGrammar => "Highlighting off: no grammar".to_owned(),
        }
    }
}

/// A cap in the units the settings use: "512 KiB", "2 MiB".
fn kib_words(bytes: u64) -> String {
    let kib = bytes / 1024;
    if kib >= 1024 && kib.is_multiple_of(1024) {
        format!("{} MiB", kib / 1024)
    } else {
        format!("{} KiB", diroxide_core::format::grouped(kib))
    }
}

/// A file's lines in token classes, and its symbols from the same parse.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Highlighted {
    /// For each line, its runs, in order; empty for a plain line.
    pub runs: Vec<Vec<ClassRun>>,
    /// The file's symbols in file order: from the grammar's names for
    /// code, from [`structure_symbols`] for structured text.
    pub symbols: Vec<Symbol>,
}

/// Whether this build has the syntax set.
pub const fn is_built() -> bool {
    cfg!(feature = "syntax-set")
}

/// Loads the syntax set now, if it is not loaded, and warms the nine
/// grammars (their patterns compiled by a parse of a short text each),
/// and says how long the load took (`None` without the syntax set). The
/// worker calls it before a file's deadline starts, so neither the load
/// nor a grammar's first use counts against the deadline (FZ6); the
/// bench, spike H2 and the fuzz target call it too.
pub fn load_syntax_set() -> Option<Duration> {
    #[cfg(feature = "syntax-set")]
    {
        engine::syntax_set();
        engine::warm();
        engine::load_time()
    }
    #[cfg(not(feature = "syntax-set"))]
    {
        None
    }
}

/// The names of the grammars in the syntax set: for the test that the
/// nine languages are all there.
pub fn grammar_names() -> Vec<String> {
    #[cfg(feature = "syntax-set")]
    {
        engine::syntax_set()
            .syntaxes()
            .iter()
            .map(|s| s.name.clone())
            .collect()
    }
    #[cfg(not(feature = "syntax-set"))]
    {
        Vec::new()
    }
}

/// The work one highlighting may do, checked as it goes (FZ6), so the
/// bound holds by construction and not by the caller's care: the grammar
/// is given no line longer than `max_line_chars` characters or
/// `max_line_bytes` bytes (that line stays plain), no more than
/// `max_bytes` in all and no more than `max_lines` lines (the rest stay
/// plain), and the deadline and the cancel are checked before every
/// line. A line's parse cannot be stopped from outside, so the time is at
/// most the deadline plus the parse of one line within the line limits,
/// never more.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(feature = "syntax-set"), allow(dead_code))]
pub(crate) struct Budget {
    pub max_bytes: u64,
    pub max_lines: u64,
    pub max_line_chars: u64,
    pub max_line_bytes: u64,
    pub deadline: Option<Instant>,
}

impl Budget {
    /// The budget of the caps, with the deadline counted from `since`;
    /// the line limits never above [`MAX_FED_LINE_CHARS`] and
    /// [`MAX_FED_LINE_BYTES`].
    pub(crate) fn of(caps: &Caps, since: Instant) -> Self {
        Self {
            max_bytes: caps.max_bytes,
            max_lines: caps.max_lines,
            max_line_chars: caps.max_line_chars.min(MAX_FED_LINE_CHARS),
            max_line_bytes: MAX_FED_LINE_BYTES,
            deadline: Some(since + caps.deadline),
        }
    }

    /// Whether a line is longer than the grammar is given: by bytes
    /// first, so the count of characters runs only on a long line.
    #[cfg(feature = "syntax-set")]
    fn too_long(&self, line: &str) -> bool {
        line.len() as u64 > self.max_line_bytes
            || (line.len() as u64 > self.max_line_chars
                && line.chars().count() as u64 > self.max_line_chars)
    }
}

/// The longest line the grammar is ever given, in characters, whatever
/// the `highlight_max_line_chars` setting says (FZ6). syntect's parse of
/// one line runs to its end and cannot be stopped, and some grammars'
/// backreference patterns are compiled and run again at each token of a
/// line, each up to the regex engine's backtracking limit, so one line's
/// cost grows faster than its length: a line of 1,000 backticks took 1.3
/// seconds in a release build, 2,000 took 3.3. The ceiling is the largest
/// round value at which the worst line built (Markdown, a line of `~~`)
/// takes at most a quarter of the default deadline in a release build:
/// at 500 bytes 0.25 seconds, at 750 already 0.47. Past it a line stays
/// plain, and is still shown and read whole.
pub const MAX_FED_LINE_CHARS: u64 = 500;

/// The same ceiling in bytes, since the engine's cost follows bytes: 500
/// accented letters are 1,000 bytes.
pub const MAX_FED_LINE_BYTES: u64 = 500;

/// What one highlighting gave the grammar: for the tests that prove the
/// budget by counting work, never by a clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Work {
    /// The lines given to the grammar.
    pub lines_fed: u64,
    /// Their bytes, in all.
    pub bytes_fed: u64,
    /// The longest of them, in characters.
    pub longest_fed: u64,
    /// The longest of them, in bytes.
    pub longest_fed_bytes: u64,
    /// The lines left plain because they were over the line limits.
    pub lines_too_long: u64,
    /// Markdown fences whose language was taken off before the grammar
    /// saw them, being off the allow-list.
    pub fences_unnamed: u64,
}

/// Highlights lines now, on this thread, within the default [`Caps`]
/// (their deadline counted from now unless `deadline` is given), the
/// deadline checked before every line. For the tests; a frontend uses
/// [`Session::start`].
pub fn highlight_lines(
    language: Language,
    lines: &[String],
    deadline: Option<Instant>,
) -> Result<Highlighted, Refusal> {
    let mut budget = Budget::of(&Caps::default(), Instant::now());
    budget.deadline = deadline;
    highlight_with(language, lines, budget, &|| false).map(|(out, _)| out)
}

/// Highlights lines now within `caps` (the deadline counted from now),
/// giving the grammar no line over `max_line_bytes` bytes, at most
/// [`MAX_FED_LINE_BYTES`]. For the fuzz target, which keeps lines short so
/// its time limit measures growth, not the sanitizer's slowdown.
pub fn highlight_within(
    language: Language,
    lines: &[String],
    caps: &Caps,
    max_line_bytes: u64,
) -> Result<Highlighted, Refusal> {
    let mut budget = Budget::of(caps, Instant::now());
    budget.max_line_bytes = max_line_bytes.min(MAX_FED_LINE_BYTES);
    highlight_with(language, lines, budget, &|| false).map(|(out, _)| out)
}

/// A Markdown code fence as CommonMark has it: up to three spaces, three
/// or more backticks or tildes, then the info string. Its character, the
/// run's length, and where the info string starts and ends, in bytes.
#[cfg(feature = "syntax-set")]
fn fence_of(line: &str) -> Option<(u8, usize, usize, usize)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line.as_bytes()[indent..];
    let mark = *rest.first()?;
    if mark != b'`' && mark != b'~' {
        return None;
    }
    let run = rest.iter().take_while(|&&b| b == mark).count();
    if run < 3 {
        return None;
    }
    let info = &line[indent + run..];
    if mark == b'`' && info.contains('`') {
        return None;
    }
    let start = indent + run + (info.len() - info.trim_start().len());
    let end = line.trim_end().len().max(start);
    Some((mark, run, start, end))
}

/// The Markdown line the grammar is given (FZ6, R17): a fence that opens
/// a block in a language off the allow-list loses its language, the same
/// length in spaces, so the grammar colors a plain code block and never
/// loads a grammar that has not passed the hang test (twelve such fences
/// took 2.4 seconds on first use). What is shown and read is the line as
/// written; only the grammar's copy changes. `open` follows the fences.
#[cfg(feature = "syntax-set")]
fn markdown_fed<'a>(line: &'a str, open: &mut Option<(u8, usize)>) -> (Cow<'a, str>, bool) {
    let Some((mark, run, start, end)) = fence_of(line) else {
        return (Cow::Borrowed(line), false);
    };
    if let Some((open_mark, open_run)) = *open {
        if mark == open_mark && run >= open_run && start == end {
            *open = None;
        }
        return (Cow::Borrowed(line), false);
    }
    *open = Some((mark, run));
    let info = &line[start..end];
    let name = info.split_whitespace().next().unwrap_or_default();
    if name.is_empty() || crate::doc::fence_language(name).is_some() {
        return (Cow::Borrowed(line), false);
    }
    let mut fed = String::with_capacity(line.len());
    fed.push_str(&line[..start]);
    fed.extend(std::iter::repeat_n(' ', end - start));
    fed.push_str(&line[end..]);
    (Cow::Owned(fed), true)
}

/// The same with a budget of its own and a cancel check before every
/// line; `Ok` with fewer lines of runs than lines when cancelled. Lines
/// past the budget stay plain (empty runs); the deadline passing is
/// "Highlighting stopped: took too long".
pub(crate) fn highlight_with(
    language: Language,
    lines: &[String],
    budget: Budget,
    cancelled: &dyn Fn() -> bool,
) -> Result<(Highlighted, Work), Refusal> {
    #[cfg(feature = "syntax-set")]
    {
        let mut parser = engine::LineParser::new(language, false).ok_or(Refusal::NoGrammar)?;
        let structure = structure_symbols(language, lines);
        let mut out = Highlighted {
            runs: Vec::with_capacity(lines.len()),
            symbols: Vec::new(),
        };
        let mut work = Work::default();
        // Once the grammar fails, or the budget's bytes or lines are
        // spent, the rest of the file is plain.
        let mut stopped = false;
        let mut fence: Option<(u8, usize)> = None;
        for (n, line) in lines.iter().enumerate() {
            if cancelled() {
                return Ok((out, work));
            }
            if budget.deadline.is_some_and(|d| Instant::now() > d) {
                return Err(Refusal::TookTooLong);
            }
            if stopped {
                out.runs.push(Vec::new());
                continue;
            }
            if budget.too_long(line) {
                work.lines_too_long += 1;
                out.runs.push(Vec::new());
                continue;
            }
            if work.lines_fed >= budget.max_lines
                || work.bytes_fed + line.len() as u64 > budget.max_bytes
            {
                stopped = true;
                out.runs.push(Vec::new());
                continue;
            }
            work.lines_fed += 1;
            work.bytes_fed += line.len() as u64;
            work.longest_fed = work.longest_fed.max(line.chars().count() as u64);
            work.longest_fed_bytes = work.longest_fed_bytes.max(line.len() as u64);
            let fed = if language == Language::Markdown {
                let (fed, unnamed) = markdown_fed(line, &mut fence);
                work.fences_unnamed += u64::from(unnamed);
                fed
            } else {
                Cow::Borrowed(line.as_str())
            };
            match parser.line(&fed) {
                Some(parsed) => {
                    if structure.is_none() {
                        out.symbols.extend(code_symbols(line, n, &parsed.names));
                    }
                    out.runs.push(parsed.runs);
                }
                None => {
                    stopped = true;
                    out.runs.push(Vec::new());
                }
            }
        }
        if let Some(structure) = structure {
            out.symbols = structure;
        }
        Ok((out, work))
    }
    #[cfg(not(feature = "syntax-set"))]
    {
        let _ = (language, lines, budget, cancelled);
        Err(Refusal::NotInBuild)
    }
}

/// The symbols the grammar named on one line of code.
#[cfg(feature = "syntax-set")]
fn code_symbols<'a>(
    line: &'a str,
    n: usize,
    names: &'a [engine::Named],
) -> impl Iterator<Item = Symbol> + 'a {
    names.iter().filter_map(move |named| {
        let kind = match named.kind {
            engine::NameKind::Function => SymbolKind::Function,
            engine::NameKind::Type => SymbolKind::Type,
            engine::NameKind::Impl => SymbolKind::Impl,
            engine::NameKind::Module => SymbolKind::Module,
            engine::NameKind::Section => return None,
        };
        let name = line.get(named.start as usize..named.end as usize)?.trim();
        (!name.is_empty()).then(|| Symbol::new(kind, name, n))
    })
}

/// Every scope the grammar pushes on these lines, by name: for the tests
/// that check the scopes the mapper depends on.
pub fn scopes_of(language: Language, lines: &[String]) -> Vec<String> {
    #[cfg(feature = "syntax-set")]
    {
        let Some(mut parser) = engine::LineParser::new(language, true) else {
            return Vec::new();
        };
        let mut scopes: Vec<String> = lines
            .iter()
            .filter_map(|line| parser.line(line))
            .flat_map(|out| out.scopes)
            .collect();
        scopes.sort();
        scopes.dedup();
        scopes
    }
    #[cfg(not(feature = "syntax-set"))]
    {
        let _ = (language, lines);
        Vec::new()
    }
}

#[cfg(test)]
mod tests;
