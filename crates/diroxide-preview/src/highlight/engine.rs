//! syntect as a tokenizer: a line parsed into scope operations, the
//! scope stack walked, and each stretch between two operations given the
//! class of its stack (the scope mapper). syntect's highlighter, themes
//! and HTML output are not used; nothing here has a color.
//!
//! The syntax set (syntect's own grammars with bat's, from two-face) is
//! loaded on first use, never at startup, on whichever thread asks first:
//! the highlight worker's.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use syntect::parsing::{ParseState, Scope, ScopeStack, ScopeStackOp, SyntaxSet};

use super::language::Language;
use super::scopes::{class_of, rule_of};
use crate::classes::{ClassRun, TokenClass};

static SET: OnceLock<SyntaxSet> = OnceLock::new();
static LOAD_TIME: OnceLock<Duration> = OnceLock::new();

/// The syntax set, loaded on first use.
pub(crate) fn syntax_set() -> &'static SyntaxSet {
    SET.get_or_init(|| {
        let started = Instant::now();
        let set = two_face::syntax::extra_newlines();
        let _ = LOAD_TIME.set(started.elapsed());
        set
    })
}

/// How long loading the syntax set took, once it has been loaded.
pub(crate) fn load_time() -> Option<Duration> {
    LOAD_TIME.get().copied()
}

static WARMED: OnceLock<usize> = OnceLock::new();

/// Text that walks each allowed grammar through its common contexts
/// (strings, comments, numbers, brackets, keywords, embedded parts), so
/// their patterns are compiled at load and not inside a timed parse
/// (FZ6: a grammar's first use compiles its patterns inside one line's
/// parse, which the deadline cannot stop).
fn warm_text(language: Language) -> &'static [&'static str] {
    match language {
        Language::Markdown => &[
            "---",
            "title: x",
            "---",
            "# Heading *em* **strong** `code` [link](https://example.org) ![i](a.png)",
            "> quote <b>html</b> &amp; \\* - [ ] task",
            "1. item ~~gone~~ <!-- note -->",
            "| a | b |",
            "|---|---|",
            "```rust",
            "fn main() {}",
            "```",
            "```sh",
            "echo x",
            "```",
            "```python",
            "x = 1",
            "```",
            "```json",
            "{\"a\": 1}",
            "```",
            "```toml",
            "a = 1",
            "```",
            "```yaml",
            "a: 1",
            "```",
            "```html",
            "<p>x</p>",
            "```",
            "```css",
            "a { b: c; }",
            "```",
            "```",
            "plain",
            "```",
            "    indented code",
        ],
        Language::Json => &["{\"a\": [1, 2.5e3, true, null, \"s\\n\"], \"b\": {}} // c"],
        Language::Toml => &[
            "# c",
            "[t.u]",
            "[[a]]",
            "k = \"s\\n\" # c",
            "d = 1979-05-27T07:32:00Z",
            "m = '''x'''",
            "n = [1, 2.5, true, { x = 1 }]",
        ],
        Language::Yaml => &[
            "%YAML 1.2",
            "---",
            "a: \"s\" # c",
            "b: 'x'",
            "c: [1, 2.5, true, null]",
            "d: {e: f}",
            "- &anchor x",
            "- *anchor",
            "g: |",
            "  block",
            "h: !!str x",
        ],
        Language::Shell => &[
            "#!/bin/bash",
            "f() { local a=\"$1 ${b:-c} $(d) $((1 + 2))\"; echo 'x' | grep -q y && return 0; }",
            "if [[ -f x ]]; then for i in a b; do case $i in a) :;; esac; done; fi # c",
            "cat <<EOF",
            "text $x",
            "EOF",
            "arr=(1 2) ; export A=1",
        ],
        Language::Rust => &[
            "//! doc",
            "use std::fmt; /* c */",
            "#[derive(Debug)]",
            "pub struct S<'a, T: Clone> { a: &'a str, b: Vec<T> }",
            "impl<T> fmt::Display for S<'_, T> {",
            "    fn f(&self) -> Result<u8, E> { let x = r#\"raw\"#; b'x'; 0x1f_u8; 1.5e3; 'c'; Ok(m!(x)) }",
            "}",
            "mod m { enum E { A } trait T {} macro_rules! m { () => {}; } }",
        ],
        Language::Python => &[
            "#!/usr/bin/env python3",
            "\"\"\"doc\"\"\"",
            "import os  # c",
            "@dec",
            "class C(B):",
            "    def f(self, a: int = 1, *b, **c) -> str:",
            "        return f\"{a!r}\" + r'x' + b\"y\" + str(0x1f) + str(1.5e3) + str([i for i in b])",
            "lambda x: x if x else None",
        ],
        Language::Html => &[
            "<!DOCTYPE html>",
            "<html lang=\"en\"><head><title>x</title>",
            "<style>body { margin: 0; color: #222; }</style>",
            "<script>var a = function () { return [1, 'x', `t`]; };</script>",
            "</head><body><!-- c --><p class=\"a\" style=\"b: c\" onclick=\"f()\">x &amp; y</p></body></html>",
        ],
        Language::Css => &[
            "/* c */",
            "@media (max-width: 600px) { a:hover, .b > #c[d=\"e\"]::before { color: #fff; margin: 0 1px 2em; content: \"x\"; } }",
            "@import url(\"a.css\");",
            ":root { --x: calc(1px + 2%); }",
        ],
    }
}

/// Parses each allowed grammar's warm text once, after the load and
/// before any deadline starts; how many grammars were warmed.
pub(crate) fn warm() -> usize {
    *WARMED.get_or_init(|| {
        let mut warmed = 0;
        for language in Language::ALL {
            let Some(mut parser) = LineParser::new(language, false) else {
                continue;
            };
            for line in warm_text(language) {
                let _ = parser.line(line);
            }
            warmed += 1;
        }
        warmed
    })
}

/// How many grammars were warmed, once the warm-up has run.
#[cfg(test)]
pub(crate) fn warmed() -> Option<usize> {
    WARMED.get().copied()
}

/// What a named token is, from its scope: the symbols the outline lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum NameKind {
    /// `entity.name.function`.
    Function,
    /// `entity.name.class`, `struct`, `enum`, `trait`, `type`, `union`,
    /// `interface`.
    Type,
    /// `entity.name.impl`.
    Impl,
    /// `entity.name.module`, `entity.name.namespace`.
    Module,
    /// `entity.name.section`: a heading.
    Section,
}

impl NameKind {
    fn of(scope: &str) -> Option<Self> {
        let rest = scope.strip_prefix("entity.name.")?;
        let first = rest.split('.').next().unwrap_or(rest);
        Some(match first {
            "function" => NameKind::Function,
            "class" | "struct" | "enum" | "trait" | "type" | "union" | "interface" => {
                NameKind::Type
            }
            "impl" => NameKind::Impl,
            "module" | "namespace" => NameKind::Module,
            "section" => NameKind::Section,
            _ => return None,
        })
    }
}

/// A token whose scope names something: its bytes and kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Named {
    pub start: u32,
    pub end: u32,
    pub kind: NameKind,
}

/// One line, tokenized.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct LineOut {
    pub runs: Vec<ClassRun>,
    pub names: Vec<Named>,
    /// Every scope seen in the line, by name, when asked for.
    pub scopes: Vec<String>,
}

/// A parser for one file, line after line.
pub(crate) struct LineParser {
    set: &'static SyntaxSet,
    state: ParseState,
    stack: ScopeStack,
    rules: HashMap<Scope, Option<(TokenClass, u8)>>,
    names: HashMap<Scope, Option<NameKind>>,
    collect_scopes: bool,
}

impl LineParser {
    /// A parser for the language, loading the syntax set if needed; `None`
    /// when the set has no grammar of that name.
    pub(crate) fn new(language: Language, collect_scopes: bool) -> Option<Self> {
        let set = syntax_set();
        let syntax = set.find_syntax_by_name(language.syntax_name())?;
        Some(Self {
            set,
            state: ParseState::new(syntax),
            stack: ScopeStack::new(),
            rules: HashMap::new(),
            names: HashMap::new(),
            collect_scopes,
        })
    }

    fn class_now(&mut self) -> TokenClass {
        let rules = &mut self.rules;
        let found: Vec<Option<(TokenClass, u8)>> = self
            .stack
            .as_slice()
            .iter()
            .rev()
            .map(|scope| {
                *rules
                    .entry(*scope)
                    .or_insert_with(|| rule_of(&scope.build_string()))
            })
            .collect();
        class_of(found)
    }

    fn name_now(&mut self) -> Option<NameKind> {
        let names = &mut self.names;
        self.stack.as_slice().iter().rev().find_map(|scope| {
            *names
                .entry(*scope)
                .or_insert_with(|| NameKind::of(&scope.build_string()))
        })
    }

    /// Tokenizes one line (without its line end); `None` when the grammar
    /// failed on it, after which the rest of the file is plain.
    pub(crate) fn line(&mut self, text: &str) -> Option<LineOut> {
        let fed = format!("{text}\n");
        let ops = self.state.parse_line(&fed, self.set).ok()?;
        let mut out = LineOut::default();
        let mut at = 0usize;
        let mut class = self.class_now();
        let mut name = self.name_now();
        for (pos, op) in ops {
            let pos = pos.min(text.len());
            if pos > at {
                emit(&mut out, at, pos, class, name);
                at = pos;
            }
            if self.collect_scopes
                && let ScopeStackOp::Push(scope) = &op
            {
                out.scopes.push(scope.build_string());
            }
            self.stack.apply(&op).ok()?;
            class = self.class_now();
            name = self.name_now();
        }
        if text.len() > at {
            emit(&mut out, at, text.len(), class, name);
        }
        Some(out)
    }
}

/// Adds a stretch of one class to the line, joined to the run before it
/// when the class is the same.
fn emit(out: &mut LineOut, start: usize, end: usize, class: TokenClass, name: Option<NameKind>) {
    let (start, end) = (start as u32, end as u32);
    if let Some(kind) = name {
        match out.names.last_mut() {
            Some(last) if last.end == start && last.kind == kind => last.end = end,
            _ => out.names.push(Named { start, end, kind }),
        }
    }
    if class == TokenClass::Plain {
        return;
    }
    match out.runs.last_mut() {
        Some(last) if last.end == start && last.class == class => last.end = end,
        _ => out.runs.push(ClassRun::new(start, end, class)),
    }
}
