//! Archive jobs in the app (plan commits 60 and 61): a copy out of an
//! archive routed through the unpack runner, so five thousand files out of
//! a tar.gz read the archive once; the plans of unpack and pack shown as
//! their rows with the question starting on No; the limit questions of a
//! plan asked first, once per kind; the run, its progress and its result
//! in the runner's own lines.

use diroxide_archive::{AddAnswers, AddRequest, FolderRule, UnpackRequest};
use diroxide_core::{Command, Effect, JobKind, Message, Place, Redraw, Side};

use super::plugin_lists::{under_list_row, under_list_words};
use super::{App, Flow, Purpose, Then};
use crate::commands::ids;
use crate::dialog::{Dialog, with_default_no};
use crate::request::{AddAsk, ArchivePlan, Request};

/// The line said when an archive job starts, the verb first: "Unpack
/// started: 4 members into out".
fn start_line(plan: &ArchivePlan) -> String {
    let summary = plan.question().text;
    let summary = summary.trim_end_matches("? y or n");
    match summary.split_once(' ') {
        Some((verb, rest)) => format!("{verb} started: {rest}"),
        None => format!("{summary} started"),
    }
}

/// The member paths of places inside one archive, `/` between names, and
/// that archive; `None` when a place is not inside it.
pub(super) fn members_of(places: &[Place]) -> Option<(Place, Vec<String>)> {
    let (container, _) = places.first()?.archive()?;
    let container = container.clone();
    let mut members = Vec::new();
    for place in places {
        let (outer, member) = place.archive()?;
        if *outer != container || member.is_empty() {
            return None;
        }
        members.push(member.to_owned());
    }
    Some((container, members))
}

/// A member path in the folder `place` names inside its archive: "" at
/// the root, "week1" in that folder.
pub(super) fn folder_member(place: &Place) -> Option<(Place, String)> {
    let (container, member) = place.archive()?;
    Some((container.clone(), member.trim_matches('/').to_owned()))
}

/// The folder an add goes into, as a place: the zip's top, or a folder in
/// it.
fn add_folder(plan: &diroxide_archive::AddPlan) -> Option<Place> {
    plan.folder
        .split('/')
        .filter(|name| !name.is_empty())
        .try_fold(plan.archive.clone().into_archive(), |at, name| {
            at.join(name)
        })
        .ok()
}

/// Joins a member folder and a name: "week1/notes.txt", or the name at
/// the root.
fn member_path(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

impl App {
    /// Delete, Rename and Make folder inside a zip (alpha 4, lane AW, R30
    /// commit 82; the owner's answer 114): the job these commands would
    /// plan becomes a rewrite of the archive, planned on a worker, then
    /// asked about with its cost and what it loses, starting on No. The
    /// old archive goes to the trash only after the new one tests clean,
    /// so Undo restores it. A 7z or a tar keeps the read-only sentence;
    /// RAR and the other formats read through 7-Zip say they are never
    /// written. `None` for any job that does not change an archive.
    pub(super) fn rewrite_instead(
        &mut self,
        side: Side,
        request: &diroxide_core::JobRequest,
        note: Option<String>,
    ) -> Option<Vec<Effect>> {
        let (archive, removals, renames, folders) = match request.kind {
            JobKind::Trash | JobKind::DeletePermanently => {
                let (archive, members) = members_of(&request.sources)?;
                (archive, members, Vec::new(), Vec::new())
            }
            JobKind::MakeFolder => {
                let (archive, folder) = folder_member(request.destination.as_ref()?)?;
                let name = request.new_name.clone()?;
                (
                    archive,
                    Vec::new(),
                    Vec::new(),
                    vec![member_path(&folder, &name)],
                )
            }
            JobKind::Rename => {
                let places: Vec<Place> = request.renames.iter().map(|(p, _)| p.clone()).collect();
                let (archive, members) = members_of(&places)?;
                let renames = members
                    .iter()
                    .zip(&request.renames)
                    .map(|(old, (_, new))| {
                        let folder = old.rsplit_once('/').map_or("", |(f, _)| f);
                        (old.clone(), member_path(folder, new))
                    })
                    .collect();
                (archive, Vec::new(), renames, Vec::new())
            }
            _ => return None,
        };
        let job = request.id;
        self.flows.insert(
            job,
            Flow {
                side,
                note,
                then: Then::Report,
                confirm: true,
                kind: JobKind::Rewrite,
            },
        );
        self.request(Request::PlanRewrite(Box::new(crate::request::RewriteAsk {
            job,
            archive,
            removals,
            renames,
            folders,
        })));
        Some(Vec::new())
    }

    /// Copy, Move or Paste into a folder inside an archive (alpha 7, lane
    /// AR2; the owner's answers 194, 195 and 197): the files are added to
    /// the zip, planned on a worker, every taken name asked first, then
    /// always asked with its rows, starting on No, whatever the settings
    /// say about confirming a copy. A Move out of an archive is refused
    /// before anything is planned. An archive that is not a zip is refused
    /// by the plan, in the words of any change inside it.
    pub(super) fn add_instead(
        &mut self,
        side: Side,
        moving: bool,
        sources: Vec<Place>,
        note: Option<String>,
        destination: &Place,
        then: Then,
    ) -> Vec<Effect> {
        let Some((archive, folder)) = folder_member(destination) else {
            return Vec::new();
        };
        if moving && let Some(refusal) = crate::add_sources::from_archive(&sources) {
            return vec![self.say(Message::error(refusal))];
        }
        let job = self.next_job_id();
        self.flows.insert(
            job,
            Flow {
                side,
                note,
                then,
                confirm: true,
                kind: JobKind::Rewrite,
            },
        );
        self.request(Request::PlanAdd(Box::new(AddAsk {
            job,
            request: AddRequest {
                sources,
                archive,
                folder,
                moving,
                answers: AddAnswers::default(),
            },
        })));
        Vec::new()
    }

    /// A copy whose sources are inside an archive: an unpack of those
    /// members into the destination, with no folder made for the archive
    /// (W2b's notes). The archive is the sources' own, since a list of
    /// results holds members of archives no panel shows. Never asked of a
    /// place outside an archive.
    pub(super) fn copy_out(
        &mut self,
        side: Side,
        sources: Vec<Place>,
        note: Option<String>,
        destination: Place,
    ) -> Vec<Effect> {
        let Some((container, _)) = sources.first().and_then(Place::archive) else {
            return Vec::new();
        };
        let container = container.clone();
        let members: Vec<String> = sources
            .iter()
            .filter_map(|p| p.archive().map(|(_, member)| member.to_owned()))
            .filter(|m| !m.is_empty())
            .collect();
        let mut request = UnpackRequest::new(container, destination);
        request.members = members;
        request.folder_rule = FolderRule::Never;
        let job = self.next_job_id();
        self.flows.insert(
            job,
            Flow {
                side,
                note,
                then: Then::Report,
                confirm: self.settings.confirm.copy,
                kind: JobKind::Unpack,
            },
        );
        self.request(Request::PlanUnpack {
            job,
            request: Box::new(request),
        });
        Vec::new()
    }

    /// An archive job's plan arrived: its refusal said, or its limit
    /// questions asked first, then its confirmation (or the run, when the
    /// flow does not confirm).
    pub(super) fn archive_planned(
        &mut self,
        job: diroxide_core::JobId,
        result: Result<Box<ArchivePlan>, Message>,
    ) -> Vec<Effect> {
        let Some(flow) = self.flows.get(&job).cloned() else {
            self.request(Request::DropArchiveJob(job));
            return Vec::new();
        };
        let plan = match result {
            Ok(plan) => plan,
            Err(message) => {
                self.flows.remove(&job);
                self.jobs.finish(job);
                return vec![Effect::Redraw(Redraw::JobsLine), self.say(message)];
            }
        };
        if let Some(why) = self.list_job_lost(job) {
            self.request(Request::DropArchiveJob(job));
            return self.list_job_let_go(job, why);
        }
        if let ArchivePlan::Unpack { plan: unpack, .. } = plan.as_ref() {
            if let Some(refusal) = unpack.refusal() {
                self.flows.remove(&job);
                self.request(Request::DropArchiveJob(job));
                let text = format!("{} Nothing was unpacked.", refusal.text);
                return vec![self.say(Message::error(text))];
            }
            if unpack.members.is_empty() {
                self.flows.remove(&job);
                self.request(Request::DropArchiveJob(job));
                return vec![self.say(Message::info("Nothing to unpack."))];
            }
            let mut questions = unpack.questions.clone();
            if !questions.is_empty() {
                let first = questions.remove(0);
                return self.ask_plan_question(plan, first, questions);
            }
        }
        let _ = flow;
        self.confirm_archive(plan)
    }

    /// One of a plan's limit questions, before its confirmation.
    fn ask_plan_question(
        &mut self,
        plan: Box<ArchivePlan>,
        question: diroxide_archive::Question,
        rest: Vec<diroxide_archive::Question>,
    ) -> Vec<Effect> {
        let message = with_default_no(question.message());
        self.open_dialog(
            Dialog::Confirm {
                question: message,
                listing: Vec::new(),
                on_yes: Command::new(ids::YES),
            },
            Purpose::ArchiveQuestion {
                plan,
                question,
                rest,
            },
        )
    }

    /// The answer to one of a plan's limit questions: yes lets that kind
    /// pass for the job; then the next question, or the confirmation.
    pub(super) fn plan_question_answered(
        &mut self,
        mut plan: Box<ArchivePlan>,
        question: &diroxide_archive::Question,
        mut rest: Vec<diroxide_archive::Question>,
        yes: bool,
    ) -> Vec<Effect> {
        if yes && let ArchivePlan::Unpack { allow, .. } = plan.as_mut() {
            *allow = allow.with(question.kind);
        }
        if !rest.is_empty() {
            let next = rest.remove(0);
            return self.ask_plan_question(plan, next, rest);
        }
        self.confirm_archive(plan)
    }

    /// The plan's rows and its question, starting on No; or the run, when
    /// its flow does not confirm (a copy out with the copy question off).
    fn confirm_archive(&mut self, plan: Box<ArchivePlan>) -> Vec<Effect> {
        let job = plan.job();
        if let Some(why) = self.list_job_lost(job) {
            self.request(Request::DropArchiveJob(job));
            return self.list_job_let_go(job, why);
        }
        let confirm = self.flows.get(&job).is_none_or(|flow| flow.confirm);
        // Into a folder hidden under a list: asked whatever the settings
        // say, and named.
        let under = match plan.as_ref() {
            ArchivePlan::Unpack { plan, .. } => Some(plan.chosen.clone()),
            ArchivePlan::Pack { plan, .. } => plan.destination.parent(),
            ArchivePlan::Rewrite { .. } => None,
            ArchivePlan::Add(add) => add_folder(&add.plan),
        }
        .filter(|to| self.goes_under_list(to));
        if !confirm && under.is_none() {
            return self.run_archive(*plan);
        }
        let mut question = plan.question();
        if let Some(to) = &under {
            // An unpack that makes no folder of its own names this one.
            let before = match plan.as_ref() {
                ArchivePlan::Unpack { plan, .. } if plan.made_folder.is_none() => Some("into"),
                // The question names the zip, which is the folder at its top.
                ArchivePlan::Add(add) if add.plan.folder.is_empty() => Some("into"),
                _ => None,
            };
            question.text = under_list_words(&question.text, to, before);
        }
        let question = with_default_no(question);
        // That there is no Undo comes before every other row.
        let mut listing = match plan.as_ref() {
            ArchivePlan::Add(add) => add.warnings(),
            _ => Vec::new(),
        };
        listing.extend(under.iter().map(under_list_row));
        if let Some(note) = self.flows.get(&job).and_then(|f| f.note.clone()) {
            listing.push(note);
        }
        let other_panel = match plan.as_ref() {
            ArchivePlan::Pack { plan: pack, .. } => {
                let other = self
                    .flows
                    .get(&job)
                    .map(|flow| self.panel(flow.side.other()).place().clone());
                pack.destination.parent() == other
            }
            ArchivePlan::Unpack { .. } | ArchivePlan::Rewrite { .. } | ArchivePlan::Add(_) => true,
        };
        listing.extend(plan.rows(other_panel));
        self.open_dialog(
            Dialog::Confirm {
                question,
                listing,
                on_yes: Command::new(ids::YES),
            },
            Purpose::RunArchive(plan),
        )
    }

    /// Runs a confirmed archive job, exactly as planned.
    pub(super) fn run_archive(&mut self, plan: ArchivePlan) -> Vec<Effect> {
        let job = plan.job();
        if let Some(why) = self.list_job_lost(job) {
            self.request(Request::DropArchiveJob(job));
            return self.list_job_let_go(job, why);
        }
        let line = start_line(&plan);
        let now = self.now();
        let kind = plan.job_request().kind;
        self.jobs.begin(job, kind, line.clone(), now);
        if let ArchivePlan::Pack { plan: pack, .. } = &plan
            && let Some(folder) = pack.destination.parent()
        {
            self.remember_pack_folder(&folder);
        }
        // A rewrite writes its new copy beside the archive too, so the
        // sweep at start finds what an interrupted one left.
        let rewritten = match &plan {
            ArchivePlan::Rewrite { plan } => Some(&plan.archive),
            ArchivePlan::Add(add) => Some(&add.plan.archive),
            _ => None,
        };
        if let Some(folder) = rewritten.and_then(Place::parent) {
            self.remember_pack_folder(&folder);
        }
        // Where the cursor goes when it ends.
        if let ArchivePlan::Add(add) = &plan
            && let Some(name) = add.first_name()
        {
            let folder = (add.plan.archive.clone(), add.plan.folder.clone());
            self.adding.insert(job, (folder, name));
        }
        self.request(Request::RunArchive(Box::new(plan)));
        vec![
            Effect::Redraw(Redraw::JobsLine),
            self.say(Message::info(line)),
        ]
    }

    /// A confirmation of an archive job said no: nothing changed, and its
    /// passwords are dropped.
    pub(super) fn archive_declined(&mut self, plan: &ArchivePlan) -> Vec<Effect> {
        let job = plan.job();
        self.flows.remove(&job);
        self.jobs.finish(job);
        self.request(Request::DropArchiveJob(job));
        vec![
            Effect::Redraw(Redraw::JobsLine),
            self.say(Message::info("Nothing changed.")),
        ]
    }

    /// An archive job ended: its result in the runner's own lines, the
    /// summary first; the rest is any job's end (the undo record, the
    /// panels read again).
    pub(super) fn archive_finished(
        &mut self,
        report: diroxide_ops::JobReport,
        lines: Vec<String>,
    ) -> Vec<Effect> {
        self.finish_lines = Some(lines);
        let effects = self.job_finished(report);
        self.finish_lines = None;
        effects
    }

    /// Notes a folder a pack writes into, for the sweep of temporary
    /// archives at the next start.
    pub(super) fn remember_pack_folder(&mut self, folder: &Place) {
        let history = self
            .histories
            .entry(crate::state::keys::PACK_FOLDERS.to_owned())
            .or_default();
        crate::state::remember(history, &folder.to_string());
        history.truncate(PACK_FOLDERS_KEPT);
        let entries = history.clone();
        self.request(Request::SaveHistory {
            key: crate::state::keys::PACK_FOLDERS.to_owned(),
            entries,
        });
    }
}

/// How many folders packs wrote into the app remembers, for the sweep at
/// start.
const PACK_FOLDERS_KEPT: usize = 16;
