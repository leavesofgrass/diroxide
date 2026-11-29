//! The highlighter's guardrails, and spike H2 (research/alpha2-plan.md
//! 4.7): the nine samples under the worker with a two-second deadline,
//! arbitrary text per language with no hang past the deadline, the
//! pause-for-the-session path, and the syntax set's first-use load time
//! (printed with `--no-capture`). `DIRO_FUZZ_SECONDS=60` runs the fuzz
//! pass for that long in all; without it, a short pass.

// Without the syntax set most of these tests are compiled out.
#![cfg_attr(not(feature = "syntax-set"), allow(unused_imports, dead_code))]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use proptest::prelude::*;
use proptest::strategy::ValueTree;
use proptest::test_runner::{Config, RngAlgorithm, TestRng, TestRunner};

use super::*;
use crate::classes::runs_fit;

/// The sample of each language in `fixtures/viewer/code/`.
pub(super) const SAMPLES: [(Language, &str); 9] = [
    (Language::Markdown, "report.md"),
    (Language::Json, "data.json"),
    (Language::Toml, "config.toml"),
    (Language::Yaml, "ci.yaml"),
    (Language::Shell, "build.sh"),
    (Language::Rust, "main.rs"),
    (Language::Python, "sample.py"),
    (Language::Html, "page.html"),
    (Language::Css, "site.css"),
];

pub(super) fn sample_lines(name: &str) -> Vec<String> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/viewer/code")
        .join(name);
    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    text.lines().map(str::to_owned).collect()
}

#[test]
fn the_caps_say_why_a_file_is_plain_in_40_cells() {
    let caps = Caps::default();
    let small = vec!["fn main() {}".to_owned()];
    assert_eq!(caps.check(12, &small), Ok(()));
    let refusal = caps.check(600 * 1024, &small).unwrap_err();
    assert_eq!(refusal.line(), "Highlighting off: over 512 KiB");
    let many = vec![String::new(); 10_001];
    assert_eq!(
        caps.check(10_001, &many).unwrap_err().line(),
        "Highlighting off: over 10,000 lines"
    );
    let long = vec!["x".repeat(2_001)];
    assert_eq!(
        caps.check(2_001, &long).unwrap_err().line(),
        "Highlighting off: a line is too long"
    );
    let accents = vec!["\u{e9}".repeat(1_500)];
    assert_eq!(caps.check(3_000, &accents), Ok(()), "characters, not bytes");
    for refusal in [
        Refusal::TooLarge { max_bytes: 2 << 20 },
        Refusal::TooManyLines { max: 10_000 },
        Refusal::LineTooLong { max: 2_000 },
        Refusal::Paused,
        Refusal::TookTooLong,
        Refusal::NotInBuild,
        Refusal::NoGrammar,
    ] {
        let line = refusal.line();
        assert!(line.chars().count() <= 40, "{line}");
        assert!(line.starts_with("Highlighting "), "{line}");
    }
    assert_eq!(
        Refusal::TooLarge { max_bytes: 2 << 20 }.line(),
        "Highlighting off: over 2 MiB"
    );
}

#[cfg(feature = "syntax-set")]
#[test]
fn the_syntax_set_has_all_nine_grammars() {
    let names = grammar_names();
    for language in Language::ALL {
        assert!(
            names.iter().any(|n| n == language.syntax_name()),
            "{} ({}) is missing",
            language.name(),
            language.syntax_name()
        );
    }
}

#[cfg(feature = "syntax-set")]
#[test]
fn spike_h2_each_sample_highlights_inside_the_deadline() {
    let load = load_syntax_set().unwrap_or_default();
    let profile = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    eprintln!("H2: syntax set first-use load {load:?} ({profile})");
    let session = Session::new();
    for (language, name) in SAMPLES {
        let lines = Arc::new(sample_lines(name));
        let bytes: u64 = lines.iter().map(|l| l.len() as u64 + 1).sum();
        let started = Instant::now();
        let mut job = session
            .start(language, Arc::clone(&lines), bytes, Caps::default())
            .unwrap();
        let done = job
            .wait()
            .unwrap_or_else(|r| panic!("{name}: {}", r.line()));
        eprintln!("H2: {name} in {:?}", started.elapsed());
        assert_eq!(done.runs.len(), lines.len(), "{name}");
        for (line, runs) in lines.iter().zip(&done.runs) {
            assert!(runs_fit(line, runs), "{name}: {line:?} {runs:?}");
        }
        assert!(
            done.runs.iter().any(|r| !r.is_empty()),
            "{name} has some classes"
        );
    }
    assert!(!session.is_paused());
}

#[cfg(feature = "syntax-set")]
#[test]
fn a_parse_past_its_deadline_pauses_the_session() {
    let session = Session::new();
    let lines: Arc<Vec<String>> = Arc::new(
        (0..3_000)
            .map(|i| format!("fn f{i}() {{ let x = \"{i}\"; }}"))
            .collect(),
    );
    let caps = Caps {
        deadline: Duration::from_nanos(1),
        ..Caps::default()
    };
    let mut job = session
        .start(Language::Rust, Arc::clone(&lines), 100_000, caps)
        .unwrap();
    let refusal = job.wait().unwrap_err();
    assert_eq!(refusal.line(), "Highlighting stopped: took too long");
    assert!(session.is_paused());
    let again = session
        .start(Language::Rust, lines, 100_000, Caps::default())
        .unwrap_err();
    assert_eq!(again.line(), "Highlighting paused for this session");
    assert!(!Session::new().is_paused(), "a new session starts fresh");
}

#[cfg(feature = "syntax-set")]
#[test]
fn a_cancelled_job_ends_without_runs() {
    let session = Session::new();
    let lines: Arc<Vec<String>> = Arc::new(vec!["x = 1".to_owned(); 5_000]);
    let job = session
        .start(Language::Python, lines, 30_000, Caps::default())
        .unwrap();
    job.cancel();
    drop(job);
    let mut next = session
        .start(
            Language::Toml,
            Arc::new(vec!["a = 1".to_owned()]),
            6,
            Caps::default(),
        )
        .unwrap();
    assert_eq!(next.wait().unwrap().runs.len(), 1, "the next one runs");
}

#[cfg(not(feature = "syntax-set"))]
#[test]
fn without_the_syntax_set_it_says_so() {
    let refusal = Session::new()
        .start(Language::Rust, Arc::new(Vec::new()), 0, Caps::default())
        .unwrap_err();
    assert_eq!(refusal.line(), "Highlighting off: not in this build");
}

/// The text the fuzz pass feeds: what grammars react to, in any order.
fn code_like() -> impl Strategy<Value = String> {
    let pieces = prop::sample::select(vec![
        "(", ")", "[", "]", "{", "}", "<", ">", "\"", "'", "`", "\\", "/", "*", "#", "?", ":", ";",
        ",", ".", "=", "!", "-", "+", "|", "&", "$", "%", "@", "~", "^", " ", "\t", "\n", "a",
        "fn", "def", "let", "i", "0", "1", "x", "//", "/*", "*/", "<!--", "-->", "```", "#!",
        "\u{e9}", "\u{65e5}", "\r",
    ]);
    prop::collection::vec(pieces, 0..120).prop_map(|parts| parts.concat())
}

#[cfg(feature = "syntax-set")]
#[test]
fn spike_h2_arbitrary_text_never_hangs_past_the_deadline() {
    let seconds: u64 = std::env::var("DIRO_FUZZ_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    let budget = Duration::from_secs(seconds);
    let started = Instant::now();
    let session = Session::new();
    let mut cases = 0u64;
    for (round, language) in Language::ALL.into_iter().enumerate() {
        let mut runner = TestRunner::new_with_rng(
            Config {
                failure_persistence: None,
                ..Config::default()
            },
            TestRng::from_seed(RngAlgorithm::ChaCha, &[round as u8 + 1; 32]),
        );
        let share = budget / Language::ALL.len() as u32;
        let until = started + share * (round as u32 + 1);
        let mut here = 0u32;
        loop {
            let text = code_like().new_tree(&mut runner).unwrap().current();
            let lines: Arc<Vec<String>> = Arc::new(text.lines().map(str::to_owned).collect());
            let bytes = text.len() as u64;
            let mut job = session
                .start(language, lines, bytes, Caps::default())
                .unwrap();
            match job.wait() {
                Ok(_) => {}
                Err(refusal) => panic!("{}: {} on {text:?}", language.name(), refusal.line()),
            }
            cases += 1;
            here += 1;
            if Instant::now() >= until && here >= 8 {
                break;
            }
        }
    }
    eprintln!(
        "H2: fuzz pass, {cases} inputs over the nine languages in {:?}, no hang",
        started.elapsed()
    );
    assert!(!session.is_paused());
}

#[test]
fn the_default_build_brings_no_c_regex_engine_and_no_yaml_or_plist_loader() {
    let lock = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.lock");
    let text = std::fs::read_to_string(&lock).unwrap();
    for name in ["onig", "onig_sys", "yaml-rust", "plist"] {
        let line = format!("name = \"{name}\"");
        assert!(
            !text.lines().any(|l| l.trim() == line),
            "{name} is in the lock file"
        );
    }
}

#[cfg(feature = "syntax-set")]
#[test]
fn each_sample_has_the_scopes_the_mapper_depends_on() {
    let expected: [(&str, &[&str]); 9] = [
        (
            "report.md",
            &[
                "markup.heading",
                "entity.name.section",
                "markup.bold",
                "markup.raw",
                "markup.underline.link",
            ],
        ),
        (
            "data.json",
            &[
                "meta.mapping.key",
                "string.quoted",
                "constant.numeric",
                "constant.language",
            ],
        ),
        (
            "config.toml",
            &[
                "comment",
                "entity.name.table",
                "entity.name.tag.toml",
                "string.quoted",
                "constant.numeric",
            ],
        ),
        (
            "ci.yaml",
            &["comment", "entity.name.tag.yaml", "string.unquoted"],
        ),
        (
            "build.sh",
            &[
                "comment",
                "entity.name.function",
                "keyword.control",
                "string.quoted",
                "variable.function",
            ],
        ),
        (
            "main.rs",
            &[
                "comment",
                "entity.name.function",
                "entity.name.struct",
                "entity.name.enum",
                "entity.name.impl",
                "entity.name.module",
                "storage.type",
                "keyword",
                "string.quoted",
                "constant.numeric",
                "punctuation.section.block",
            ],
        ),
        (
            "sample.py",
            &[
                "comment",
                "entity.name.function",
                "entity.name.class",
                "keyword",
                "string.quoted",
            ],
        ),
        (
            "page.html",
            &[
                "comment",
                "entity.name.tag",
                "entity.other.attribute-name",
                "string.quoted",
            ],
        ),
        (
            "site.css",
            &[
                "comment",
                "entity.name.tag",
                "entity.other.attribute-name",
                "support.type.property-name",
                "constant.numeric",
            ],
        ),
    ];
    for ((language, name), (sample, wanted)) in SAMPLES.into_iter().zip(expected) {
        assert_eq!(name, sample);
        let scopes = scopes_of(language, &sample_lines(name));
        for prefix in wanted {
            assert!(
                scopes
                    .iter()
                    .any(|s| s == prefix || s.starts_with(&format!("{prefix}."))),
                "{name} has no {prefix} scope"
            );
        }
    }
}

#[cfg(feature = "syntax-set")]
#[test]
fn each_sample_yields_the_kinds_it_holds() {
    use crate::classes::TokenClass as C;
    let expected: [&[C]; 9] = [
        &[C::Heading, C::Emphasis, C::Code, C::Link, C::Comment],
        &[
            C::Attribute,
            C::String,
            C::Number,
            C::Constant,
            C::Punctuation,
        ],
        &[C::Comment, C::Attribute, C::Heading, C::String, C::Number],
        &[C::Comment, C::Attribute, C::String],
        &[
            C::Comment,
            C::FunctionName,
            C::Keyword,
            C::String,
            C::Variable,
        ],
        &[
            C::Comment,
            C::Keyword,
            C::FunctionName,
            C::TypeName,
            C::String,
            C::Number,
            C::Operator,
            C::Punctuation,
        ],
        &[
            C::Comment,
            C::Keyword,
            C::FunctionName,
            C::TypeName,
            C::String,
            C::Number,
        ],
        &[C::Comment, C::Tag, C::Attribute, C::String],
        &[C::Comment, C::Tag, C::Attribute, C::Number],
    ];
    for ((language, name), kinds) in SAMPLES.into_iter().zip(expected) {
        let lines = sample_lines(name);
        let done = highlight_lines(language, &lines, None).unwrap();
        let seen: Vec<C> = done.runs.iter().flatten().map(|r| r.class).collect();
        for kind in kinds {
            assert!(seen.contains(kind), "{name} has no {}", kind.word());
        }
    }
}

#[cfg(feature = "syntax-set")]
#[test]
fn code_symbols_come_from_the_grammar_in_file_order() {
    let rows = |language, name| -> Vec<String> {
        highlight_lines(language, &sample_lines(name), None)
            .unwrap()
            .symbols
            .iter()
            .map(Symbol::row)
            .collect()
    };
    assert_eq!(
        rows(Language::Rust, "main.rs"),
        [
            "type Config, line 8",
            "type Problem, line 14",
            "impl Config, line 19",
            "function parse_args, line 21",
            "module greeting, line 37",
            "function hello, line 39",
            "function main, line 47",
        ]
    );
    assert_eq!(
        rows(Language::Python, "sample.py"),
        [
            "type Counter, line 9",
            "function __init__, line 12",
            "function add, line 15",
            "function main, line 21",
        ]
    );
    assert_eq!(
        rows(Language::Shell, "build.sh"),
        ["function greet, line 5", "function clean_up, line 10"]
    );
    assert_eq!(
        rows(Language::Markdown, "report.md").len(),
        5,
        "from pulldown-cmark"
    );
}

/// FZ6: the budget is kept inside the parse, whoever calls it. Proved by
/// counting what the grammar was given, never by a clock: no line over
/// the line limit, no more bytes or lines than the caps, every line
/// still there as plain text.
#[cfg(feature = "syntax-set")]
#[test]
fn the_grammar_is_never_given_more_than_the_budget() {
    let caps = Caps {
        max_bytes: 4_096,
        max_lines: 50,
        max_line_chars: 100,
        deadline: Duration::from_secs(3_600),
    };
    let budget = Budget::of(&caps, Instant::now());
    let mut lines: Vec<String> = vec!["a: b".to_owned(); 20];
    lines.push("- ".repeat(5_000));
    lines.push("\u{e9}".repeat(100));
    lines.extend(vec!["key: value".to_owned(); 200]);
    let (out, work) = highlight_with(Language::Yaml, &lines, budget, &|| false).unwrap();
    assert_eq!(
        out.runs.len(),
        lines.len(),
        "every line is kept, plain or not"
    );
    assert_eq!(work.lines_too_long, 1, "the long line stays plain");
    assert!(out.runs[20].is_empty());
    assert!(work.longest_fed <= 100, "{work:?}");
    assert_eq!(
        work.longest_fed, 100,
        "100 accented letters are 100 characters"
    );
    assert!(work.bytes_fed <= 4_096, "{work:?}");
    assert!(work.lines_fed <= 50, "{work:?}");
    assert_eq!(work.lines_fed, 50, "the lines cap is reached first");
    assert!(
        out.runs[..20].iter().any(|r| !r.is_empty()),
        "the start has colors"
    );
    assert!(
        out.runs[60..].iter().all(Vec::is_empty),
        "past the caps, plain"
    );
}

/// FZ6: the setting may ask for longer lines, but the grammar is never
/// given one over [`MAX_FED_LINE_CHARS`].
#[cfg(feature = "syntax-set")]
#[test]
fn no_setting_gives_the_grammar_a_line_past_the_ceiling() {
    let caps = Caps {
        max_line_chars: 100_000,
        ..Caps::default()
    };
    let budget = Budget::of(&caps, Instant::now());
    assert_eq!(budget.max_line_chars, MAX_FED_LINE_CHARS);
    let lines = vec![
        "x".repeat(MAX_FED_LINE_CHARS as usize),
        "x".repeat(MAX_FED_LINE_CHARS as usize + 1),
    ];
    let (out, work) = highlight_with(Language::Markdown, &lines, budget, &|| false).unwrap();
    assert_eq!(out.runs.len(), 2);
    assert_eq!(work.lines_fed, 1);
    assert_eq!(work.lines_too_long, 1);
    assert_eq!(work.longest_fed, MAX_FED_LINE_CHARS);
}

/// FZ6: the direct call keeps the default caps too, so the fuzz target
/// and the tests are bounded the way the viewer is.
#[cfg(feature = "syntax-set")]
#[test]
fn the_direct_call_keeps_the_default_caps() {
    let long = "(".repeat(50_000);
    let lines = vec!["fn main() {}".to_owned(), long, "let x = 1;".to_owned()];
    let out = highlight_lines(Language::Rust, &lines, None).unwrap();
    assert_eq!(out.runs.len(), 3);
    assert!(out.runs[1].is_empty(), "the long line is plain");
    assert!(!out.runs[0].is_empty() && !out.runs[2].is_empty());
}

/// FZ6: a deadline already passed stops before the first line, so the
/// check runs before every line, not every two hundred.
#[cfg(feature = "syntax-set")]
#[test]
fn a_passed_deadline_stops_before_the_first_line() {
    let _ = load_syntax_set();
    let lines = vec!["x = 1".to_owned(); 3];
    let now = Instant::now();
    let past = now.checked_sub(Duration::from_secs(1)).unwrap_or(now);
    let refusal = highlight_lines(Language::Python, &lines, Some(past)).unwrap_err();
    assert_eq!(refusal.line(), "Highlighting stopped: took too long");
    assert!(refusal.line().chars().count() <= 40);
    // The cancel, too, is asked before every line.
    let calls = std::cell::Cell::new(0u32);
    let budget = Budget::of(&Caps::default(), Instant::now());
    let (out, work) = highlight_with(Language::Python, &lines, budget, &|| {
        calls.set(calls.get() + 1);
        calls.get() > 1
    })
    .unwrap();
    assert_eq!(work.lines_fed, 1, "cancelled before the second line");
    assert_eq!(out.runs.len(), 1);
}

/// FZ6: the worst lines built, at the product's ceiling, in every
/// language: at the ceiling they are given to the grammar, one byte over
/// they stay plain. Counted work, no clock; the times are in the probes.
#[cfg(feature = "syntax-set")]
#[test]
fn the_worst_lines_built_stop_at_the_ceiling() {
    let budget = Budget::of(
        &Caps::default(),
        Instant::now() + Duration::from_secs(3_600),
    );
    assert_eq!(budget.max_line_bytes, 500);
    assert_eq!(budget.max_line_chars, 500);
    for language in Language::ALL {
        for piece in WORST_PIECES {
            let at = piece.repeat(500 / piece.len());
            let mut over = at.clone();
            while over.len() <= 500 {
                over.push_str(piece);
            }
            let lines = vec![at.clone(), over, "\u{e9}".repeat(300)];
            let (out, work) = highlight_with(language, &lines, budget, &|| false)
                .unwrap_or_else(|r| panic!("{} {piece:?}: {}", language.name(), r.line()));
            assert_eq!(out.runs.len(), 3, "every line kept");
            assert!(work.longest_fed_bytes <= 500, "{work:?}");
            assert_eq!(work.lines_fed, 1, "{} {piece:?}: {work:?}", language.name());
            assert_eq!(work.lines_too_long, 2, "600 bytes in 300 letters is over");
            assert!(out.runs[1].is_empty() && out.runs[2].is_empty());
        }
    }
}

/// FZ6 (R17): a fence naming a language off the allow-list reaches the
/// grammar without its name; one on the list keeps it. The text is
/// unchanged; only the grammar's copy is.
#[cfg(feature = "syntax-set")]
#[test]
fn fences_off_the_allow_list_reach_the_grammar_unnamed() {
    let lines: Vec<String> = [
        "# Title",
        "```js",
        "var a = 1;",
        "```",
        "~~~~ c extra",
        "```js inside, not a fence end",
        "~~~~",
        "```rust",
        "fn main() {}",
        "```",
        "```",
        "plain",
        "```",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect();
    let budget = Budget::of(
        &Caps::default(),
        Instant::now() + Duration::from_secs(3_600),
    );
    let (out, work) = highlight_with(Language::Markdown, &lines, budget, &|| false).unwrap();
    assert_eq!(
        work.fences_unnamed, 2,
        "js and c, not rust, not the line inside"
    );
    assert_eq!(out.runs.len(), lines.len());
    for (line, runs) in lines.iter().zip(&out.runs) {
        assert!(runs_fit(line, runs), "{line:?} {runs:?}");
    }
    let mut open = None;
    let (fed, unnamed) = markdown_fed("  ```js  ", &mut open);
    assert!(unnamed);
    assert_eq!(fed, "  ```    ", "the same length, in spaces");
    let (fed, unnamed) = markdown_fed("```js", &mut open);
    assert!(!unnamed && fed == "```js", "inside a block it is text");
    let (_, _) = markdown_fed("```", &mut open);
    assert!(open.is_none(), "closed");
    assert_eq!(fence_of("    ```js"), None, "four spaces is indented code");
    assert_eq!(fence_of("`` x"), None);
    assert_eq!(
        fence_of("``` a`b"),
        None,
        "a backtick fence's info has none"
    );
}

/// FZ6: the nine grammars are warmed at load, before any deadline starts,
/// so a grammar's first use is never counted against one.
#[cfg(feature = "syntax-set")]
#[test]
fn the_load_warms_all_nine_grammars_before_any_deadline() {
    let _ = load_syntax_set();
    assert_eq!(engine::warmed(), Some(Language::ALL.len()));
}

/// FZ6's probe of how one line's cost grows with its length, for the
/// slowest pieces the first probe found. Run by hand.
#[cfg(feature = "syntax-set")]
#[test]
#[ignore = "a measurement, run by hand"]
fn fz6_probe_line_growth() {
    let _ = load_syntax_set();
    let unbounded = Budget {
        max_bytes: u64::MAX,
        max_lines: u64::MAX,
        max_line_chars: u64::MAX,
        max_line_bytes: u64::MAX,
        deadline: None,
    };
    for bytes in [250usize, 400, 500, 750, 1_000] {
        let mut worst: Vec<(Duration, String)> = Vec::new();
        for language in Language::ALL {
            for piece in WORST_PIECES {
                let line = piece.repeat((bytes / piece.len()).max(1));
                // The second of two runs: the grammar is warm.
                let _ = highlight_with(language, std::slice::from_ref(&line), unbounded, &|| false);
                let started = Instant::now();
                let _ = highlight_with(language, &[line], unbounded, &|| false);
                worst.push((started.elapsed(), format!("{} {piece:?}", language.name())));
            }
        }
        worst.sort_by_key(|w| std::cmp::Reverse(w.0));
        for (took, what) in worst.iter().take(4) {
            eprintln!("FZ6 growth: {bytes} B, {took:?}, {what}");
        }
    }
}

/// The pieces whose repetition makes the slowest lines, from the first
/// probe, with their neighbors.
#[cfg(feature = "syntax-set")]
const WORST_PIECES: [&str; 24] = [
    "`", "``", "~", "~~", "`a", "~a", " ", "  ", "\t", "\r", "a", "\u{e9}", "fn", "x", "a.", "a_",
    "0x", "*", "_", "**", "a=\"", "<a ", "${", "\\",
];

/// FZ6's probe of one fuzz input, named by `DIRO_FZ6_INPUT`: where its
/// time goes, the symbols' scan apart from the grammar. Run by hand.
#[cfg(feature = "syntax-set")]
#[test]
#[ignore = "a measurement, run by hand"]
fn fz6_probe_one_input() {
    let Ok(path) = std::env::var("DIRO_FZ6_INPUT") else {
        return;
    };
    let data = std::fs::read(path).unwrap();
    let (&pick, rest) = data.split_first().unwrap();
    let language = Language::ALL[usize::from(pick) % Language::ALL.len()];
    let text = String::from_utf8_lossy(rest);
    let lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let _ = load_syntax_set();
    let started = Instant::now();
    let _ = structure_symbols(language, &lines);
    eprintln!(
        "FZ6 input: {} symbols {:?}",
        language.name(),
        started.elapsed()
    );
    let mut budget = Budget::of(
        &Caps::default(),
        Instant::now() + Duration::from_secs(3_600),
    );
    budget.max_line_bytes = 64;
    for round in 0..2 {
        let started = Instant::now();
        let (_, work) = highlight_with(language, &lines, budget, &|| false).unwrap();
        eprintln!("FZ6 input: round {round} {:?} {work:?}", started.elapsed());
    }
    for (n, line) in lines.iter().enumerate() {
        let started = Instant::now();
        let _ = highlight_with(language, std::slice::from_ref(line), budget, &|| false);
        eprintln!(
            "FZ6 input: line {n}, {} B, {:?}",
            line.len(),
            started.elapsed()
        );
    }
}

/// FZ6's probe of first use: the syntax set's load, then Markdown, then a
/// Markdown file whose fences name twelve languages, then each again.
/// Run alone, in a fresh process, by hand.
#[cfg(feature = "syntax-set")]
#[test]
#[ignore = "a measurement, run by hand"]
fn fz6_probe_first_use() {
    let started = Instant::now();
    let _ = load_syntax_set();
    eprintln!("FZ6 first use: load {:?}", started.elapsed());
    let fences: Vec<String> = [
        "js",
        "c",
        "cpp",
        "java",
        "go",
        "sql",
        "php",
        "ruby",
        "typescript",
        "haskell",
        "perl",
        "latex",
    ]
    .iter()
    .flat_map(|l| {
        [
            format!("```{l}"),
            "a = b(1, \"x\") // y".to_owned(),
            "```".to_owned(),
        ]
    })
    .collect();
    let plain = vec!["# Plain".to_owned(), "Some *text* and `code`.".to_owned()];
    let script = vec![
        "<html><head><style>body { margin: 0; }</style>".to_owned(),
        "<script>var a = () => [1].map(x => x * 2);</script>".to_owned(),
        "</head></html>".to_owned(),
    ];
    let unbounded = Budget {
        max_bytes: u64::MAX,
        max_lines: u64::MAX,
        max_line_chars: u64::MAX,
        max_line_bytes: u64::MAX,
        deadline: None,
    };
    for (name, language, lines) in [
        ("plain Markdown", Language::Markdown, &plain),
        ("plain Markdown again", Language::Markdown, &plain),
        ("Markdown, 12 fences", Language::Markdown, &fences),
        ("Markdown, 12 fences again", Language::Markdown, &fences),
        ("HTML, style and script", Language::Html, &script),
        ("HTML again", Language::Html, &script),
    ] {
        let started = Instant::now();
        let _ = highlight_with(language, lines, unbounded, &|| false);
        eprintln!("FZ6 first use: {name} {:?}", started.elapsed());
    }
}

/// FZ6's probe: the slowest constructed inputs per language, printed
/// with their times. Not a check; run by hand with `--ignored
/// --no-capture` in a release build.
#[cfg(feature = "syntax-set")]
#[test]
#[ignore = "a measurement, run by hand"]
fn fz6_probe_slowest_inputs() {
    let pieces = [
        "(", ")", "[", "]", "{", "}", "<", ">", "\"", "'", "`", "\\", "/", "*", "#", "?", ":", ";",
        ",", ".", "=", "!", "-", "+", "|", "&", "$", "%", "@", "~", "^", " ", "\t", "a", "fn",
        "def", "let", "0", "1", "x", "//", "/*", "*/", "<!--", "-->", "```", "#!", "\u{e9}", "\r",
        "a ", "- ", ": ", "a:", "${", "$(", "\\\"", "'a", "<a", "a=", "a.", "0.", "0x", "_", "a_",
        "a-", "# ", "* ", "[a", "](", "![", "<a ", "a=\"", "url(", "@media", "r#", "\"\\", "'\\",
        "${a", "$((", "<<", "<<<", "a:\n", "  ", "* a", "**", "__", "~~",
    ];
    let _ = load_syntax_set();
    let mut worst: Vec<(Duration, String, String)> = Vec::new();
    for language in Language::ALL {
        for piece in pieces {
            for shape in ["one line", "lines of 80"] {
                let n = 4_000 / piece.len().max(1);
                let text = piece.repeat(n);
                let lines: Vec<String> = if shape == "one line" {
                    vec![text.replace('\n', " ")]
                } else {
                    let chars: Vec<char> = text.chars().collect();
                    chars.chunks(80).map(|c| c.iter().collect()).collect()
                };
                // Unbounded, as the fuzz target called it before FZ6: every
                // line given whole, no deadline.
                let unbounded = Budget {
                    max_bytes: u64::MAX,
                    max_lines: u64::MAX,
                    max_line_chars: u64::MAX,
                    max_line_bytes: u64::MAX,
                    deadline: None,
                };
                let started = Instant::now();
                let _ = highlight_with(language, &lines, unbounded, &|| false);
                let before = started.elapsed();
                let started = Instant::now();
                let _ = highlight_lines(
                    language,
                    &lines,
                    Some(Instant::now() + Duration::from_secs(1)),
                );
                let after = started.elapsed();
                worst.push((
                    before,
                    language.name().to_owned(),
                    format!("{piece:?} x{n}, {shape}, after {after:?}"),
                ));
            }
        }
    }
    worst.sort_by_key(|w| std::cmp::Reverse(w.0));
    for (took, language, what) in worst.iter().take(40) {
        eprintln!("FZ6: {took:?} {language} {what}");
    }
}
