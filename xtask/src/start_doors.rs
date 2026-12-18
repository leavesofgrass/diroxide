//! The program's doors' source check (lane PG, the owner's answer 180).
//! With `DIRO_NO_START` at `1`, which the `[env]` table of
//! `.cargo/config.toml` sets for every cargo run in the repository, every
//! door to the system refuses in words and starts nothing. This check
//! proves the doors ask first, from the source, without calling one: no
//! test may be able to open a window if the guard were missing.
//!
//! Over program code (every file under `crates/*/src`, without its test
//! modules, read as the quiet tests' check reads them, comments aside):
//!
//! - **The doors.** Each function in [`DOORS`] has the guard,
//!   `diroxide_core::no_start::refusal`, as its first statement, and
//!   returns the refusal within the guard's block. A first statement that
//!   begins with a block comment fails.
//! - **Windowed starts.** A file that names a way to open a window (a name
//!   that begins `ShellExecute`, `CreateProcess`, `MessageBox`, `WinExec`,
//!   `DialogBox` or `SHOpenWithDialog`, or the `opener` crate) is a file
//!   of the doors. Naming one in an import counts.
//! - **Process starts.** A file that starts a process with the standard
//!   library (its `Command` by the path, in an import group, through a
//!   glob import or an alias of the module) is a file of the doors or
//!   listed in [`NOT_DOORS`] with its reason.
//! - **Counts in the door files.** Each door file's windowed names and
//!   process starts are counted and pinned in [`DOOR_COUNTS`], so a new
//!   unguarded start in a door file fails until it is behind a door.
//! - **`ProcessSpec`.** A file that names the tools crate's process
//!   starter is listed in [`SPEC_USERS`] with its reason.
//!
//! Over test code (as the quiet tests' check defines it): test code that
//! names `DIRO_NO_START`, or the core's constant for it, at all is listed
//! in [`ENV_ALLOWED`] with its reason; clearing a child's environment
//! fails everywhere.
//!
//! A table entry that matches nothing fails too, so no list keeps a stale
//! line. Every needle is made with `concat!`, so this file never names one
//! whole. Compiled for xtask's tests only, beside `quiet_tests.rs`; to run
//! it alone: `cargo nextest run -p xtask start_doors` (in the development
//! container).

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use crate::quiet_tests::tests::{
        code_of, declared_test_files, inline_tests_start, names, relative, root, rust_files,
        whole_file_is_checked,
    };

    /// The guard every door calls first.
    const GUARD: &str = concat!("no_start", "::refusal(");

    /// What the guard's block must do with the refusal: return it.
    const RETURNS: [&str; 2] = [concat!("return", " Err("), concat!("return", ";")];

    /// The variable's name, and the core's constant for it.
    const VARIABLE: &str = concat!("DIRO_NO", "_START");
    const VARIABLE_CONSTANT: &str = concat!("no_start", "::VARIABLE");

    /// The ways to open a window or start a program through the system,
    /// by the start of the name, so the ANSI, wide and extended variants
    /// are all caught.
    const WINDOWED: [&str; 7] = [
        concat!("Shell", "Execute"),
        concat!("Create", "Process"),
        concat!("Message", "Box"),
        concat!("Win", "Exec"),
        concat!("Dialog", "Box"),
        concat!("SHOpenWith", "Dialog"),
        concat!("opener", "::"),
    ];

    /// The standard library's process starter, by its path.
    const PROCESS_COMMAND: &str = concat!("process", "::Command");

    /// An import group from the standard library's process module.
    const PROCESS_GROUP: &str = concat!("process", "::{");

    /// The whole process module imported.
    const PROCESS_GLOB: &str = concat!("process", "::*");

    /// The process module under another name.
    const PROCESS_ALIAS: &str = concat!("process", " as ");

    /// A command made, whichever `Command` it is: counted in door files.
    const COMMAND_NEW: &str = concat!("Command", "::new(");

    /// The tools crate's process starter.
    const PROCESS_SPEC: &str = concat!("Process", "Spec");

    /// Clears a child's whole environment, the variable with it.
    const ENV_CLEAR: &str = concat!("env", "_clear(");

    /// One door: the file (from the workspace's root, forward slashes), a
    /// line before the function that makes it unique in the file (empty
    /// for the file's first), the function, and what it opens or starts.
    type Door = (&'static str, &'static str, &'static str, &'static str);

    /// The doors to the system, each the lowest function of its route
    /// (and two higher ones on the app's side, which do no harm).
    const DOORS: [Door; 16] = [
        (
            "crates/diroxide-app/src/runtime.rs",
            concat!("impl Opener for System", "Opener"),
            "open",
            "a file with its program, through the opener crate",
        ),
        (
            "crates/diroxide-app/src/runtime.rs",
            concat!("impl Opener for System", "Opener"),
            "open_address",
            "a web or mail address, through the opener crate",
        ),
        (
            "crates/diroxide-app/src/runtime.rs",
            concat!("impl OpenWithPrograms for System", "OpenWith"),
            "start",
            "a program from Open with (the app's side)",
        ),
        (
            "crates/diroxide-app/src/runtime.rs",
            concat!("impl OpenWithPrograms for System", "OpenWith"),
            "choose_another",
            "the system's Open with dialog (the app's side)",
        ),
        (
            "crates/diroxide-app/src/runtime.rs",
            concat!("impl Launcher for System", "Launcher"),
            "run",
            "a program: the editor, the shell, a command line",
        ),
        (
            "crates/diroxide-app/src/runtime/access.rs",
            concat!("impl SecurityDialog for System", "SecurityDialog"),
            "open",
            "the Security dialog (the app's side)",
        ),
        (
            "crates/diroxide-vfs/src/sys/open_with.rs",
            "impl OpenWithApp",
            "start",
            "a program from Open with, by its command",
        ),
        (
            "crates/diroxide-vfs/src/sys/open_with.rs",
            "",
            "choose_another_program",
            "the system's Open with dialog",
        ),
        (
            "crates/diroxide-vfs/src/sys/open_with.rs",
            "",
            "start_by_class",
            "a program by its class",
        ),
        (
            "crates/diroxide-vfs/src/sys/windows_open_with.rs",
            "",
            "choose_another_program",
            "Windows' Open with dialog, through rundll32",
        ),
        (
            "crates/diroxide-vfs/src/sys/windows_open_with.rs",
            "",
            "start_by_class",
            "a program by its class, through the shell",
        ),
        (
            "crates/diroxide-vfs/src/sys/security_dialog.rs",
            "",
            concat!("open_security", "_dialog"),
            "Windows' Security dialog, through the shell",
        ),
        (
            "crates/diroxide-gui/src/spawn.rs",
            "",
            "start",
            "a program from the window: editor, shell, terminal",
        ),
        (
            "crates/diroxide-gui/src/platform.rs",
            "",
            "message_box",
            "the start-error message box",
        ),
        (
            "crates/diroxide-gui/src/platform.rs",
            "",
            "start_in_new_console",
            "a program in a console window of its own",
        ),
        (
            "crates/diroxide-gui/src/platform.rs",
            "",
            "start_through_shell",
            "a program through the shell",
        ),
    ];

    /// Each door file's program code: how many windowed names and how
    /// many process starts (the standard library's forms, and every
    /// `Command::new`) it holds today. A new start in a door file changes
    /// the count: put it behind a door of the table, then update it here.
    const DOOR_COUNTS: [(&str, usize, usize); 7] = [
        ("crates/diroxide-app/src/runtime.rs", 2, 2),
        ("crates/diroxide-app/src/runtime/access.rs", 0, 0),
        ("crates/diroxide-vfs/src/sys/open_with.rs", 0, 2),
        ("crates/diroxide-vfs/src/sys/windows_open_with.rs", 2, 2),
        ("crates/diroxide-vfs/src/sys/security_dialog.rs", 2, 0),
        ("crates/diroxide-gui/src/spawn.rs", 0, 2),
        ("crates/diroxide-gui/src/platform.rs", 6, 0),
    ];

    /// Program files that start a process and are not doors, each with
    /// its reason. Their children are console tools with no window of
    /// their own, plugins, or helpers; none opens a file or a dialog
    /// through the system. Read before listing; not changed by lane PG.
    const NOT_DOORS: [(&str, &str); 5] = [
        (
            "crates/diroxide-theme/src/os.rs",
            "reads the system's theme and text size with reg or defaults, \
             a console tool with the no-window flag on Windows, output read \
             and the child stopped at a time limit",
        ),
        (
            "crates/diroxide-components/src/curl.rs",
            "the components fetch through curl or wget, a console tool with \
             the no-window flag on Windows, output read",
        ),
        (
            "crates/diroxide-ops/src/convert/carta.rs",
            "carta, the conversion helper, a console tool whose request goes \
             on its standard input and answer comes on its standard output; \
             no no-window flag (lane PG's report)",
        ),
        (
            "crates/diroxide-tools/src/process.rs",
            "ProcessSpec, the start of console tools, scripts, hooks' and \
             plugins' children; the no-window flag on Windows for a tree or \
             a detached child, none for a child that takes the terminal",
        ),
        (
            "crates/diroxide-plugins/src/bin/fake_plugin.rs",
            "the plugin crate's test plugin binary, built with the \
             fake-plugin feature for the plugin tests, never shipped; it \
             starts only itself again",
        ),
    ];

    /// Program files that name the tools crate's process starter, each
    /// with its reason. None is a door: their children are plugins,
    /// script commands and console tools.
    const SPEC_USERS: [(&str, &str); 12] = [
        (
            "crates/diroxide-tools/src/process.rs",
            "the starter itself: its spec, its tie and its flags",
        ),
        (
            "crates/diroxide-tools/src/lib.rs",
            "re-exports the starter, and starts a found tool to read its \
             version, output read",
        ),
        (
            "crates/diroxide-tools/src/run.rs",
            "runs a console tool to its end, output read, under a limit",
        ),
        (
            "crates/diroxide-tools/src/runner.rs",
            "the tool runner: a registered console tool by its found path",
        ),
        (
            "crates/diroxide-tools/src/version.rs",
            "starts a console tool with its version flag, output read",
        ),
        (
            "crates/diroxide-plugins/src/host.rs",
            "starts a plugin's program, which speaks the protocol on its \
             standard streams",
        ),
        (
            "crates/diroxide-plugins/src/transport.rs",
            "the plugin child's transport: its spec, its streams and its tie",
        ),
        (
            "crates/diroxide-plugins/src/tools.rs",
            "the plugin crate's console tools, output read",
        ),
        (
            "crates/diroxide-plugins/src/script/context.rs",
            "a script command's child: piped, detached in launch mode, or \
             given the terminal in terminal mode (lane PG's report)",
        ),
        (
            "crates/diroxide-plugins/src/script/interpreter.rs",
            "finds a script's interpreter by asking it for its version",
        ),
        (
            "crates/diroxide-plugins/src/script/recipes.rs",
            "a script recipe's child, output read",
        ),
        (
            "crates/diroxide-plugins/src/script/runner.rs",
            "runs a script command's spec made in context.rs",
        ),
    ];

    /// Test code allowed to name `DIRO_NO_START` or the core's constant
    /// for it, by the file and the reason.
    const ENV_ALLOWED: [(&str, &str); 1] = [(
        "crates/diroxide-core/src/no_start.rs",
        "the switch's own unit tests: they check the refusal's and the \
         tripwire's words, which name the variable, from values passed in, \
         and never change the environment",
    )];

    /// One file's code, split in two: the program's lines and the test
    /// lines, each with its number from 1, comments left out.
    struct Source {
        rel: String,
        program: Vec<(usize, String)>,
        tests: Vec<(usize, String)>,
    }

    impl Source {
        /// A file read as program code up to `tests_from` (its test
        /// module's first line; 1 for a file that is all tests; none for
        /// a file with no tests).
        fn of(rel: &str, text: &str, tests_from: Option<usize>) -> Self {
            let mut program = Vec::new();
            let mut tests = Vec::new();
            for (index, line) in text.lines().enumerate() {
                let number = index + 1;
                let Some(code) = code_of(line) else {
                    continue;
                };
                if tests_from.is_some_and(|from| number >= from) {
                    tests.push((number, code.to_owned()));
                } else {
                    program.push((number, code.to_owned()));
                }
            }
            Self {
                rel: rel.to_owned(),
                program,
                tests,
            }
        }

        /// Whether a file under `crates/*/src`, where program code lives.
        fn in_program_folder(&self) -> bool {
            let parts: Vec<&str> = self.rel.split('/').collect();
            parts.len() > 3 && parts[0] == "crates" && parts[2] == "src"
        }

        /// The program code as one text.
        fn program_text(&self) -> String {
            let lines: Vec<&str> = self.program.iter().map(|(_, c)| c.as_str()).collect();
            lines.join("\n")
        }
    }

    /// The tables the check reads: the real ones, or a planted test's.
    struct Tables<'a> {
        doors: &'a [Door],
        counts: &'a [(&'a str, usize, usize)],
        not_doors: &'a [(&'a str, &'a str)],
        spec_users: &'a [(&'a str, &'a str)],
        env_allowed: &'a [(&'a str, &'a str)],
    }

    /// The real tables.
    fn real() -> Tables<'static> {
        Tables {
            doors: &DOORS,
            counts: &DOOR_COUNTS,
            not_doors: &NOT_DOORS,
            spec_users: &SPEC_USERS,
            env_allowed: &ENV_ALLOWED,
        }
    }

    /// Every Rust file of the workspace's crates, xtask and plugins.
    fn sources() -> Vec<Source> {
        let root = root();
        let mut files: Vec<PathBuf> = Vec::new();
        for folder in ["crates", "xtask", "plugins"] {
            rust_files(&root.join(folder), &mut files);
        }
        let declared = declared_test_files(&files);
        files
            .iter()
            .map(|file| {
                let text = fs::read_to_string(file).unwrap();
                let from = if whole_file_is_checked(&root, file, &declared) {
                    Some(1)
                } else {
                    inline_tests_start(&text)
                };
                Source::of(&relative(&root, file), &text, from)
            })
            .collect()
    }

    /// Whether `needle` is at `at` in `code` as a whole name: the
    /// character after it is not part of a longer name.
    fn ends_a_name(code: &str, at: usize, needle: &str) -> bool {
        !code[at + needle.len()..]
            .chars()
            .next()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    }

    /// Whether `needle` is at `at` in `code` as the start of a name: the
    /// character before it is not part of a longer name.
    fn starts_a_name(code: &str, at: usize) -> bool {
        !code[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
    }

    /// How many times `needle` begins a name in `code`.
    fn count_names(code: &str, needle: &str) -> usize {
        code.match_indices(needle)
            .filter(|(at, _)| starts_a_name(code, *at))
            .count()
    }

    /// How many times this code starts a process with the standard
    /// library: its `Command` by the path, imported in a group, the
    /// module imported whole or under another name.
    fn process_forms(code: &str) -> usize {
        let by_path = code
            .match_indices(PROCESS_COMMAND)
            .filter(|(at, _)| ends_a_name(code, *at, PROCESS_COMMAND))
            .count();
        let in_group = code
            .match_indices(PROCESS_GROUP)
            .filter(|(at, _)| {
                let group = code[at + PROCESS_GROUP.len()..]
                    .split('}')
                    .next()
                    .unwrap_or("");
                group
                    .split(|c: char| c == ',' || c.is_whitespace())
                    .any(|name| name == "Command")
            })
            .count();
        by_path
            + in_group
            + code.matches(PROCESS_GLOB).count()
            + code.matches(PROCESS_ALIAS).count()
    }

    /// Whether this code starts a process with the standard library.
    fn starts_process(code: &str) -> bool {
        process_forms(code) > 0
    }

    /// How many windowed names a file's program code holds.
    fn windowed_count(code: &str) -> usize {
        WINDOWED
            .iter()
            .map(|needle| count_names(code, needle))
            .sum()
    }

    /// How many process starts a door file's program code holds: the
    /// standard library's forms and every `Command::new`.
    fn start_count(code: &str) -> usize {
        process_forms(code) + count_names(code, COMMAND_NEW)
    }

    /// Why a door does not ask first and return the refusal, or `None`
    /// when it does: the function after `anchor`, its body's first code
    /// line, and the three after it.
    fn door_fault(source: &Source, anchor: &str, function: &str) -> Option<String> {
        let rel = &source.rel;
        let lines = &source.program;
        let from = if anchor.is_empty() {
            0
        } else {
            match lines.iter().position(|(_, code)| code.contains(anchor)) {
                Some(at) => at,
                None => {
                    return Some(format!(
                        "Fail: {rel}: the door {function} is not found, since \
                         nothing reads {anchor:?}; update the table of doors in \
                         xtask/src/start_doors.rs."
                    ));
                }
            }
        };
        let signature = format!("fn {function}(");
        let Some(start) = lines[from..]
            .iter()
            .position(|(_, code)| names(code, &signature))
            .map(|at| from + at)
        else {
            return Some(format!(
                "Fail: {rel}: the door {function} is not found; update the \
                 table of doors in xtask/src/start_doors.rs."
            ));
        };
        let Some(open) = lines[start..]
            .iter()
            .position(|(_, code)| code.trim_end().ends_with('{'))
            .map(|at| start + at)
        else {
            return Some(format!(
                "Fail: {rel}:{}: the door {function} has no body.",
                lines[start].0
            ));
        };
        let body: Vec<&(usize, String)> = lines[open + 1..]
            .iter()
            .filter(|(_, code)| !code.trim().is_empty())
            .take(4)
            .collect();
        let Some((number, first)) = body.first().map(|(n, c)| (*n, c.as_str())) else {
            return Some(format!(
                "Fail: {rel}:{}: the door {function} has no statement.",
                lines[open].0
            ));
        };
        let must = "Its first statement must be the guard, returning its \
                    words: if let Some(words) = \
                    diroxide_core::no_start::refusal(\"what was tried\") \
                    { return Err(...) } (lane PG).";
        if first.trim_start().starts_with("/*") {
            return Some(format!(
                "Fail: {rel}:{number}: the door {function} begins with a block \
                 comment. {must}"
            ));
        }
        if !first.contains(GUARD) {
            return Some(format!(
                "Fail: {rel}:{number}: the door {function} does not ask \
                 {VARIABLE} first. {must}"
            ));
        }
        let returns = body
            .iter()
            .any(|(_, code)| RETURNS.iter().any(|r| code.contains(r)));
        if !returns {
            return Some(format!(
                "Fail: {rel}:{number}: the door {function} asks {VARIABLE} \
                 but does not return the refusal. {must}"
            ));
        }
        None
    }

    /// Every failure of the check over these sources and these tables.
    fn check(sources: &[Source], tables: &Tables<'_>) -> Vec<String> {
        let mut fails = Vec::new();
        let is_door_file = |rel: &str| tables.doors.iter().any(|(file, ..)| *file == rel);
        let find = |rel: &str| sources.iter().find(|s| s.rel == rel);

        for (file, anchor, function, _) in tables.doors {
            match find(file) {
                Some(source) => fails.extend(door_fault(source, anchor, function)),
                None => fails.push(format!(
                    "Fail: the door {function} in {file}: the file is gone; \
                     update the table of doors in xtask/src/start_doors.rs."
                )),
            }
        }

        for (file, ..) in tables.doors {
            if !tables.counts.iter().any(|(counted, ..)| counted == file) {
                fails.push(format!(
                    "Fail: the door file {file} has no counts in DOOR_COUNTS \
                     in xtask/src/start_doors.rs."
                ));
            }
        }
        for (file, windowed, starts) in tables.counts {
            let Some(source) = find(file).filter(|_| is_door_file(file)) else {
                fails.push(format!(
                    "Fail: the counted file {file} is not a door file now; \
                     remove it from DOOR_COUNTS in xtask/src/start_doors.rs."
                ));
                continue;
            };
            let code = source.program_text();
            let (now_windowed, now_starts) = (windowed_count(&code), start_count(&code));
            if now_windowed != *windowed || now_starts != *starts {
                fails.push(format!(
                    "Fail: {file}: the door file's starts changed: windowed \
                     names {windowed} before, {now_windowed} now; process \
                     starts {starts} before, {now_starts} now. Put a new start \
                     behind a door of the table, then update DOOR_COUNTS in \
                     xtask/src/start_doors.rs (lane PG)."
                ));
            }
        }

        let mut started = Vec::new();
        let mut spec_named = Vec::new();
        for source in sources.iter().filter(|s| s.in_program_folder()) {
            for (number, code) in &source.program {
                for needle in WINDOWED {
                    if count_names(code, needle) > 0 && !is_door_file(&source.rel) {
                        fails.push(format!(
                            "Fail: {}:{number}: program code names {needle}, a \
                             way to open a window, outside the doors. Make it a \
                             door that asks {VARIABLE} first, and add it to the \
                             table in xtask/src/start_doors.rs (lane PG).",
                            source.rel
                        ));
                    }
                }
            }
            let code = source.program_text();
            if starts_process(&code) {
                started.push(source.rel.clone());
                let listed = tables.not_doors.iter().any(|(file, _)| *file == source.rel);
                if !is_door_file(&source.rel) && !listed {
                    fails.push(format!(
                        "Fail: {}: program code starts a process and is neither \
                         a door nor a listed start. Make it a door that asks \
                         {VARIABLE} first, or list it with its reason in \
                         NOT_DOORS in xtask/src/start_doors.rs (lane PG).",
                        source.rel
                    ));
                }
            }
            if names(&code, PROCESS_SPEC) {
                spec_named.push(source.rel.clone());
                if !tables
                    .spec_users
                    .iter()
                    .any(|(file, _)| *file == source.rel)
                {
                    fails.push(format!(
                        "Fail: {}: program code names {PROCESS_SPEC} and is not \
                         listed. List it with its reason in SPEC_USERS in \
                         xtask/src/start_doors.rs, after reading what it \
                         starts (lane PG).",
                        source.rel
                    ));
                }
            }
        }
        for (file, reason) in tables.not_doors {
            if !started.iter().any(|rel| rel == file) {
                fails.push(format!(
                    "Fail: the listed start {file} starts no process now; \
                     remove it from NOT_DOORS in xtask/src/start_doors.rs \
                     (it said: {reason})."
                ));
            }
        }
        for (file, reason) in tables.spec_users {
            if !spec_named.iter().any(|rel| rel == file) {
                fails.push(format!(
                    "Fail: the listed file {file} names no {PROCESS_SPEC} now; \
                     remove it from SPEC_USERS in xtask/src/start_doors.rs \
                     (it said: {reason})."
                ));
            }
        }

        let mut naming = Vec::new();
        for source in sources {
            for (number, code) in &source.tests {
                if code.contains(ENV_CLEAR) {
                    fails.push(format!(
                        "Fail: {}:{number}: a test clears a child's environment, \
                         {VARIABLE} with it, which keeps every door closed in a \
                         test run (lane PG).",
                        source.rel
                    ));
                }
                if code.contains(VARIABLE) || code.contains(VARIABLE_CONSTANT) {
                    if !naming.contains(&source.rel) {
                        naming.push(source.rel.clone());
                    }
                    if !tables
                        .env_allowed
                        .iter()
                        .any(|(file, _)| *file == source.rel)
                    {
                        fails.push(format!(
                            "Fail: {}:{number}: test code names {VARIABLE}, which \
                             keeps every door closed in a test run. A test leaves \
                             it as cargo sets it; list a place that must name it, \
                             with its reason, in ENV_ALLOWED in \
                             xtask/src/start_doors.rs (lane PG).",
                            source.rel
                        ));
                    }
                }
            }
        }
        for (file, reason) in tables.env_allowed {
            if !naming.iter().any(|rel| rel == file) {
                fails.push(format!(
                    "Fail: the allowed place {file} names no {VARIABLE} now; \
                     remove it from ENV_ALLOWED in xtask/src/start_doors.rs \
                     (it said: {reason})."
                ));
            }
        }
        fails
    }

    #[test]
    fn every_door_asks_first_and_every_start_is_known() {
        let fails = check(&sources(), &real());
        assert!(fails.is_empty(), "{}", fails.join("\n"));
    }

    // The planted faults, each in a small tree of its own.

    const DOOR_FILE: &str = "crates/demo/src/door.rs";

    /// A door's file with the guard first, as the check wants it: one
    /// windowed name (the opener crate) and no process start.
    fn guarded(function: &str) -> String {
        format!(
            "use x;\n\
             pub fn {function}(file: &Path) -> Result<(), String> {{\n    \
             if let Some(words) = diroxide_core::{GUARD}\"opening\") {{\n        \
             return Err(words);\n    }}\n    {}open(file)\n}}\n",
            WINDOWED[6]
        )
    }

    const ONE_DOOR: [Door; 1] = [(DOOR_FILE, "", "open_it", "a test door")];
    const ONE_COUNT: [(&str, usize, usize); 1] = [(DOOR_FILE, 1, 0)];

    /// Tables with the one test door and these lists.
    fn planted<'a>(
        not_doors: &'a [(&'a str, &'a str)],
        spec_users: &'a [(&'a str, &'a str)],
        env_allowed: &'a [(&'a str, &'a str)],
    ) -> Tables<'a> {
        Tables {
            doors: &ONE_DOOR,
            counts: &ONE_COUNT,
            not_doors,
            spec_users,
            env_allowed,
        }
    }

    fn plain() -> Tables<'static> {
        planted(&[], &[], &[])
    }

    /// The tree the planted faults change: one guarded door.
    fn clean() -> Vec<Source> {
        vec![Source::of(DOOR_FILE, &guarded("open_it"), None)]
    }

    /// The tree with the door's file replaced by `text`.
    fn with_door(text: &str) -> Vec<Source> {
        vec![Source::of(DOOR_FILE, text, None)]
    }

    #[test]
    fn a_clean_tree_passes() {
        assert_eq!(check(&clean(), &plain()), Vec::<String>::new());
    }

    #[test]
    fn a_door_without_the_guard_fails() {
        let text = guarded("open_it").replace(GUARD, "other(");
        let fails = check(&with_door(&text), &plain());
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(fails[0].starts_with(&format!("Fail: {DOOR_FILE}:3: the door open_it")));
        assert!(fails[0].contains("does not ask"), "{}", fails[0]);
        // The guard second, after another statement, fails too.
        let text = guarded("open_it").replacen("    if let", "    let _ = 1;\n    if let", 1);
        assert_eq!(check(&with_door(&text), &plain()).len(), 1);
    }

    #[test]
    fn a_guard_whose_answer_is_dropped_fails() {
        // Called, and its answer thrown away.
        let text = format!(
            "pub fn open_it(file: &Path) -> Result<(), String> {{\n    \
             let _ = diroxide_core::{GUARD}\"opening\");\n    {}open(file)\n}}\n",
            WINDOWED[6]
        );
        let fails = check(&with_door(&text), &plain());
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(
            fails[0].contains("does not return the refusal"),
            "{}",
            fails[0]
        );
        // In an if let, with no return.
        let text = guarded("open_it").replace("return Err(words);", "eprintln!(\"{words}\");");
        let fails = check(&with_door(&text), &plain());
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(
            fails[0].contains("does not return the refusal"),
            "{}",
            fails[0]
        );
        // A door with no result returns with a bare return.
        let text = guarded("open_it").replace("return Err(words);", "return;");
        assert!(check(&with_door(&text), &plain()).is_empty());
    }

    #[test]
    fn a_guard_in_a_block_comment_fails() {
        let text = guarded("open_it").replace("    if let", "    /* if let");
        let text = text.replace("\"opening\") {", "\"opening\") { */ if true {");
        let fails = check(&with_door(&text), &plain());
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(
            fails[0].contains("begins with a block comment"),
            "{}",
            fails[0]
        );
    }

    #[test]
    fn one_more_start_in_a_door_file_fails() {
        // A second, unguarded function that opens through the opener crate.
        let mut text = guarded("open_it");
        text.push_str(&format!(
            "pub fn sneak(file: &Path) {{\n    let _ = {}open(file);\n}}\n",
            WINDOWED[6]
        ));
        let fails = check(&with_door(&text), &plain());
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(
            fails[0].contains("windowed names 1 before, 2 now"),
            "{}",
            fails[0]
        );
        // A process start in a door file.
        let mut text = guarded("open_it");
        text.push_str("fn run() {\n    let _ = Command::new(\"x\").spawn();\n}\n");
        let fails = check(&with_door(&text), &plain());
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(
            fails[0].contains("process starts 0 before, 1 now"),
            "{}",
            fails[0]
        );
    }

    #[test]
    fn a_new_file_naming_a_windowed_start_fails() {
        for needle in WINDOWED {
            let mut tree = clean();
            // An import alone counts, and so does a variant of the name.
            let text = if needle == WINDOWED[6] {
                format!("fn f() {{ {needle}open(p); }}\n")
            } else {
                format!("use windows_sys::Win32::{needle}A;\nfn f() {{}}\n")
            };
            tree.push(Source::of("crates/demo/src/new.rs", &text, None));
            let fails = check(&tree, &plain());
            assert_eq!(fails.len(), 1, "{needle}: {fails:?}");
            assert!(
                fails[0].starts_with("Fail: crates/demo/src/new.rs:1: program code names"),
                "{}",
                fails[0]
            );
        }
        // In a test module, or in a comment, it does not count.
        let mut tree = clean();
        let text = format!(
            "// {}\nfn f() {{}}\n#[cfg(test)]\nmod tests {{\n    fn g() {{ {}W(); }}\n}}\n",
            WINDOWED[2], WINDOWED[2]
        );
        tree.push(Source::of("crates/demo/src/new.rs", &text, Some(3)));
        assert!(check(&tree, &plain()).is_empty());
    }

    #[test]
    fn a_new_process_start_in_neither_list_fails() {
        for text in [
            format!("fn f() {{ std::{PROCESS_COMMAND}::new(\"x\"); }}\n"),
            format!("use std::{PROCESS_GROUP}Child, Command, Stdio}};\n"),
            format!("use std::{PROCESS_GROUP}\n    Child,\n    Command,\n}};\n"),
            format!("use std::{PROCESS_GLOB};\n"),
            format!("use std::{PROCESS_ALIAS}proc;\n"),
        ] {
            let mut tree = clean();
            tree.push(Source::of("crates/demo/src/tool.rs", &text, None));
            let fails = check(&tree, &plain());
            assert_eq!(fails.len(), 1, "{text}: {fails:?}");
            assert!(
                fails[0].starts_with("Fail: crates/demo/src/tool.rs: program code starts"),
                "{}",
                fails[0]
            );
            // Listed with its reason, it passes.
            let listed = [("crates/demo/src/tool.rs", "a console tool")];
            assert!(check(&tree, &planted(&listed, &[], &[])).is_empty());
        }
        // The core's own Command, an extension trait, and a longer name
        // are not process starts.
        assert!(!starts_process("let c = Command::new(id);"));
        assert!(!starts_process(&format!(
            "use std::os::windows::{PROCESS_COMMAND}Ext;"
        )));
        assert!(!starts_process(&format!(
            "use std::{PROCESS_GROUP}Child, CommandExt}};"
        )));
    }

    #[test]
    fn a_new_file_naming_the_tools_starter_fails() {
        let mut tree = clean();
        let text = format!("use diroxide_tools::process::{PROCESS_SPEC};\n");
        tree.push(Source::of("crates/demo/src/hook.rs", &text, None));
        let fails = check(&tree, &plain());
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(
            fails[0].starts_with("Fail: crates/demo/src/hook.rs: program code names"),
            "{}",
            fails[0]
        );
        let listed = [("crates/demo/src/hook.rs", "a helper")];
        assert!(check(&tree, &planted(&[], &listed, &[])).is_empty());
        // A longer name is not the starter.
        assert!(!names(&format!("My{PROCESS_SPEC}"), PROCESS_SPEC));
    }

    #[test]
    fn test_code_that_names_the_variable_fails() {
        let split = format!(
            "    unsafe {{\n        std::env::remove_var(\n            \"{VARIABLE}\",\n        )\n    }};"
        );
        for body in [
            format!("    unsafe {{ std::env::remove_var(\"{VARIABLE}\") }};"),
            format!("    command.env(\"{VARIABLE}\", \"0\");"),
            split,
            format!("    command.env(diroxide_core::{VARIABLE_CONSTANT}, \"0\");"),
            format!("    let name = {VARIABLE_CONSTANT};"),
        ] {
            let mut tree = clean();
            let text = format!("#[test]\nfn t() {{\n{body}\n}}\n");
            tree.push(Source::of("crates/demo/tests/it/main.rs", &text, Some(1)));
            let fails = check(&tree, &plain());
            assert_eq!(fails.len(), 1, "{body}: {fails:?}");
            assert!(
                fails[0].starts_with("Fail: crates/demo/tests/it/main.rs:"),
                "{}",
                fails[0]
            );
            assert!(fails[0].contains("test code names"), "{}", fails[0]);
            let allowed = [("crates/demo/tests/it/main.rs", "a reason")];
            assert!(check(&tree, &planted(&[], &[], &allowed)).is_empty());
        }
        // Clearing a child's environment fails even where naming is allowed.
        let mut tree = clean();
        let text = format!("#[test]\nfn t() {{\n    command.{ENV_CLEAR});\n}}\n");
        tree.push(Source::of("crates/demo/tests/it/main.rs", &text, Some(1)));
        let fails = check(&tree, &plain());
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(
            fails[0].starts_with("Fail: crates/demo/tests/it/main.rs:3: a test clears"),
            "{}",
            fails[0]
        );
    }

    #[test]
    fn a_stale_entry_in_each_list_fails() {
        // A door whose function is gone.
        let doors = [(DOOR_FILE, "", "gone", "x")];
        let tables = Tables {
            doors: &doors,
            ..plain()
        };
        let fails = check(&clean(), &tables);
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(
            fails[0].contains("the door gone is not found"),
            "{}",
            fails[0]
        );
        // A door in a file that is gone.
        let doors = [ONE_DOOR[0], ("crates/demo/src/gone.rs", "", "f", "x")];
        let counts = [ONE_COUNT[0], ("crates/demo/src/gone.rs", 0, 0)];
        let tables = Tables {
            doors: &doors,
            counts: &counts,
            ..plain()
        };
        let fails = check(&clean(), &tables);
        assert!(
            fails.iter().any(|f| f.contains("the file is gone")),
            "{fails:?}"
        );
        // A door whose anchor reads nothing.
        let doors = [(DOOR_FILE, "impl Gone for Nothing", "open_it", "x")];
        let tables = Tables {
            doors: &doors,
            ..plain()
        };
        assert_eq!(check(&clean(), &tables).len(), 1);
        // A count for a file that is no door file.
        let counts = [ONE_COUNT[0], ("crates/demo/src/other.rs", 0, 0)];
        let tables = Tables {
            counts: &counts,
            ..plain()
        };
        let fails = check(&clean(), &tables);
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(fails[0].contains("is not a door file now"), "{}", fails[0]);
        // A door file with no count.
        let tables = Tables {
            counts: &[],
            ..plain()
        };
        let fails = check(&clean(), &tables);
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(fails[0].contains("has no counts"), "{}", fails[0]);
        // A listed start that starts nothing.
        let listed = [(DOOR_FILE, "it used to start curl")];
        let fails = check(&clean(), &planted(&listed, &[], &[]));
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(fails[0].contains("starts no process now"), "{}", fails[0]);
        // A listed user of the starter that names it no more.
        let listed = [(DOOR_FILE, "it used to")];
        let fails = check(&clean(), &planted(&[], &listed, &[]));
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(fails[0].contains("names no"), "{}", fails[0]);
        // An allowed place that names the variable no more.
        let allowed = [("crates/demo/tests/it/main.rs", "it used to")];
        let fails = check(&clean(), &planted(&[], &[], &allowed));
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(fails[0].contains("names no"), "{}", fails[0]);
    }

    #[test]
    fn the_real_doors_are_read_where_they_are() {
        // Every door is found in the real tree, so the table is not
        // passing on files it cannot read.
        let sources = sources();
        for (file, anchor, function, _) in DOORS {
            let source = sources.iter().find(|s| s.rel == file).unwrap();
            assert!(
                door_fault(source, anchor, function).is_none(),
                "{file} {function}"
            );
            assert!(source.in_program_folder(), "{file}");
        }
    }
}
