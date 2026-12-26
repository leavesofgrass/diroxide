//! `diro completions SHELL`: print the shell's own completion script for
//! `diro`, so its subcommands, options and places complete at a prompt
//! (plan section 5.19). Bash, zsh, fish and PowerShell.
//!
//! The scripts come from clap's completion generator over [`command`], a
//! description of diro's command line that exists only for completion:
//! the parser in `lib.rs` stays the one that runs. A test keeps the two
//! in step: every subcommand `diro --help` names is in [`command`].

use std::io::Write;

use clap::{Arg, ArgAction, Command, ValueHint};
use clap_complete::{Shell as ClapShell, generate};

use crate::CliError;

/// A shell diro writes completions for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shell {
    /// Bash.
    Bash,
    /// zsh.
    Zsh,
    /// fish.
    Fish,
    /// PowerShell, 5.1 and 7.
    PowerShell,
}

impl Shell {
    /// Every shell, in the order the help names them.
    pub const ALL: [Shell; 4] = [Shell::Bash, Shell::Zsh, Shell::Fish, Shell::PowerShell];

    /// The name typed after `diro completions`.
    pub const fn name(self) -> &'static str {
        match self {
            Shell::Bash => "bash",
            Shell::Zsh => "zsh",
            Shell::Fish => "fish",
            Shell::PowerShell => "powershell",
        }
    }

    /// The shell for a typed name, ignoring case; `pwsh` is PowerShell.
    pub fn from_name(name: &str) -> Option<Shell> {
        match name.to_ascii_lowercase().as_str() {
            "bash" => Some(Shell::Bash),
            "zsh" => Some(Shell::Zsh),
            "fish" => Some(Shell::Fish),
            "powershell" | "pwsh" => Some(Shell::PowerShell),
            _ => None,
        }
    }

    const fn generator(self) -> ClapShell {
        match self {
            Shell::Bash => ClapShell::Bash,
            Shell::Zsh => ClapShell::Zsh,
            Shell::Fish => ClapShell::Fish,
            Shell::PowerShell => ClapShell::PowerShell,
        }
    }
}

/// What `diro completions` was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionsArgs {
    /// Print the script for this shell.
    Script(Shell),
    /// Print the help for `diro completions`.
    Help,
}

/// The help for `diro completions`, one line each, meaning first.
pub fn help_text() -> String {
    [
        "diro completions: print the shell's completion script for diro.",
        "",
        "Usage:",
        "diro completions SHELL   SHELL is bash, zsh, fish or powershell",
        "",
        "Load it once in a session, or save it where the shell looks:",
        "bash:        diro completions bash > ~/.local/share/bash-completion/completions/diro",
        "zsh:         diro completions zsh > ~/.zfunc/_diro (with ~/.zfunc in fpath)",
        "fish:        diro completions fish > ~/.config/fish/completions/diro.fish",
        "PowerShell:  diro completions powershell | Out-String | Invoke-Expression",
        "",
        "Exit codes:",
        "0  printed",
        "2  wrong use: no shell, or a shell diro does not know",
    ]
    .join("\n")
}

/// Reads the arguments after `completions`.
pub fn parse(args: &[String]) -> Result<CompletionsArgs, CliError> {
    match args {
        [] => Err(CliError::Missing("completions".to_owned())),
        [flag] if flag == "--help" || flag == "-h" => Ok(CompletionsArgs::Help),
        [name] => Shell::from_name(name)
            .map(CompletionsArgs::Script)
            .ok_or_else(|| {
                CliError::Failed(format!(
                    "there are no completions for {name}; use bash, zsh, fish or powershell"
                ))
            }),
        [_, ..] => Err(CliError::TooMany("completions".to_owned())),
    }
}

/// Prints the script or the help.
pub fn run(args: CompletionsArgs, out: &mut dyn Write) -> Result<i32, CliError> {
    let failed =
        |e: std::io::Error| CliError::Failed(format!("the script could not be written: {e}"));
    match args {
        CompletionsArgs::Help => writeln!(out, "{}", help_text()).map_err(failed)?,
        CompletionsArgs::Script(shell) => {
            let mut script = Vec::new();
            generate(shell.generator(), &mut command(), "diro", &mut script);
            out.write_all(&script).map_err(failed)?;
        }
    }
    Ok(0)
}

fn flag(name: &'static str, help: &'static str) -> Arg {
    Arg::new(name)
        .long(name)
        .action(ArgAction::SetTrue)
        .help(help)
}

fn named(name: &'static str, help: &'static str) -> Arg {
    Arg::new(name).required(true).help(help)
}

/// diro's command line as clap describes it, for completion only. Keep in
/// step with `parse` in `lib.rs` and the subcommands' own parsers: a new
/// subcommand or option goes here too.
pub fn command() -> Command {
    let no_help = |command: Command| command.disable_help_flag(true);
    Command::new("diro")
        .about("A two-panel file manager, keyboard first and accessible first.")
        .version(env!("CARGO_PKG_VERSION"))
        .disable_help_subcommand(true)
        .arg(flag("portable", "Keep the settings beside the program"))
        .arg(flag("no-plugins", "Start without plugins"))
        .arg(flag("tui", "Open in the terminal, even with a display"))
        .arg(flag("gui", "Open the GUI (it comes with a later alpha)"))
        .arg(flag(
            "inline",
            "Draw below the prompt, not on the whole screen",
        ))
        .arg(
            Arg::new("cwd-file")
                .long("cwd-file")
                .value_name("FILE")
                .value_hint(ValueHint::FilePath)
                .help("At quit, write the active folder to FILE for the shell"),
        )
        .arg(
            Arg::new("theme")
                .long("theme")
                .value_name("NAME")
                .help("Use this theme for this session"),
        )
        .arg(
            Arg::new("places")
                .num_args(0..=2)
                .value_hint(ValueHint::AnyPath)
                .help("Open the panels at PATH and OTHER"),
        )
        .subcommand(
            Command::new("ls")
                .about("List a place, one entry a line, the name first")
                .arg(flag(
                    "long",
                    "Add the exact size, times, attributes and owner",
                ))
                .arg(flag("json", "Write one JSON object a line"))
                .arg(flag("hidden", "List hidden entries too"))
                .arg(flag("lines", "With -, read one path a line"))
                .arg(flag("null", "With -, read NUL-separated paths").short('0'))
                .arg(
                    Arg::new("place")
                        .value_hint(ValueHint::AnyPath)
                        .help("The place to list, or - for paths on standard input"),
                ),
        )
        .subcommand(
            Command::new("completions")
                .about("Print the shell's completion script for diro")
                .arg(
                    Arg::new("shell")
                        .required(true)
                        .value_parser(Shell::ALL.map(Shell::name))
                        .help("The shell"),
                ),
        )
        .subcommand(
            Command::new("keys")
                .about("Check, print or choose the keys, as keymap.toml and the presets hold them")
                .disable_help_subcommand(true)
                .subcommand(
                    Command::new("check")
                        .about("Say each problem in keymap.toml or FILE")
                        .arg(
                            Arg::new("file")
                                .value_hint(ValueHint::FilePath)
                                .help("The keymap file"),
                        ),
                )
                .subcommand(
                    Command::new("print").about("Print the current keys as keymap.toml text"),
                )
                .subcommand(
                    Command::new("test").about("Say what each key sends and runs; Escape ends it"),
                )
                .subcommand(
                    Command::new("probe").about("Ask for each key in turn and print what arrived"),
                )
                .subcommand(
                    Command::new("preset")
                        .about("List the key presets, or apply NAME; your own keys stay on top")
                        .arg(Arg::new("name").help("The preset")),
                ),
        )
        .subcommand(
            Command::new("init")
                .about("Print the shell function that moves the shell where diro left it")
                .arg(
                    Arg::new("shell")
                        .required(true)
                        .value_parser(super::init::InitShell::ALL.map(super::init::InitShell::name))
                        .help("The shell"),
                ),
        )
        .subcommand(archive_command())
        .subcommand(
            Command::new("split")
                .about("Split a file into numbered parts with a .crc checksum file")
                .arg(
                    Arg::new("preset")
                        .long("preset")
                        .value_name("NAME")
                        .help("Parts of a preset's size, by name"),
                )
                .arg(
                    Arg::new("size")
                        .long("size")
                        .value_name("N")
                        .help("Parts of N bytes, or with a unit: 20MB, 100MiB"),
                )
                .arg(
                    Arg::new("parts")
                        .long("parts")
                        .value_name("N")
                        .help("N equal parts"),
                )
                .arg(flag("presets", "List the presets"))
                .arg(
                    Arg::new("into")
                        .long("into")
                        .value_name("FOLDER")
                        .value_hint(ValueHint::DirPath)
                        .help("Write the parts there"),
                )
                .arg(flag("replace", "Replace parts of the same names"))
                .arg(
                    Arg::new("file")
                        .value_hint(ValueHint::FilePath)
                        .help("The file to split"),
                ),
        )
        .subcommand(
            Command::new("join")
                .about("Join a split file's parts back into one file")
                .arg(
                    Arg::new("into")
                        .long("into")
                        .value_name("FOLDER")
                        .value_hint(ValueHint::DirPath)
                        .help("Write the whole there"),
                )
                .arg(flag("replace", "Replace a file of the same name"))
                .arg(
                    Arg::new("part")
                        .required(true)
                        .value_hint(ValueHint::FilePath)
                        .help("Any part of the set"),
                ),
        )
        .subcommand(
            Command::new("diff")
                .about("Compare two files: the verdict first, then each change")
                .arg(flag("brief", "Print the verdict line only").short('q'))
                .arg(
                    Arg::new("format")
                        .long("format")
                        .value_parser(["words", "unified", "json"])
                        .help("How to write the result"),
                )
                .arg(
                    Arg::new("context")
                        .long("context")
                        .value_name("N")
                        .help("Same lines around each change when unified, 0 to 9"),
                )
                .arg(flag("ignore-case", "Ignore upper and lower case").short('i'))
                .arg(flag(
                    "ignore-trailing-space",
                    "Ignore space at the end of lines",
                ))
                .arg(
                    flag(
                        "ignore-space-change",
                        "Ignore changes in the amount of space",
                    )
                    .short('b'),
                )
                .arg(flag("ignore-all-space", "Ignore all space").short('w'))
                .arg(
                    flag(
                        "ignore-blank-lines",
                        "Ignore changes whose lines are all blank",
                    )
                    .short('B'),
                )
                .arg(flag("line-endings", "Compare line endings too"))
                .arg(flag(
                    "head",
                    "Over 16 MiB, compare the first 16 MiB as text",
                ))
                .arg(named("before", "The before file").value_hint(ValueHint::FilePath))
                .arg(named("after", "The after file").value_hint(ValueHint::FilePath)),
        )
        .subcommand(search_command())
        .subcommand(
            Command::new("watch")
                .about("Say each file that settles in a folder; Ctrl+C stops")
                .arg(
                    Arg::new("settle")
                        .long("settle")
                        .value_name("SECONDS")
                        .help("Wait this long with no change, 0.5 to 3600; 2 by default"),
                )
                .arg(
                    flag("print0", "Write NUL-separated paths only")
                        .visible_alias("null")
                        .short('0'),
                )
                .arg(
                    Arg::new("task")
                        .long("task")
                        .visible_alias("rule")
                        .value_name("NAME")
                        .help("Run this task's watched folder"),
                )
                .arg(flag("once", "Catch up, run the queue, then end"))
                .arg(flag("dry-run", "Say what the task would do; touch nothing"))
                .arg(flag("list", "List the tasks, one a line, the name first"))
                .arg(
                    Arg::new("place")
                        .value_hint(ValueHint::DirPath)
                        .help("The folder to watch; the current folder by default"),
                ),
        )
        .subcommand(components_command())
        .subcommand(doctor_command())
        .subcommand(convert_command())
        .subcommand(info_command())
        .subcommand(sum_command())
        .subcommand(rename_command())
        .subcommand(dups_command())
        .subcommand(sync_command())
        .subcommand(task_command())
        .subcommand(no_help(
            Command::new("serve")
                .about("Serve the app over JSON-RPC on standard input and output")
                .arg(flag("stdio", "Use standard input and output")),
        ))
        .subcommand(plugin_command())
        .subcommand(
            Command::new("run")
                .about("Run one command headless and say what it says")
                .arg(flag("yes", "Answer yes to the questions it asks").short('y'))
                .arg(flag("portable", "Use the settings beside the program"))
                .arg(
                    Arg::new("other")
                        .long("other")
                        .value_name("PLACE")
                        .value_hint(ValueHint::DirPath)
                        .help("The other panel's place"),
                )
                .arg(named("command", "The command's id, such as file.copy"))
                .arg(
                    Arg::new("arguments")
                        .num_args(0..)
                        .help("Each argument as NAME=VALUE"),
                ),
        )
}

/// `diro plugin` as `cmd/plugin.rs` reads it (W4b), for completion only.
fn plugin_command() -> Command {
    let name = || named("name", "The plugin or script, by id or name");
    let yes = || flag("yes", "Answer yes to the question").short('y');
    Command::new("plugin")
        .about("Plugins and script commands")
        .disable_help_subcommand(true)
        .arg(
            flag(
                "portable",
                "Use the settings and plugins beside the program",
            )
            .global(true),
        )
        .subcommand(Command::new("list").about("Each plugin and script: name, state, kind, id"))
        .subcommand(
            Command::new("new")
                .about("Write a working skeleton of a new plugin or script")
                .arg(named(
                    "name",
                    "Its name: lowercase letters, digits, - and _",
                ))
                .arg(
                    Arg::new("language")
                        .long("language")
                        .value_parser(["python", "bash"])
                        .help("Its language"),
                )
                .arg(
                    Arg::new("kind")
                        .long("kind")
                        .value_parser(["command", "lister", "provider"])
                        .help("For Python: a command, a lister or a provider"),
                )
                .arg(
                    Arg::new("dir")
                        .long("dir")
                        .value_name("FOLDER")
                        .value_hint(ValueHint::DirPath)
                        .help("Where to write it; the plugins folder by default"),
                ),
        )
        .subcommand(
            Command::new("enable")
                .about("Say what it may do, ask, then enable it")
                .arg(yes())
                .arg(name()),
        )
        .subcommand(
            Command::new("disable")
                .about("Forget that it was enabled")
                .arg(name()),
        )
        .subcommand(
            Command::new("run")
                .about("Run it once on the paths after --")
                .arg(yes())
                .arg(flag("explain", "Say what it would run; run nothing"))
                .arg(name())
                .arg(Arg::new("command").help("The command, for a plugin with several"))
                .arg(
                    Arg::new("paths")
                        .last(true)
                        .num_args(0..)
                        .value_hint(ValueHint::AnyPath)
                        .help("The selection"),
                ),
        )
        .subcommand(
            Command::new("restart")
                .about("Start it, check that it answers, stop it")
                .arg(yes())
                .arg(name()),
        )
        .subcommand(
            Command::new("log")
                .about("The last lines of its log")
                .arg(name()),
        )
        .subcommand(
            Command::new("check")
                .about("Every problem, its field and its fix")
                .arg(
                    Arg::new("target")
                        .value_hint(ValueHint::AnyPath)
                        .help("A plugin or script, by name or path; every one by default"),
                ),
        )
        .subcommand(
            Command::new("install")
                .about("Copy a plugin folder or a script in; it is not enabled")
                .arg(named("path", "The plugin folder or script").value_hint(ValueHint::AnyPath)),
        )
        .subcommand(
            Command::new("conformance")
                .about("The protocol's checks over a plugin folder, a line a group")
                .arg(
                    named("path", "The plugin folder, or an installed plugin's name")
                        .value_hint(ValueHint::DirPath),
                ),
        )
        .subcommand(
            Command::new("preview")
                .about("Show what a plugin's previewer shows for a file")
                .arg(yes())
                .arg(named("plugin", "The plugin"))
                .arg(named("id", "The previewer's id"))
                .arg(named("file", "The file").value_hint(ValueHint::FilePath)),
        )
        .subcommand(
            Command::new("convert")
                .about("Convert a file with a plugin's converter")
                .arg(yes())
                .arg(named("plugin", "The plugin"))
                .arg(named("id", "The converter's id"))
                .arg(named("file", "The file").value_hint(ValueHint::FilePath))
                .arg(
                    Arg::new("to")
                        .long("to")
                        .value_name("FOLDER")
                        .value_hint(ValueHint::DirPath)
                        .help("Where to write; the file's folder by default"),
                ),
        )
}

/// `diro components` as `cmd/components.rs` reads it (W4c), for
/// completion only.
fn components_command() -> Command {
    let source = || {
        Arg::new("source")
            .long("source")
            .value_name("FOLDER")
            .value_hint(ValueHint::DirPath)
            .global(true)
            .help("Use this folder as the components source for this run")
    };
    Command::new("components")
        .about("Optional components: list, download, verify, remove, install")
        .disable_help_subcommand(true)
        .arg(source())
        .arg(
            flag(
                "portable",
                "Use the settings and components beside the program",
            )
            .global(true),
        )
        .subcommand(
            Command::new("list")
                .about("Each component: title, state, size, license, id")
                .arg(flag("json", "Write one JSON object a line")),
        )
        .subcommand(
            Command::new("download")
                .about("Say its size and license, ask, then download it")
                .arg(flag("yes", "Answer yes to the question").short('y'))
                .arg(named("id", "The component")),
        )
        .subcommand(
            Command::new("verify")
                .about("Check each installed file by size and SHA-256")
                .arg(Arg::new("id").help("The component")),
        )
        .subcommand(
            Command::new("remove")
                .about("List its files, ask, then remove them")
                .arg(flag("yes", "Answer yes to the question").short('y'))
                .arg(named("id", "The component")),
        )
        .subcommand(
            Command::new("install")
                .about("Install from a zip file or a folder")
                .arg(named("id", "The component"))
                .arg(named("path", "The zip file or folder").value_hint(ValueHint::AnyPath)),
        )
}

/// `diro convert` as `cmd/convert.rs` reads it (alpha 4's lane AW), for
/// completion only.
fn convert_command() -> Command {
    let valued = |name: &'static str, value: &'static str, help: &'static str| {
        Arg::new(name).long(name).value_name(value).help(help)
    };
    Command::new("convert")
        .about("Convert files with recipes, one line a result")
        .arg(valued(
            "to",
            "FORMAT",
            "The format to make: an extension or its words",
        ))
        .arg(valued("recipe", "ID", "Use this recipe"))
        .arg(valued("out", "FOLDER", "Put the outputs here").value_hint(ValueHint::DirPath))
        .arg(
            valued(
                "conflicts",
                "WHICH",
                "A taken name: keep-both, skip or newer",
            )
            .value_parser(["keep-both", "skip", "newer"]),
        )
        .arg(flag("recursive", "Convert folders with everything below them").short('r'))
        .arg(flag("dry-run", "Say the plan and write nothing"))
        .arg(
            valued("report", "FILE", "Write the report as Markdown")
                .value_hint(ValueHint::FilePath),
        )
        .arg(flag("json", "One JSON object a line"))
        .arg(
            flag("print0", "Write the made files' paths only")
                .visible_alias("null")
                .short('0'),
        )
        .arg(flag("list", "List the recipes, or those for a file"))
        .arg(
            Arg::new("files")
                .num_args(0..)
                .value_hint(ValueHint::AnyPath)
                .help("The files and folders"),
        )
}

/// `diro info` as `cmd/info.rs` reads it (alpha 4's lane MA), for
/// completion only.
fn info_command() -> Command {
    Command::new("info")
        .about("A file's details as plain lines, the name first")
        .arg(
            Arg::new("path")
                .required(true)
                .num_args(1..)
                .value_hint(ValueHint::AnyPath)
                .help("The files"),
        )
}

/// `diro sum` as `cmd/sum.rs` reads it (alpha 4's lane MA), for
/// completion only.
fn sum_command() -> Command {
    Command::new("sum")
        .about("Checksums as plain lines, the name first; --check checks a list")
        .arg(
            flag(
                "check",
                "Check every file the list names, the verdict first",
            )
            .short('c'),
        )
        .arg(flag("list", "Print the lines a list holds, HASH  NAME"))
        .arg(
            Arg::new("algorithm")
                .long("algorithm")
                .short('a')
                .value_parser(["sha256", "sha512", "blake3", "md5", "crc32"])
                .help("The algorithm; sha256 by default"),
        )
        .arg(
            Arg::new("file")
                .required(true)
                .num_args(1..)
                .value_hint(ValueHint::FilePath)
                .help("The files, or with --check the list"),
        )
}

/// An option that takes a value.
fn valued(name: &'static str, value: &'static str, help: &'static str) -> Arg {
    Arg::new(name).long(name).value_name(value).help(help)
}

/// `diro rename` as `cmd/rename.rs` reads it (alpha 5's lane CX), for
/// completion only.
fn rename_command() -> Command {
    Command::new("rename")
        .about("Rename many names by a rule, the preview first")
        .arg(valued("in", "FOLDER", "Rename the entries of FOLDER").value_hint(ValueHint::DirPath))
        .arg(valued(
            "filter",
            "EXPRESSION",
            "With --in, the entries the filter keeps",
        ))
        .arg(flag("hidden", "With --in, hidden entries too"))
        .arg(flag("stdin", "Rename the paths on standard input"))
        .arg(flag(
            "from-pairs",
            "Old path, a tab, new name, one pair a line",
        ))
        .arg(flag("null", "Standard input is NUL-separated").short('0'))
        .arg(valued("find", "TEXT", "Replace this text"))
        .arg(valued(
            "regex",
            "PATTERN",
            "Replace what this pattern matches",
        ))
        .arg(valued(
            "replace",
            "TEXT",
            "What the text or pattern becomes",
        ))
        .arg(flag("all", "Every match, not only the first"))
        .arg(flag("ignore-case", "Find without regard to case").short('i'))
        .arg(valued(
            "template",
            "TEXT",
            "Make the name anew from a template",
        ))
        .arg(valued("start", "N", "The template's first counter"))
        .arg(valued("step", "N", "What the counter adds each time"))
        .arg(valued("width", "N", "The counter's fewest digits"))
        .arg(
            Arg::new("case")
                .long("case")
                .value_parser(["lower", "upper", "title", "sentence"])
                .help("Change the case"),
        )
        .arg(
            Arg::new("apply-to")
                .long("apply-to")
                .value_parser(["stem", "ext", "name"])
                .help("The part the rules change; stem by default"),
        )
        .arg(valued(
            "preset",
            "NAME",
            "A preset from rename-presets.toml",
        ))
        .arg(
            valued("recipe", "FILE", "A recipe file in the presets' shape")
                .value_hint(ValueHint::FilePath),
        )
        .arg(flag("portable", "The presets beside the program"))
        .arg(flag("dry-run", "Print the preview and rename nothing").short('n'))
        .arg(flag("yes", "Rename without asking").short('y'))
        .arg(flag("accept-care", "Rows marked Care may be renamed"))
        .arg(flag(
            "skip-problems",
            "Rename the rows without problems, list the rest",
        ))
        .arg(
            Arg::new("sort")
                .long("sort")
                .value_parser(["name", "natural", "modified", "size", "given"])
                .help("The order that feeds the counter"),
        )
        .arg(
            Arg::new("format")
                .long("format")
                .value_parser(["text", "tsv", "json"])
                .help("The preview as text, tsv or json"),
        )
        .arg(script_arg())
        .arg(flag(
            "undo",
            "Undo the newest rename, after a listing and a question",
        ))
        .arg(
            Arg::new("path")
                .num_args(0..)
                .value_hint(ValueHint::AnyPath)
                .help("The entries to rename"),
        )
}

/// `diro dups` as `cmd/dups.rs` reads it (alpha 5's lane CX), for
/// completion only.
fn dups_command() -> Command {
    Command::new("dups")
        .about("Find duplicate files, the count first, then each group")
        .arg(
            Arg::new("keep")
                .long("keep")
                .value_parser(["oldest", "newest", "shortest", "name", "first"])
                .help("Say what would be marked, keeping one copy a group"),
        )
        .arg(
            valued(
                "keep-in",
                "FOLDER",
                "Keep the copies in FOLDER, mark the others",
            )
            .value_hint(ValueHint::DirPath),
        )
        .arg(
            Arg::new("format")
                .long("format")
                .value_parser(["text", "tsv", "json"])
                .help("How to write what was found"),
        )
        .arg(flag("null", "Print only the paths, NUL-separated").short('0'))
        .arg(flag("empty", "Group empty files too"))
        .arg(flag("bytes", "Compare the bytes too, after the hash"))
        .arg(flag("yes", "Read without asking, however much").short('y'))
        .arg(
            Arg::new("path")
                .required(true)
                .num_args(1..)
                .value_hint(ValueHint::DirPath)
                .help("The folders to search"),
        )
}

/// `diro sync` as `cmd/sync.rs` reads it (alpha 5's lane CX), for
/// completion only.
fn sync_command() -> Command {
    Command::new("sync")
        .about("Compare two folders, then copy by the plan")
        .arg(
            Arg::new("mode")
                .long("mode")
                .value_parser(["update", "both", "mirror"])
                .help("update by default; mirror also removes there, to the trash"),
        )
        .arg(
            Arg::new("by")
                .long("by")
                .value_parser(["time", "size", "content"])
                .help("What decides the same; size and time by default"),
        )
        .arg(valued(
            "tolerance",
            "SECONDS",
            "Times this close count as the same",
        ))
        .arg(flag("dry-run", "Print the plan and change nothing").short('n'))
        .arg(flag("yes", "Run without asking").short('y'))
        .arg(script_arg())
        .arg(named("here", "The folder here").value_hint(ValueHint::DirPath))
        .arg(named("there", "The folder there").value_hint(ValueHint::DirPath))
}

/// `--script FORM` of `diro sync` and `diro rename` (alpha 6, lane CL).
fn script_arg() -> Arg {
    Arg::new("script")
        .long("script")
        .value_parser(["diro", "sh", "powershell"])
        .help("Print the plan as a script and run nothing")
}

/// `diro task` as `cmd/task.rs` reads it (alpha 6, lane CL), for
/// completion only.
fn task_command() -> Command {
    let name = || {
        Arg::new("name")
            .required(true)
            .help("The task's name, its file's stem")
    };
    Command::new("task")
        .about("Run a saved task by hand, or print its schedule line")
        .arg(flag("portable", "The tasks beside the program").global(true))
        .subcommand(
            Command::new("list")
                .about("List the saved tasks, the name first")
                .arg(flag("null", "The names alone, NUL-separated").short('0'))
                .arg(flag("print0", "The names alone, NUL-separated")),
        )
        .subcommand(
            Command::new("show")
                .about("Say what a task does, its places and its newest run")
                .arg(name()),
        )
        .subcommand(
            Command::new("run")
                .about("Plan the task, show the plan, ask, then run it")
                .arg(flag("dry-run", "Print the plan and change nothing").short('n'))
                .arg(flag("unattended", "Never ask: what needs a yes is refused"))
                .arg(flag("yes", "Skip the run question; it never approves").short('y'))
                .arg(
                    valued(
                        "report",
                        "FILE",
                        "Also write the run's lines to FILE, a new file",
                    )
                    .value_hint(ValueHint::FilePath),
                )
                .arg(name()),
        )
        .subcommand(
            Command::new("schedule")
                .about("Print lines that would run it daily; nothing is registered")
                .arg(name()),
        )
}

/// `diro doctor` as `cmd/doctor.rs` reads it (alpha 4's lane K), for
/// completion only.
fn doctor_command() -> Command {
    Command::new("doctor")
        .about("Say the tools, components and plugins diro finds")
        .arg(
            Arg::new("check")
                .long("check")
                .value_name("TOOL")
                .num_args(0..)
                .help("Exit 1 when a needed tool is missing: these, or your recipes' tools"),
        )
        .arg(flag(
            "paths",
            "Say the folders in full, home folder included",
        ))
        .arg(flag(
            "portable",
            "Use the settings and components beside the program",
        ))
}

/// `diro archive` as clap describes it, for completion only; keep in step
/// with `cmd::archive::parse`.
/// `diro search`'s options, as `cmd/search.rs` reads them (W3s).
fn search_command() -> Command {
    let valued = |name: &'static str, value: &'static str, help: &'static str| {
        Arg::new(name)
            .long(name)
            .value_name(value)
            .action(ArgAction::Append)
            .help(help)
    };
    Command::new("search")
        .about("Find entries by name, kind, size, date and contents")
        .arg(
            Arg::new("place")
                .required(true)
                .value_hint(ValueHint::DirPath)
                .help("Where to search"),
        )
        .arg(
            Arg::new("expression")
                .num_args(0..)
                .help("The expression, in the filter language"),
        )
        .arg(flag("hidden", "Search hidden entries too").short('H'))
        .arg(flag("ignore-files", "Skip what ignore files list"))
        .arg(flag("no-ignore", "Read no ignore files").short('I'))
        .arg(flag("follow", "Follow links to folders inside the place").short('L'))
        .arg(flag("archives", "Search inside archives"))
        .arg(valued("max-depth", "N", "Go at most N folders deep").short('d'))
        .arg(
            valued(
                "type",
                "T",
                "f file, d folder, l link, x executable, e empty",
            )
            .short('t')
            .value_parser(["f", "d", "l", "x", "e"]),
        )
        .arg(valued("extension", "EXT", "This extension").short('e'))
        .arg(valued("size", "SIZE", "+10M over 10 MB, -1ki under 1 KiB").short('S'))
        .arg(valued(
            "changed-within",
            "WHEN",
            "A duration such as 2d, or a date",
        ))
        .arg(valued(
            "changed-before",
            "WHEN",
            "A date, or a duration such as 1y",
        ))
        .arg(valued("exclude", "GLOB", "Leave out names that match").short('E'))
        .arg(valued("content", "TEXT", "Files that hold this text"))
        .arg(valued("content-regex", "RE", "Files that hold a match"))
        .arg(flag("lines", "One row per matching line"))
        .arg(flag("glob", "Read the expression as one glob").short('g'))
        .arg(flag(
            "regex",
            "Read the expression as one regular expression",
        ))
        .arg(flag("full-path", "Match the pattern against the whole path").short('p'))
        .arg(flag("ignore-case", "Ignore case").short('i'))
        .arg(flag("case-sensitive", "Match case").short('s'))
        .arg(flag("null", "Write NUL-separated paths only").short('0'))
        .arg(flag("json", "Write one JSON object a line"))
        .arg(flag("explain", "Read the expression back; search nothing"))
        .arg(valued("threads", "N", "Walk with N threads"))
        .arg(valued("max-results", "N", "Write at most N hits"))
}

fn archive_command() -> Command {
    let archive = |help: &'static str| {
        Arg::new("archive")
            .required(true)
            .value_hint(ValueHint::FilePath)
            .help(help)
    };
    Command::new("archive")
        .about("List, pack, add to, unpack and test archives")
        .disable_help_subcommand(true)
        .subcommand(
            Command::new("list")
                .about("List every member, the path first")
                .arg(flag(
                    "long",
                    "Add exact sizes, the packed size, CRC-32 and mode",
                ))
                .arg(flag("json", "Write one JSON object a line"))
                .arg(flag("hidden", "List hidden members too"))
                .arg(flag("null", "Write only the paths, each ended by NUL").short('0'))
                .arg(
                    Arg::new("place")
                        .required(true)
                        .value_hint(ValueHint::AnyPath)
                        .help("The archive, or a folder inside one"),
                ),
        )
        .subcommand(
            Command::new("pack")
                .about("Pack items into a new archive; the name gives the format")
                .arg(
                    Arg::new("level")
                        .long("level")
                        .value_parser(["fastest", "fast", "normal", "maximum", "ultra"])
                        .help("How hard to compress"),
                )
                .arg(flag("password", "Ask for a password, typed twice"))
                .arg(flag("hide-names", "With --password, hide a 7z's names too"))
                .arg(flag("not-solid", "Write a 7z that is not solid"))
                .arg(flag("lines", "With -, read one path a line"))
                .arg(flag("replace", "Replace an archive of that name"))
                .arg(archive("The new archive"))
                .arg(
                    Arg::new("items")
                        .required(true)
                        .num_args(1..)
                        .value_hint(ValueHint::AnyPath)
                        .help("What goes in, or - for paths on standard input"),
                ),
        )
        .subcommand(
            Command::new("add")
                .about("Add items to a zip; it asks first")
                .arg(
                    Arg::new("into")
                        .long("into")
                        .value_name("FOLDER")
                        .help("Add into this folder of the zip"),
                )
                .arg(flag("replace", "Replace files whose name is taken"))
                .arg(flag("skip", "Leave out files whose name is taken"))
                .arg(flag("keep-both", "Number the files whose name is taken"))
                .arg(flag("move", "Remove the items once the zip is tested"))
                .arg(flag("yes", "Add without asking"))
                .arg(flag("lines", "With -, read one path a line"))
                .arg(archive("The zip to add to"))
                .arg(
                    Arg::new("items")
                        .required(true)
                        .num_args(1..)
                        .value_hint(ValueHint::AnyPath)
                        .help("What goes in, or - for paths on standard input"),
                ),
        )
        .subcommand(
            Command::new("unpack")
                .about("Unpack into the current folder")
                .arg(
                    Arg::new("into")
                        .long("into")
                        .value_name("FOLDER")
                        .value_hint(ValueHint::DirPath)
                        .help("Unpack there instead"),
                )
                .arg(flag("replace", "Replace files of the same name"))
                .arg(archive("The archive, or a member inside one")),
        )
        .subcommand(
            Command::new("test")
                .about("Read every member and check it")
                .arg(archive("The archive")),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn the_description_is_valid() {
        command().debug_assert();
    }

    #[test]
    fn arguments_are_read() {
        assert_eq!(
            parse(&args(&["bash"])),
            Ok(CompletionsArgs::Script(Shell::Bash))
        );
        assert_eq!(
            parse(&args(&["PWSH"])),
            Ok(CompletionsArgs::Script(Shell::PowerShell))
        );
        assert_eq!(parse(&args(&["--help"])), Ok(CompletionsArgs::Help));
        assert_eq!(
            parse(&args(&[])),
            Err(CliError::Missing("completions".into()))
        );
        assert_eq!(
            parse(&args(&["tcsh"])),
            Err(CliError::Failed(
                "there are no completions for tcsh; use bash, zsh, fish or powershell".into()
            ))
        );
        assert_eq!(
            parse(&args(&["bash", "zsh"])),
            Err(CliError::TooMany("completions".into()))
        );
    }

    #[test]
    fn every_shell_gets_a_script_that_knows_the_subcommands() {
        for shell in Shell::ALL {
            let mut out = Vec::new();
            assert_eq!(run(CompletionsArgs::Script(shell), &mut out), Ok(0));
            let script = String::from_utf8(out).unwrap();
            // fish writes long options as `-l hidden`, the others as
            // `--hidden`.
            for word in ["diro", "ls", "completions", "hidden", "--language"] {
                let word = if shell == Shell::Fish {
                    word.trim_start_matches('-')
                } else {
                    word
                };
                assert!(script.contains(word), "{} lacks {word}", shell.name());
            }
            // clap's fish and PowerShell generators do not offer a
            // positional argument's values, so `diro completions` completes
            // its shell names in bash and zsh only.
            if matches!(shell, Shell::Bash | Shell::Zsh) {
                assert!(script.contains("powershell"), "{}", shell.name());
            }
        }
    }

    #[test]
    fn task_and_the_new_options_complete() {
        let command = command();
        let task = command
            .find_subcommand("task")
            .expect("diro task completes");
        for sub in ["list", "show", "run", "schedule"] {
            assert!(task.find_subcommand(sub).is_some(), "diro task {sub}");
        }
        let run = task.find_subcommand("run").unwrap();
        for option in ["dry-run", "unattended", "yes", "report"] {
            assert!(
                run.get_arguments().any(|a| a.get_long() == Some(option)),
                "diro task run --{option}"
            );
        }
        for (sub, options) in [
            (
                "rename",
                &[
                    "accept-care",
                    "skip-problems",
                    "sort",
                    "format",
                    "script",
                    "undo",
                ][..],
            ),
            ("sync", &["script"]),
        ] {
            let found = command.find_subcommand(sub).unwrap();
            for option in options {
                assert!(
                    found.get_arguments().any(|a| a.get_long() == Some(*option)),
                    "diro {sub} --{option}"
                );
            }
        }
        // The two lines proposed for diro --help, read as the help test
        // reads them.
        for line in [
            "diro task list            list the saved tasks, the name first",
            "diro task run NAME        plan a saved task, show it, ask, then run it",
        ] {
            let sub = line.split_whitespace().nth(1).unwrap();
            assert!(command.find_subcommand(sub).is_some(), "{line}");
        }
    }

    #[test]
    fn every_subcommand_in_the_help_completes() {
        let command = command();
        for line in crate::help_text().lines() {
            let mut words = line.split_whitespace();
            if words.next() != Some("diro") {
                continue;
            }
            let Some(sub) = words.next() else { continue };
            if sub.starts_with(['-', '[']) {
                continue;
            }
            assert!(
                command.find_subcommand(sub).is_some(),
                "diro --help names {sub}, which completions do not know"
            );
        }
    }

    #[test]
    fn the_help_says_the_shells_first() {
        let help = help_text();
        assert!(diroxide_core::format::within_cells(
            help.lines().next().unwrap(),
            "diro completions: print the shell's"
        ));
        assert!(help.contains("Exit codes:"));
    }
}
