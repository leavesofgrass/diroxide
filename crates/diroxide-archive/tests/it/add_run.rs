//! The run of an add (alpha 7): the words, what a Move may remove, the old
//! zip in the trash and Undo, and every way a run can stop, each leaving
//! the zip as it was.

use diroxide_archive::rewrite::{COMMENTS_LOST, COMPRESSION_REDONE, OLD_NOT_KEPT, OLD_TO_TRASH};
use diroxide_archive::{AddRequest, run_add};
use diroxide_core::format::within_cells;
use diroxide_core::{ConflictAction, JobId, Timestamp};
use diroxide_ops::{FakeProvider, FakeSwitches, JobControl, UndoLog};

use crate::add_rig::{
    all, copy, copy_into, course, go, leaves, member_names, members, ready, source, source_place,
};
use crate::build::{noise, zip_of};
use crate::jobs::{Answers, Sink, engine, env};
use crate::pack_zip::read_zip;
use crate::rewrite::assert_fits;
use crate::world::World;

#[test]
fn files_go_into_a_plain_zip_after_the_old_ones() {
    let world = World::plain();
    let old = course();
    let archive = world.put("course.zip", &old);
    let one = source(&world, "one.txt", b"one");
    let big = noise(40_000, 9);
    let two = source(&world, "two.bin", &big);
    let three = source(&world, "three.txt", b"");
    world
        .fake
        .set_modified(&one, Timestamp::from_unix(1_760_000_000, 0));
    let plan = ready(&world, &copy(&archive, &[&one, &two, &three]));
    assert_eq!(plan.question().text, "Copy 3 items into course.zip? y or n");
    let rows = plan.rows();
    let cost = plan.cost_line();
    assert!(cost.starts_with("Rewrites all of course.zip: "), "{cost}");
    assert_eq!(
        rows,
        [
            "Copy 3 items into course.zip",
            cost.as_str(),
            "Adds 3 files, 40.0 KB",
            COMMENTS_LOST,
            COMPRESSION_REDONE,
            OLD_TO_TRASH,
        ]
    );
    assert_fits(&rows);
    assert!(!plan.locked);
    let outcome = go(&world, &plan, None);
    assert!(outcome.changed && outcome.old_in_trash);
    assert_eq!(
        outcome.lines,
        [
            "Copied 3 items into course.zip",
            "Checked 9 of 9 entries, all good.",
            "Old copy of course.zip is in the trash",
        ]
    );
    assert_fits(&outcome.lines);
    assert_eq!(
        outcome.report.done,
        [one.clone(), two.clone(), three.clone()]
    );
    assert_eq!(outcome.written, outcome.report.done);
    assert_eq!(world.fake.trash_contents(), std::slice::from_ref(&old));
    // The old members are first, with their bytes and times.
    let before = read_zip(&old);
    let after = read_zip(&world.fake.contents(&archive).unwrap());
    for (was, is) in before.iter().zip(&after) {
        assert_eq!((&was.0, &was.1, was.3), (&is.0, &is.1, is.3));
    }
    assert_eq!(after[5].0, "one.txt");
    assert_eq!(after[5].3.0, 2025, "the source's own time");
    assert_eq!(after[6].1, big);
    // The sources stay: the crate removes none.
    assert!(world.fake.exists(&one) && world.fake.exists(&two));
    // The panel reads the new zip.
    assert_eq!(
        world.rows(&archive.clone().into_archive()).unwrap().len(),
        5
    );
}

#[test]
fn a_folder_goes_into_a_folder_with_all_it_holds() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    source(&world, "extra/a.txt", b"a");
    source(&world, "extra/sub/b.txt", b"b");
    world
        .fake
        .add_link(&source_place(&world, "extra/link"), "a.txt", false);
    let extra = source_place(&world, "extra");
    let plan = ready(&world, &copy_into(&archive, "Week1/deep/", &[&extra]));
    assert_eq!(plan.folder, "Week1/deep");
    assert!(plan.rows().contains(&"Into folder Week1/deep".to_owned()));
    assert_eq!(plan.added, 3);
    let outcome = go(&world, &plan, None);
    assert_eq!(outcome.lines[0], "Copied extra into course.zip");
    assert_eq!(
        member_names(&world, &archive)[5..],
        [
            "Week1/deep/extra/",
            "Week1/deep/extra/a.txt",
            "Week1/deep/extra/link",
            "Week1/deep/extra/sub/",
            "Week1/deep/extra/sub/b.txt",
        ]
    );
    let bytes = world.fake.contents(&archive).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    assert!(zip.by_name("Week1/deep/extra/link").unwrap().is_symlink());
    assert_eq!(leaves(&outcome.written), ["a.txt", "link", "b.txt"]);
    assert_eq!(outcome.report.done.len(), 5, "the folders too");
}

#[test]
fn only_folders_are_said_as_folders() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let empty = source_place(&world, "empty");
    world.fake.add_folder(&empty);
    let taken = source_place(&world, "in/readme.txt");
    world.fake.add_folder(&taken);
    let plan = ready(&world, &copy(&archive, &[&empty, &taken]));
    let rows = plan.rows();
    assert_eq!(rows[2], "Adds 1 folder");
    assert_eq!(rows[3], "Skips 1 folder: name taken");
    let outcome = go(&world, &plan, None);
    assert!(outcome.changed);
    assert!(outcome.written.is_empty(), "a folder is never listed");
}

#[test]
fn a_move_lists_only_the_files_that_are_in_the_zip() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    source(&world, "Week1/plan.txt", b"new plan");
    source(&world, "Week1/new.txt", b"new");
    // The walk drops this one without a word.
    source(&world, "Week1/.diroxide-7.tmp", b"another job's");
    let folder = source_place(&world, "Week1");
    let request = AddRequest {
        moving: true,
        ..all(copy(&archive, &[&folder]), ConflictAction::Skip)
    };
    let plan = ready(&world, &request);
    assert_eq!(plan.question().text, "Move Week1 into course.zip? y or n");
    let rows = plan.rows();
    assert!(rows.contains(&"Sources removed after the zip is tested".to_owned()));
    assert_fits(&rows);
    let outcome = go(&world, &plan, None);
    assert_eq!(outcome.lines[0], "Moved Week1 into course.zip");
    assert_eq!(outcome.lines[1], "1 skipped: name taken");
    assert_eq!(
        outcome.written,
        [source_place(&world, "Week1/new.txt")],
        "not the skipped file, not the dropped one, not the folder"
    );
    assert!(world.fake.exists(&source_place(&world, "Week1/new.txt")));
}

#[test]
fn a_member_of_another_zip_goes_in() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let inner = zip_of(&[("deep.txt", b"from the inner zip")]);
    let other = world.put(
        "other.zip",
        &zip_of(&[("box/a.txt", b"from the other zip"), ("inner.zip", &inner)]),
    );
    let folder = world.inside(&other, "box");
    let nested = world.inside(&other, "inner.zip!deep.txt");
    let whole = world.inside(&other, "inner.zip");
    let plan = ready(&world, &copy(&archive, &[&folder, &nested, &whole]));
    let outcome = go(&world, &plan, None);
    assert!(outcome.changed, "{:?}", outcome.lines);
    let now = members(&world, &archive);
    assert!(now.contains(&("box/a.txt".to_owned(), "from the other zip".to_owned())));
    assert!(now.contains(&("deep.txt".to_owned(), "from the inner zip".to_owned())));
    assert_eq!(
        read_zip(&world.fake.contents(&archive).unwrap())[8].1,
        inner
    );
}

#[test]
fn undo_brings_the_old_zip_back() {
    let world = World::plain();
    let old = course();
    let archive = world.put("course.zip", &old);
    let free = source(&world, "free.txt", b"free");
    let outcome = go(&world, &ready(&world, &copy(&archive, &[&free])), None);
    assert_ne!(world.fake.contents(&archive).unwrap(), old);
    assert_eq!(outcome.report.undo.created, std::slice::from_ref(&archive));
    assert_eq!(outcome.report.undo.trashed, std::slice::from_ref(&archive));
    let mut log = UndoLog::default();
    log.record(outcome.report.undo);
    let undone = engine(&world)
        .undo_last(
            &mut log,
            JobId::new(42),
            &JobControl::new(),
            &Sink::skipping(),
        )
        .unwrap();
    assert!(undone.failed.is_empty(), "{:?}", undone.failed);
    assert_eq!(world.fake.contents(&archive).unwrap(), old);
    assert!(world.fake.exists(&free));
}

#[test]
fn a_place_without_a_trash_says_so() {
    let world = World::with_fake(FakeProvider::with_switches(FakeSwitches {
        no_trash: true,
        ..FakeSwitches::default()
    }));
    let archive = world.put("course.zip", &course());
    let free = source(&world, "free.txt", b"free");
    let plan = ready(&world, &copy(&archive, &[&free]));
    assert!(!plan.keeps_old);
    assert_eq!(plan.rows().last().unwrap(), OLD_NOT_KEPT);
    let outcome = go(&world, &plan, None);
    assert!(outcome.changed && !outcome.old_in_trash);
    assert_eq!(outcome.lines.last().unwrap(), &plan.not_kept_line());
}

#[test]
fn a_cancel_leaves_the_zip_and_lists_nothing() {
    let world = World::plain();
    let old = course();
    let archive = world.put("course.zip", &old);
    let sources: Vec<_> = (0..4)
        .map(|n| source(&world, &format!("{n}.bin"), &noise(9_000, n + 1)))
        .collect();
    let sources: Vec<_> = sources.iter().collect();
    let plan = ready(&world, &copy(&archive, &sources));
    // While an old member is written, and while a new one is.
    for after in [2, 7] {
        let engine = engine(&world);
        let control = JobControl::new();
        let mut sink = Sink::skipping();
        sink.cancel_after = Some((after, control.clone()));
        let answers = Answers::no();
        let env = env(&world, &engine, &control, &sink, &answers, None);
        let outcome = run_add(&plan, None, &env);
        assert_eq!(outcome.lines, ["Cancelled: course.zip is unchanged"]);
        assert!(outcome.report.cancelled && !outcome.changed);
        assert!(outcome.written.is_empty() && outcome.report.done.is_empty());
        assert_eq!(world.fake.contents(&archive).unwrap(), old);
        assert!(world.fake.unfinished().is_empty());
        assert_eq!(world.fake.trashed(), 0);
    }
}

#[test]
fn a_zip_changed_since_the_plan_is_left_alone() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let free = source(&world, "free.txt", b"free");
    let plan = ready(&world, &copy(&archive, &[&free]));
    let other = zip_of(&[("other.txt", b"someone else wrote this")]);
    world.fake.add_file(&archive, &other);
    let outcome = go(&world, &plan, None);
    assert_eq!(
        outcome.lines,
        [
            "Could not change course.zip: it changed since it was listed",
            "course.zip is unchanged",
        ]
    );
    assert!(outcome.written.is_empty());
    assert_eq!(world.fake.contents(&archive).unwrap(), other);
}

#[test]
fn a_source_gone_since_the_plan_changes_nothing() {
    let world = World::plain();
    let old = course();
    let archive = world.put("course.zip", &old);
    let gone = source(&world, "gone.txt", b"here for now");
    let free = source(&world, "free.txt", b"free");
    let plan = ready(&world, &copy(&archive, &[&free, &gone]));
    world.fake.switches_mut().offline.push(gone.clone());
    let outcome = go(&world, &plan, None);
    assert!(!outcome.changed);
    assert_eq!(outcome.report.failed[0].0, gone, "the source is named");
    assert_eq!(outcome.lines[1], "course.zip is unchanged");
    assert!(outcome.written.is_empty());
    assert_eq!(world.fake.contents(&archive).unwrap(), old);
}

#[test]
fn another_program_holding_a_source_is_said_of_the_source() {
    let world = World::plain();
    let old = course();
    let archive = world.put("course.zip", &old);
    let free = source(&world, "free.txt", b"free");
    let held = source(&world, "notes.txt", b"open elsewhere");
    let plan = ready(&world, &copy(&archive, &[&free, &held]));
    world.fake.switches_mut().locked.push(held.clone());
    let outcome = go(&world, &plan, None);
    assert_eq!(
        outcome.lines,
        [
            "Could not read notes.txt: another program has it open",
            "course.zip is unchanged",
        ]
    );
    assert!(within_cells(&outcome.lines[0], "Could not read notes.txt"));
    assert_eq!(outcome.report.failed[0].0, held);
    assert!(outcome.written.is_empty());
    assert_eq!(world.fake.contents(&archive).unwrap(), old);
    assert_eq!(world.fake.trashed(), 0);
}

#[test]
fn another_program_holding_the_zip_leaves_it() {
    let world = World::plain();
    let old = course();
    let archive = world.put("course.zip", &old);
    let free = source(&world, "free.txt", b"free");
    let plan = ready(&world, &copy(&archive, &[&free]));
    world.fake.switches_mut().locked.push(archive.clone());
    let outcome = go(&world, &plan, None);
    assert_eq!(
        outcome.lines[0],
        "Could not replace course.zip: another program has it open"
    );
    assert!(outcome.written.is_empty());
    assert_eq!(world.fake.contents(&archive).unwrap(), old);
}
