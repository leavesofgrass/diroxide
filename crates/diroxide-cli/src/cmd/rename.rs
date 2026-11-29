//! `diro rename`: the batch rename engine from a shell (alpha 5, lane CX;
//! `research/bulk-rename.md`, "The shell form").
//!
//! - **What to rename:** `PATH...` as typed; `--in FOLDER`, with
//!   `--filter EXPRESSION` in the filter language, for the shells that
//!   expand no wildcards (PowerShell and cmd.exe); `--stdin` for paths on
//!   standard input, one a line or NUL-separated with `--null`; or
//!   `--from-pairs` for an old path and a new name on each line, a tab
//!   between them.
//! - **How:** `--find TEXT` or `--regex PATTERN` with `--replace TEXT`
//!   (`--all`, `--ignore-case`), `--template TEXT` with `--start`,
//!   `--step` and `--width` for `{counter}`, `--case FORM`, each on the
//!   part `--apply-to` names; or `--preset NAME` from
//!   `rename-presets.toml`, or `--recipe FILE` in the same shape.
//! - **The preview is the plan:** the heading, the count line, then one
//!   row a name, problems first, in the engine's own words.
//!   `--dry-run` stops there and ends "Nothing was renamed."; without it
//!   the question starts on No, or `--yes` renames without asking.
//!
//! - **The rows' choices** (alpha 6, lane CL; `research/bulk-rename.md`,
//!   "The shell form"): `--accept-care` lets rows marked Care be renamed,
//!   which are otherwise refused; `--skip-problems` renames the rows
//!   without problems and lists the ones skipped; `--sort
//!   name|natural|modified|size|given` is the order that feeds the
//!   counter; `--format text|tsv|json` is the preview's form, the
//!   statuses lower case with no spaces, the other words then on standard
//!   error. Neither choice runs anything by itself: the question, or
//!   `--yes`, still decides.
//! - `--script diro|sh|powershell` writes the plan as a script to
//!   standard output and runs nothing; a plan this command would refuse
//!   is refused the same way first (ruling R40).
//! - `--undo` undoes the newest rename that has not been undone, after a
//!   listing of its names and a question (ruling R42); it stands alone.
//!
//! Nothing is ever overwritten, deleted or moved to another folder: a
//! name that is taken is a problem row and the batch does not run. One
//! job renames the batch, with the engine's order for swaps and rings,
//! journaled in the state folder under an id claimed for it (ruling R41),
//! its origin the command line.
//!
//! Exit codes: 0 renamed, or a dry run with no problems; 1 problems, a
//! path that could not be read, a No, or nothing could run; 2 wrong use
//! or a rule that cannot be read; 3 partly renamed, or renamed with rows
//! skipped.

use std::collections::BTreeSet;
use std::io::{Read, Write};

use diroxide_config::Paths;
use diroxide_core::filter::Lookup;
use diroxide_core::names::{display_name, spell_out};
use diroxide_core::sort::{FolderOrder, SortDirection, SortKey, SortSpec, compare, sort_entries};
use diroxide_core::{Entry, Explain, Filter, JobKind, JobOrigin, Message, Place};
use diroxide_ops::rename_rules::{
    CaseForm, Choices, Counter, FindMode, MAX_COUNTER_WIDTH, Note, Part, Presets, Recipe,
    RenameContext, RenamePlan, RenameRow, RenameSource, RowState, Rule, plan_pairs,
    plan_rename_with, read_context, run_rename,
};
use diroxide_ops::script_out::{ScriptForm, ScriptSource};
use diroxide_ops::{JobControl, Journal, UndoRecord};
use diroxide_search::{PathLimits, PathSeparator, read_path_list};
use diroxide_vfs::OpContext;

use crate::CliError;
use crate::cmd::archive::{
    Relay, Session, Unanswered, failure_lines, line, lines, report_code, with_terminal,
};
use crate::cmd::sync::{journaled_engine, script_form_named, write_plan_script};

/// The last line of every run that renamed nothing (20 cells).
pub const NOTHING_RENAMED: &str = "Nothing was renamed.";

/// The last line when nobody was there to say yes (37 cells).
pub const ADD_YES: &str = "Nothing renamed. Add --yes to rename.";

/// The presets file in the config folder.
pub const PRESETS_FILE: &str = "rename-presets.toml";

/// Where the names to rename come from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Names {
    /// The paths as typed.
    #[default]
    Paths,
    /// The entries of one folder (`--in`).
    InFolder(String),
    /// Paths on standard input (`--stdin`).
    Stdin,
    /// Old paths and new names on standard input (`--from-pairs`).
    Pairs,
}

/// `diro rename`'s arguments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RenameArgs {
    /// Where the names come from.
    pub names: Names,
    /// The paths, as typed, for [`Names::Paths`].
    pub paths: Vec<String>,
    /// `--filter EXPRESSION`, with `--in`.
    pub filter: Option<String>,
    /// `--hidden`: with `--in`, hidden entries too.
    pub hidden: bool,
    /// `--null`: standard input is NUL-separated.
    pub null: bool,
    /// `--find TEXT`.
    pub find: Option<String>,
    /// `--regex PATTERN`.
    pub regex: Option<String>,
    /// `--replace TEXT`.
    pub replace: Option<String>,
    /// `--all`: every match.
    pub all: bool,
    /// `--ignore-case`, when finding.
    pub ignore_case: bool,
    /// `--case FORM`.
    pub case: Option<CaseForm>,
    /// `--template TEXT`.
    pub template: Option<String>,
    /// `--start N`, `--step N`, `--width N` for `{counter}`.
    pub counter: Option<Counter>,
    /// `--apply-to stem|ext|name`.
    pub part: Part,
    /// `--preset NAME`.
    pub preset: Option<String>,
    /// `--recipe FILE`.
    pub recipe: Option<String>,
    /// `--portable`: the presets beside the program.
    pub portable: bool,
    /// `--dry-run`: the preview and nothing else.
    pub dry_run: bool,
    /// `--yes`: rename without asking.
    pub yes: bool,
    /// `--accept-care`: rows marked Care may be renamed.
    pub accept_care: bool,
    /// `--skip-problems`: rename the rows without problems, list the rest.
    pub skip_problems: bool,
    /// `--sort ORDER`: the order that feeds the counter.
    pub sort: Option<RenameSort>,
    /// `--format FORM`: the preview's form.
    pub format: RenameFormat,
    /// `--script FORM`: the plan as a script, nothing run.
    pub script: Option<ScriptForm>,
    /// `--undo`: undo the newest rename.
    pub undo: bool,
    /// Print the help for `diro rename` and nothing else.
    pub help: bool,
}

/// The order that feeds the counter (`--sort`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenameSort {
    /// By name, character by character.
    Name,
    /// By name, digits as numbers: `2` before `10`.
    Natural,
    /// Oldest first.
    Modified,
    /// Smallest first.
    Size,
    /// As given: the command line's or standard input's order, or the
    /// folder's as listed.
    Given,
}

/// The preview's form (`--format`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RenameFormat {
    /// Words, one row a line.
    #[default]
    Text,
    /// Tab-separated: status, old, new, detail.
    Tsv,
    /// One JSON object a line: status, folder, old, new, detail.
    Json,
}

/// The help for `diro rename`, one usage a line, meaning first.
pub fn help_text() -> String {
    [
        "diro rename: rename many names by a rule, the preview first.",
        "",
        "Usage:",
        "diro rename PATH... RULE      rename these entries",
        "diro rename --in FOLDER RULE  rename the entries of FOLDER; --filter EXPRESSION picks",
        "diro rename --stdin RULE      rename the paths on standard input, one a line",
        "diro rename --from-pairs      old path, a tab, new name, one pair a line",
        "diro rename --undo            undo the newest rename, after a listing and a question",
        "",
        "Rules, applied in this order:",
        "--find TEXT --replace TEXT    replace the first TEXT; --all for every one",
        "--regex PATTERN --replace TEXT  a pattern, $1 for a group",
        "--ignore-case                 find without regard to case",
        "--template TEXT               make the name anew: {stem}, {counter}, {modified}",
        "--start N --step N --width N  the counter of --template; 1, 1 and 1 by default",
        "--case FORM                   lower, upper, title or sentence",
        "--apply-to PART               stem (the default), ext or name",
        "--preset NAME                 a preset from rename-presets.toml",
        "--recipe FILE                 a recipe file in the presets' shape",
        "",
        "Options:",
        "--dry-run, -n                 print the preview and rename nothing",
        "--yes, -y                     rename without asking",
        "--accept-care                 rows marked Care may be renamed; else refused",
        "--skip-problems               rename the rows without problems, list the rest",
        "--sort ORDER                  the counter's order: name, natural, modified,",
        "                              size or given",
        "--format FORM                 the preview as text (the default), tsv or json",
        "--script FORM                 print the plan as a script and rename nothing:",
        "                              diro, sh or powershell; redirect it to a file",
        "--null, -0                    standard input is NUL-separated",
        "--hidden                      with --in, hidden entries too",
        "--portable                    the presets beside the program",
        "",
        "Exit codes:",
        "0  renamed, or a dry run with no problems",
        "1  problems, a path not read, a No, or nothing could run; nothing renamed",
        "2  wrong use, or a rule that cannot be read",
        "3  partly renamed, or renamed with rows skipped: the output says which",
    ]
    .join("\n")
}

/// Reads the arguments after `rename`.
pub fn parse(args: &[String]) -> Result<RenameArgs, CliError> {
    let mut parsed = RenameArgs::default();
    let mut only_paths = false;
    let mut folder: Option<String> = None;
    let mut stdin = false;
    let mut pairs = false;
    let mut start: Option<i64> = None;
    let mut step: Option<i64> = None;
    let mut width: Option<u8> = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if only_paths {
            parsed.paths.push(arg.clone());
            continue;
        }
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) if name.starts_with("--") => (name, Some(value.to_owned())),
            _ => (arg.as_str(), None),
        };
        // A value may be empty only for --replace, which removes the text.
        let mut value = |flag: &str, empty_ok: bool| -> Result<String, CliError> {
            match inline.clone().or_else(|| rest.next().cloned()) {
                Some(value) if empty_ok || !value.is_empty() => Ok(value),
                _ => Err(CliError::Missing(flag.to_owned())),
            }
        };
        match name {
            "--" => only_paths = true,
            "--help" | "-h" => parsed.help = true,
            "--in" => folder = Some(value("--in", false)?),
            "--filter" => parsed.filter = Some(value("--filter", false)?),
            "--hidden" => parsed.hidden = true,
            "--stdin" => stdin = true,
            "--from-pairs" => pairs = true,
            "--null" | "-0" => parsed.null = true,
            "--find" => parsed.find = Some(value("--find", false)?),
            "--regex" => parsed.regex = Some(value("--regex", false)?),
            "--replace" => parsed.replace = Some(value("--replace", true)?),
            "--all" => parsed.all = true,
            "--ignore-case" | "-i" => parsed.ignore_case = true,
            "--case" => {
                let text = value("--case", false)?;
                parsed.case = Some(case_named(&text).ok_or_else(|| {
                    CliError::Failed(format!(
                        "there is no case {text}; use lower, upper, title or sentence"
                    ))
                })?);
            }
            "--template" => parsed.template = Some(value("--template", false)?),
            "--start" => start = Some(number("--start", &value("--start", false)?)?),
            "--step" => step = Some(number("--step", &value("--step", false)?)?),
            "--width" => {
                let text = value("--width", false)?;
                width = Some(match text.parse::<u8>() {
                    Ok(n) if (1..=MAX_COUNTER_WIDTH).contains(&n) => n,
                    _ => {
                        return Err(CliError::Failed(format!(
                            "the width {text} is not a number from 1 to {MAX_COUNTER_WIDTH}"
                        )));
                    }
                });
            }
            "--apply-to" => {
                let text = value("--apply-to", false)?;
                parsed.part = match text.to_lowercase().as_str() {
                    "stem" => Part::Stem,
                    "ext" | "extension" => Part::Extension,
                    "name" => Part::Name,
                    _ => {
                        return Err(CliError::Failed(format!(
                            "there is no part {text}; use stem, ext or name"
                        )));
                    }
                };
            }
            "--preset" => parsed.preset = Some(value("--preset", false)?),
            "--recipe" => parsed.recipe = Some(value("--recipe", false)?),
            "--portable" => parsed.portable = true,
            "--dry-run" | "-n" => parsed.dry_run = true,
            "--yes" | "-y" => parsed.yes = true,
            "--accept-care" => parsed.accept_care = true,
            "--skip-problems" => parsed.skip_problems = true,
            "--sort" => {
                let text = value("--sort", false)?;
                parsed.sort = Some(match text.to_lowercase().as_str() {
                    "name" => RenameSort::Name,
                    "natural" => RenameSort::Natural,
                    "modified" => RenameSort::Modified,
                    "size" => RenameSort::Size,
                    "given" => RenameSort::Given,
                    _ => {
                        return Err(wrong(&format!(
                            "there is no sort {text}; use name, natural, modified, size or given"
                        )));
                    }
                });
            }
            "--format" => {
                let text = value("--format", false)?;
                parsed.format = match text.to_lowercase().as_str() {
                    "text" => RenameFormat::Text,
                    "tsv" => RenameFormat::Tsv,
                    "json" => RenameFormat::Json,
                    _ => {
                        return Err(wrong(&format!(
                            "there is no format {text}; use text, tsv or json"
                        )));
                    }
                };
            }
            "--script" => parsed.script = Some(script_form_named(&value("--script", false)?)?),
            "--undo" => parsed.undo = true,
            option if option.starts_with('-') && option.len() > 1 => {
                return Err(CliError::UnknownOption(option.to_owned()));
            }
            path => parsed.paths.push(path.to_owned()),
        }
    }
    if parsed.help {
        return Ok(parsed);
    }
    if parsed.undo {
        let named = !parsed.paths.is_empty() || folder.is_some() || stdin || pairs;
        let ruled = parsed.find.is_some()
            || parsed.regex.is_some()
            || parsed.replace.is_some()
            || parsed.template.is_some()
            || parsed.case.is_some()
            || parsed.preset.is_some()
            || parsed.recipe.is_some()
            || start.is_some()
            || step.is_some()
            || width.is_some();
        let chosen = parsed.script.is_some()
            || parsed.accept_care
            || parsed.skip_problems
            || parsed.sort.is_some()
            || parsed.format != RenameFormat::Text
            || parsed.filter.is_some()
            || parsed.hidden
            || parsed.null
            || parsed.all
            || parsed.ignore_case;
        if named || ruled || chosen {
            return Err(wrong(
                "--undo stands alone: leave out names, rules and the other options",
            ));
        }
        return Ok(parsed);
    }
    if parsed.script.is_some() && (parsed.yes || parsed.dry_run) {
        return Err(wrong(
            "--script renames nothing: leave out --yes and --dry-run",
        ));
    }
    if parsed.script.is_some() && parsed.format != RenameFormat::Text {
        return Err(wrong("--script writes a script: leave out --format"));
    }
    let sources = [!parsed.paths.is_empty(), folder.is_some(), stdin, pairs];
    match sources.iter().filter(|given| **given).count() {
        0 => return Err(CliError::Missing("rename".to_owned())),
        1 => {}
        _ => {
            return Err(wrong(
                "name the entries one way: paths, --in, --stdin or --from-pairs",
            ));
        }
    }
    parsed.names = match (folder, stdin, pairs) {
        (Some(folder), _, _) => Names::InFolder(folder),
        (_, true, _) => Names::Stdin,
        (_, _, true) => Names::Pairs,
        _ => Names::Paths,
    };
    let in_folder = matches!(parsed.names, Names::InFolder(_));
    if (parsed.filter.is_some() || parsed.hidden) && !in_folder {
        return Err(wrong("--filter and --hidden go with --in FOLDER"));
    }
    if let Some(text) = &parsed.filter
        && let Err(error) = Filter::parse(text)
    {
        return Err(wrong(&format!(
            "the filter cannot be read: {error}. {}",
            error.next_step()
        )));
    }
    if parsed.null && !matches!(parsed.names, Names::Stdin | Names::Pairs) {
        return Err(wrong("--null goes with --stdin or --from-pairs"));
    }
    if parsed.find.is_some() && parsed.regex.is_some() {
        return Err(wrong("use --find or --regex, not both"));
    }
    let finds = parsed.find.is_some() || parsed.regex.is_some();
    if finds && parsed.replace.is_none() {
        return Err(CliError::Missing("--replace".to_owned()));
    }
    if parsed.replace.is_some() && !finds {
        return Err(wrong("--replace goes with --find or --regex"));
    }
    if (parsed.all || parsed.ignore_case) && !finds {
        return Err(wrong("--all and --ignore-case go with --find or --regex"));
    }
    let counted = start.is_some() || step.is_some() || width.is_some();
    if counted && parsed.template.is_none() {
        return Err(wrong("--start, --step and --width go with --template"));
    }
    if counted {
        let base = Counter::default();
        parsed.counter = Some(Counter {
            start: start.unwrap_or(base.start),
            step: step.unwrap_or(base.step),
            width: width.unwrap_or(base.width),
            per_folder: false,
        });
    }
    let inline = finds || parsed.case.is_some() || parsed.template.is_some();
    let saved = [parsed.preset.is_some(), parsed.recipe.is_some()];
    if saved.iter().all(|given| *given) {
        return Err(wrong("use --preset or --recipe, not both"));
    }
    let any_saved = saved.iter().any(|given| *given);
    if parsed.names == Names::Pairs {
        if inline || any_saved {
            return Err(wrong(
                "--from-pairs takes the new names from its input, not rules",
            ));
        }
        if parsed.sort.is_some() {
            return Err(wrong(
                "--sort orders the counter; --from-pairs has its new names",
            ));
        }
    } else if inline && any_saved {
        return Err(wrong(
            "a preset or a recipe holds its own rules; leave out the rule options",
        ));
    } else if !inline && !any_saved {
        return Err(wrong(
            "say how to rename: --find, --regex, --template, --case, --preset or --recipe",
        ));
    }
    Ok(parsed)
}

/// A usage mistake in words; `main_with` exits 2 for it.
fn wrong(sentence: &str) -> CliError {
    CliError::Failed(sentence.to_owned())
}

fn number(flag: &str, text: &str) -> Result<i64, CliError> {
    text.parse::<i64>()
        .map_err(|_| wrong(&format!("{flag} needs a whole number, not {text}")))
}

/// A case form by its name.
pub fn case_named(text: &str) -> Option<CaseForm> {
    match text.to_lowercase().as_str() {
        "lower" | "lowercase" => Some(CaseForm::Lower),
        "upper" | "uppercase" => Some(CaseForm::Upper),
        "title" => Some(CaseForm::Title),
        "sentence" => Some(CaseForm::Sentence),
        _ => None,
    }
}

/// The recipe of the inline rule options, in the order the help gives:
/// the replacement, the template, the case.
pub fn inline_recipe(args: &RenameArgs) -> Recipe {
    let mut rules = Vec::new();
    let found = match (&args.find, &args.regex) {
        (Some(find), _) => Some((find, FindMode::Text)),
        (_, Some(pattern)) => Some((pattern, FindMode::Pattern)),
        _ => None,
    };
    if let Some((find, mode)) = found {
        rules.push(Rule::Replace {
            find: find.clone(),
            with: args.replace.clone().unwrap_or_default(),
            mode,
            all: args.all,
            ignore_case: args.ignore_case,
            part: args.part,
        });
    }
    if let Some(template) = &args.template {
        rules.push(Rule::template(template.clone()).on(args.part));
    }
    if let Some(form) = args.case {
        rules.push(Rule::case(form).on(args.part));
    }
    let recipe = Recipe::of(rules);
    match args.counter {
        Some(counter) => recipe.counting(counter),
        None => recipe,
    }
}

/// Runs `diro rename` on this computer's files and the terminal.
pub fn run(args: &RenameArgs, input: &mut dyn Read, out: &mut dyn Write) -> Result<i32, CliError> {
    if args.help {
        line(out, &help_text())?;
        return Ok(0);
    }
    let paths = crate::open::paths(args.portable);
    let mut err = std::io::stderr();
    with_terminal(|session| run_with(args, input, out, &mut err, session, paths.as_ref()))
}

/// Where a run's lines go: the preview's rows to standard output, and
/// with a machine form (`--format tsv|json`, `--script`) every other word
/// to standard error, so standard output holds only the rows or the
/// script.
struct RenameOuts<'a> {
    out: &'a mut dyn Write,
    err: &'a mut dyn Write,
    machine: bool,
}

impl RenameOuts<'_> {
    /// Where the words go.
    fn words(&mut self) -> &mut dyn Write {
        if self.machine {
            &mut *self.err
        } else {
            &mut *self.out
        }
    }
}

/// What the plan was made from, to plan again with rows skipped.
enum Made<'a> {
    Rules(&'a [RenameSource], Recipe),
    Pairs(Vec<(RenameSource, String)>),
}

/// `--skip-problems`: the plan with every problem row skipped, planned
/// again until none is left (a skipped row keeps its name, which another
/// row may then clash with), and the lines of the rows skipped, each with
/// its problem. Rules keep the counter's positions (`Choices::toggle_skip`);
/// pairs are planned again without the skipped pairs.
fn skip_problem_rows(
    plan: RenamePlan,
    made: &Made<'_>,
    context: &RenameContext<'_>,
) -> Result<(RenamePlan, Vec<String>), String> {
    let mut plan = plan;
    let mut choices = Choices::new();
    let mut said = Vec::new();
    let mut pairs = match made {
        Made::Pairs(pairs) => pairs.clone(),
        Made::Rules(..) => Vec::new(),
    };
    loop {
        let problems: Vec<&RenameRow> = plan
            .rows()
            .iter()
            .filter(|row| row.state.is_problem())
            .collect();
        if problems.is_empty() {
            return Ok((plan, said));
        }
        said.extend(problems.iter().map(|row| row.line()));
        let skipped: BTreeSet<usize> = problems.iter().map(|row| row.index).collect();
        plan = match made {
            Made::Rules(sources, recipe) => {
                for index in &skipped {
                    choices.toggle_skip(*index);
                }
                plan_rename_with(sources, recipe, context, &choices).map_err(|e| e.line())?
            }
            Made::Pairs(_) => {
                pairs = pairs
                    .into_iter()
                    .enumerate()
                    .filter(|(index, _)| !skipped.contains(index))
                    .map(|(_, pair)| pair)
                    .collect();
                plan_pairs(&pairs, context)
            }
        };
    }
}

/// "Skipped, with problems: 1" (25 cells): the heading over the rows
/// `--skip-problems` left out.
pub fn skipped_heading(skipped: usize) -> String {
    format!("Skipped, with problems: {skipped}")
}

/// Rows marked Care without `--accept-care`: "Not renamed: 1 needs care.
/// Add --accept-care." (its meaning in the first 26 cells).
pub fn care_refusal(care: usize) -> String {
    let verb = if care == 1 { "needs" } else { "need" };
    format!("Not renamed: {care} {verb} care. Add --accept-care.")
}

/// Runs `diro rename` in a session: the providers, the clock, the current
/// folder and who answers; `err` is standard error, for the words of a
/// machine form; `paths` holds the presets and the state folder the job
/// is journaled in.
pub fn run_with(
    args: &RenameArgs,
    input: &mut dyn Read,
    out: &mut dyn Write,
    err: &mut dyn Write,
    session: &Session<'_>,
    paths: Option<&Paths>,
) -> Result<i32, CliError> {
    if args.help {
        line(out, &help_text())?;
        return Ok(0);
    }
    if args.undo {
        return undo_newest_rename(args, out, session, paths);
    }
    let mut outs = RenameOuts {
        out,
        err,
        machine: args.script.is_some() || args.format != RenameFormat::Text,
    };
    let mut read = match gather(args, input, session) {
        Ok(read) => read,
        Err(Stop(lines_said, code)) => {
            lines(outs.words(), &lines_said)?;
            return Ok(code);
        }
    };
    lines(outs.words(), &read.refused)?;
    if let (Some(order), Batch::Rules(sources)) = (args.sort, &mut read.batch) {
        sort_rename_sources(sources, order);
    }
    let engine = session.engine();
    let control = JobControl::new();
    let sources: Vec<RenameSource> = match &read.batch {
        Batch::Rules(sources) => sources.clone(),
        Batch::Pairs(pairs) => pairs.iter().map(|(source, _)| source.clone()).collect(),
    };
    let context = read_context(&engine, &sources, &control).with_offset(session.clock.offset());
    let made = match &read.batch {
        Batch::Rules(sources) => match recipe_for(args, session, paths) {
            Ok(recipe) => Made::Rules(sources, recipe),
            Err(Stop(lines_said, code)) => {
                lines(outs.words(), &lines_said)?;
                return Ok(code);
            }
        },
        Batch::Pairs(pairs) => Made::Pairs(pairs.clone()),
    };
    let first = match &made {
        Made::Rules(sources, recipe) => {
            match plan_rename_with(sources, recipe, &context, &Choices::new()) {
                Ok(plan) => plan,
                Err(error) => {
                    lines(outs.words(), &[error.line(), NOTHING_RENAMED.to_owned()])?;
                    return Ok(2);
                }
            }
        }
        Made::Pairs(pairs) => plan_pairs(pairs, &context),
    };
    let (plan, skipped) = if args.skip_problems {
        match skip_problem_rows(first, &made, &context) {
            Ok(found) => found,
            Err(line_said) => {
                lines(outs.words(), &[line_said, NOTHING_RENAMED.to_owned()])?;
                return Ok(2);
            }
        }
    } else {
        (first, Vec::new())
    };
    let unread = !read.refused.is_empty();
    if args.script.is_none() {
        match args.format {
            RenameFormat::Text => lines(outs.out, &preview_lines(&plan))?,
            form => lines(outs.out, &machine_rows(&plan, form))?,
        }
        if !skipped.is_empty() {
            let words = outs.words();
            line(words, &skipped_heading(skipped.len()))?;
            lines(words, &skipped)?;
        }
    }
    if args.dry_run {
        line(outs.words(), NOTHING_RENAMED)?;
        return Ok(if plan.problems() > 0 || unread { 1 } else { 0 });
    }
    if unread {
        line(outs.words(), NOTHING_RENAMED)?;
        return Ok(1);
    }
    if plan.needs_care() > 0 && !args.accept_care {
        lines(
            outs.words(),
            &[care_refusal(plan.needs_care()), NOTHING_RENAMED.to_owned()],
        )?;
        return Ok(1);
    }
    if let Some(refusal) = plan.refusal_line() {
        line(outs.words(), &refusal)?;
        if plan.problems() > 0 {
            line(outs.words(), NOTHING_RENAMED)?;
            return Ok(1);
        }
        return Ok(0);
    }
    if let Some(form) = args.script {
        // Checked before any question; asks nothing, claims no id.
        return write_plan_script(
            &ScriptSource::Rename(&plan),
            form,
            session.clock,
            outs.out,
            outs.err,
        );
    }
    if !args.yes {
        let question = format!("{} y or n", plan.question());
        if !session.confirm(&question, outs.words())? {
            let last = if session.asker.present() {
                NOTHING_RENAMED
            } else {
                ADD_YES
            };
            line(outs.words(), last)?;
            return Ok(1);
        }
    }
    let (engine, job) = match journaled_engine(session, paths) {
        Ok(found) => found,
        Err(why) => {
            lines(outs.words(), &[why, NOTHING_RENAMED.to_owned()])?;
            return Ok(1);
        }
    };
    let relay = Relay::new();
    let mut unanswered = Unanswered::default();
    let env = diroxide_ops::rename_rules::RenameEnv {
        engine: &engine,
        job,
        control: &control,
        sink: relay.as_ref(),
        lookup: None,
        offset: session.clock.offset(),
        origin: JobOrigin::CommandLine,
    };
    let result = session.drive(&relay, &mut unanswered, || run_rename(&plan, &env));
    let words = outs.words();
    unanswered.write(words)?;
    match result {
        Err(refused) => {
            lines(words, &[refused.line(), NOTHING_RENAMED.to_owned()])?;
            Ok(1)
        }
        Ok(report) => {
            let wanted = plan.renaming();
            let done = report.done.len().min(wanted);
            let summary = if done == wanted && report.failed.is_empty() {
                renamed_line(done)
            } else {
                format!(
                    "Renamed {done} of {wanted}. {} not renamed.",
                    wanted.saturating_sub(done)
                )
            };
            line(words, &summary)?;
            let not_renamed: Vec<String> = report
                .skipped
                .iter()
                .map(|(place, why)| format!("Not renamed: {}, {why}", place_name(place)))
                .collect();
            lines(words, &not_renamed)?;
            lines(words, &failure_lines(&report))?;
            let code = report_code(&report);
            // A batch that skipped rows is partly done.
            Ok(if code == 0 && !skipped.is_empty() {
                3
            } else {
                code
            })
        }
    }
}

/// Orders the names that feed the counter.
pub fn sort_rename_sources(sources: &mut [RenameSource], order: RenameSort) {
    let spec = |key: SortKey, natural: bool| SortSpec {
        key,
        direction: SortDirection::Ascending,
        folders: FolderOrder::Mixed,
        natural,
        ..SortSpec::default()
    };
    let spec = match order {
        RenameSort::Given => return,
        RenameSort::Name => spec(SortKey::Name, false),
        RenameSort::Natural => spec(SortKey::Name, true),
        RenameSort::Modified => spec(SortKey::Modified, true),
        RenameSort::Size => spec(SortKey::Size, true),
    };
    sources.sort_by(|a, b| compare(&a.entry, &b.entry, &spec));
}

/// A row's status for `--format tsv|json`: the preview's words, lower
/// case with no spaces (`renames`, `same-name`, `problem-name-taken`).
pub fn row_status(row: &RenameRow) -> &'static str {
    match &row.state {
        RowState::Changes if row.edited => "edited",
        RowState::Changes => match row.note {
            Some(Note::Swap { .. }) => "swap",
            Some(Note::Cycle { .. }) => "ring",
            Some(Note::CaseOnly) => "case-only",
            _ => "renames",
        },
        RowState::Unchanged => "same-name",
        RowState::Skipped => "skipped",
        RowState::ConflictWithRow { .. } => "problem-same-new-name",
        RowState::ConflictOnDisk { .. } => "problem-name-taken",
        RowState::NotAllowed(_) => "problem-not-allowed",
        RowState::NeedsCare(_) => "care",
        RowState::FormOnly { .. } => "care-form-only",
        _ => "other",
    }
}

/// A row's detail for `--format tsv|json`: why it is a problem or needs
/// care, or what its note says; empty for an ordinary row.
pub fn row_detail(row: &RenameRow) -> String {
    match &row.state {
        RowState::ConflictWithRow { other } => format!("same new name as {}", spell_out(other)),
        RowState::ConflictOnDisk { .. } => "name taken".to_owned(),
        RowState::NotAllowed(blocker) => blocker.words(),
        RowState::NeedsCare(issue) => issue.describe(),
        RowState::FormOnly { .. } => "form only".to_owned(),
        RowState::Changes => match &row.note {
            Some(Note::Swap { with }) => format!("swap with {}", spell_out(with)),
            Some(Note::Cycle { length }) => format!("ring of {length}"),
            Some(Note::CaseOnly) => "case only".to_owned(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

/// The preview's rows in a machine form, problems first: `tsv` (status,
/// old, new, detail, a tab between; names spelled out, so no tab or line
/// break can break a row) or `json` (one object a line).
pub fn machine_rows(plan: &RenamePlan, form: RenameFormat) -> Vec<String> {
    plan.problems_first()
        .into_iter()
        .map(|row| {
            let status = row_status(row);
            let detail = row_detail(row);
            match form {
                RenameFormat::Json => serde_json::json!({
                    "status": status,
                    "folder": row.place.parent().map(|f| f.to_string()).unwrap_or_default(),
                    "old": row.old,
                    "new": row.new,
                    "detail": detail,
                })
                .to_string(),
                _ => format!(
                    "{status}\t{}\t{}\t{detail}",
                    spell_out(&row.old),
                    spell_out(&row.new)
                ),
            }
        })
        .collect()
}

// ---------------------------------------------------------------------
// --undo (ruling R42).

/// The last line of an undo that changed nothing (19 cells).
pub const NOTHING_UNDONE: &str = "Nothing was undone.";

/// No rename in the journal to undo (33 cells).
pub const NO_RENAME_TO_UNDO: &str = "Nothing to undo: no rename found.";

/// The newest job not undone is another kind (38 cells).
pub const NOT_A_RENAME: &str = "Not undone: newest job is not a rename";

/// After [`NOT_A_RENAME`] (19 cells).
pub const UNDO_IN_THE_APP: &str = "Undo it in the app.";

/// The undo's heading and question's start: "Undo rename of 2 files"
/// (22 cells).
pub fn undo_heading(names: usize) -> String {
    let files = if names == 1 { "file" } else { "files" };
    format!("Undo rename of {names} {files}")
}

/// Who made the rename, in words: "Made by task Tidy names".
pub fn undo_origin_line(origin: &JobOrigin) -> String {
    match origin {
        JobOrigin::Task(name) => format!("Made by task {}", app_title(name)),
        JobOrigin::CommandLine => "Made by diro rename".to_owned(),
        JobOrigin::Plugin(name) => format!("Made by plugin {name}"),
        JobOrigin::Script(name) => format!("Made by script {name}"),
        JobOrigin::HotFolder(name) => format!("Made by watched folder {name}"),
        _ => "Made in the app".to_owned(),
    }
}

/// A task's name as said.
fn app_title(name: &str) -> String {
    diroxide_app::tasks_ui::words::title_of(name)
}

/// The renames a record holds, as the names were before and are now, one
/// pair a source: a temporary name between (a swap's, a ring's) is passed
/// through, so each row is the old name and the present one.
pub fn undo_pairs(record: &UndoRecord) -> Vec<(Place, Place)> {
    let mut pairs: Vec<(Place, Place)> = Vec::new();
    for (from, to) in &record.moves {
        match pairs.iter_mut().find(|(_, now)| now == from) {
            Some(pair) => pair.1 = to.clone(),
            None => pairs.push((from.clone(), to.clone())),
        }
    }
    pairs.retain(|(before, now)| before != now);
    pairs
}

/// "trip-0001.jpg back to IMG_0001.jpg": the present name first.
pub fn undo_row(before: &Place, now: &Place) -> String {
    format!("{} back to {}", place_name(now), place_name(before))
}

/// "Undone: 2 names back." or "Undone: 1 of 2 names back."
pub fn undone_line(done: usize, wanted: usize) -> String {
    let names = if wanted == 1 { "name" } else { "names" };
    if done >= wanted {
        format!("Undone: {wanted} {names} back.")
    } else {
        format!("Undone: {done} of {wanted} {names} back.")
    }
}

/// `diro rename --undo`: the newest rename that has not been undone, and
/// nothing else, listed, asked, then undone on the journaled engine, so a
/// second `--undo` pairs with this one and never repeats it.
fn undo_newest_rename(
    args: &RenameArgs,
    out: &mut dyn Write,
    session: &Session<'_>,
    paths: Option<&Paths>,
) -> Result<i32, CliError> {
    let Some(paths) = paths else {
        lines(
            out,
            &[
                "Not undone: the state folder is not known.".to_owned(),
                NOTHING_UNDONE.to_owned(),
            ],
        )?;
        return Ok(1);
    };
    let journal = Journal::new(paths.state_dir.clone());
    let records = diroxide_app::startup::pair_undo_records(journal.records());
    let Some(record) = records.last() else {
        line(out, NO_RENAME_TO_UNDO)?;
        return Ok(1);
    };
    if record.kind != Some(JobKind::Rename) {
        lines(
            out,
            &[
                NOT_A_RENAME.to_owned(),
                UNDO_IN_THE_APP.to_owned(),
                NOTHING_UNDONE.to_owned(),
            ],
        )?;
        return Ok(1);
    }
    let pairs = undo_pairs(record);
    let heading = undo_heading(pairs.len());
    let mut said = vec![heading.clone(), undo_origin_line(&record.origin)];
    said.extend(pairs.iter().map(|(before, now)| undo_row(before, now)));
    lines(out, &said)?;
    if args.dry_run {
        line(out, NOTHING_UNDONE)?;
        return Ok(0);
    }
    if !args.yes && !session.confirm(&format!("{heading}? y or n"), out)? {
        line(out, NOTHING_UNDONE)?;
        return Ok(1);
    }
    let job = match journal.claim_next_id(diroxide_core::JobId::new(0)) {
        Ok(job) => job,
        Err(error) => {
            lines(
                out,
                &[
                    format!("Not undone: no journal id: {error}"),
                    NOTHING_UNDONE.to_owned(),
                ],
            )?;
            return Ok(1);
        }
    };
    let engine = session.engine().with_journal(journal);
    let plan = match engine.plan_undo(record, job) {
        Ok(plan) => plan,
        Err(error) => {
            lines(
                out,
                &[format!("Not undone: {error}"), NOTHING_UNDONE.to_owned()],
            )?;
            return Ok(1);
        }
    };
    let control = JobControl::new();
    let relay = Relay::new();
    let mut unanswered = Unanswered::default();
    let report = session.drive(&relay, &mut unanswered, || {
        engine.run(&plan, &control, relay.as_ref())
    });
    unanswered.write(out)?;
    let done = report.done.len().min(pairs.len());
    line(out, &undone_line(done, pairs.len()))?;
    let not_undone: Vec<String> = report
        .skipped
        .iter()
        .map(|(place, why)| format!("Not undone: {}, {why}", place_name(place)))
        .collect();
    lines(out, &not_undone)?;
    lines(out, &failure_lines(&report))?;
    Ok(report_code(&report))
}

/// "Renamed 50 files." (17 cells), "Renamed 1 file."
pub fn renamed_line(done: usize) -> String {
    let files = if done == 1 { "file" } else { "files" };
    format!("Renamed {done} {files}.")
}

/// The preview: the heading, the count line, then every row, problems
/// first.
pub fn preview_lines(plan: &RenamePlan) -> Vec<String> {
    let mut said = vec![heading(plan), plan.count_line()];
    said.extend(plan.problems_first().into_iter().map(|row| row.line()));
    said
}

/// "Rename preview in D:\photos." or "Rename preview in 3 folders."
pub fn heading(plan: &RenamePlan) -> String {
    let folders: BTreeSet<String> = plan
        .sources()
        .iter()
        .filter_map(|source| source.place.parent())
        .map(|folder| folder.to_string())
        .collect();
    match folders.len() {
        1 => format!(
            "Rename preview in {}.",
            folders
                .iter()
                .next()
                .map(String::as_str)
                .unwrap_or_default()
        ),
        0 => "Rename preview.".to_owned(),
        n => format!("Rename preview in {n} folders."),
    }
}

fn place_name(place: &Place) -> String {
    display_name(place.name().unwrap_or_default()).into_owned()
}

/// What the run was given, read and checked.
struct Gathered {
    batch: Batch,
    /// The paths that could not be read, said first.
    refused: Vec<String>,
}

enum Batch {
    Rules(Vec<RenameSource>),
    Pairs(Vec<(RenameSource, String)>),
}

/// A stop before the preview: the lines to say and the exit code.
struct Stop(Vec<String>, i32);

/// "Could not rename X: CAUSE. NEXT STEP."
fn could_not(text: &str, error: &dyn Explain) -> String {
    Message::from_error("rename", &display_name(text), error).text
}

/// Reads the names to rename.
fn gather(
    args: &RenameArgs,
    input: &mut dyn Read,
    session: &Session<'_>,
) -> Result<Gathered, Stop> {
    let mut refused = Vec::new();
    let batch = match &args.names {
        Names::Paths => Batch::Rules(stat_all(&args.paths, session, &mut refused)),
        Names::InFolder(folder) => Batch::Rules(in_folder(args, folder, session)?),
        Names::Stdin => {
            let separator = if args.null {
                PathSeparator::Nul
            } else {
                PathSeparator::Lines
            };
            let list = read_path_list(input, separator, PathLimits::default())
                .map_err(|error| Stop(vec![error.to_string(), NOTHING_RENAMED.to_owned()], 2))?;
            let mut texts = Vec::new();
            for item in &list.items {
                match &item.text {
                    Some(text) => texts.push(text.clone()),
                    None => refused.push(format!(
                        "Could not rename {}: the name is not valid Unicode. Rename it, or open its folder and move to it.",
                        item.what()
                    )),
                }
            }
            if list.stopped_at_limit {
                return Err(Stop(
                    vec![
                        format!("List is too long: over {} paths.", list.max_paths),
                        NOTHING_RENAMED.to_owned(),
                    ],
                    1,
                ));
            }
            Batch::Rules(stat_all(&texts, session, &mut refused))
        }
        Names::Pairs => Batch::Pairs(read_pairs(args, input, session, &mut refused)?),
    };
    let empty = match &batch {
        Batch::Rules(sources) => sources.is_empty(),
        Batch::Pairs(pairs) => pairs.is_empty(),
    };
    if empty {
        refused.push("Nothing to rename: no names were given.".to_owned());
        refused.push(NOTHING_RENAMED.to_owned());
        return Err(Stop(refused, 1));
    }
    Ok(Gathered { batch, refused })
}

/// Each path read through its provider; one that cannot be read is said
/// and left out.
fn stat_all(
    texts: &[String],
    session: &Session<'_>,
    refused: &mut Vec<String>,
) -> Vec<RenameSource> {
    let mut seen = std::collections::HashSet::new();
    let mut sources = Vec::new();
    for text in texts {
        match stat_one(text, session) {
            Ok(source) if seen.insert(source.place.clone()) => sources.push(source),
            Ok(_) => {}
            Err(sentence) => refused.push(sentence),
        }
    }
    sources
}

fn stat_one(text: &str, session: &Session<'_>) -> Result<RenameSource, String> {
    let place = Place::resolve(text, session.here).map_err(|e| could_not(text, &e))?;
    let entry = session
        .registry
        .resolve(&place)
        .and_then(|provider| provider.stat(&place, &OpContext::new()))
        .map_err(|e| could_not(text, &AtTheShell(&e)))?;
    Ok(RenameSource::new(place, entry))
}

/// A provider's error at the shell: a place that is not there asks for
/// the path to be checked.
struct AtTheShell<'a>(&'a diroxide_vfs::VfsError);

impl std::fmt::Display for AtTheShell<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl Explain for AtTheShell<'_> {
    fn next_step(&self) -> String {
        match self.0 {
            diroxide_vfs::VfsError::NotFound => "Check the path.".to_owned(),
            other => other.next_step(),
        }
    }
}

/// A filter's lookup for a folder's direct entries.
struct Direct;

impl Lookup for Direct {
    fn depth(&self, _entry: &Entry) -> Option<u32> {
        Some(1)
    }
}

/// The entries of one folder in the panel's order, hidden ones left out
/// unless asked, the filter kept.
fn in_folder(
    args: &RenameArgs,
    text: &str,
    session: &Session<'_>,
) -> Result<Vec<RenameSource>, Stop> {
    let stop = |sentence: String| Stop(vec![sentence, NOTHING_RENAMED.to_owned()], 1);
    let folder = Place::resolve(text, session.here).map_err(|e| stop(could_not(text, &e)))?;
    let mut entries = session
        .registry
        .resolve(&folder)
        .and_then(|provider| provider.list(&folder, &OpContext::new()))
        .map_err(|e| stop(could_not(text, &AtTheShell(&e))))?;
    if !args.hidden {
        entries.retain(|entry| !entry.hidden);
    }
    if let Some(filter) = &args.filter {
        let filter = Filter::parse(filter).map_err(|e| {
            Stop(
                vec![format!("The filter cannot be read: {e}. {}", e.next_step())],
                2,
            )
        })?;
        let test = filter.evaluator(session.clock);
        entries.retain(|entry| test.matches(entry, &Direct));
    }
    if args.sort != Some(RenameSort::Given) {
        sort_entries(&mut entries, &SortSpec::default());
    }
    Ok(entries
        .into_iter()
        .filter_map(|entry| {
            let place = folder.join(&entry.name).ok()?;
            Some(RenameSource::new(place, entry))
        })
        .collect())
}

/// Reads `old<TAB>new` lines, or with `--null` old and new names in turn.
fn read_pairs(
    args: &RenameArgs,
    input: &mut dyn Read,
    session: &Session<'_>,
    refused: &mut Vec<String>,
) -> Result<Vec<(RenameSource, String)>, Stop> {
    let mut bytes = Vec::new();
    input
        .take(PathLimits::default().max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| Stop(vec![format!("standard input could not be read: {e}")], 1))?;
    if bytes.len() as u64 > PathLimits::default().max_bytes {
        return Err(Stop(
            vec![
                "List is too long: over 64 MiB.".to_owned(),
                NOTHING_RENAMED.to_owned(),
            ],
            1,
        ));
    }
    let text = String::from_utf8(bytes).map_err(|_| {
        Stop(
            vec![
                "The pairs are not valid Unicode. Rename it, or open its folder and move to it."
                    .to_owned(),
                NOTHING_RENAMED.to_owned(),
            ],
            2,
        )
    })?;
    let mut raw: Vec<(String, String)> = Vec::new();
    if args.null {
        let items: Vec<&str> = text.split('\0').filter(|item| !item.is_empty()).collect();
        if items.len() % 2 == 1 {
            return Err(Stop(
                vec![
                    "The last old name has no new name after it.".to_owned(),
                    NOTHING_RENAMED.to_owned(),
                ],
                2,
            ));
        }
        for pair in items.chunks(2) {
            raw.push((pair[0].to_owned(), pair[1].to_owned()));
        }
    } else {
        if text.contains('\0') {
            return Err(Stop(
                vec![
                    "The pairs have NUL separators. Add --null.".to_owned(),
                    NOTHING_RENAMED.to_owned(),
                ],
                2,
            ));
        }
        for (number, line_text) in text.lines().enumerate() {
            let line_text = line_text.strip_suffix('\r').unwrap_or(line_text);
            if line_text.is_empty() {
                continue;
            }
            match line_text.split_once('\t') {
                Some((old, new)) if !new.contains('\t') => {
                    raw.push((old.to_owned(), new.to_owned()));
                }
                Some(_) => {
                    return Err(Stop(
                        vec![
                            format!("Line {} has more than one tab.", number + 1),
                            NOTHING_RENAMED.to_owned(),
                        ],
                        2,
                    ));
                }
                None => {
                    return Err(Stop(
                        vec![
                            format!("Line {} has no tab between the names.", number + 1),
                            NOTHING_RENAMED.to_owned(),
                        ],
                        2,
                    ));
                }
            }
        }
    }
    let mut pairs = Vec::new();
    for (old, new) in raw {
        match stat_one(&old, session) {
            Ok(source) => pairs.push((source, new)),
            Err(sentence) => refused.push(sentence),
        }
    }
    Ok(pairs)
}

/// The recipe: the inline rules, a preset by name from the config folder
/// of `paths`, or a recipe file.
fn recipe_for(
    args: &RenameArgs,
    session: &Session<'_>,
    paths: Option<&Paths>,
) -> Result<Recipe, Stop> {
    let stop = |sentence: String, code: i32| Stop(vec![sentence, NOTHING_RENAMED.to_owned()], code);
    if let Some(file) = &args.recipe {
        let place = Place::resolve(file, session.here).map_err(|e| stop(could_not(file, &e), 1))?;
        let text = std::fs::read_to_string(place.to_string()).map_err(|e| {
            stop(
                format!("Could not read the recipe {}: {e}.", display_name(file)),
                1,
            )
        })?;
        return Recipe::from_toml(&text).map_err(|e| stop(e.to_string(), 2));
    }
    if let Some(name) = &args.preset {
        let file = paths
            .map(|paths| paths.config_file(PRESETS_FILE))
            .ok_or_else(|| stop("The config folder could not be found.".to_owned(), 1))?;
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(stop(format!("Could not read {PRESETS_FILE}: {e}."), 1)),
        };
        let presets = Presets::from_toml(&text).map_err(|e| stop(e.to_string(), 2))?;
        return presets
            .get(name)
            .map(|preset| preset.recipe.clone())
            .ok_or_else(|| {
                stop(
                    format!("No rename preset is named {}.", display_name(name)),
                    1,
                )
            });
    }
    Ok(inline_recipe(args))
}

#[cfg(test)]
mod tests;
