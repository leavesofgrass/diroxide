//! The quiet tests' source check (lane NW). A native test run opened
//! Notepad on the owner's desktop: a test had built a runtime with the
//! system's doors open and pressed Enter on a text file. Every test now
//! builds its runtime through the quiet set-up,
//! `diroxide_app::test_doors::runtime` or `local`, which closes the four
//! doors to the system (the opener, the launcher, Open with and the
//! Security dialog) and fails a test that reaches one.
//!
//! This check fails in words, with the file and the line, when test code
//! builds a runtime another way or names a system door: the runtime's
//! two builders, the CLI's `build_on` and `build_for` (whose runtime has
//! every real door; the CLI's own unit tests get theirs closed by a
//! `cfg(test)` line in `build_for`), the four system doors, the window's real launcher, and
//! the lowest doors in the file system crate and the `opener` crate. Test
//! code is every file under a `tests` folder, every file a parent declares
//! as a test module (`#[cfg(test)] mod name;`, and the files below it),
//! and the rest of a file from its inline test module on
//! (`#[cfg(test)] mod name {`). All of xtask is checked too, since its
//! commands run on a developer's machine, not in the program. Comments
//! are not read.
//!
//! Compiled for xtask's tests only, so it runs wherever the workspace's
//! tests run: `scripts/dev-check.sh`, the merge check and CI. To run it
//! alone: `cargo nextest run -p xtask quiet_tests` (in the development
//! container).

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::BTreeSet;
    use std::fs;
    use std::path::{Path, PathBuf};

    /// What a test may not write, each made with `concat!` so this file
    /// never names one itself.
    const NEEDLES: [&str; 14] = [
        concat!("Runtime", "::new("),
        concat!("Runtime", "::with_local("),
        // The CLI's builders, whose runtime has every real door (lane
        // NW2); a test takes its runtime from the CLI's quiet helper.
        concat!("build", "_on("),
        concat!("build", "_for("),
        concat!("System", "Opener"),
        concat!("System", "Launcher"),
        concat!("System", "OpenWith"),
        concat!("System", "SecurityDialog"),
        concat!("WindowLauncher", "::new("),
        concat!("opener", "::open("),
        concat!("open_security", "_dialog("),
        concat!("choose_another", "_program("),
        concat!("start_by", "_class("),
        // The Security dialog's platform half, past its DIRO_NO_START
        // guard (lane PG).
        concat!("open_on_this", "_system("),
    ];

    /// The places allowed to name one, by the file (from the workspace's
    /// root, with forward slashes) and the needle, with the reason. An
    /// entry that no longer matches anything fails the check too, so the
    /// list never keeps a stale exception.
    const ALLOWED: [(&str, &str, &str); 5] = [
        (
            "crates/diroxide-app/tests/it/support.rs",
            concat!("Runtime", "::new("),
            "the app's integration tests' own quiet set-up, quiet_runtime: \
             they cannot reach diroxide_app::test_doors, whose feature would \
             need the app to depend on itself, which cargo xtask deps refuses",
        ),
        (
            "crates/diroxide-cli/tests/it/support.rs",
            concat!("build", "_on("),
            "the CLI's integration tests' one way to diro's app and runtime, \
             quiet_build: it closes the runtime's doors with \
             diroxide_app::test_doors::quiet before a test gets it",
        ),
        (
            "xtask/src/bench.rs",
            concat!("Runtime", "::with_local("),
            "the columns scenario of the bench command, not a test: it only \
             lists folders through the runtime, and its doors are closed by \
             xtask's own ClosedDoors, which refuse in words and start nothing",
        ),
        (
            "xtask/src/bench/alpha5.rs",
            concat!("Runtime", "::with_local("),
            "the alpha 5 bench's started app, not a test: the duplicates \
             scenario presses Enter twice on dialog rows, and its doors are \
             closed by xtask's own ClosedDoors, which refuse in words and \
             start nothing",
        ),
        (
            "crates/diroxide-vfs/src/sys/security_dialog.rs",
            concat!("open_on_this", "_system("),
            "the file system crate's own test of the door's platform half, \
             past the DIRO_NO_START guard (lane PG), built only where the \
             system has no Security dialog, so the call only says \
             Unsupported",
        ),
    ];

    pub(crate) fn root() -> PathBuf {
        crate::bench::workspace_root().unwrap()
    }

    /// The Rust files below `folder`, in a steady order.
    pub(crate) fn rust_files(folder: &Path, out: &mut Vec<PathBuf>) {
        let Ok(entries) = fs::read_dir(folder) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        paths.sort();
        for path in paths {
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n == "target") {
                    continue;
                }
                rust_files(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// The file's path from the workspace's root, with forward slashes.
    pub(crate) fn relative(root: &Path, file: &Path) -> String {
        let rest = file.strip_prefix(root).unwrap_or(file);
        rest.components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/")
    }

    /// The name of a module declared on this line without a body
    /// (`mod name;` or `pub(crate) mod name;`).
    fn declared_module(line: &str) -> Option<&str> {
        let line = line.trim();
        let rest = line.strip_prefix("pub(crate) ").unwrap_or(line);
        let rest = rest.strip_prefix("pub(super) ").unwrap_or(rest);
        let rest = rest.strip_prefix("pub ").unwrap_or(rest);
        let name = rest.strip_prefix("mod ")?.strip_suffix(';')?;
        Some(name.trim())
    }

    /// Whether this line opens an inline module (`mod name {`).
    fn inline_module(line: &str) -> bool {
        let line = line.trim();
        let rest = line.strip_prefix("pub(crate) ").unwrap_or(line);
        let rest = rest.strip_prefix("pub ").unwrap_or(rest);
        rest.starts_with("mod ") && rest.ends_with('{')
    }

    /// A `#[path = "..."]` attribute's file.
    fn path_attribute(line: &str) -> Option<&str> {
        let rest = line.trim().strip_prefix("#[path = \"")?;
        rest.strip_suffix("\"]")
    }

    /// Whether the line is exactly the test attribute.
    fn test_attribute(line: &str) -> bool {
        line.trim() == "#[cfg(test)]"
    }

    /// The files declared as test modules, from every file's
    /// `#[cfg(test)] mod name;`, as the paths the compiler reads: beside
    /// a `lib.rs`, `main.rs` or `mod.rs`, else in the folder named for
    /// the file; `name.rs` or `name/mod.rs`, or the `#[path]` given.
    pub(crate) fn declared_test_files(files: &[PathBuf]) -> BTreeSet<PathBuf> {
        let mut found = BTreeSet::new();
        for file in files {
            let text = fs::read_to_string(file).unwrap();
            let lines: Vec<&str> = text.lines().collect();
            for (at, line) in lines.iter().enumerate() {
                if !test_attribute(line) {
                    continue;
                }
                let mut path_given = None;
                for next in lines.iter().skip(at + 1).take(4) {
                    if let Some(given) = path_attribute(next) {
                        path_given = Some(given);
                        continue;
                    }
                    if next.trim().starts_with("#[") {
                        continue;
                    }
                    if let Some(name) = declared_module(next) {
                        let parent = file.parent().unwrap();
                        let stem = file.file_stem().unwrap().to_string_lossy();
                        let folder = if ["lib", "main", "mod"].contains(&stem.as_ref()) {
                            parent.to_path_buf()
                        } else {
                            parent.join(stem.as_ref())
                        };
                        if let Some(given) = path_given {
                            found.insert(parent.join(given));
                        } else {
                            found.insert(folder.join(format!("{name}.rs")));
                            found.insert(folder.join(name).join("mod.rs"));
                        }
                        // The module's own children, below its folder.
                        found.insert(folder.join(name));
                    }
                    break;
                }
            }
        }
        found
    }

    /// Whether the whole file is test code (or xtask's, checked whole).
    pub(crate) fn whole_file_is_checked(
        root: &Path,
        file: &Path,
        declared: &BTreeSet<PathBuf>,
    ) -> bool {
        let rel = relative(root, file);
        if rel.starts_with("xtask/") {
            return true;
        }
        if rel.split('/').any(|part| part == "tests") {
            return true;
        }
        declared
            .iter()
            .any(|test| file == test || (test.extension().is_none() && file.starts_with(test)))
    }

    /// The line number (from 1) where the checked part of a file starts:
    /// its inline test module's attribute, or none.
    pub(crate) fn inline_tests_start(text: &str) -> Option<usize> {
        let lines: Vec<&str> = text.lines().collect();
        for (at, line) in lines.iter().enumerate() {
            if !test_attribute(line) {
                continue;
            }
            let opens = lines
                .iter()
                .skip(at + 1)
                .take(4)
                .find(|next| !next.trim().starts_with("#["))
                .is_some_and(|next| inline_module(next));
            if opens {
                return Some(at + 1);
            }
        }
        None
    }

    /// Whether `needle` is in `code` as a name of its own: the character
    /// before it, if any, is not part of a longer name.
    pub(crate) fn names(code: &str, needle: &str) -> bool {
        let mut from = 0;
        while let Some(at) = code[from..].find(needle) {
            let start = from + at;
            let before = code[..start].chars().next_back();
            if !before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                return true;
            }
            from = start + needle.len();
        }
        false
    }

    /// A line's code, without a comment that fills the line.
    pub(crate) fn code_of(line: &str) -> Option<&str> {
        let trimmed = line.trim_start();
        if trimmed.starts_with("//") {
            None
        } else {
            Some(line)
        }
    }

    /// Every place where checked code names a needle: the file (from the
    /// root), the line number and the needle.
    fn findings() -> Vec<(String, usize, &'static str)> {
        let root = root();
        let mut files = Vec::new();
        for folder in ["crates", "xtask", "plugins"] {
            rust_files(&root.join(folder), &mut files);
        }
        let declared = declared_test_files(&files);
        let mut found = Vec::new();
        for file in &files {
            let text = fs::read_to_string(file).unwrap();
            let from = if whole_file_is_checked(&root, file, &declared) {
                1
            } else if let Some(start) = inline_tests_start(&text) {
                start
            } else {
                continue;
            };
            let rel = relative(&root, file);
            for (index, line) in text.lines().enumerate() {
                let number = index + 1;
                if number < from {
                    continue;
                }
                let Some(code) = code_of(line) else {
                    continue;
                };
                for needle in NEEDLES {
                    if names(code, needle) {
                        found.push((rel.clone(), number, needle));
                    }
                }
            }
        }
        found
    }

    #[test]
    fn no_test_builds_a_runtime_or_names_a_system_door_outside_the_quiet_set_up() {
        let found = findings();
        let mut fails = Vec::new();
        for (file, line, needle) in &found {
            let allowed = ALLOWED
                .iter()
                .any(|(place, allowed, _)| file == place && needle == allowed);
            if !allowed {
                fails.push(format!(
                    "Fail: {file}:{line}: a test writes {needle} outside the quiet set-up. \
                     Build the runtime with diroxide_app::test_doors::runtime or \
                     test_doors::local, and give it a recorder for a door it tests \
                     (lane NW)."
                ));
            }
        }
        for (place, allowed, reason) in ALLOWED {
            let used = found
                .iter()
                .any(|(file, _, needle)| file == place && *needle == allowed);
            if !used {
                fails.push(format!(
                    "Fail: the allowed place {place} for {allowed} matches nothing now; \
                     remove it from the list in xtask/src/quiet_tests.rs (it said: {reason})."
                ));
            }
        }
        assert!(fails.is_empty(), "{}", fails.join("\n"));
    }

    #[test]
    fn the_check_finds_what_it_must() {
        // A builder, a door and a lowest door are found; longer names
        // and comments are not.
        assert!(names(
            &format!("let r = {}Arc::new(x));", NEEDLES[0]),
            NEEDLES[0]
        ));
        assert!(names(&format!("Arc::new({})", NEEDLES[5]), NEEDLES[5]));
        assert!(names(
            &format!("diroxide_vfs::{}f)", NEEDLES[11]),
            NEEDLES[11]
        ));
        // The CLI's builders, by path or alone; a longer name is not.
        assert!(names(
            &format!("diroxide_cli::open::{}&o, p, h, r)", NEEDLES[2]),
            NEEDLES[2]
        ));
        assert!(names(&format!("let b = {}&o)", NEEDLES[3]), NEEDLES[3]));
        assert!(!names(&format!("quiet_{}x)", NEEDLES[2]), NEEDLES[2]));
        assert!(!names(&format!("Plugin{}", NEEDLES[0]), NEEDLES[0]));
        assert!(code_of("    /// see the system's opener").is_none());
        assert!(code_of("    let x = 1; // a note").is_some());
        // A test module declared alone, inline, or with a path.
        assert_eq!(declared_module("mod tests;"), Some("tests"));
        assert_eq!(
            declared_module("pub(crate) mod act_tests;"),
            Some("act_tests")
        );
        assert_eq!(declared_module("mod tests {"), None);
        assert!(inline_module("mod tests {"));
        assert_eq!(
            path_attribute("#[path = \"x/tests.rs\"]"),
            Some("x/tests.rs")
        );
        assert_eq!(
            inline_tests_start("fn a() {}\n#[cfg(test)]\nmod tests {\n}\n"),
            Some(2)
        );
        assert_eq!(inline_tests_start("fn a() {}\n"), None);
    }

    #[test]
    fn the_check_reads_the_test_files_it_must() {
        let root = root();
        let mut files = Vec::new();
        rust_files(&root.join("crates"), &mut files);
        let declared = declared_test_files(&files);
        for rel in [
            "crates/diroxide-app/src/app/collections/tests.rs",
            "crates/diroxide-app/src/app/duplicates/act_tests.rs",
            "crates/diroxide-gui/tests/it/rig.rs",
            "xtask/src/bench.rs",
        ] {
            assert!(
                whole_file_is_checked(&root, &root.join(rel), &declared),
                "{rel} is not checked"
            );
        }
        let runtime = fs::read_to_string(root.join("crates/diroxide-app/src/runtime.rs")).unwrap();
        assert!(inline_tests_start(&runtime).is_some());
        assert!(!whole_file_is_checked(
            &root,
            &root.join("crates/diroxide-app/src/runtime.rs"),
            &declared
        ));
    }
}
