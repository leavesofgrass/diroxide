//! The archive jobs on workers (plan commits 60 to 62): an unpack or a copy
//! out of an archive, a pack and Test archive, run by the archive crate's
//! runners in the engine's terms (its sink, control and report).
//!
//! A job's passwords live in one [`JobSecrets`], made when it is planned
//! and handed to its run, so a locked 7z asks once per job; it is
//! forgotten when the job ends. A limit's question that comes up while a
//! job plans or runs is asked through the app once per kind
//! ([`Question::Limit`]), starting on No; a password through the masked
//! prompt, "Wrong password" first from the second try.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use diroxide_archive::{
    AddPlanned, Allowances, ArchiveError, ArchiveFormat, ArchiveProvider, ArchiveQuestions, JobEnv,
    JobSecrets, PackRequest, UnpackRequest, ZIP_ONLY, plan_add, plan_pack, plan_rewrite,
    plan_unpack, run_add, run_pack, run_rewrite, run_unpack, test_archive,
};
use diroxide_core::{
    ConflictAction, ConflictAnswer, ErrorAction, JobId, JobKind, Message, Place, Secret,
    SecretRequest,
};
use diroxide_ops::{
    Conflict, ConnectionAnswer, ConnectionQuestion, Engine, ItemError, JobControl, JobNotice,
    JobProgress, JobReport, JobSink,
};
use diroxide_vfs::{CancelToken, OpContext, Registry, SecretSource, ToolRunner, VfsError};

use super::{ForwardSecrets, Shared, forward_sink, lock};
use crate::add_sources::{SourceTrash, no_undo_row, refuse_move, remove_sources, settle_undo};
use crate::app::AppEvent;
use crate::request::{AddAsk, AddJob, ArchivePlan, Question, Reply, RewriteAsk};

/// The secrets of the archive jobs between their plan and their run.
pub(super) type JobSecretsMap = Arc<Mutex<HashMap<JobId, Arc<JobSecrets>>>>;

/// Asks a running job's limit questions through the app.
struct ForwardQuestions {
    job: JobId,
    shared: Arc<Shared>,
    cancel: CancelToken,
}

impl ArchiveQuestions for ForwardQuestions {
    fn ask(&self, question: &diroxide_archive::Question) -> bool {
        let asked = Question::Limit {
            job: Some(self.job),
            question: question.clone(),
        };
        matches!(
            self.shared.ask(asked, &self.cancel, Reply::Confirm(false)),
            Reply::Confirm(true)
        )
    }
}

/// The secrets of a job: the ones its plan made, or new ones that ask the
/// app.
fn secrets_of(shared: &Arc<Shared>, map: &JobSecretsMap, job: JobId) -> Arc<JobSecrets> {
    lock(map).remove(&job).unwrap_or_else(|| {
        let source: Arc<dyn SecretSource> = Arc::new(ForwardSecrets {
            job: Some(job),
            shared: Arc::clone(shared),
        });
        JobSecrets::new(source)
    })
}

/// Runs `op` again after each limit question the user answers yes, until
/// it is done or the user says no.
fn asking<T>(
    shared: &Arc<Shared>,
    job: JobId,
    cancel: &CancelToken,
    mut op: impl FnMut(Allowances) -> Result<T, ArchiveError>,
) -> Result<(T, Allowances), ArchiveError> {
    let mut allow = Allowances::default();
    loop {
        match op(allow) {
            Err(ArchiveError::Ask(question)) => {
                let asked = Question::Limit {
                    job: Some(job),
                    question: question.clone(),
                };
                match shared.ask(asked, cancel, Reply::Confirm(false)) {
                    Reply::Confirm(true) => allow = allow.with(question.kind),
                    _ => return Err(ArchiveError::Vfs(question.as_error())),
                }
            }
            other => return other.map(|done| (done, allow)),
        }
    }
}

/// The archive file's name, as the sentences say it.
fn name_of(place: &Place) -> String {
    let container = place.archive().map_or(place, |(c, _)| c);
    container.name().map_or_else(
        || container.to_string(),
        |n| diroxide_core::names::display_name(n).into_owned(),
    )
}

/// Plans an unpack and sends the plan, or why not.
pub(super) fn plan_unpack_job(
    shared: &Arc<Shared>,
    registry: &Registry,
    archives: &ArchiveProvider,
    map: &JobSecretsMap,
    job: JobId,
    request: &UnpackRequest,
    tools: Arc<dyn ToolRunner>,
) {
    let source: Arc<dyn SecretSource> = Arc::new(ForwardSecrets {
        job: Some(job),
        shared: Arc::clone(shared),
    });
    let secrets = JobSecrets::new(source);
    let ctx = OpContext::new().with_tools(tools);
    let planned = asking(shared, job, &ctx.cancel, |allow| {
        secrets.with_tries(&ctx, |ctx| {
            plan_unpack(archives, registry, request, job, ctx, allow)
        })
    });
    let result = match planned {
        Ok((plan, allow)) => {
            lock(map).insert(job, Arc::clone(&secrets));
            Ok(Box::new(ArchivePlan::Unpack {
                plan: Box::new(plan),
                allow,
            }))
        }
        Err(error) => Err(needs_seven_zip(&error, &request.source)
            .unwrap_or_else(|| error.message("unpack", &name_of(&request.source)))),
    };
    shared.send(AppEvent::ArchivePlanned { job, result });
}

/// Plans a pack and sends the plan, or why not.
pub(super) fn plan_pack_job(
    shared: &Arc<Shared>,
    registry: &Registry,
    job: JobId,
    request: &PackRequest,
    tools: Arc<dyn ToolRunner>,
) {
    let ctx = OpContext::new().with_tools(tools);
    let result = match plan_pack(registry, request, job, &ctx) {
        Ok(plan) => Ok(Box::new(ArchivePlan::Pack {
            plan: Box::new(plan),
            password: request.password.clone(),
        })),
        Err(error) => {
            let name = request.destination.name().map_or_else(
                || request.destination.to_string(),
                |n| diroxide_core::names::display_name(n).into_owned(),
            );
            Err(error.message("pack", &name))
        }
    };
    shared.send(AppEvent::ArchivePlanned { job, result });
}

/// Runs a confirmed archive job to its end and sends its report and
/// lines.
pub(super) fn run_archive_job(
    shared: &Arc<Shared>,
    engine: &Engine,
    registry: &Registry,
    archives: &ArchiveProvider,
    map: &JobSecretsMap,
    control: &JobControl,
    plan: &ArchivePlan,
) {
    let job = plan.job();
    let sink = forward_sink(job, shared, engine, control);
    let questions = ForwardQuestions {
        job,
        shared: Arc::clone(shared),
        cancel: control.cancel.clone(),
    };
    let secrets = secrets_of(shared, map, job);
    // The plan's secrets hold a password only when the plan needed one and
    // it worked (a locked 7z's names): the run reuses it, so the job asks
    // once. Otherwise the run asks the app itself, so each wrong try is
    // forgotten before the next (the runner's own JobSecrets counts them).
    let forward = ForwardSecrets {
        job: Some(job),
        shared: Arc::clone(shared),
    };
    let source: Arc<dyn SecretSource> = match plan {
        ArchivePlan::Add(add) => Arc::new(AddSecrets {
            planned: secrets.clone(),
            zip: add.plan.archive_name(),
            forward,
        }),
        _ if secrets.holds_a_password() => secrets.clone(),
        _ => Arc::new(forward),
    };
    // A rewrite's rows say the rewrite, not the pack that runs it.
    let rewriting = RewriteSink(&sink);
    let job_sink: &dyn JobSink = match plan {
        ArchivePlan::Rewrite { .. } | ArchivePlan::Add(_) => &rewriting,
        _ => &sink,
    };
    let env = JobEnv::new(engine, archives, job, control, job_sink)
        .with_questions(&questions)
        .with_secrets(source)
        .with_tools(Arc::clone(engine.tools()));
    let (report, lines) = match plan {
        ArchivePlan::Unpack { plan, allow } => {
            let outcome = run_unpack(plan, None, *allow, &env);
            (outcome.report, outcome.lines)
        }
        ArchivePlan::Pack { plan, password } => {
            let outcome = run_pack(plan, password.as_ref(), &env);
            (outcome.report, outcome.lines)
        }
        ArchivePlan::Rewrite { plan } => {
            let mut outcome = run_rewrite(plan, None, &env);
            as_rewrite(&mut outcome.report);
            (outcome.report, outcome.lines)
        }
        ArchivePlan::Add(add) => run_add_job(add, registry, control, &env),
    };
    secrets.forget();
    shared.send(AppEvent::ArchiveFinished {
        report: Box::new(report),
        lines,
    });
}

/// The report of a change inside a zip says the change, not the pack that
/// ran it, and so do its Undo words.
fn as_rewrite(report: &mut JobReport) {
    report.kind = JobKind::Rewrite;
    if report.undo.kind.is_some() {
        report.undo.kind = Some(JobKind::Rewrite);
    }
}

/// Runs an add, then does what a Move does to its sources, before the
/// report goes out, so its Undo record holds them too.
fn run_add_job(
    add: &AddJob,
    registry: &Registry,
    control: &JobControl,
    env: &JobEnv<'_>,
) -> (JobReport, Vec<String>) {
    let mut outcome = run_add(&add.plan, None, env);
    as_rewrite(&mut outcome.report);
    if !outcome.changed {
        // Nothing is in the zip, so nothing was done.
        outcome.report.done.clear();
        return (outcome.report, outcome.lines);
    }
    let removed = add
        .sources
        .as_ref()
        .map(|sources| {
            let ctx = OpContext {
                cancel: control.cancel.clone(),
                ..OpContext::new()
            };
            remove_sources(registry, &add.plan, &outcome, sources, &ctx)
        })
        .unwrap_or_default();
    settle_undo(
        &mut outcome.report.undo,
        add.sources.as_ref(),
        outcome.old_in_trash,
        &removed,
    );
    let mut lines = outcome.lines;
    lines.extend(removed.lines());
    let mut report = outcome.report;
    report.warnings.extend(removed.not_removed);
    (report, lines)
}

/// The passwords an add asks while it runs. A source archive whose names
/// are locked was asked for its password while the add was planned: that
/// one answers its first ask here. The zip's own password is never taken
/// from there, and a second try always asks.
struct AddSecrets {
    planned: Arc<JobSecrets>,
    zip: String,
    forward: ForwardSecrets,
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
            self.forward.ask(request, cancel)
        }
    }
}

/// Plans an add to a zip, asking every name that is taken before anything
/// runs, and sends the plan, or why not in words: the refusals of the
/// archive crate, those of a change inside an archive that is no zip, a
/// Move whose source is the zip by another path, or "Nothing was added to
/// course.zip" when a question was answered with Cancel.
pub(super) fn plan_add_job(
    shared: &Arc<Shared>,
    engine: &Engine,
    registry: &Registry,
    archives: &ArchiveProvider,
    map: &JobSecretsMap,
    ask: AddAsk,
) {
    let job = ask.job;
    let ctx = OpContext::new().with_tools(Arc::clone(engine.tools()));
    let secrets = JobSecrets::new(Arc::new(ForwardSecrets {
        job: Some(job),
        shared: Arc::clone(shared),
    }));
    let result = settle_add(shared, engine, registry, archives, &secrets, ask, &ctx);
    if result.is_ok() {
        lock(map).insert(job, secrets);
    }
    shared.send(AppEvent::ArchivePlanned {
        job,
        result: result.map(|add| Box::new(ArchivePlan::Add(Box::new(add)))),
    });
}

/// The add with every clash answered, or the sentence to say instead.
fn settle_add(
    shared: &Arc<Shared>,
    engine: &Engine,
    registry: &Registry,
    archives: &ArchiveProvider,
    secrets: &Arc<JobSecrets>,
    ask: AddAsk,
    ctx: &OpContext,
) -> Result<AddJob, Message> {
    let AddAsk { job, mut request } = ask;
    let sources = request
        .moving
        .then(|| SourceTrash::look(registry, &request.sources, ctx));
    let keeps = engine.options().replace_keeps_old_in_trash;
    let trash_there = registry
        .resolve(&request.archive)
        .is_ok_and(|p| p.capabilities(&request.archive).trash);
    let replace_undoable = no_undo_row(sources.as_ref(), keeps && trash_there).is_none();
    let plan = loop {
        let planned = secrets.with_tries(ctx, |ctx| plan_add(archives, &request, job, ctx));
        let clashes = match planned {
            Ok(AddPlanned::Ready(plan)) => break plan,
            Ok(AddPlanned::Clashes(clashes)) => clashes,
            Err(ArchiveError::Refused(sentence)) if sentence == ZIP_ONLY => {
                return Err(not_rewritten(archives, &request.archive, ctx));
            }
            Err(error) => {
                return Err(needs_seven_zip(&error, &request.archive)
                    .unwrap_or_else(|| error.message("add to", &name_of(&request.archive))));
            }
        };
        for clash in clashes {
            let question = Question::Conflict {
                job,
                conflict: Box::new(clash.conflict),
                replace_undoable,
                adding: true,
            };
            let cancel = Reply::Conflict(ConflictAnswer::once(ConflictAction::Cancel));
            let answer = match shared.ask(question, &ctx.cancel, cancel) {
                Reply::Conflict(answer) => answer,
                _ => ConflictAnswer::once(ConflictAction::Cancel),
            };
            if answer.action == ConflictAction::Cancel {
                let zip = diroxide_core::names::spell_out(&name_of(&request.archive)).into_owned();
                return Err(Message::info(format!("Nothing was added to {zip}")));
            }
            if answer.apply_to_rest {
                request.answers.rest = Some(answer.action);
                break;
            }
            request.answers.by_path.insert(clash.path, answer.action);
        }
    };
    if let Some(sources) = &sources
        && let Some(refusal) =
            refuse_move(registry, &plan, sources, &engine.options().protected, ctx)
    {
        return Err(Message::error(refusal));
    }
    let old_kept = plan.keeps_old && keeps;
    Ok(AddJob {
        plan: *plan,
        sources,
        old_kept,
    })
}

/// Tests an archive to its end: every member read and checked, nothing
/// written; sends the report and the verdict's lines.
pub(super) fn test_archive_job(
    shared: &Arc<Shared>,
    engine: &Engine,
    archives: &ArchiveProvider,
    control: &JobControl,
    job: JobId,
    archive: &Place,
) {
    let sink = forward_sink(job, shared, engine, control);
    let questions = ForwardQuestions {
        job,
        shared: Arc::clone(shared),
        cancel: control.cancel.clone(),
    };
    let source: Arc<dyn SecretSource> = Arc::new(ForwardSecrets {
        job: Some(job),
        shared: Arc::clone(shared),
    });
    let env = JobEnv::new(engine, archives, job, control, &sink)
        .with_questions(&questions)
        .with_secrets(source)
        .with_tools(Arc::clone(engine.tools()));
    let outcome = test_archive(archive, None, &env);
    let mut lines = vec![outcome.sentence().text];
    for line in outcome.lines() {
        if !lines.contains(&line) {
            lines.push(line);
        }
    }
    shared.send(AppEvent::ArchiveFinished {
        report: Box::new(outcome.report),
        lines,
    });
}

/// Plans a rewrite of a zip (Delete, Rename or Make folder inside it) and
/// sends the plan, or why not in words: a refusal said whole; 7z and tar
/// the old read-only sentence ("Archives are read only here. Use Pack to
/// make a new one."); a format read through 7-Zip its own ("RAR is read
/// only in diroxide").
pub(super) fn plan_rewrite_job(
    shared: &Arc<Shared>,
    archives: &ArchiveProvider,
    ask: &RewriteAsk,
    tools: Arc<dyn ToolRunner>,
) {
    let ctx = OpContext::new().with_tools(tools);
    let planned = plan_rewrite(
        archives,
        &ask.archive,
        &ask.removals,
        &ask.renames,
        &ask.folders,
        ask.job,
        &ctx,
    );
    let result = match planned {
        Ok(plan) => Ok(Box::new(ArchivePlan::Rewrite {
            plan: Box::new(plan),
        })),
        Err(ArchiveError::Refused(sentence)) if sentence == ZIP_ONLY => {
            Err(not_rewritten(archives, &ask.archive, &ctx))
        }
        Err(error) => Err(needs_seven_zip(&error, &ask.archive)
            .unwrap_or_else(|| error.message("change", &name_of(&ask.archive)))),
    };
    shared.send(AppEvent::ArchivePlanned {
        job: ask.job,
        result,
    });
}

/// Why an archive that is not a zip is not changed: a format read through
/// 7-Zip is never written; any other keeps the read-only sentence.
fn not_rewritten(archives: &ArchiveProvider, archive: &Place, ctx: &OpContext) -> Message {
    let format = archives
        .open_archive(archive, ctx, Allowances::all())
        .map(|opened| opened.format())
        .ok();
    match format {
        Some(ArchiveFormat::Tool(signature)) => {
            Message::error(diroxide_archive::sniff::never_written(signature))
        }
        _ => Message::error(diroxide_archive::READ_ONLY),
    }
}

/// The 7-Zip need said with the format first and the way to get it:
/// "RAR needs 7-Zip: not installed. Get it from Manage optional
/// components, then try again." `None` for any other error.
fn needs_seven_zip(error: &ArchiveError, archive: &Place) -> Option<Message> {
    let needs = matches!(
        error,
        ArchiveError::Vfs(VfsError::NeedsHelper { .. })
            | ArchiveError::Vfs(VfsError::UnsupportedFeature { .. })
    );
    let container = archive.archive().map_or(archive, |(c, _)| c);
    let signature = container
        .name()
        .and_then(diroxide_archive::sniff::tool_signature_of_name)?;
    if !needs || signature.is_disk_image() {
        return None;
    }
    Some(Message::error(format!(
        "{}. Get it from Manage optional components, then try again.",
        diroxide_archive::sniff::not_installed_line(signature)
    )))
}

/// A job's sink that says a rewrite's progress as the rewrite's, not the
/// pack's that runs it ("Rewriting course.zip", lane AW).
struct RewriteSink<'a>(&'a dyn JobSink);

impl JobSink for RewriteSink<'_> {
    fn progress(&self, progress: &JobProgress) {
        let mut progress = progress.clone();
        if progress.kind == JobKind::Pack {
            progress.kind = JobKind::Rewrite;
        }
        self.0.progress(&progress);
    }

    fn conflict(&self, conflict: &Conflict) -> ConflictAnswer {
        self.0.conflict(conflict)
    }

    fn error(&self, error: &ItemError) -> ErrorAction {
        self.0.error(error)
    }

    fn connection(&self, question: &ConnectionQuestion) -> ConnectionAnswer {
        self.0.connection(question)
    }

    fn notice(&self, notice: &JobNotice) {
        self.0.notice(notice);
    }
}

/// A plan's sentence when the job could not even be planned.
pub(super) fn no_archives(verb: &str) -> Message {
    Message::could_not(
        verb,
        "the archive",
        "this runtime has no archive provider",
        "",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keeps the kinds of progress it is told of.
    #[derive(Default)]
    struct Kinds(Mutex<Vec<JobKind>>);

    impl JobSink for Kinds {
        fn progress(&self, progress: &JobProgress) {
            self.0.lock().unwrap().push(progress.kind);
        }
        fn conflict(&self, _conflict: &Conflict) -> ConflictAnswer {
            ConflictAnswer::once(ConflictAction::Cancel)
        }
        fn error(&self, _error: &ItemError) -> ErrorAction {
            ErrorAction::Cancel
        }
    }

    /// An add and an edit inside a zip run as a pack, and are heard as
    /// "Rewriting course.zip" (lanes AW and AR2).
    #[test]
    fn a_change_in_a_zip_says_rewriting_while_it_runs() {
        let kinds = Kinds::default();
        RewriteSink(&kinds).progress(&JobProgress {
            kind: JobKind::Pack,
            state: diroxide_core::JobState::Running,
            items_done: 1,
            items_total: 2,
            bytes_done: 0,
            bytes_total: None,
            bytes_per_second: None,
            seconds_left: None,
            current: None,
            waits_for: None,
        });
        assert_eq!(*kinds.0.lock().unwrap(), [JobKind::Rewrite]);
        assert_eq!(JobKind::Rewrite.progress_word(), "Rewriting");
    }
}
