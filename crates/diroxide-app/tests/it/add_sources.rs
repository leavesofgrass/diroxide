//! What a Move into a zip does to its sources (alpha 7, lane AR2), tested
//! by itself on the fake disk: the module has no app and no runtime, and
//! `diro archive add --move` calls it too.

use std::sync::Arc;

use diroxide_app::add_sources::{
    MOVE_FROM_ARCHIVE, NO_UNDO_OLD_COPY, NO_UNDO_SOURCES, Removed, SOURCES_FOR_GOOD, SourceTrash,
    from_archive, no_undo_row, plan_rows, refuse_move, remove_sources, settle_undo,
};
use diroxide_archive::{
    AddAnswers, AddOutcome, AddPlan, AddPlanned, AddRequest, ArchiveFormat, ArchiveProvider,
    JobEnv, Limits, PackRequest, plan_add, run_add,
};
use diroxide_core::{ConflictAction, ConflictAnswer, ErrorAction, JobId, Place};
use diroxide_ops::{Conflict, Engine, FakeProvider, ItemError, JobControl, JobProgress, JobSink};
use diroxide_vfs::{CancelToken, OpContext, Registry, TrashCheck};

/// A run that is asked nothing.
struct Quiet;

impl JobSink for Quiet {
    fn progress(&self, _progress: &JobProgress) {}
    fn conflict(&self, conflict: &Conflict) -> ConflictAnswer {
        panic!("a run asks no name: {conflict:?}");
    }
    fn error(&self, error: &ItemError) -> ErrorAction {
        panic!("no error is expected: {error:?}");
    }
}

/// A fake disk with `course.zip` (one member, `notes.txt`) in the folder
/// `zips`, and sources in the folder `src`.
struct Disk {
    fake: FakeProvider,
    archives: Arc<ArchiveProvider>,
    registry: Arc<Registry>,
    zip: Place,
    src: Place,
}

fn under(place: &Place, path: &str) -> Place {
    path.split('/')
        .fold(place.clone(), |at, name| at.join(name).unwrap())
}

impl Disk {
    fn new() -> Self {
        let root = Place::parse(if cfg!(windows) { "D:/fake" } else { "/fake" }).unwrap();
        let fake = FakeProvider::new();
        let archives = Arc::new(ArchiveProvider::new(Limits::default()));
        let mut registry = Registry::new();
        registry.set_local(Arc::new(fake.clone()));
        registry.set_archive(archives.clone());
        let registry = Arc::new(registry);
        archives.connect(&registry);
        let first = under(&root, "build/notes.txt");
        fake.add_file(&first, b"notes");
        let zip = under(&root, "zips/course.zip");
        fake.add_folder(&under(&root, "zips"));
        let request = PackRequest::new(vec![first], zip.clone(), ArchiveFormat::Zip);
        diroxide_archive::pack(&request, &registry, &OpContext::new()).unwrap();
        Self {
            fake,
            archives,
            registry,
            zip,
            src: under(&root, "src"),
        }
    }

    /// Puts a file at a path in `src`.
    fn file(&self, path: &str) -> Place {
        let place = under(&self.src, path);
        self.fake.add_file(&place, path.as_bytes());
        place
    }

    fn plan(&self, sources: &[Place], rest: Option<ConflictAction>) -> AddPlan {
        let request = AddRequest {
            sources: sources.to_vec(),
            archive: self.zip.clone(),
            folder: String::new(),
            moving: true,
            answers: AddAnswers {
                rest,
                ..AddAnswers::default()
            },
        };
        match plan_add(&self.archives, &request, JobId::new(7), &OpContext::new()).unwrap() {
            AddPlanned::Ready(plan) => *plan,
            AddPlanned::Clashes(clashes) => panic!("still to answer: {clashes:?}"),
        }
    }

    fn look(&self, sources: &[Place]) -> SourceTrash {
        SourceTrash::look(&self.registry, sources, &OpContext::new())
    }

    fn run(&self, plan: &AddPlan) -> AddOutcome {
        let engine = Engine::new(Arc::clone(&self.registry));
        let control = JobControl::new();
        let env = JobEnv::new(&engine, &self.archives, JobId::new(7), &control, &Quiet);
        let outcome = run_add(plan, None, &env);
        assert!(outcome.changed, "{:?}", outcome.lines);
        outcome
    }

    /// The whole of a Move: looked at, planned, allowed, run, removed.
    fn moved(&self, sources: &[Place], rest: Option<ConflictAction>) -> (AddOutcome, Removed) {
        let trash = self.look(sources);
        let plan = self.plan(sources, rest);
        assert_eq!(self.refusal(&plan, &trash), None);
        let outcome = self.run(&plan);
        let removed = self.remove(&plan, &outcome, &trash);
        (outcome, removed)
    }

    fn refusal(&self, plan: &AddPlan, trash: &SourceTrash) -> Option<String> {
        refuse_move(&self.registry, plan, trash, &[], &OpContext::new())
    }

    fn remove(&self, plan: &AddPlan, outcome: &AddOutcome, trash: &SourceTrash) -> Removed {
        remove_sources(&self.registry, plan, outcome, trash, &OpContext::new())
    }
}

fn fits(line: &str) {
    assert!(line.chars().count() <= 40, "{line}");
}

#[test]
fn every_line_fits_a_braille_line_or_has_its_meaning_there() {
    for line in [NO_UNDO_OLD_COPY, NO_UNDO_SOURCES, SOURCES_FOR_GOOD] {
        fits(line);
    }
    assert!(MOVE_FROM_ARCHIVE.starts_with("Move from an archive is refused."));
}

#[test]
fn a_source_inside_an_archive_is_refused_and_a_plain_one_is_not() {
    let disk = Disk::new();
    let plain = disk.file("a.txt");
    let member = under(&disk.zip.clone().into_archive(), "notes.txt");
    assert_eq!(from_archive(std::slice::from_ref(&plain)), None);
    assert_eq!(from_archive(&[plain, member]), Some(MOVE_FROM_ARCHIVE));
}

#[test]
fn a_moved_folder_goes_to_the_trash_and_the_list_restores_in_order() {
    let disk = Disk::new();
    disk.file("trip/one.txt");
    disk.file("trip/deep/two.txt");
    disk.fake.add_folder(&under(&disk.src, "trip/empty"));
    let trip = under(&disk.src, "trip");
    let (mut outcome, removed) = disk.moved(std::slice::from_ref(&trip), None);
    assert!(!disk.fake.exists(&trip));
    assert!(removed.not_removed.is_empty() && removed.for_good.is_empty());
    assert!(removed.lines().is_empty());
    // Each place comes after the folder it is in.
    let list = &removed.trashed;
    assert_eq!(list[0], trip);
    assert_eq!(list.len(), 5, "{list:?}");
    for (at, place) in list.iter().enumerate().skip(1) {
        let parent = place.parent().unwrap();
        assert!(list[..at].contains(&parent), "{place} before {parent}");
    }
    // Undo gets them after the old zip.
    let trash = disk.look(&[]);
    settle_undo(&mut outcome.report.undo, Some(&trash), true, &removed);
    assert_eq!(outcome.report.undo.trashed[0], disk.zip);
    assert_eq!(outcome.report.undo.trashed[1..], removed.trashed);
}

#[test]
fn what_did_not_go_in_stays_with_the_folders_above_it() {
    let disk = Disk::new();
    let taken = disk.file("notes.txt");
    let new = disk.file("trip/new.txt");
    let trip = under(&disk.src, "trip");
    let sources = [taken.clone(), trip.clone()];
    let trash = disk.look(&sources);
    let plan = disk.plan(&sources, Some(ConflictAction::Skip));
    let outcome = disk.run(&plan);
    // A file that came while the job ran, hidden or not, is not in the zip.
    let late = disk.file("trip/.late");
    let removed = disk.remove(&plan, &outcome, &trash);
    assert!(disk.fake.exists(&taken), "skipped");
    assert!(!disk.fake.exists(&new));
    assert!(disk.fake.exists(&late));
    assert!(disk.fake.exists(&trip));
    assert_eq!(removed.trashed, [new]);
}

#[test]
fn a_file_that_changed_since_it_was_read_stays_and_is_named() {
    let disk = Disk::new();
    let file = disk.file("a.txt");
    let sources = std::slice::from_ref(&file);
    let trash = disk.look(sources);
    let plan = disk.plan(sources, None);
    let outcome = disk.run(&plan);
    disk.fake.add_file(&file, b"longer than it was before");
    let removed = disk.remove(&plan, &outcome, &trash);
    assert!(disk.fake.exists(&file));
    assert_eq!(removed.lines(), ["Not removed: a.txt"]);
}

#[test]
fn no_trash_removes_for_good_and_empties_the_undo_record() {
    let disk = Disk::new();
    let file = disk.file("trip/a.txt");
    let trip = under(&disk.src, "trip");
    let sources = std::slice::from_ref(&trip);
    disk.fake.switches_mut().no_trash = true;
    let trash = disk.look(sources);
    assert!(trash.any_for_good());
    assert_eq!(trash.row(), Some(SOURCES_FOR_GOOD));
    disk.fake.switches_mut().no_trash = false;
    let plan = disk.plan(sources, None);
    let rows = plan_rows(&plan, Some(&trash), true);
    assert!(
        rows.contains(&"Old copy: to the trash, without Undo".to_owned()),
        "{rows:?}"
    );
    let mut outcome = disk.run(&plan);
    let removed = disk.remove(&plan, &outcome, &trash);
    assert_eq!(removed.for_good, [file.clone(), trip.clone()]);
    assert!(!disk.fake.exists(&trip) && !disk.fake.in_trash(&file));
    settle_undo(&mut outcome.report.undo, Some(&trash), true, &removed);
    assert!(outcome.report.undo.trashed.is_empty());
    assert!(outcome.report.undo.created.is_empty());
}

#[test]
fn a_trash_that_refuses_never_becomes_a_removal_for_good() {
    let disk = Disk::new();
    let locked = disk.file("trip/a.txt");
    let trip = under(&disk.src, "trip");
    let sources = std::slice::from_ref(&trip);
    let trash = disk.look(sources);
    let plan = disk.plan(sources, None);
    let outcome = disk.run(&plan);
    disk.fake.switches_mut().locked.push(locked.clone());
    let removed = disk.remove(&plan, &outcome, &trash);
    assert!(disk.fake.exists(&locked) && disk.fake.exists(&trip));
    assert!(removed.for_good.is_empty() && removed.trashed.is_empty());
    assert_eq!(removed.lines(), ["Not removed: a.txt"]);
}

#[test]
fn a_trash_that_lost_a_file_is_said_and_leaves_no_undo() {
    let disk = Disk::new();
    let file = disk.file("a.txt");
    let sources = std::slice::from_ref(&file);
    let trash = disk.look(sources);
    let plan = disk.plan(sources, None);
    let mut outcome = disk.run(&plan);
    disk.fake.switches_mut().trash_check = Some(TrashCheck::GoneNotInTrash);
    let removed = disk.remove(&plan, &outcome, &trash);
    assert_eq!(removed.lost, [file]);
    assert_eq!(removed.lines(), ["Not in the trash: a.txt"]);
    settle_undo(&mut outcome.report.undo, Some(&trash), true, &removed);
    assert!(outcome.report.undo.trashed.is_empty());
}

#[test]
fn a_link_goes_and_what_it_points_to_stays() {
    let disk = Disk::new();
    let far = disk.file("far/keep.txt");
    let link = under(&disk.src, "trip/link");
    disk.fake.add_folder(&under(&disk.src, "trip"));
    disk.fake.add_link(&link, "../far", true);
    let trip = under(&disk.src, "trip");
    disk.moved(std::slice::from_ref(&trip), None);
    assert!(!disk.fake.exists(&link) && !disk.fake.exists(&trip));
    assert!(disk.fake.exists(&far));
}

#[test]
fn a_source_that_is_the_zip_by_another_path_is_refused() {
    let line = "Source reaches course.zip: not moved";
    fits(line);
    // The folder of the zip under a second name.
    let disk = Disk::new();
    let alias = under(&disk.src, "alias");
    disk.fake.add_folder(&disk.src);
    disk.fake
        .add_folder_alias(&alias, &disk.zip.parent().unwrap());
    for source in [alias.clone(), disk.src.clone(), under(&alias, "course.zip")] {
        let sources = std::slice::from_ref(&source);
        let trash = disk.look(sources);
        let plan = disk.plan(sources, None);
        assert_eq!(
            disk.refusal(&plan, &trash).as_deref(),
            Some(line),
            "{source}"
        );
    }
    // The zip under a second name: a hard link.
    let disk = Disk::new();
    let twin = under(&disk.src, "twin.zip");
    disk.fake.add_folder(&disk.src);
    disk.fake.add_hard_link(&twin, &disk.zip);
    let sources = std::slice::from_ref(&twin);
    let trash = disk.look(sources);
    let plan = disk.plan(sources, None);
    assert_eq!(disk.refusal(&plan, &trash).as_deref(), Some(line));
}

#[test]
fn a_twin_of_the_zip_that_is_another_file_may_go() {
    let disk = Disk::new();
    let twin = under(&disk.src, "course.zip");
    let bytes = disk.fake.contents(&disk.zip).unwrap();
    disk.fake.add_file(&twin, &bytes);
    disk.moved(std::slice::from_ref(&twin), None);
    assert!(!disk.fake.exists(&twin));
    assert!(disk.fake.exists(&disk.zip));
}

#[test]
fn a_protected_folder_or_one_above_it_is_never_moved() {
    let disk = Disk::new();
    disk.file("home/a.txt");
    let home = under(&disk.src, "home");
    for source in [home.clone(), disk.src.clone()] {
        let sources = std::slice::from_ref(&source);
        let trash = disk.look(sources);
        let plan = disk.plan(sources, None);
        let refusal = refuse_move(
            &disk.registry,
            &plan,
            &trash,
            std::slice::from_ref(&home),
            &OpContext::new(),
        )
        .unwrap();
        assert!(refusal.starts_with("Not moved, protected: "), "{refusal}");
    }
}

#[test]
fn a_cancel_leaves_the_rest_and_says_so_up_to_twenty() {
    let disk = Disk::new();
    let sources: Vec<Place> = (10..35).map(|n| disk.file(&format!("f{n}.txt"))).collect();
    let trash = disk.look(&sources);
    let plan = disk.plan(&sources, None);
    let outcome = disk.run(&plan);
    let cancel = CancelToken::new();
    cancel.cancel();
    let ctx = OpContext::new().with_cancel(cancel);
    let removed = remove_sources(&disk.registry, &plan, &outcome, &trash, &ctx);
    assert!(sources.iter().all(|place| disk.fake.exists(place)));
    let lines = removed.lines();
    assert_eq!(lines.len(), 21);
    assert_eq!(lines[0], "Not removed: f10.txt");
    assert_eq!(lines[20], "Not removed too: 5 more");
}

#[test]
fn the_first_row_names_why_there_is_no_undo() {
    let disk = Disk::new();
    let file = disk.file("a.txt");
    let trash = disk.look(std::slice::from_ref(&file));
    assert_eq!(no_undo_row(None, true), None);
    assert_eq!(no_undo_row(Some(&trash), true), None);
    assert_eq!(no_undo_row(None, false), Some(NO_UNDO_OLD_COPY));
    // The setting that keeps no old copy, which the plan does not know.
    let plan = disk.plan(std::slice::from_ref(&file), None);
    let rows = plan_rows(&plan, Some(&trash), false);
    let row = "Old copy: not kept, as the settings say";
    assert!(rows.contains(&row.to_owned()), "{rows:?}");
    assert!(!rows.iter().any(|r| r.contains("Undo restores")));
    rows.iter().for_each(|row| fits(row));
}
