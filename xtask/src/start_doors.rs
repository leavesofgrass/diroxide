//! The program's doors' source check (lane PG, the owner's answer 180).
//! With `DIRO_NO_START` at `1`, which `.cargo/config.toml` sets for every
//! cargo run in the repository, every door to the system refuses in words
//! and starts nothing. This check proves the doors ask first, from the
//! source, without calling one: no test may be able to open a window if
//! the guard were missing.
//!
//! Over program code (every file under `crates/*/src`, without its test
//! modules, read as the quiet tests' check reads them, comments aside):
//!
//! - **The doors.** Each function in [`DOORS`] has the guard,
//!   `diroxide_core::no_start::refusal`, as its first statement.
//! - **Windowed starts.** A file that names a way to open a window
//!   (`ShellExecuteExW`, `ShellExecuteW`, `CreateProcessW`,
//!   `SHOpenWithDialog`, `MessageBoxW`, the `opener` crate) is a file of
//!   the doors. Naming one in an import counts.
//! - **Process starts.** A file that names the standard library's process
//!   `Command` (by its path, or in an import) is a file of the doors or
//!   listed in [`NOT_DOORS`] with its reason.
//!
//! Over test code (as the quiet tests' check defines it): no test writes
//! or removes `DIRO_NO_START`, or clears a child's environment, except
//! the places in [`ENV_ALLOWED`], which starts empty.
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

    /// The variable's name.
    const VARIABLE: &str = concat!("DIRO_NO", "_START");

    /// The ways to open a window or start a program through the system.
    const WINDOWED: [&str; 6] = [
        concat!("ShellExecute", "ExW"),
        concat!("ShellExecute", "W"),
        concat!("CreateProcess", "W"),
        concat!("SHOpenWith", "Dialog"),
        concat!("MessageBox", "W"),
        concat!("opener", "::"),
    ];

    /// The standard library's process starter, by its path.
    const PROCESS_COMMAND: &str = concat!("process", "::Command");

    /// An import group from the standard library's process module.
    const PROCESS_GROUP: &str = concat!("process", "::{");

    /// Writes to the environment, of this process or a child's.
    const ENV_WRITERS: [&str; 5] = [
        concat!("set", "_var("),
        concat!("remove", "_var("),
        concat!(".env", "("),
        concat!(".env", "_remove("),
        concat!(".envs", "("),
    ];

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

    /// Test code allowed to write, remove or clear `DIRO_NO_START`, by the
    /// file and the reason. Empty: no kept test needs it.
    const ENV_ALLOWED: [(&str, &str); 0] = [];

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

    /// Whether this code starts a process with the standard library: its
    /// `Command` by the path, or imported in a group.
    fn starts_process(code: &str) -> bool {
        let mut from = 0;
        while let Some(at) = code[from..].find(PROCESS_COMMAND) {
            let start = from + at;
            if ends_a_name(code, start, PROCESS_COMMAND) {
                return true;
            }
            from = start + PROCESS_COMMAND.len();
        }
        let mut from = 0;
        while let Some(at) = code[from..].find(PROCESS_GROUP) {
            let start = from + at + PROCESS_GROUP.len();
            let group = code[start..].split('}').next().unwrap_or("");
            if group
                .split(|c: char| c == ',' || c.is_whitespace())
                .any(|name| name == "Command")
            {
                return true;
            }
            from = start;
        }
        false
    }

    /// Why a door does not ask first, or `None` when it does: the
    /// function after `anchor`, its body's first code line.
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
        let first = lines[open + 1..]
            .iter()
            .find(|(_, code)| !code.trim().is_empty());
        match first {
            Some((_, code)) if code.contains(GUARD) => None,
            Some((number, _)) => Some(format!(
                "Fail: {rel}:{number}: the door {function} does not ask \
                 {VARIABLE} first. Its first statement must be the guard: \
                 if let Some(words) = diroxide_core::no_start::refusal(\"what \
                 was tried\") {{ return Err(...) }} (lane PG)."
            )),
            None => Some(format!(
                "Fail: {rel}:{}: the door {function} has no statement.",
                lines[open].0
            )),
        }
    }

    /// Whether a test line writes, removes or clears the variable.
    fn writes_the_variable(code: &str) -> bool {
        code.contains(ENV_CLEAR)
            || (code.contains(VARIABLE) && ENV_WRITERS.iter().any(|w| code.contains(w)))
    }

    /// Every failure of the check over these sources and these tables.
    fn check(
        sources: &[Source],
        doors: &[Door],
        not_doors: &[(&str, &str)],
        env_allowed: &[(&str, &str)],
    ) -> Vec<String> {
        let mut fails = Vec::new();
        let is_door_file = |rel: &str| doors.iter().any(|(file, ..)| *file == rel);
        let find = |rel: &str| sources.iter().find(|s| s.rel == rel);

        for (file, anchor, function, _) in doors {
            match find(file) {
                Some(source) => fails.extend(door_fault(source, anchor, function)),
                None => fails.push(format!(
                    "Fail: the door {function} in {file}: the file is gone; \
                     update the table of doors in xtask/src/start_doors.rs."
                )),
            }
        }

        let mut started = Vec::new();
        for source in sources.iter().filter(|s| s.in_program_folder()) {
            for (number, code) in &source.program {
                for needle in WINDOWED {
                    if names(code, needle) && !is_door_file(&source.rel) {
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
            let program: Vec<&str> = source.program.iter().map(|(_, c)| c.as_str()).collect();
            if starts_process(&program.join("\n")) {
                started.push(source.rel.clone());
                let listed = not_doors.iter().any(|(file, _)| *file == source.rel);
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
        }
        for (file, reason) in not_doors {
            if !started.iter().any(|rel| rel == file) {
                fails.push(format!(
                    "Fail: the listed start {file} starts no process now; \
                     remove it from NOT_DOORS in xtask/src/start_doors.rs \
                     (it said: {reason})."
                ));
            }
        }

        let mut writers = Vec::new();
        for source in sources {
            for (number, code) in &source.tests {
                if writes_the_variable(code) {
                    writers.push(source.rel.clone());
                    if !env_allowed.iter().any(|(file, _)| *file == source.rel) {
                        fails.push(format!(
                            "Fail: {}:{number}: a test writes, removes or clears \
                             {VARIABLE}, which keeps every door closed in a test \
                             run. Leave it as cargo sets it (lane PG).",
                            source.rel
                        ));
                    }
                }
            }
        }
        for (file, reason) in env_allowed {
            if !writers.iter().any(|rel| rel == file) {
                fails.push(format!(
                    "Fail: the allowed place {file} writes no {VARIABLE} now; \
                     remove it from ENV_ALLOWED in xtask/src/start_doors.rs \
                     (it said: {reason})."
                ));
            }
        }
        fails
    }

    #[test]
    fn every_door_asks_first_and_every_start_is_known() {
        let fails = check(&sources(), &DOORS, &NOT_DOORS, &ENV_ALLOWED);
        assert!(fails.is_empty(), "{}", fails.join("\n"));
    }

    // The planted faults, each in a small tree of its own.

    /// A door's file with the guard first, as the check wants it.
    fn guarded(function: &str) -> String {
        format!(
            "use x;\n\
             pub fn {function}(file: &Path) -> Result<(), String> {{\n    \
             if let Some(words) = diroxide_core::{GUARD}\"opening\") {{\n        \
             return Err(words);\n    }}\n    {}::open(file)\n}}\n",
            WINDOWED[5].trim_end_matches(':')
        )
    }

    fn door(file: &'static str, function: &'static str) -> Door {
        (file, "", function, "a test door")
    }

    const DOOR_FILE: &str = "crates/demo/src/door.rs";

    /// The tree the planted faults change: one guarded door.
    fn clean() -> Vec<Source> {
        vec![Source::of(DOOR_FILE, &guarded("open_it"), None)]
    }

    #[test]
    fn a_clean_tree_passes() {
        assert_eq!(
            check(&clean(), &[door(DOOR_FILE, "open_it")], &[], &[]),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_door_without_the_guard_fails() {
        let text = guarded("open_it").replace(GUARD, "other(");
        let tree = vec![Source::of(DOOR_FILE, &text, None)];
        let fails = check(&tree, &[door(DOOR_FILE, "open_it")], &[], &[]);
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(fails[0].starts_with(&format!("Fail: {DOOR_FILE}:3: the door open_it")));
        assert!(fails[0].contains("does not ask"), "{}", fails[0]);
        // The guard second, after another statement, fails too.
        let text = guarded("open_it").replacen("    if let", "    let _ = 1;\n    if let", 1);
        let tree = vec![Source::of(DOOR_FILE, &text, None)];
        assert_eq!(
            check(&tree, &[door(DOOR_FILE, "open_it")], &[], &[]).len(),
            1
        );
    }

    #[test]
    fn a_new_file_naming_a_windowed_start_fails() {
        for needle in WINDOWED {
            let mut tree = clean();
            let text = format!("use windows_sys::Win32::{needle}Thing;\nfn f() {{}}\n");
            // An import alone counts.
            let text = if needle == WINDOWED[5] {
                format!("fn f() {{ {needle}open(p); }}\n")
            } else {
                text.replace("Thing", "")
            };
            tree.push(Source::of("crates/demo/src/new.rs", &text, None));
            let fails = check(&tree, &[door(DOOR_FILE, "open_it")], &[], &[]);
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
            "// {}\nfn f() {{}}\n#[cfg(test)]\nmod tests {{\n    fn g() {{ {}(); }}\n}}\n",
            WINDOWED[4], WINDOWED[4]
        );
        tree.push(Source::of("crates/demo/src/new.rs", &text, Some(3)));
        assert!(check(&tree, &[door(DOOR_FILE, "open_it")], &[], &[]).is_empty());
    }

    #[test]
    fn a_new_process_start_in_neither_list_fails() {
        for text in [
            format!("fn f() {{ std::{PROCESS_COMMAND}::new(\"x\"); }}\n"),
            format!("use std::{PROCESS_GROUP}Child, Command, Stdio}};\n"),
            format!("use std::{PROCESS_GROUP}\n    Child,\n    Command,\n}};\n"),
        ] {
            let mut tree = clean();
            tree.push(Source::of("crates/demo/src/tool.rs", &text, None));
            let fails = check(&tree, &[door(DOOR_FILE, "open_it")], &[], &[]);
            assert_eq!(fails.len(), 1, "{text}: {fails:?}");
            assert!(
                fails[0].starts_with("Fail: crates/demo/src/tool.rs: program code starts"),
                "{}",
                fails[0]
            );
            // Listed with its reason, it passes.
            let listed = [("crates/demo/src/tool.rs", "a console tool")];
            assert!(check(&tree, &[door(DOOR_FILE, "open_it")], &listed, &[]).is_empty());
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
    fn a_test_that_changes_the_variable_fails() {
        for line in [
            format!(
                "    unsafe {{ std::env::{}\"{VARIABLE}\") }};",
                ENV_WRITERS[1]
            ),
            format!(
                "    unsafe {{ std::env::{}\"{VARIABLE}\", \"0\") }};",
                ENV_WRITERS[0]
            ),
            format!("    command{}\"{VARIABLE}\", \"0\");", ENV_WRITERS[2]),
            format!("    command{}\"{VARIABLE}\");", ENV_WRITERS[3]),
            format!("    command.{ENV_CLEAR});"),
        ] {
            let mut tree = clean();
            let text = format!("#[test]\nfn t() {{\n{line}\n}}\n");
            tree.push(Source::of("crates/demo/tests/it/main.rs", &text, Some(1)));
            let fails = check(&tree, &[door(DOOR_FILE, "open_it")], &[], &[]);
            assert_eq!(fails.len(), 1, "{line}: {fails:?}");
            assert!(
                fails[0].starts_with("Fail: crates/demo/tests/it/main.rs:3: a test writes"),
                "{}",
                fails[0]
            );
            let allowed = [("crates/demo/tests/it/main.rs", "a reason")];
            assert!(check(&tree, &[door(DOOR_FILE, "open_it")], &[], &allowed).is_empty());
        }
        // Reading it, or naming it in words, is not writing it.
        assert!(!writes_the_variable(&format!(
            "assert!(std::env::var_os(\"{VARIABLE}\").is_some());"
        )));
    }

    #[test]
    fn a_stale_entry_in_each_list_fails() {
        // A door whose function is gone.
        let fails = check(&clean(), &[door(DOOR_FILE, "gone")], &[], &[]);
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(
            fails
                .iter()
                .any(|f| f.contains("the door gone is not found"))
        );
        // A door in a file that is gone.
        let fails = check(
            &clean(),
            &[
                door(DOOR_FILE, "open_it"),
                door("crates/demo/src/gone.rs", "f"),
            ],
            &[],
            &[],
        );
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(fails[0].contains("the file is gone"), "{}", fails[0]);
        // A door whose anchor reads nothing.
        let fails = check(
            &clean(),
            &[(DOOR_FILE, "impl Gone for Nothing", "open_it", "x")],
            &[],
            &[],
        );
        assert_eq!(fails.len(), 1, "{fails:?}");
        // A listed start that starts nothing.
        let listed = [("crates/demo/src/door.rs", "it used to start curl")];
        let fails = check(&clean(), &[door(DOOR_FILE, "open_it")], &listed, &[]);
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(fails[0].contains("starts no process now"), "{}", fails[0]);
        // An allowed writer that writes nothing.
        let allowed = [("crates/demo/tests/it/main.rs", "it used to")];
        let fails = check(&clean(), &[door(DOOR_FILE, "open_it")], &[], &allowed);
        assert_eq!(fails.len(), 1, "{fails:?}");
        assert!(fails[0].contains("writes no"), "{}", fails[0]);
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
