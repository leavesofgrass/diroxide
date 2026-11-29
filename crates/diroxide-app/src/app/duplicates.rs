//! Duplicates in the app (alpha 5, lane DA; R34's commits 18 to 21): the
//! scope, the options, the search as a job, the groups list, the keep
//! rules, each copy's mark, and the trash through the engine, over the
//! engine half in `diroxide_ops::dups` and the words in
//! [`crate::dups_ui`].
//!
//! - **Find duplicates** (Tools menu) asks where to look ("This folder",
//!   the marked entries, both panels), then shows the options (the least
//!   size, the byte check, hidden files) under "Find now". The search is
//!   a job: "Hashing 120 of 450 files" at the progress interval, Cancel
//!   in the Jobs list. Above the size the settings name it stops and
//!   asks first, No the default, and Yes searches again without the
//!   limit.
//! - **The groups list** opens with the count line first: "3 groups, 7
//!   files, 44 KB to free", then what was left out ("2 empty files left
//!   out"). Each group is a row with its marks ("none marked", "2
//!   marked"); Enter lists its copies, each "Kept: a.txt, in D:\x" or
//!   "Marked: b.txt, in D:\y", where Enter changes the copy's mark and
//!   the last kept copy of a group can never be marked: "One copy must
//!   stay." The copies list's last row shows the group in the results
//!   lister (`App::open_list` with `ListKind::DuplicateGroup`).
//! - **Choose copies to keep** (a row of the groups list, and the
//!   command) offers the engine's rules, the oldest first, the default
//!   (question 54): it marks every copy but the keeper in each group and
//!   says what it did, "Marked 4 files, 44 KB. Kept the oldest in 3
//!   groups."
//! - **Trash the marked** has the engine read every keeper and every
//!   marked copy again; a group whose keeper changed is refused whole.
//!   What may go is shown as the trash's plan, with the bytes it frees,
//!   under a question that starts on No; the plan's check before each
//!   step compares each copy with the size and time the search hashed.
//!   It is one job, and Undo takes it back. Nothing here deletes.

use diroxide_core::access::LinkKind;
use diroxide_core::format::count;
use diroxide_core::{
    Command, CommandId, ConflictPolicy, Effect, Importance, JobId, JobKind, Key, KeyCode,
    ListModel, ListRow, Message, MessageKind, Place, Redraw, Side,
};
use diroxide_ops::dups::{ActPlan, DupError, DupEstimate, KeepRule, Rechecked};
use diroxide_ops::{OpsError, Plan, Step};
use diroxide_search::SearchHit;
use diroxide_vfs::VfsError;

use super::organize::Wants;
use super::searching::{ListKind, ListOpen};
use super::{App, Flow, Purpose, Then};
use crate::commands::ids;
use crate::dialog::{Dialog, with_default_no};
use crate::dups_ui::{
    ActRun, COPIES_CHANGED, DupAct, DupScope, DupSetup, DupView, DupsAsk, DupsNote, FOR_GOOD_ROW,
    HARD_ROW, IN_A_COLLECTION, LEAST_SIZES, LINK_KIND_TITLE, MARKS_UNCHANGED, NO_GROUPS_OPEN,
    NOTHING_DELETED, NOTHING_LINKED, NOTHING_MARKED, NOTHING_SEARCHED, NOTHING_TRASHED,
    OPTIONS_TITLE, RULES_TITLE, SCOPE_TITLE, SEARCH_ENDED, SYMBOLIC_ROW, TRASH_ROW, WAITING,
    act_pairs, act_result_lines, check_act_plan, for_good_label, for_good_question, for_good_row,
    gone_line, last_search_row, link_question, progress_line, trash_question, typed_count,
    typed_wrong,
};
use crate::entry::{CompletionSource, EntryField};
use crate::jobs::FinishedJob;
use crate::request::Request;

/// What a dialog of duplicates is for, hosted under `Wants::Dups`. Each
/// list carries what it shows, so the groups and their marks live in the
/// dialog that shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum DupsWants {
    /// Where to look.
    Scope {
        /// The panel it was asked from.
        side: Side,
    },
    /// The options, under "Find now".
    Options(Box<DupSetup>),
    /// The question before a large read, while its search waits on the
    /// worker for the answer (alpha 6).
    Estimate {
        /// The waiting search.
        job: JobId,
        /// Its scope and options.
        setup: Box<DupSetup>,
    },
    /// The groups.
    Groups(Box<DupView>),
    /// One group's copies.
    Members {
        /// The groups.
        view: Box<DupView>,
        /// The group shown.
        group: usize,
    },
    /// The keep rules.
    Rules(Box<DupView>),
    /// The question before the trash, with its plan.
    Trash {
        /// The groups, shown again on No.
        view: Box<DupView>,
        /// The trash's plan.
        plan: Box<Plan>,
    },
    /// Which kind of link, hard links first (alpha 6, lane FA).
    LinkKind(Box<DupView>),
    /// The question before a link in place, with the engine's plan.
    Link {
        /// The groups, shown again on No.
        view: Box<DupView>,
        /// Hard or symbolic.
        kind: LinkKind,
        /// The engine's plan, run exactly as listed on Yes.
        plan: Box<Plan>,
    },
    /// The question before a delete for good, with the engine's listing;
    /// its Yes asks for the typed count.
    ForGood {
        /// The groups, shown again on No.
        view: Box<DupView>,
        /// Each copy to be deleted with the copy kept for it, from the
        /// engine's preview.
        listed: Vec<(Place, Place)>,
    },
    /// The field for the typed count of a delete for good.
    ForGoodCount {
        /// The groups, shown again on any answer but the count.
        view: Box<DupView>,
        /// The preview's copies: their count is the number to type.
        listed: Vec<(Place, Place)>,
    },
}

impl DupsWants {
    /// The purpose's name for the window's test of every purpose.
    pub(super) fn purpose(&self) -> &'static str {
        match self {
            DupsWants::Scope { .. } => "DupsScope",
            DupsWants::Options(_) => "DupsOptions",
            DupsWants::Estimate { .. } => "DupsEstimate",
            DupsWants::Groups(_) => "DupsGroups",
            DupsWants::Members { .. } => "DupsMembers",
            DupsWants::Rules(_) => "DupsRules",
            DupsWants::Trash { .. } => "DupsTrash",
            DupsWants::LinkKind(_) => "DupsLinkKind",
            DupsWants::Link { .. } => "DupsLink",
            DupsWants::ForGood { .. } => "DupsForGood",
            DupsWants::ForGoodCount { .. } => "DupsForGoodCount",
        }
    }
}

/// A duplicates command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Do {
    Find,
    Keep,
    // Alpha 6's two actions (lane FA; reserved by lane P6).
    Link,
    DeleteForGood,
}

const ROUTES: [(CommandId, Do); 4] = [
    (ids::FIND_DUPLICATES, Do::Find),
    (ids::DUPS_KEEP, Do::Keep),
    (ids::DUPS_LINK, Do::Link),
    (ids::DUPS_DELETE_FOR_GOOD, Do::DeleteForGood),
];

fn route(id: &CommandId) -> Option<Do> {
    ROUTES
        .iter()
        .find(|(route, _)| route == id)
        .map(|(_, action)| *action)
}

/// The keep rules' rows: each (id, words).
fn rule_rows(folder: &Place) -> Vec<(&'static str, String)> {
    vec![
        ("oldest", "Keep the oldest".to_owned()),
        ("newest", "Keep the newest".to_owned()),
        ("shortest", "Keep the shortest path".to_owned()),
        ("folder", format!("Keep the copies in {folder}")),
        ("name", "Keep the first by name".to_owned()),
    ]
}

fn rule_of(id: &str, folder: &Place) -> Option<KeepRule> {
    Some(match id {
        "oldest" => KeepRule::Oldest,
        "newest" => KeepRule::Newest,
        "shortest" => KeepRule::ShortestPath,
        "folder" => KeepRule::InFolder(folder.clone()),
        "name" => KeepRule::FirstByName,
        _ => return None,
    })
}

/// The groups list's action rows, by id, the trash first.
const TRASH: &str = "trash";
const LINK_HARD: &str = "hard";
const LINK_SYMBOLIC: &str = "symbolic";
const FOR_GOOD: &str = "for-good";

/// The scope list's row of the marks kept after Escape.
const LAST_SEARCH: &str = "last";

/// The groups list's row of a kind of link.
fn link_row(kind: LinkKind) -> &'static str {
    if kind == LinkKind::Symbolic {
        LINK_SYMBOLIC
    } else {
        LINK_HARD
    }
}

/// A row id with a number after its letter: "g2" is group 2.
fn numbered(row: &str, letter: char) -> Option<usize> {
    row.strip_prefix(letter)?.parse().ok()
}

fn with_focus(mut list: ListModel, focus: Option<&str>) -> ListModel {
    if let Some(id) = focus {
        list.focus_id(id);
    }
    list
}

impl App {
    /// The duplicates commands; `None` for any other.
    pub(super) fn dups_dispatch(&mut self, command: &Command) -> Option<Vec<Effect>> {
        let action = route(&command.id)?;
        Some(match action {
            Do::Find => self.find_duplicates(command),
            Do::Keep => self.keep_copies(command),
            Do::Link => self.link_duplicates(command),
            Do::DeleteForGood => self.delete_duplicates_for_good(command),
        })
    }

    /// The groups and their marks of the open groups list, or of the
    /// copies list on top of it; `None` when neither is on top.
    fn open_dups_view(&self) -> Option<DupView> {
        match self.opens.last().map(|open| &open.purpose) {
            Some(Purpose::Organize(wants)) => match wants.as_ref() {
                Wants::Dups(DupsWants::Groups(view) | DupsWants::Members { view, .. }) => {
                    Some((**view).clone())
                }
                _ => None,
            },
            _ => None,
        }
    }

    /// Link duplicates: the marked copies replaced with links to the ones
    /// kept, after a byte-for-byte reread (alpha 6, lane FA; rulings R12,
    /// R15). With the groups open, which kind of link, hard links first.
    fn link_duplicates(&mut self, _command: &Command) -> Vec<Effect> {
        let Some(view) = self.open_dups_view() else {
            return vec![self.say(Message::info(NO_GROUPS_OPEN))];
        };
        let mut effects = self.close_top();
        effects.extend(self.show_link_kinds(view));
        effects
    }

    /// Delete copies for good: the marked copies, after the engine's
    /// listing and behind the typed count (alpha 6, lane FA).
    fn delete_duplicates_for_good(&mut self, _command: &Command) -> Vec<Effect> {
        let Some(view) = self.open_dups_view() else {
            return vec![self.say(Message::info(NO_GROUPS_OPEN))];
        };
        let mut effects = self.close_top();
        effects.extend(self.for_good_start(view));
        effects
    }

    /// The two kinds of link, hard links first.
    fn show_link_kinds(&mut self, view: DupView) -> Vec<Effect> {
        let rows = vec![
            ListRow::new(LINK_HARD, "Hard links"),
            ListRow::new(LINK_SYMBOLIC, "Symbolic links"),
        ];
        let mut list = ListModel::new(LINK_KIND_TITLE).with_rows(rows);
        list.set_help(
            "A hard link is the kept file under a second name, on the same drive. A symbolic link points to the kept file. Enter plans it and asks first; Escape links nothing.",
        );
        self.open_organize(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::ACCEPT),
            },
            Wants::Dups(DupsWants::LinkKind(Box::new(view))),
        )
    }

    /// A planning job of this lane: begun in the Jobs list and said.
    fn begin_dups_planning(&mut self, line: String) -> (JobId, Vec<Effect>) {
        let job = self.next_job_id();
        let now = self.now();
        self.jobs
            .begin(job, JobKind::FindDuplicates, line.clone(), now);
        (
            job,
            vec![
                Effect::Redraw(Redraw::JobsLine),
                self.say(Message::info(format!("{line}."))),
            ],
        )
    }

    /// A link chosen: the engine plans it, as a job; the question
    /// follows. Nothing marked plans nothing.
    fn link_start(&mut self, view: DupView, kind: LinkKind) -> Vec<Effect> {
        let (files, _) = view.marked_totals();
        let row = link_row(kind);
        if files == 0 {
            return self.show_groups(view, Some(row), Some(Message::info(NOTHING_MARKED)));
        }
        let line = format!(
            "Checking {} before the link",
            count(files as u64, "copy", "copies")
        );
        let (job, effects) = self.begin_dups_planning(line);
        let plan_job = self.next_job_id();
        self.request(Request::Duplicates(Box::new(DupsAsk::Link {
            job,
            plan_job,
            kind,
            view: Box::new(view),
        })));
        effects
    }

    /// Delete for good chosen: the engine's preview lists what would go,
    /// as a job. Nothing marked asks nothing.
    fn for_good_start(&mut self, view: DupView) -> Vec<Effect> {
        let (files, _) = view.marked_totals();
        if files == 0 {
            return self.show_groups(view, Some(FOR_GOOD), Some(Message::info(NOTHING_MARKED)));
        }
        let line = format!(
            "Checking {} to delete for good",
            count(files as u64, "copy", "copies")
        );
        let (job, effects) = self.begin_dups_planning(line);
        self.request(Request::Duplicates(Box::new(DupsAsk::Preview {
            job,
            view: Box::new(view),
        })));
        effects
    }

    /// The engine's link plan: its question, on No, with what was left
    /// out first; or why there is nothing to link.
    fn dups_linked(
        &mut self,
        job: JobId,
        kind: LinkKind,
        view: DupView,
        result: Result<Box<ActPlan>, OpsError>,
    ) -> Vec<Effect> {
        let mut effects = vec![Effect::Redraw(Redraw::JobsLine)];
        let row = link_row(kind);
        let act = match result {
            Ok(act) => act,
            Err(error) => {
                let cancelled = matches!(error, OpsError::Vfs(VfsError::Cancelled));
                let line = if cancelled {
                    format!("Check cancelled. {NOTHING_LINKED}")
                } else {
                    format!("{error}. {NOTHING_LINKED}")
                };
                self.finish_dups_job(job, &line, 0, cancelled);
                effects.extend(self.show_groups(view, Some(row), Some(Message::warning(line))));
                return effects;
            }
        };
        let left = act.left_out_lines();
        let copies = act.copies();
        let summary = link_question(copies);
        self.finish_dups_job(job, &summary, copies as u64, false);
        if copies == 0 {
            let mut line = left.join(". ");
            if !line.is_empty() {
                line.push_str(". ");
            }
            line.push_str(NOTHING_LINKED);
            effects.extend(self.show_groups(view, Some(row), Some(Message::warning(line))));
            return effects;
        }
        if let Err(line) = check_act_plan(&act.plan, &view.selection()) {
            let line = format!("{line}. {NOTHING_LINKED}");
            effects.extend(self.show_groups(view, Some(row), Some(Message::warning(line))));
            return effects;
        }
        let mut listing = left;
        listing.extend(act.plan.listing());
        let question = with_default_no(Message::new(
            format!("{summary} y or n"),
            Importance::High,
            MessageKind::Question,
        ));
        effects.extend(self.open_organize(
            Dialog::Confirm {
                question,
                listing,
                on_yes: Command::new(ids::YES),
            },
            Wants::Dups(DupsWants::Link {
                view: Box::new(view),
                kind,
                plan: Box::new(act.plan),
            }),
        ));
        effects
    }

    /// The engine's preview of a delete for good: the question that lists
    /// each copy by name, on No; or why there is nothing to delete.
    fn dups_previewed(
        &mut self,
        job: JobId,
        view: DupView,
        result: Result<crate::dups_ui::DeletePreview, OpsError>,
    ) -> Vec<Effect> {
        let mut effects = vec![Effect::Redraw(Redraw::JobsLine)];
        let (listed, left) = match result {
            Ok(preview) => preview,
            Err(error) => {
                let cancelled = matches!(error, OpsError::Vfs(VfsError::Cancelled));
                let line = if cancelled {
                    format!("Check cancelled. {NOTHING_DELETED}")
                } else {
                    format!("{error}. {NOTHING_DELETED}")
                };
                self.finish_dups_job(job, &line, 0, cancelled);
                effects.extend(self.show_groups(
                    view,
                    Some(FOR_GOOD),
                    Some(Message::warning(line)),
                ));
                return effects;
            }
        };
        let left: Vec<String> = left.into_iter().map(|row| row.why).collect();
        let summary = for_good_question(listed.len());
        self.finish_dups_job(job, &summary, listed.len() as u64, false);
        if listed.is_empty() {
            let mut line = left.join(". ");
            if !line.is_empty() {
                line.push_str(". ");
            }
            line.push_str(NOTHING_DELETED);
            effects.extend(self.show_groups(view, Some(FOR_GOOD), Some(Message::warning(line))));
            return effects;
        }
        let mut listing = left;
        listing.extend(
            listed
                .iter()
                .map(|(marked, kept)| for_good_row(marked, kept)),
        );
        listing.push("No undo: the files do not go to the trash.".to_owned());
        let question = with_default_no(Message::new(
            format!("{summary} y or n"),
            Importance::High,
            MessageKind::Question,
        ));
        effects.extend(self.open_organize(
            Dialog::Confirm {
                question,
                listing,
                on_yes: Command::new(ids::YES),
            },
            Wants::Dups(DupsWants::ForGood {
                view: Box::new(view),
                listed,
            }),
        ));
        effects
    }

    /// Yes to the delete for good's question: the field for the typed
    /// count, plain, with no list.
    fn for_good_count(&mut self, view: DupView, listed: Vec<(Place, Place)>) -> Vec<Effect> {
        let field = EntryField::new(for_good_label(listed.len()), CompletionSource::None);
        self.open_organize(
            Dialog::edit(field),
            Wants::Dups(DupsWants::ForGoodCount {
                view: Box::new(view),
                listed,
            }),
        )
    }

    /// The count typed: the app's own check first, before any engine
    /// call; only the preview's own count plans the delete, with the
    /// number as typed.
    fn for_good_typed(
        &mut self,
        view: DupView,
        listed: Vec<(Place, Place)>,
        text: &str,
    ) -> Vec<Effect> {
        let mut effects = self.close_top();
        let checked = typed_count(text).map_err(str::to_owned).and_then(|typed| {
            if typed == listed.len() as u64 {
                Ok(typed)
            } else {
                Err(typed_wrong(typed))
            }
        });
        let typed = match checked {
            Ok(typed) => typed,
            Err(line) => {
                effects.extend(self.show_groups(view, Some(FOR_GOOD), Some(Message::info(line))));
                return effects;
            }
        };
        // The number as the owner typed it reaches the engine.
        let line = format!(
            "Checking {} to delete for good",
            count(typed, "copy", "copies")
        );
        let (job, said) = self.begin_dups_planning(line);
        effects.extend(said);
        let plan_job = self.next_job_id();
        self.request(Request::Duplicates(Box::new(DupsAsk::DeleteForGood {
            job,
            plan_job,
            typed,
            listed,
            view: Box::new(view),
        })));
        effects
    }

    /// The delete for good's plan: run only when it removes exactly the
    /// places listed and keeps every kept copy; otherwise nothing runs,
    /// said in one line, and the groups come back. Nothing is retried by
    /// itself.
    fn dups_deleting(
        &mut self,
        job: JobId,
        listed: Vec<(Place, Place)>,
        view: DupView,
        result: Result<Box<ActPlan>, OpsError>,
    ) -> Vec<Effect> {
        let mut effects = vec![Effect::Redraw(Redraw::JobsLine)];
        let refused = match &result {
            Err(OpsError::Vfs(VfsError::Cancelled)) => {
                Some(format!("Check cancelled. {NOTHING_DELETED}"))
            }
            Err(error) => Some(format!("{error}. {NOTHING_DELETED}")),
            Ok(act) => for_good_plan_check(&act.plan, &listed, &view.selection()).err(),
        };
        let cancelled = matches!(result, Err(OpsError::Vfs(VfsError::Cancelled)));
        if let Some(line) = refused {
            self.finish_dups_job(job, &line, 0, cancelled);
            effects.extend(self.show_groups(view, Some(FOR_GOOD), Some(Message::warning(line))));
            return effects;
        }
        let Ok(act) = result else {
            return effects;
        };
        let summary = for_good_question(listed.len());
        self.finish_dups_job(job, &summary, listed.len() as u64, false);
        effects.extend(self.run_dups_act(&view, DupAct::DeleteForGood, act.plan));
        effects
    }

    /// Runs a plan of duplicates exactly as listed: the marks kept after
    /// Escape are dropped, the job is noted for its result words, and the
    /// panel it was asked from is the one read again.
    fn run_dups_act(&mut self, view: &DupView, act: DupAct, plan: Plan) -> Vec<Effect> {
        self.dups.kept = None;
        let places: Vec<Place> = act_pairs(&plan).into_iter().map(|(p, _)| p).collect();
        self.dups.runs.insert(
            plan.job,
            ActRun {
                act,
                copies: plan.steps.len(),
                sizes: view.sizes_of(&places),
            },
        );
        self.flows.insert(
            plan.job,
            Flow {
                side: view.setup.side,
                note: None,
                then: Then::Report,
                confirm: false,
                kind: JobKind::Deduplicate,
            },
        );
        self.run_plan(plan)
    }

    /// The result lines of a job of duplicates that just ended, said in
    /// place of the report's summary (called from the shared
    /// `job_finished`, ruling R29): the line names the act, then each
    /// cause of the copies not done once, its count first. `None` for any
    /// other job.
    // The call in the shared `job_finished` is lane LF1's, joined to this
    // function at the merge.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn dups_job_lines(
        &mut self,
        report: &diroxide_ops::JobReport,
    ) -> Option<Vec<String>> {
        if report.kind != JobKind::Deduplicate {
            return None;
        }
        let run = self.dups.runs.remove(&report.job)?;
        let bytes = run
            .sizes
            .iter()
            .filter(|(place, _)| report.done.contains(place))
            .map(|(_, bytes)| *bytes)
            .sum();
        let mut not_done = report.failed.clone();
        not_done.extend(report.skipped.iter().cloned());
        Some(act_result_lines(
            run.act,
            run.copies,
            report.done.len(),
            bytes,
            report.cancelled,
            &not_done,
            &report.warnings,
        ))
    }

    /// Find duplicates: where to look, a list.
    fn find_duplicates(&mut self, _command: &Command) -> Vec<Effect> {
        let side = self.active;
        let here = self.panel(side).place().clone();
        let there = self.panel(side.other()).place().clone();
        let marked = self.panel(side).list().selected_count();
        let mut rows = Vec::new();
        if marked > 0 {
            rows.push(ListRow::new(
                DupScope::Marked.id(),
                format!("Marked: {}", count(marked as u64, "entry", "entries")),
            ));
        }
        rows.push(ListRow::new(
            DupScope::ThisFolder.id(),
            format!("This folder: {here}"),
        ));
        if there != here {
            rows.push(ListRow::new(
                DupScope::BothPanels.id(),
                format!(
                    "Both panels: {} and {}",
                    crate::panel::place_leaf(&here),
                    crate::panel::place_leaf(&there)
                ),
            ));
        }
        rows.push(ListRow::new(
            DupScope::Collection(String::new()).id(),
            IN_A_COLLECTION,
        ));
        // The marks kept after Escape come back only here, as the groups
        // list, so every mark is shown before any action row is reached.
        if let Some(view) = &self.dups.kept {
            rows.push(ListRow::new(LAST_SEARCH, last_search_row(view)));
        }
        let mut list = ListModel::new(SCOPE_TITLE).with_rows(rows);
        list.set_help(
            "Where Find duplicates looks: every folder below it is searched too. Enter goes on to the options; Escape searches nothing.",
        );
        self.open_organize(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::ACCEPT),
            },
            Wants::Dups(DupsWants::Scope { side }),
        )
    }

    /// The setup a scope starts from: the places it names, the settings'
    /// options.
    fn dups_setup(&self, side: Side, scope: DupScope) -> Option<DupSetup> {
        let here = self.panel(side).place().clone();
        let roots = match scope {
            DupScope::ThisFolder => vec![here],
            DupScope::BothPanels => vec![here, self.panel(side.other()).place().clone()],
            // The items come from the runtime, set by the caller.
            DupScope::Collection(_) => vec![here],
            DupScope::Marked => {
                let names: Vec<String> = self
                    .panel(side)
                    .list()
                    .selected_ids()
                    .into_iter()
                    .map(str::to_owned)
                    .collect();
                names.iter().filter_map(|n| here.join(n).ok()).collect()
            }
        };
        if roots.is_empty() {
            return None;
        }
        use diroxide_config::settings::DupHidden;
        let hidden = match self.settings.duplicates.hidden {
            DupHidden::Panel => self.panel(side).shows_hidden(),
            DupHidden::Include => true,
            DupHidden::LeaveOut => false,
        };
        let interval_ms = if self.screen_reader {
            self.settings.progress_interval_seconds.saturating_mul(1000)
        } else {
            1000
        }
        .max(250);
        Some(DupSetup {
            side,
            scope,
            roots,
            least: 0,
            byte_compare: false,
            hidden,
            ask_above: Some(
                self.settings
                    .duplicates
                    .ask_above_gb
                    .saturating_mul(1_000_000_000),
            ),
            interval_ms,
            cache: self.settings.duplicates.hash_cache,
        })
    }

    /// The options list, the focus on `focus`, saying `message` or the
    /// list's name.
    fn show_dups_options(
        &mut self,
        setup: DupSetup,
        focus: Option<&str>,
        message: Option<Message>,
    ) -> Vec<Effect> {
        let rows = setup
            .option_rows()
            .into_iter()
            .map(|(id, words)| ListRow::new(id, words))
            .collect();
        let mut list = ListModel::new(OPTIONS_TITLE).with_rows(rows);
        list.set_help(
            "Enter on Find now starts the search; Enter on an option changes it. Escape searches nothing.",
        );
        let list = with_focus(list, focus);
        let dialog = Dialog::Choose {
            list,
            on_enter: Command::new(ids::ACCEPT),
        };
        let wants = Wants::Dups(DupsWants::Options(Box::new(setup)));
        match message {
            Some(message) => {
                self.open_dialog_saying(dialog, Purpose::Organize(Box::new(wants)), message)
            }
            None => self.open_organize(dialog, wants),
        }
    }

    /// Enter on an option: Find now starts; another changes and is said.
    fn dups_option(&mut self, mut setup: DupSetup, row: &str) -> Vec<Effect> {
        let mut effects = self.close_top();
        match row {
            "find" => {
                effects.extend(self.start_dups(setup));
                return effects;
            }
            "least" => setup.least = (setup.least + 1) % LEAST_SIZES.len(),
            "bytes" => setup.byte_compare = !setup.byte_compare,
            "hidden" => setup.hidden = !setup.hidden,
            "cache" => setup.cache = !setup.cache,
            _ => {}
        }
        let said = setup
            .option_rows()
            .into_iter()
            .find(|(id, _)| *id == row)
            .map(|(_, words)| words)
            .unwrap_or_default();
        effects.extend(self.show_dups_options(setup, Some(row), Some(Message::status(said))));
        effects
    }

    /// The search, as a job.
    fn start_dups(&mut self, setup: DupSetup) -> Vec<Effect> {
        // A new search drops the marks kept after Escape.
        self.dups.kept = None;
        let job = self.next_job_id();
        let line = setup.start_line();
        let now = self.now();
        self.jobs
            .begin(job, JobKind::FindDuplicates, line.clone(), now);
        self.request(Request::Duplicates(Box::new(DupsAsk::Find {
            job,
            setup: Box::new(setup),
        })));
        // Said with its period, so a live region does not run it into
        // the count line (lane AS); the jobs line keeps none.
        vec![
            Effect::Redraw(Redraw::JobsLine),
            self.say(Message::info(format!("{line}."))),
        ]
    }

    /// The groups list, the focus on `focus`, saying `message` or the
    /// list's name and the focused row.
    fn show_groups(
        &mut self,
        view: DupView,
        focus: Option<&str>,
        message: Option<Message>,
    ) -> Vec<Effect> {
        let mut rows: Vec<ListRow> = (0..view.result.groups.len())
            .filter_map(|at| {
                let (row, marks) = view.group_row(at)?;
                Some(ListRow::new(format!("g{at}"), row).with_details([marks]))
            })
            .collect();
        // The four actions after the keep rules, the trash first: no
        // setting and no remembered choice changes this order.
        rows.push(ListRow::new("keep", RULES_TITLE));
        rows.push(ListRow::new(TRASH, TRASH_ROW).with_details([view.trash_details()]));
        rows.push(ListRow::new(LINK_HARD, HARD_ROW));
        rows.push(ListRow::new(LINK_SYMBOLIC, SYMBOLIC_ROW));
        rows.push(ListRow::new(FOR_GOOD, FOR_GOOD_ROW));
        let mut list = ListModel::new(view.title()).with_rows(rows);
        list.set_help(
            "Enter on a group lists its copies, where Enter marks or keeps one. Choose copies to keep marks all but one in each group. Moving the marked to the trash can be undone. Links and delete for good list what they do and ask first; delete for good has no undo. One copy of each group always stays.",
        );
        let list = with_focus(list, focus);
        let dialog = Dialog::Choose {
            list,
            on_enter: Command::new(ids::ACCEPT),
        };
        let wants = Wants::Dups(DupsWants::Groups(Box::new(view)));
        match message {
            Some(message) => {
                self.open_dialog_saying(dialog, Purpose::Organize(Box::new(wants)), message)
            }
            None => self.open_organize(dialog, wants),
        }
    }

    /// One group's copies, the focus on `focus`, saying `message` or the
    /// list's name and the focused row.
    fn show_members(
        &mut self,
        view: DupView,
        group: usize,
        focus: Option<&str>,
        message: Option<Message>,
    ) -> Vec<Effect> {
        let files = view
            .result
            .groups
            .get(group)
            .map(|g| g.files.len())
            .unwrap_or_default();
        let mut rows: Vec<ListRow> = (0..files)
            .filter_map(|file| {
                Some(ListRow::new(
                    format!("m{file}"),
                    view.member_row(group, file)?,
                ))
            })
            .collect();
        rows.push(ListRow::new("show", "Show these in the results list"));
        let mut list = ListModel::new(view.members_title(group)).with_rows(rows);
        list.set_help(
            "Enter on a copy marks it for the trash or keeps it; one copy always stays. Escape goes back to the groups.",
        );
        let list = with_focus(list, focus);
        let dialog = Dialog::Choose {
            list,
            on_enter: Command::new(ids::ACCEPT),
        };
        let wants = Wants::Dups(DupsWants::Members {
            view: Box::new(view),
            group,
        });
        match message {
            Some(message) => {
                self.open_dialog_saying(dialog, Purpose::Organize(Box::new(wants)), message)
            }
            None => self.open_organize(dialog, wants),
        }
    }

    /// The keep rules over the groups, the oldest first.
    fn show_dup_rules(&mut self, view: DupView) -> Vec<Effect> {
        let folder = self.panel(view.setup.side).place().clone();
        let rows = rule_rows(&folder)
            .into_iter()
            .map(|(id, words)| ListRow::new(id, words))
            .collect();
        let mut list = ListModel::new(RULES_TITLE).with_rows(rows);
        list.set_help(
            "Each rule keeps one copy in every group and marks the rest; a tie goes to the shortest path. A group a rule cannot decide is left alone and said.",
        );
        self.open_organize(
            Dialog::Choose {
                list,
                on_enter: Command::new(ids::ACCEPT),
            },
            Wants::Dups(DupsWants::Rules(Box::new(view))),
        )
    }

    /// Choose copies to keep: the keep rules over the open groups.
    fn keep_copies(&mut self, _command: &Command) -> Vec<Effect> {
        let view = match self.opens.last().map(|open| &open.purpose) {
            Some(Purpose::Organize(wants)) => match wants.as_ref() {
                Wants::Dups(DupsWants::Groups(view) | DupsWants::Members { view, .. }) => {
                    Some((**view).clone())
                }
                _ => None,
            },
            _ => None,
        };
        let Some(view) = view else {
            return vec![self.say(Message::info(NO_GROUPS_OPEN))];
        };
        let mut effects = self.close_top();
        effects.extend(self.show_dup_rules(view));
        effects
    }

    /// A rule chosen: it marks, says what it did, and the groups come
    /// back with their marks.
    fn rule_chosen(&mut self, mut view: DupView, row: &str) -> Vec<Effect> {
        let folder = self.panel(view.setup.side).place().clone();
        let Some(rule) = rule_of(row, &folder) else {
            return Vec::new();
        };
        let mut effects = self.close_top();
        let chosen = view.apply(&rule);
        let mut line = chosen.summary();
        if let Some(first) = chosen.left_alone_lines().first() {
            line.push(' ');
            line.push_str(first);
            line.push('.');
        }
        effects.extend(self.show_groups(view, Some(TRASH), Some(Message::done(line))));
        effects
    }

    /// Enter on a copy: its mark changes, or the refusal is said.
    fn member_chosen(&mut self, mut view: DupView, group: usize, row: &str) -> Vec<Effect> {
        let mut effects = self.close_top();
        if row == "show" {
            effects.extend(self.show_members(view.clone(), group, Some("show"), None));
            effects.extend(self.show_group_list(&view, group));
            return effects;
        }
        let Some(file) = numbered(row, 'm') else {
            effects.extend(self.show_members(view, group, None, None));
            return effects;
        };
        let message = match view.toggle(group, file) {
            Ok(line) => Message::status(line),
            Err(refusal) => Message::warning(refusal),
        };
        effects.extend(self.show_members(view, group, Some(row), Some(message)));
        effects
    }

    /// A key in a duplicates list (lane AS): Space on a copy changes its
    /// mark as Enter does, and the copy's new words are said once; `None`
    /// for any other key or list.
    pub(super) fn dups_key(&mut self, wants: &DupsWants, key: &Key) -> Option<Vec<Effect>> {
        let DupsWants::Members { view, group } = wants else {
            return None;
        };
        if key.code != KeyCode::Char(' ') || !key.mods.is_empty() {
            return None;
        }
        let row = self.top_row_id()?;
        numbered(&row, 'm')?;
        Some(self.member_chosen((**view).clone(), *group, &row))
    }

    /// A group's copies in the results lister, each with its mark after
    /// its name; the copies list waits under it.
    fn show_group_list(&mut self, view: &DupView, group: usize) -> Vec<Effect> {
        let Some(found) = view.result.groups.get(group) else {
            return Vec::new();
        };
        let mut hits = Vec::new();
        let mut notes = Vec::new();
        for (file, member) in found.files.iter().enumerate() {
            let Some(entry) = view.seen(&member.place) else {
                continue;
            };
            hits.push(SearchHit::new(member.place.clone(), entry));
            let word = if view.is_marked(group, file) {
                "marked"
            } else {
                "kept"
            };
            notes.push((member.place.clone(), word.to_owned()));
        }
        let title = view.members_title(group);
        let (effects, _) = self.open_list(ListOpen {
            kind: ListKind::DuplicateGroup,
            side: view.setup.side,
            title: title.clone(),
            root: None,
            hits,
            gone: Vec::new(),
            notes,
            start: format!("{title}, duplicates"),
            streaming: false,
        });
        effects
    }

    /// Trash the marked: the engine reads every keeper and every marked
    /// copy again first, as a job.
    fn trash_marked(&mut self, view: DupView) -> Vec<Effect> {
        let (files, _) = view.marked_totals();
        if files == 0 {
            return self.show_groups(view, Some("keep"), Some(Message::info(NOTHING_MARKED)));
        }
        let job = self.next_job_id();
        let line = format!("Checking {} again", count(files as u64, "copy", "copies"));
        let now = self.now();
        self.jobs
            .begin(job, JobKind::FindDuplicates, line.clone(), now);
        self.request(Request::Duplicates(Box::new(DupsAsk::Recheck {
            job,
            view: Box::new(view),
        })));
        vec![
            Effect::Redraw(Redraw::JobsLine),
            self.say(Message::info(format!("{line}."))),
        ]
    }

    /// Enter or a typed answer in one of these dialogs.
    pub(super) fn dups_accept(
        &mut self,
        wants: DupsWants,
        row: Option<String>,
        text: &str,
    ) -> Vec<Effect> {
        // The typed count comes with no row: its text is the answer.
        if let DupsWants::ForGoodCount { view, listed } = wants {
            return self.for_good_typed(*view, listed, text);
        }
        let Some(row) = row else {
            return Vec::new();
        };
        match wants {
            DupsWants::Scope { side } => {
                if row == LAST_SEARCH {
                    let mut effects = self.close_top();
                    match self.dups.kept.take() {
                        Some(view) => effects.extend(self.show_groups(view, None, None)),
                        None => effects.push(self.say(Message::info(NO_GROUPS_OPEN))),
                    }
                    return effects;
                }
                if row == DupScope::Collection(String::new()).id() {
                    let mut effects = self.close_top();
                    self.lists_ask(crate::lists::ListsAsk::Collections {
                        side,
                        purpose: crate::lists::ListPurpose::Duplicates,
                    });
                    effects.push(Effect::Redraw(Redraw::All));
                    return effects;
                }
                let Some(scope) = DupScope::from_id(&row) else {
                    return Vec::new();
                };
                let mut effects = self.close_top();
                match self.dups_setup(side, scope) {
                    Some(setup) => effects.extend(self.show_dups_options(setup, None, None)),
                    None => effects.push(self.say(Message::info(NOTHING_SEARCHED))),
                }
                effects
            }
            DupsWants::Options(setup) => self.dups_option(*setup, &row),
            DupsWants::Groups(view) => {
                let mut effects = self.close_top();
                match row.as_str() {
                    "keep" => effects.extend(self.show_dup_rules(*view)),
                    TRASH => effects.extend(self.trash_marked(*view)),
                    LINK_HARD => effects.extend(self.link_start(*view, LinkKind::Hard)),
                    LINK_SYMBOLIC => effects.extend(self.link_start(*view, LinkKind::Symbolic)),
                    FOR_GOOD => effects.extend(self.for_good_start(*view)),
                    _ => match numbered(&row, 'g') {
                        Some(group) => effects.extend(self.show_members(*view, group, None, None)),
                        None => effects.extend(self.show_groups(*view, None, None)),
                    },
                }
                effects
            }
            DupsWants::Members { view, group } => self.member_chosen(*view, group, &row),
            DupsWants::Rules(view) => self.rule_chosen(*view, &row),
            DupsWants::LinkKind(view) => {
                let kind = match row.as_str() {
                    LINK_HARD => LinkKind::Hard,
                    LINK_SYMBOLIC => LinkKind::Symbolic,
                    _ => return Vec::new(),
                };
                let mut effects = self.close_top();
                effects.extend(self.link_start(*view, kind));
                effects
            }
            DupsWants::Estimate { .. }
            | DupsWants::Trash { .. }
            | DupsWants::Link { .. }
            | DupsWants::ForGood { .. }
            | DupsWants::ForGoodCount { .. } => self.dialog_escape(),
        }
    }

    /// Yes to one of these questions: the large read searches again
    /// without its limit; the trash's plan runs as one job.
    pub(super) fn dups_yes(&mut self, wants: DupsWants) -> Vec<Effect> {
        match wants {
            // The waiting search goes on from where it stopped.
            DupsWants::Estimate { job, setup } => {
                if self.jobs.kind_of(job).is_none() {
                    return vec![self.say(Message::info(SEARCH_ENDED))];
                }
                self.request(Request::Duplicates(Box::new(DupsAsk::Answer {
                    job,
                    yes: true,
                })));
                let line = setup.start_line();
                self.jobs.update(job, line.clone());
                vec![
                    Effect::Redraw(Redraw::JobsLine),
                    self.say(Message::status(format!("{line}."))),
                ]
            }
            DupsWants::Link { view, kind, plan } => {
                self.run_dups_act(&view, DupAct::Link(kind), *plan)
            }
            DupsWants::ForGood { view, listed } => self.for_good_count(*view, listed),
            DupsWants::Trash { view, plan } => {
                // A job of duplicates starts: the marks kept after
                // Escape are dropped whole.
                self.dups.kept = None;
                // The rechecked plan's bytes: a group refused at the
                // recheck is not counted.
                let bytes = plan.facts.bytes;
                self.flows.insert(
                    plan.job,
                    Flow {
                        side: view.setup.side,
                        note: None,
                        then: Then::Freed(bytes),
                        confirm: false,
                        kind: JobKind::Trash,
                    },
                );
                self.run_plan(*plan)
            }
            _ => Vec::new(),
        }
    }

    /// Escape on one of these dialogs, after it closed: a list of the
    /// groups' own goes back to the groups; the first steps search
    /// nothing.
    pub(super) fn dups_escape(&mut self, wants: DupsWants) -> Vec<Effect> {
        match wants {
            DupsWants::Scope { .. } | DupsWants::Options(_) => {
                vec![self.say(Message::info(NOTHING_SEARCHED))]
            }
            // The waiting search hears No and ends; its end says so.
            DupsWants::Estimate { job, .. } => {
                self.request(Request::Duplicates(Box::new(DupsAsk::Answer {
                    job,
                    yes: false,
                })));
                Vec::new()
            }
            // The marks are kept for the session, and come back only as
            // a row of Find duplicates (safety rule 8).
            DupsWants::Groups(view) => {
                self.dups.kept = Some(*view);
                Vec::new()
            }
            DupsWants::Members { view, group } => {
                let focus = format!("g{group}");
                self.show_groups(*view, Some(&focus), None)
            }
            DupsWants::Rules(view) => {
                self.show_groups(*view, Some("keep"), Some(Message::info(MARKS_UNCHANGED)))
            }
            DupsWants::Trash { view, .. } => {
                self.show_groups(*view, Some(TRASH), Some(Message::info(NOTHING_TRASHED)))
            }
            DupsWants::LinkKind(view) => {
                self.show_groups(*view, Some(LINK_HARD), Some(Message::info(NOTHING_LINKED)))
            }
            DupsWants::Link { view, kind, .. } => self.show_groups(
                *view,
                Some(link_row(kind)),
                Some(Message::info(NOTHING_LINKED)),
            ),
            DupsWants::ForGood { view, .. } | DupsWants::ForGoodCount { view, .. } => {
                self.show_groups(*view, Some(FOR_GOOD), Some(Message::info(NOTHING_DELETED)))
            }
        }
    }

    /// What the runtime answered a [`DupsAsk`].
    pub(super) fn dups_note(&mut self, note: DupsNote) -> Vec<Effect> {
        match note {
            DupsNote::Progress { job, progress } => {
                if self.jobs.kind_of(job).is_none() {
                    return Vec::new();
                }
                let line = progress_line(&progress);
                self.jobs.update(job, line.clone());
                let mut effects = vec![Effect::Redraw(Redraw::JobsLine)];
                if self.jobs.front() == Some(job) {
                    effects.push(Effect::Announce(Message::progress(line)));
                }
                effects
            }
            DupsNote::Found {
                job,
                setup,
                result,
                hidden_left_out,
                warnings,
            } => self.dups_found(job, *setup, result, hidden_left_out, warnings),
            DupsNote::Asked {
                job,
                setup,
                estimate,
            } => self.dups_asked(job, *setup, &estimate),
            DupsNote::CollectionRoots {
                side,
                name,
                roots,
                gone,
                problem,
            } => self.dups_collection_found(side, name, roots, gone, problem),
            DupsNote::Rechecked { job, view, result } => self.dups_rechecked(job, *view, result),
            DupsNote::Linked {
                job,
                kind,
                view,
                result,
            } => self.dups_linked(job, kind, *view, result),
            DupsNote::Previewed { job, view, result } => self.dups_previewed(job, *view, result),
            DupsNote::Deleting {
                job,
                listed,
                view,
                result,
            } => self.dups_deleting(job, listed, *view, result),
        }
    }

    /// A search waits on its large-read question: the jobs line says it
    /// waits, and the question opens on No. Losing the question without
    /// an answer leaves the search waiting; Cancel in the Jobs list ends
    /// it.
    fn dups_asked(&mut self, job: JobId, setup: DupSetup, estimate: &DupEstimate) -> Vec<Effect> {
        if self.jobs.kind_of(job).is_none() {
            self.request(Request::Duplicates(Box::new(DupsAsk::Answer {
                job,
                yes: false,
            })));
            return Vec::new();
        }
        self.jobs.update(job, WAITING.to_owned());
        let question = Message::new(estimate.question(), Importance::High, MessageKind::Question);
        let mut effects = vec![Effect::Redraw(Redraw::JobsLine)];
        effects.extend(self.open_organize(
            Dialog::Confirm {
                question,
                listing: vec![format!("Looks in {}", setup.where_words())],
                on_yes: Command::new(ids::YES),
            },
            Wants::Dups(DupsWants::Estimate {
                job,
                setup: Box::new(setup),
            }),
        ));
        effects
    }

    /// A collection's items for a search: the options open over the
    /// items there, the gone ones said; with none there, nothing is
    /// searched.
    fn dups_collection_found(
        &mut self,
        side: Side,
        name: String,
        roots: Vec<Place>,
        gone: u64,
        problem: Option<String>,
    ) -> Vec<Effect> {
        if let Some(problem) = problem {
            return vec![self.say(Message::error(problem))];
        }
        if roots.is_empty() {
            let mut line = format!(
                "Nothing to search in {}.",
                diroxide_core::names::display_name(&name)
            );
            if gone > 0 {
                line = format!("{line} {}", gone_line(gone));
            }
            return vec![self.say(Message::info(line))];
        }
        let Some(mut setup) = self.dups_setup(side, DupScope::Collection(name)) else {
            return vec![self.say(Message::info(NOTHING_SEARCHED))];
        };
        setup.roots = roots;
        let message = (gone > 0).then(|| Message::info(gone_line(gone)));
        self.show_dups_options(setup, None, message)
    }

    /// The collections to search, from the runtime's list: Enter looks
    /// up the chosen one's items.
    pub(super) fn dups_collection_chosen(&mut self, side: Side, name: &str) -> Vec<Effect> {
        self.request(Request::Duplicates(Box::new(DupsAsk::CollectionRoots {
            side,
            name: name.to_owned(),
        })));
        Vec::new()
    }

    fn finish_dups_job(&mut self, job: JobId, summary: &str, done: u64, cancelled: bool) {
        self.jobs.finished(FinishedJob {
            job,
            kind: JobKind::FindDuplicates,
            summary: summary.to_owned(),
            done,
            cancelled,
            ..FinishedJob::default()
        });
    }

    /// A search ended: the groups, the question before a large read, or
    /// why it stopped.
    fn dups_found(
        &mut self,
        job: JobId,
        setup: DupSetup,
        result: Result<Box<diroxide_ops::dups::DupResult>, DupError>,
        hidden_left_out: u64,
        warnings: Vec<String>,
    ) -> Vec<Effect> {
        let mut effects = vec![Effect::Redraw(Redraw::JobsLine)];
        for warning in warnings {
            effects.push(self.say(Message::warning(warning)));
        }
        match result {
            Ok(result) => {
                let view = DupView::new(setup, *result, hidden_left_out);
                let line = view.start_line();
                self.finish_dups_job(job, &line, view.result.files_seen, false);
                if view.result.groups.is_empty() {
                    effects.push(self.say(Message::done(line)));
                } else {
                    effects.extend(self.show_groups(view, None, Some(Message::done(line))));
                }
            }
            // The owner's No, or a Cancel while the worker waited: the
            // search ends and asks nothing more (safety rule 9).
            Err(DupError::Declined(estimate)) => {
                let line = format!("Not read: {}", estimate_words(&estimate));
                self.finish_dups_job(job, &line, 0, false);
                if matches!(
                    self.organize_top(),
                    Some(Wants::Dups(DupsWants::Estimate { job: asked, .. })) if asked == job
                ) {
                    effects.extend(self.close_top());
                }
                effects.push(self.say(Message::info(NOTHING_SEARCHED)));
            }
            Err(error) => {
                let line = error.to_string();
                let cancelled = error == DupError::Cancelled;
                self.finish_dups_job(job, &line, 0, cancelled);
                let message = if cancelled {
                    Message::info(format!("{line}."))
                } else {
                    Message::error(format!("{line}."))
                };
                effects.push(self.say(message));
            }
        }
        effects
    }

    /// The check before the trash ended: the trash's plan under its
    /// question, or the groups again with what was held back.
    fn dups_rechecked(
        &mut self,
        job: JobId,
        view: DupView,
        result: Result<Rechecked, DupError>,
    ) -> Vec<Effect> {
        let mut effects = vec![Effect::Redraw(Redraw::JobsLine)];
        let checked = match result {
            Ok(checked) => checked,
            Err(error) => {
                let cancelled = error == DupError::Cancelled;
                let line = if cancelled {
                    "Check cancelled; nothing trashed.".to_owned()
                } else {
                    format!("Not trashed: {error}.")
                };
                self.finish_dups_job(job, &line, 0, cancelled);
                effects.extend(self.show_groups(view, Some("trash"), Some(Message::info(line))));
                return effects;
            }
        };
        let summary = checked.summary();
        self.finish_dups_job(job, &summary, checked.safe.len() as u64, false);
        let held: Vec<String> = checked.refused.iter().map(|r| r.line()).collect();
        if checked.safe.is_empty() {
            let mut line = format!("{summary}.");
            if let Some(first) = held.first() {
                line.push(' ');
                line.push_str(first);
                line.push('.');
            }
            effects.extend(self.show_groups(view, Some("trash"), Some(Message::warning(line))));
            return effects;
        }
        let bytes = view.bytes_of(&checked.safe);
        let plan_job = self.next_job_id();
        let steps = checked
            .safe
            .iter()
            .map(|place| Step::Trash {
                place: place.clone(),
            })
            .collect();
        let mut plan = Plan::new(plan_job, JobKind::Trash, steps, ConflictPolicy::Ask);
        plan.facts.items = checked.safe.len() as u64;
        plan.facts.files = checked.safe.len() as u64;
        plan.facts.bytes = bytes;
        plan.facts.counted = true;
        for place in &checked.safe {
            if let Some(entry) = view.seen(place) {
                plan.expected.insert(place.clone(), entry);
            }
        }
        let mut listing = vec![summary];
        listing.extend(held);
        listing.extend(plan.listing());
        let question = with_default_no(Message::new(
            trash_question(checked.safe.len(), bytes),
            Importance::High,
            MessageKind::Question,
        ));
        effects.extend(self.open_organize(
            Dialog::Confirm {
                question,
                listing,
                on_yes: Command::new(ids::YES),
            },
            Wants::Dups(DupsWants::Trash {
                view: Box::new(view),
                plan: Box::new(plan),
            }),
        ));
        effects
    }

    /// The result lines of a job of this lane's that just ended, said in
    /// place of the report's summary (called from the shared
    /// `job_finished`, ruling R29); `None` for any other job, and until
    /// lane FA fills it. A job that failed or was cancelled says so here
    /// or returns `None` for the report's own words.
    pub(super) fn dups_job_lines(
        &mut self,
        report: &diroxide_ops::JobReport,
    ) -> Option<Vec<String>> {
        let _ = report;
        None
    }
}

/// The app's check of a delete for good's plan before it runs (safety
/// rules 5 and 6): it removes exactly the places the preview listed, each
/// with the same kept copy, and never a kept copy; the line to say
/// otherwise.
fn for_good_plan_check(
    plan: &Plan,
    listed: &[(Place, Place)],
    selection: &diroxide_ops::dups::Selection,
) -> Result<(), String> {
    if act_pairs(plan) != listed {
        return Err(COPIES_CHANGED.to_owned());
    }
    check_act_plan(plan, selection).map_err(|line| {
        if line == crate::dups_ui::KEPT_WOULD_GO {
            line
        } else {
            format!("{line}. {NOTHING_DELETED}")
        }
    })
}

/// "8.0 GB in 1,204 files".
fn estimate_words(estimate: &DupEstimate) -> String {
    format!(
        "{} in {}",
        diroxide_core::format::human_size(estimate.bytes),
        count(estimate.files, "file", "files")
    )
}

#[cfg(test)]
mod act_tests;

#[cfg(test)]
mod gap_tests;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use diroxide_core::{FixedClock, Key, Timestamp, UtcOffset};

    use super::*;
    use crate::app::{AppEvent, AppOptions};
    use crate::dups_ui::ONE_COPY_MUST_STAY;
    use crate::runtime::Runtime;

    /// A folder of its own under the test's temporary folder: two copies
    /// of one text, one other text, and an empty file. Nothing a test does
    /// here reaches the trash.
    fn folder() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(dir.path().join("a.txt"), "hello world").unwrap();
        std::fs::write(sub.join("b.txt"), "hello world").unwrap();
        std::fs::write(dir.path().join("c.txt"), "something else").unwrap();
        std::fs::write(dir.path().join("e.txt"), "").unwrap();
        dir
    }

    fn started(dir: &std::path::Path) -> (App, Runtime) {
        let here = Place::parse(dir.to_str().unwrap()).unwrap();
        let mut options = AppOptions::new(here.clone(), here);
        options.clock = Arc::new(FixedClock::new(
            Timestamp::from_civil(2026, 11, 12, 16, 0, 0, UtcOffset::UTC).unwrap(),
            UtcOffset::UTC,
        ));
        options.settings.dialog_settle_ms = 0;
        let mut app = App::new(options);
        let mut runtime = Runtime::with_local();
        let start = app.start();
        runtime.run_until_idle(&mut app, start);
        (app, runtime)
    }

    fn said(effects: Vec<Effect>) -> Vec<String> {
        effects
            .into_iter()
            .filter_map(|effect| match effect {
                Effect::Announce(message) => Some(message.text),
                _ => None,
            })
            .collect()
    }

    fn key(app: &mut App, runtime: &mut Runtime, name: &str) -> Vec<String> {
        let effects = app.handle(AppEvent::Key(Key::parse(name).unwrap()));
        said(runtime.run_until_idle(app, effects))
    }

    fn command(app: &mut App, runtime: &mut Runtime, id: CommandId) -> Vec<String> {
        let effects = app.dispatch(&Command::new(id));
        said(runtime.run_until_idle(app, effects))
    }

    fn rows(app: &App) -> Vec<String> {
        match app.dialogs.last() {
            Some((_, Dialog::Choose { list, .. })) => {
                list.rows().iter().map(|r| r.label.clone()).collect()
            }
            _ => Vec::new(),
        }
    }

    /// The trash row's details in the open groups list.
    fn trash_details(app: &App) -> String {
        match app.dialogs.last() {
            Some((_, Dialog::Choose { list, .. })) => list
                .rows()
                .iter()
                .find(|r| r.id == "trash")
                .map(|r| r.details.join(", "))
                .unwrap_or_default(),
            _ => String::new(),
        }
    }

    fn focus(app: &mut App, label_start: &str) {
        let at = rows(app)
            .iter()
            .position(|r| r.starts_with(label_start))
            .unwrap_or_else(|| panic!("no row starts {label_start}: {:?}", rows(app)));
        assert!(app.focus_dialog_row(at));
    }

    /// From the command to the groups: where, the options, the search as
    /// a job, and the groups opening with the count line first.
    fn groups_open(app: &mut App, runtime: &mut Runtime) -> Vec<String> {
        let opened = command(app, runtime, ids::FIND_DUPLICATES);
        assert_eq!(app.dialog_purpose(), Some("DupsScope"));
        assert!(opened[0].starts_with("Find duplicates where, This folder: "));
        assert!(rows(app).iter().any(|r| r.starts_with("This folder: ")));
        let options = key(app, runtime, "enter");
        assert_eq!(app.dialog_purpose(), Some("DupsOptions"));
        assert!(options[0].starts_with("Find duplicates options, Find now: "));
        // An option changes and is said; the focus stays on it.
        focus(app, "Byte check");
        assert_eq!(key(app, runtime, "enter"), ["Byte check: on, slower"]);
        focus(app, "Find now");
        key(app, runtime, "enter")
    }

    #[test]
    fn the_search_finds_the_copies_and_the_groups_say_their_count_first() {
        let dir = folder();
        let (mut app, mut runtime) = started(dir.path());
        let said = groups_open(&mut app, &mut runtime);
        assert!(said[0].starts_with("Finding duplicates in "), "{said:?}");
        let start = "1 group, 2 files, 11 bytes to free. 1 empty file left out.";
        assert!(said.iter().any(|s| s == start), "{said:?}");
        assert_eq!(start.split(". ").next().unwrap().chars().count(), 34);
        assert_eq!(app.dialog_purpose(), Some("DupsGroups"));
        assert_eq!(
            rows(&app),
            [
                "Group 1 of 1, 2 copies, 11 bytes each, 11 bytes to free",
                "Choose copies to keep",
                "Move the marked to the trash",
                "Replace the marked with hard links",
                "Replace the marked with symbolic links",
                "Delete the marked for good",
            ]
        );
        assert_eq!(trash_details(&app), "none marked yet");
        // Trash with nothing marked says so and touches nothing.
        focus(&mut app, "Move the marked");
        assert_eq!(
            key(&mut app, &mut runtime, "enter"),
            ["Nothing marked: choose copies to keep."]
        );
    }

    #[test]
    fn a_rule_marks_a_copy_the_last_copy_stays_and_the_trash_asks_first() {
        let dir = folder();
        let (mut app, mut runtime) = started(dir.path());
        groups_open(&mut app, &mut runtime);
        // Choose copies to keep, the command: the rules, the oldest first.
        let rules = command(&mut app, &mut runtime, ids::DUPS_KEEP);
        assert_eq!(app.dialog_purpose(), Some("DupsRules"));
        assert_eq!(rules, ["Choose copies to keep, Keep the oldest, 1 of 5"]);
        let marked = key(&mut app, &mut runtime, "enter");
        assert!(
            marked[0].starts_with("Marked 1 file, 11 bytes. Kept the "),
            "{marked:?}"
        );
        assert_eq!(app.dialog_purpose(), Some("DupsGroups"));
        assert_eq!(rows(&app)[2], "Move the marked to the trash");
        assert_eq!(trash_details(&app), "1 file, 11 bytes");
        assert_eq!(app.top_row_id().as_deref(), Some("trash"), "the focus");

        // The group's copies: one kept, one marked; the kept one stays.
        focus(&mut app, "Group 1");
        key(&mut app, &mut runtime, "enter");
        assert_eq!(app.dialog_purpose(), Some("DupsMembers"));
        let copies = rows(&app);
        assert_eq!(copies.iter().filter(|r| r.starts_with("Kept: ")).count(), 1);
        assert_eq!(
            copies.iter().filter(|r| r.starts_with("Marked: ")).count(),
            1
        );
        assert_eq!(copies[2], "Show these in the results list");
        focus(&mut app, "Kept: ");
        assert_eq!(key(&mut app, &mut runtime, "enter"), [ONE_COPY_MUST_STAY]);
        // Unmarked and marked again, each said.
        focus(&mut app, "Marked: ");
        let kept = key(&mut app, &mut runtime, "enter");
        assert!(kept[0].starts_with("Kept "), "{kept:?}");
        let again = key(&mut app, &mut runtime, "enter");
        assert!(again[0].starts_with("Marked "), "{again:?}");
        // Space does as Enter, its new words said once (lane AS).
        let spaced = key(&mut app, &mut runtime, "space");
        assert_eq!(spaced.len(), 1, "{spaced:?}");
        assert!(spaced[0].starts_with("Kept "), "{spaced:?}");
        let spaced = key(&mut app, &mut runtime, "space");
        assert!(spaced[0].starts_with("Marked "), "{spaced:?}");
        assert_eq!(app.dialog_purpose(), Some("DupsMembers"));
        // The copies in the results lister, each with its mark.
        focus(&mut app, "Show these");
        let shown = key(&mut app, &mut runtime, "enter");
        assert!(
            shown
                .iter()
                .any(|s| s == "Group 1 of 1, 2 copies, duplicates")
        );
        assert_eq!(app.list_kind(), Some(&ListKind::DuplicateGroup));
        key(&mut app, &mut runtime, "escape");
        assert_eq!(app.dialog_purpose(), Some("DupsMembers"));
        key(&mut app, &mut runtime, "escape");
        assert_eq!(app.dialog_purpose(), Some("DupsGroups"));

        // Trash the marked: checked again, then the question on No.
        focus(&mut app, "Move the marked");
        let asked = key(&mut app, &mut runtime, "enter");
        assert_eq!(asked[0], "Checking 1 copy again.");
        assert_eq!(app.dialog_purpose(), Some("DupsTrash"));
        let question = "Trash 1 copy, 11 bytes? No is the default. y or n";
        assert!(asked.iter().any(|s| s == question), "{asked:?}");
        let Some((_, Dialog::Confirm { listing, .. })) = app.dialogs.last() else {
            panic!("no question");
        };
        assert_eq!(listing[0], "Checked again: 1 file can go to the trash");
        let plan = match app.opens.last().map(|o| &o.purpose) {
            Some(Purpose::Organize(wants)) => match wants.as_ref() {
                Wants::Dups(DupsWants::Trash { plan, .. }) => plan.clone(),
                _ => panic!("not the trash question"),
            },
            _ => panic!("not the trash question"),
        };
        assert_eq!(plan.kind, JobKind::Trash);
        assert_eq!(plan.steps.len(), 1);
        let Step::Trash { place } = &plan.steps[0] else {
            panic!("not a trash step");
        };
        assert_eq!(plan.expected[place].size, Some(11));
        // No: nothing moves, and the groups come back.
        let no = key(&mut app, &mut runtime, "n");
        assert!(no.iter().any(|s| s == NOTHING_TRASHED), "{no:?}");
        assert_eq!(app.dialog_purpose(), Some("DupsGroups"));
        assert!(dir.path().join("a.txt").exists());
        assert!(dir.path().join("sub").join("b.txt").exists());
    }

    /// Two files longer than two quick-check blocks, which go to the full
    /// hash, in a folder of the test's own.
    fn big_folder() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let big = vec![7u8; 200_000];
        std::fs::write(dir.path().join("one.bin"), &big).unwrap();
        std::fs::write(dir.path().join("two.bin"), &big).unwrap();
        dir
    }

    /// A search that stops to ask before its large read.
    fn asking(app: &mut App, runtime: &mut Runtime) -> (JobId, Vec<String>) {
        let mut setup = app.dups_setup(Side::Left, DupScope::ThisFolder).unwrap();
        setup.ask_above = Some(1);
        let effects = app.start_dups(setup);
        let heard = said(runtime.run_until_idle(app, effects));
        assert_eq!(app.dialog_purpose(), Some("DupsEstimate"), "{heard:?}");
        let Some(Wants::Dups(DupsWants::Estimate { job, .. })) = app.organize_top() else {
            panic!("not the large-read question");
        };
        (job, heard)
    }

    #[test]
    fn a_large_read_waits_on_no_and_yes_goes_on_without_a_second_walk() {
        let dir = big_folder();
        let (mut app, mut runtime) = started(dir.path());
        let (job, heard) = asking(&mut app, &mut runtime);
        let question = "Read 400 KB to find duplicates? 2 files. No is the default. y or n";
        assert!(heard.iter().any(|s| s == question), "{heard:?}");
        // The search waits, counted idle, and its jobs line says so.
        assert!(!runtime.is_busy(), "a waiting search is idle");
        assert!(app.jobs.line().contains(WAITING), "{}", app.jobs.line());
        assert!(app.jobs.kind_of(job).is_some());
        assert_eq!(WAITING.chars().count(), 23);
        // Yes answers the waiting worker: the groups, from one walk.
        let found = key(&mut app, &mut runtime, "y");
        assert_eq!(app.dialog_purpose(), Some("DupsGroups"), "{found:?}");
        let listed = found.iter().filter(|s| s.starts_with("Listing")).count();
        assert_eq!(listed, 0, "no second walk: {found:?}");
        assert!(lock_answers_empty(&runtime));
    }

    fn lock_answers_empty(runtime: &Runtime) -> bool {
        runtime.dup_answers_waiting() == 0
    }

    #[test]
    fn no_to_a_large_read_ends_the_search_and_asks_nothing_more() {
        let dir = big_folder();
        let (mut app, mut runtime) = started(dir.path());
        asking(&mut app, &mut runtime);
        let no = key(&mut app, &mut runtime, "n");
        assert_eq!(no, [NOTHING_SEARCHED]);
        assert_eq!(app.dialog_purpose(), None, "no second question");
        assert!(lock_answers_empty(&runtime));
        // Escape answers No the same way.
        asking(&mut app, &mut runtime);
        let escaped = key(&mut app, &mut runtime, "escape");
        assert_eq!(escaped, [NOTHING_SEARCHED]);
        assert_eq!(app.dialog_purpose(), None);
        assert!(!runtime.is_busy());
    }

    #[test]
    fn a_lost_question_waits_until_cancel_ends_the_search() {
        let dir = big_folder();
        let (mut app, mut runtime) = started(dir.path());
        let (job, _) = asking(&mut app, &mut runtime);
        // The question closed without an answer: the search still waits.
        let effects = app.close_all();
        runtime.run_until_idle(&mut app, effects);
        assert!(app.jobs.line().contains(WAITING), "{}", app.jobs.line());
        assert_eq!(runtime.dup_answers_waiting(), 1);
        // Cancel in the Jobs list ends it, and nothing is asked again.
        let effects = app.cancel_job(job);
        let asked = said(runtime.run_until_idle(&mut app, effects));
        assert!(asked[0].starts_with("Cancel find duplicates"), "{asked:?}");
        let mut heard = key(&mut app, &mut runtime, "y");
        // The waiting worker sees the cancel at its next look, counted
        // idle until then: the events are taken until the search ends.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        while app.jobs.kind_of(job).is_some() && std::time::Instant::now() < deadline {
            for event in runtime.wait(std::time::Duration::from_millis(50)) {
                let effects = app.handle(event);
                heard.extend(said(runtime.run_until_idle(&mut app, effects)));
            }
        }
        assert!(heard.iter().any(|s| s == NOTHING_SEARCHED), "{heard:?}");
        assert_eq!(app.dialog_purpose(), None);
        assert!(lock_answers_empty(&runtime));
        assert!(app.jobs.kind_of(job).is_none(), "the search ended");
    }

    #[test]
    fn a_cancelled_search_says_so_and_keep_needs_open_groups() {
        let dir = folder();
        let (mut app, mut runtime) = started(dir.path());
        let setup = app.dups_setup(Side::Left, DupScope::ThisFolder).unwrap();
        let effects = app.dups_note(DupsNote::Found {
            job: JobId::new(9_000),
            setup: Box::new(setup),
            result: Err(DupError::Cancelled),
            hidden_left_out: 0,
            warnings: Vec::new(),
        });
        assert_eq!(said(effects), ["Finding duplicates was cancelled."]);
        assert_eq!(
            command(&mut app, &mut runtime, ids::DUPS_KEEP),
            [NO_GROUPS_OPEN]
        );
        // Escape on where to look searches nothing.
        command(&mut app, &mut runtime, ids::FIND_DUPLICATES);
        assert_eq!(key(&mut app, &mut runtime, "escape"), [NOTHING_SEARCHED]);
    }
}
