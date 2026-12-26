//! `diro archive add ARCHIVE ITEM...`: adds files and folders to a zip
//! (alpha 7, lane AR3; the owner's answers 194 and 197 to 200).
//!
//! The plan and the run are the archive crate's ([`plan_add`],
//! [`run_add`]); what `--move` does to the sources is
//! [`diroxide_app::add_sources`], the same code the program's Move calls.
//! Here are the arguments, the question and the words.
//!
//! The command says its plan and asks before it writes; `--yes` skips the
//! question, for scripts, and with no terminal and no `--yes` the answer
//! is No. A name already in the zip needs one of `--replace`, `--skip` or
//! `--keep-both`: without one the taken names are said and nothing is
//! written. Nothing is recorded for Undo, so the lines say where the old
//! zip and the moved sources went.

use std::io::{Read, Write};
use std::sync::Arc;

use diroxide_app::add_sources::{Removed, SourceTrash, from_archive, refuse_move, remove_sources};
use diroxide_archive::rewrite::{OLD_NOT_KEPT, OLD_TO_TRASH};
use diroxide_archive::{
    AddAnswers, AddClash, AddPlan, AddPlanned, AddRequest, ArchiveError, JobEnv, JobSecrets,
    plan_add, run_add,
};
use diroxide_core::format::{count, grouped};
use diroxide_core::names::display_name;
use diroxide_core::{
    ConflictAction, ConflictAnswer, ErrorAction, JobId, JobKind, Message, Secret, SecretRequest,
};
use diroxide_ops::{Conflict, ItemError, JobControl, JobProgress, JobSink};
use diroxide_vfs::{CancelToken, SecretSource, VfsError};

use super::{
    ArchiveArgs, Arg, ListWords, Options, Relay, Session, Unanswered, failure_lines, is_help, line,
    lines, name_of, sources_from, stdin_items,
};
use crate::CliError;
use crate::cmd::ls::Separator;

/// The refusal of `--move` with a source inside an archive.
const MOVE_FROM_ARCHIVE: &str = "Move from an archive is refused. Leave out --move.";
/// The row before the question when a source's place has no trash.
const NO_TRASH_SOURCES: &str = "No trash: sources removed for good";
/// The row before the question when the zip's place has no trash.
const NO_TRASH_OLD_COPY: &str = "No trash: old copy is not kept";
/// Where the old zip goes: the crate's row without its promise of Undo.
const OLD_COPY_TO_TRASH: &str = "Old copy: to the trash";
/// What to do about a taken name.
const GIVE_AN_ANSWER: &str = "Give --replace, --skip or --keep-both";
/// The most taken names said one by one.
const MAX_TAKEN: usize = 20;

/// What the list on standard input says for an add.
const LIST_WORDS: ListWords = ListWords {
    verb: "add",
    nothing: "Nothing was added.",
    empty: "List is empty. Nothing to add.",
};

/// What `diro archive add` was asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddArgs {
    /// The zip.
    pub archive: String,
    /// What goes in; empty with `-`.
    pub items: Vec<String>,
    /// The items come from standard input, separated this way.
    pub stdin: Option<Separator>,
    /// The folder inside the zip, `/` between names; empty for the top.
    pub into: String,
    /// What to do with every name already in the zip: replace, skip or
    /// keep both. `None` stops at the first plan that meets one.
    pub taken: Option<ConflictAction>,
    /// Remove the sources once the new zip is tested and in place.
    pub moving: bool,
    /// Ask nothing before the write.
    pub yes: bool,
}

pub(super) fn parse_add(args: &[String]) -> Result<ArchiveArgs, CliError> {
    let mut parsed = AddArgs::default();
    let mut positionals: Vec<String> = Vec::new();
    let mut list_lines = false;
    let mut options = Options::new(args);
    while let Some(arg) = options.next_arg() {
        if is_help(&arg) {
            return Ok(ArchiveArgs::Help);
        }
        let taken = match arg {
            Arg::Flag("--replace", None) => ConflictAction::Replace,
            Arg::Flag("--skip", None) => ConflictAction::Skip,
            Arg::Flag("--keep-both", None) => ConflictAction::KeepBoth,
            Arg::Flag("--into", given) => {
                parsed.into = options.value("--into", given)?.to_owned();
                continue;
            }
            Arg::Flag("--move", None) => {
                parsed.moving = true;
                continue;
            }
            Arg::Flag("--yes", None) => {
                parsed.yes = true;
                continue;
            }
            Arg::Flag("--lines", None) => {
                list_lines = true;
                continue;
            }
            Arg::Flag(flag, _) => return Err(CliError::UnknownOption(flag.to_owned())),
            Arg::Positional(text) => {
                positionals.push(text.to_owned());
                continue;
            }
        };
        if parsed.taken.is_some_and(|before| before != taken) {
            return Err(CliError::Failed(
                "give only one of --replace, --skip and --keep-both".to_owned(),
            ));
        }
        parsed.taken = Some(taken);
    }
    (parsed.archive, parsed.items, parsed.stdin) =
        sources_from(&positionals, list_lines, "archive add")?;
    Ok(ArchiveArgs::Add(parsed))
}

/// The lines when names are taken and no flag answers them.
fn taken_lines(clashes: &[AddClash], zip: &str) -> Vec<String> {
    let mut said: Vec<String> = clashes
        .iter()
        .take(MAX_TAKEN)
        .map(|clash| format!("Name taken: {}", display_name(&clash.path)))
        .collect();
    if clashes.len() > MAX_TAKEN {
        let more = (clashes.len() - MAX_TAKEN) as u64;
        said.push(format!(
            "And {} taken.",
            count(more, "more name", "more names")
        ));
    }
    said.push(nothing_added(zip));
    said.push(GIVE_AN_ANSWER.to_owned());
    said
}

fn nothing_added(zip: &str) -> String {
    format!("Nothing added to {zip}.")
}

/// The rows before the question: a place with no trash first, then the
/// plan's own. The plan's row about the old copy promises Undo, which the
/// command line does not keep, so it is said without it.
fn rows(plan: &AddPlan, trash: Option<&SourceTrash>) -> Vec<String> {
    let mut rows = Vec::new();
    if trash.is_some_and(SourceTrash::any_for_good) {
        rows.push(NO_TRASH_SOURCES.to_owned());
    }
    if !plan.keeps_old {
        rows.push(NO_TRASH_OLD_COPY.to_owned());
    }
    for row in plan.rows() {
        match row.as_str() {
            OLD_TO_TRASH => rows.push(OLD_COPY_TO_TRASH.to_owned()),
            // Said first already.
            OLD_NOT_KEPT => {}
            _ => rows.push(row),
        }
    }
    rows
}

/// Where the moved sources went, files and folders counted alike, then
/// each one that could not be removed.
fn removed_lines(removed: &Removed) -> Vec<String> {
    let mut said = Vec::new();
    if !removed.trashed.is_empty() {
        let gone = grouped(removed.trashed.len() as u64);
        said.push(format!("Sources: {gone} in the trash"));
    }
    if !removed.for_good.is_empty() {
        let gone = grouped(removed.for_good.len() as u64);
        said.push(format!("Sources: {gone} removed for good"));
    }
    said.extend(removed.lines());
    said
}

/// The passwords asked while the add runs. A source archive with hidden
/// names was asked for its password while planning: that one answers its
/// first ask. The zip's own password is never taken from there.
struct AddSecrets {
    planned: Arc<JobSecrets>,
    zip: String,
    relay: Arc<Relay>,
}

impl SecretSource for AddSecrets {
    fn ask(&self, request: &SecretRequest, cancel: &CancelToken) -> Option<Secret> {
        let planned = request.attempt <= 1
            && request.subject != self.zip
            && self.planned.holds_a_password()
            && self.planned.subject().as_ref() == Some(&request.subject);
        if planned {
            self.planned.ask(request, cancel)
        } else {
            SecretSource::ask(self.relay.as_ref(), request, cancel)
        }
    }
}

/// The job's sink, whose progress says the rewrite, not the pack that
/// runs it.
struct Rewriting<'a>(&'a Relay);

impl JobSink for Rewriting<'_> {
    fn progress(&self, progress: &JobProgress) {
        self.0.progress(&JobProgress {
            kind: JobKind::Rewrite,
            ..progress.clone()
        });
    }

    fn conflict(&self, conflict: &Conflict) -> ConflictAnswer {
        self.0.conflict(conflict)
    }

    fn error(&self, error: &ItemError) -> ErrorAction {
        self.0.error(error)
    }
}

pub(super) fn add(
    args: &AddArgs,
    input: &mut dyn Read,
    out: &mut dyn Write,
    session: &Session<'_>,
) -> Result<i32, CliError> {
    let archive = session.resolve("add to", &args.archive)?;
    let name = name_of(&archive);
    let texts = match args.stdin {
        Some(separator) => match stdin_items(input, separator, &LIST_WORDS, out)? {
            Some(items) => items,
            None => return Ok(1),
        },
        None => args.items.clone(),
    };
    let mut sources = Vec::with_capacity(texts.len());
    for text in &texts {
        sources.push(session.resolve("add", text)?);
    }
    if args.moving && from_archive(&sources).is_some() {
        return Err(CliError::Said(MOVE_FROM_ARCHIVE.to_owned()));
    }
    let registry = &session.registry;
    let ctx = session.context();
    // Said here with the source's own name: the plan's error names the zip.
    for source in &sources {
        let there = registry.resolve(source).and_then(|p| p.stat(source, &ctx));
        if let Err(error @ VfsError::NotFound) = there {
            let said = Message::from_error("add", &name_of(source), &error);
            return Err(CliError::Said(said.text));
        }
    }

    let request = AddRequest {
        sources,
        archive,
        folder: args.into.clone(),
        moving: args.moving,
        answers: AddAnswers {
            rest: args.taken.clone(),
            ..AddAnswers::default()
        },
    };
    let job = JobId::new(1);
    let archives = &session.archives;
    let relay = Relay::new();
    let source: Arc<dyn SecretSource> = relay.clone();
    let secrets = JobSecrets::new(source);
    let mut unanswered = Unanswered::default();
    let planned = session.drive(&relay, &mut unanswered, || {
        let trash = args
            .moving
            .then(|| SourceTrash::look(registry, &request.sources, &ctx));
        let planned = secrets.with_tries(&ctx, |ctx| plan_add(archives, &request, job, ctx))?;
        if let (AddPlanned::Ready(plan), Some(trash)) = (&planned, &trash)
            && let Some(refusal) = refuse_move(registry, plan, trash, &session.protected, &ctx)
        {
            return Err(ArchiveError::Refused(refusal));
        }
        Ok((planned, trash))
    });
    unanswered.write(out)?;
    let (planned, trash) =
        planned.map_err(|error| CliError::Said(error.message("add to", &name).text))?;
    let plan = match planned {
        AddPlanned::Ready(plan) => plan,
        AddPlanned::Clashes(clashes) => {
            lines(out, &taken_lines(&clashes, &name))?;
            return Ok(1);
        }
    };

    lines(out, &rows(&plan, trash.as_ref()))?;
    if !args.yes && !session.confirm(&plan.question().text, out)? {
        line(out, &nothing_added(&name))?;
        return Ok(1);
    }

    let engine = session.engine();
    let control = JobControl::new();
    let mut unanswered = Unanswered::default();
    let (outcome, removed) = session.drive(&relay, &mut unanswered, || {
        let sink = Rewriting(&relay);
        let env = JobEnv::new(&engine, archives, job, &control, &sink)
            .with_questions(relay.as_ref())
            .with_secrets(Arc::new(AddSecrets {
                planned: secrets.clone(),
                zip: plan.archive_name(),
                relay: relay.clone(),
            }))
            .with_tools(Arc::clone(&session.tools));
        let outcome = run_add(&plan, None, &env);
        let removed = trash.as_ref().map_or_else(Removed::default, |trash| {
            remove_sources(registry, &plan, &outcome, trash, &ctx)
        });
        (outcome, removed)
    });
    unanswered.write(out)?;
    lines(out, &outcome.lines)?;
    if !outcome.changed {
        return Ok(1);
    }
    lines(out, &failure_lines(&outcome.report))?;
    lines(out, &removed_lines(&removed))?;
    let whole = outcome.report.failed.is_empty()
        && outcome.report.skipped.is_empty()
        && removed.not_removed.is_empty()
        && removed.lost.is_empty();
    Ok(if whole { 0 } else { 3 })
}

#[cfg(test)]
mod tests;
