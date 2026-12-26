//! The plan of an add (alpha 7): where each source goes, the names that
//! are taken and their answers, folders that merge, and every refusal,
//! each in words.

use diroxide_archive::add::ANSWER_REFUSED;
use diroxide_archive::rewrite::{NESTED_REFUSAL, SPLIT_REFUSAL};
use diroxide_archive::{Limits, ZIP_ONLY};
use diroxide_core::{ConflictAction, ConflictKind, Place};

use crate::add_rig::{
    all, clashes, copy, copy_into, course, go, leaves, member_names, members, ready, refusal,
    source, source_place,
};
use crate::build::{Method, RawMember, RawZip, sevenz_of, tar_header, tar_of, zip_of};
use crate::rewrite::assert_fits;
use crate::world::World;

fn reasons(plan: &diroxide_archive::AddPlan) -> Vec<(String, String)> {
    plan.pack
        .left_out
        .iter()
        .map(|(place, why)| (place.name().unwrap().to_owned(), why.clone()))
        .collect()
}

fn pair(name: &str, why: &str) -> (String, String) {
    (name.to_owned(), why.to_owned())
}

#[test]
fn a_taken_name_carries_all_its_question_needs() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let notes = source(&world, "notes.txt", b"newer notes");
    let free = source(&world, "free.txt", b"free");
    let asked = clashes(&world, &copy_into(&archive, "Week1", &[&notes, &free]));
    assert_eq!(asked.len(), 1, "only the taken name is asked");
    let clash = &asked[0];
    assert_eq!(clash.path, "Week1/Notes.txt", "as the zip spells it");
    assert_eq!(clash.conflict.kind, ConflictKind::FileOverFile);
    assert_eq!(clash.conflict.source, notes);
    assert_eq!(
        clash.conflict.target,
        world.inside(&archive, "Week1/Notes.txt")
    );
    assert_eq!(clash.conflict.source_entry.size, Some(11));
    assert_eq!(clash.conflict.target_entry.name, "Notes.txt");
    assert_eq!(clash.conflict.target_entry.size, Some(13));
    assert_eq!(clash.conflict.keep_both_name, "notes (2).txt");
}

#[test]
fn each_answer_does_what_it_says() {
    let world = World::plain();
    let notes = source(&world, "notes.txt", b"newer notes");
    let free = source(&world, "free.txt", b"free");
    for (action, rows, line) in [
        (
            ConflictAction::Replace,
            vec!["Adds 1 file, 4 bytes", "Replaces 1 file in the zip"],
            "Copied 2 items into course.zip",
        ),
        (
            ConflictAction::KeepBoth,
            vec!["Adds 2 files, 15 bytes"],
            "Copied 2 items into course.zip",
        ),
        (
            ConflictAction::Skip,
            vec![
                "Adds 1 file, 4 bytes",
                "Skips 1 file: name taken",
                "Skipped notes.txt: name taken.",
            ],
            "Copied free.txt into course.zip",
        ),
    ] {
        let archive = world.put("course.zip", &course());
        let mut request = copy_into(&archive, "Week1", &[&notes, &free]);
        request
            .answers
            .by_path
            .insert("Week1/Notes.txt".to_owned(), action.clone());
        let plan = ready(&world, &request);
        let said = plan.rows();
        assert_eq!(said[2], "Into folder Week1");
        assert_eq!(said[3..3 + rows.len()], rows[..], "{action:?}");
        assert_fits(&said);
        let outcome = go(&world, &plan, None);
        assert_eq!(outcome.lines[0], line);
        assert_fits(&outcome.lines);
        let now = members(&world, &archive);
        let text = |name: &str| now.iter().find(|m| m.0 == name).map(|m| m.1.as_str());
        assert_eq!(text("Week1/free.txt"), Some("free"));
        match action {
            ConflictAction::Replace => {
                assert_eq!(text("Week1/Notes.txt"), Some("newer notes"));
                assert_eq!(now.len(), 6);
                assert_eq!(leaves(&outcome.written), ["notes.txt", "free.txt"]);
            }
            ConflictAction::KeepBoth => {
                assert_eq!(text("Week1/Notes.txt"), Some("the old notes"));
                assert_eq!(text("Week1/notes (2).txt"), Some("newer notes"));
                assert_eq!(leaves(&outcome.written), ["notes.txt", "free.txt"]);
            }
            _ => {
                assert_eq!(text("Week1/Notes.txt"), Some("the old notes"));
                assert_eq!(outcome.lines[1], "1 skipped: name taken");
                assert_eq!(leaves(&outcome.written), ["free.txt"]);
                assert_eq!(
                    outcome.report.skipped,
                    [(notes.clone(), "name taken".to_owned())]
                );
            }
        }
    }
}

#[test]
fn one_answer_for_the_rest_leaves_the_named_ones_alone() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let notes = source(&world, "Notes.txt", b"new notes");
    let plan_file = source(&world, "plan.txt", b"new plan");
    let mut request = copy_into(&archive, "Week1", &[&notes, &plan_file]);
    assert_eq!(clashes(&world, &request).len(), 2);
    request
        .answers
        .by_path
        .insert("Week1/Notes.txt".to_owned(), ConflictAction::Skip);
    let left = clashes(&world, &request);
    assert_eq!(left.len(), 1, "an answered name is not asked again");
    assert_eq!(left[0].path, "Week1/plan.txt");
    let plan = ready(&world, &all(request, ConflictAction::Replace));
    assert_eq!((plan.replaced, plan.skipped, plan.added), (1, 1, 0));
}

#[test]
fn keep_both_looks_at_old_and_new_names() {
    let world = World::plain();
    let old = zip_of(&[("a.txt", b"old"), ("A (2).TXT", b"old two")]);
    let archive = world.put("course.zip", &old);
    let a = source(&world, "a.txt", b"new");
    // Found after a.txt, and it takes the next number first.
    let three = source(&world, "a (3).txt", b"new three");
    let request = copy(&archive, &[&a, &three]);
    let shown = clashes(&world, &request)[0].conflict.keep_both_name.clone();
    assert_eq!(shown, "a (4).txt");
    let outcome = go(
        &world,
        &ready(&world, &all(request, ConflictAction::KeepBoth)),
        None,
    );
    assert!(outcome.changed);
    assert_eq!(
        member_names(&world, &archive),
        ["a.txt", "A (2).TXT", "a (4).txt", "a (3).txt"]
    );
}

#[test]
fn keep_both_with_no_number_left_skips_and_says_so() {
    let world = World::plain();
    let names: Vec<String> = std::iter::once("a.txt".to_owned())
        .chain((2..1000).map(|n| format!("a ({n}).txt")))
        .collect();
    let old: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
    let archive = world.put("course.zip", &zip_of(&old));
    let a = source(&world, "a.txt", b"new");
    let free = source(&world, "free.txt", b"free");
    let request = copy(&archive, &[&a, &free]);
    assert_eq!(clashes(&world, &request)[0].conflict.keep_both_name, "");
    let plan = ready(&world, &all(request, ConflictAction::KeepBoth));
    assert_eq!(
        reasons(&plan),
        [pair("a.txt", "no free numbered name after 999 tries")]
    );
    assert_eq!((plan.added, plan.skipped), (1, 1));
}

#[test]
fn answers_that_are_not_built_are_refused() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let readme = source(&world, "readme.txt", b"new");
    for action in [
        ConflictAction::ReplaceIfNewer,
        ConflictAction::Rename("other.txt".to_owned()),
        ConflictAction::Cancel,
    ] {
        let mut request = copy(&archive, &[&readme]);
        request
            .answers
            .by_path
            .insert("readme.txt".to_owned(), action.clone());
        assert_eq!(refusal(&world, &request), ANSWER_REFUSED);
        let request = all(copy(&archive, &[&readme]), action);
        assert_eq!(
            refusal(&world, &request),
            "Only replace, skip or keep both here"
        );
    }
}

#[test]
fn folders_merge_in_the_spelling_of_the_zip() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    source(&world, "week1/new.txt", b"new");
    source(&world, "week1/DEEP/d.txt", b"d");
    let empty = source_place(&world, "week1/empty");
    world.fake.add_folder(&empty);
    let week1 = source_place(&world, "week1");
    let plan = ready(&world, &copy(&archive, &[&week1]));
    assert_eq!(plan.summary(), "Copy week1 into course.zip");
    assert!(plan.pack.left_out.is_empty(), "a merge is not a skip");
    let outcome = go(&world, &plan, None);
    assert!(outcome.changed);
    assert_eq!(
        member_names(&world, &archive),
        [
            "Week1/",
            "Week1/Notes.txt",
            "Week1/plan.txt",
            "Week1/deep/c.txt",
            "readme.txt",
            "Week1/deep/d.txt",
            "Week1/empty/",
            "Week1/new.txt",
        ],
        "old members first, no folder twice, the empty folder kept"
    );
    assert_eq!(leaves(&outcome.written), ["d.txt", "new.txt"]);
}

#[test]
fn a_file_and_a_folder_never_replace_each_other() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    // A file where the zip has a folder.
    let file = source(&world, "week1", b"not a folder");
    // A folder where the zip has a file, with files inside it.
    source(&world, "in/README.TXT/one.txt", b"1");
    source(&world, "in/README.TXT/sub/two.txt", b"2");
    let folder = source_place(&world, "in/README.TXT");
    let free = source(&world, "free.txt", b"free");
    let request = all(
        copy(&archive, &[&file, &folder, &free]),
        ConflictAction::Replace,
    );
    let plan = ready(&world, &request);
    assert_eq!(
        reasons(&plan),
        [
            pair("week1", "a folder has its name here"),
            pair("README.TXT", "a file has its name here"),
            pair("one.txt", "a file has its name here"),
            pair("sub", "a file has its name here"),
            pair("two.txt", "a file has its name here"),
        ]
    );
    assert_eq!((plan.added, plan.replaced, plan.skipped), (1, 0, 3));
    assert_eq!(plan.summary(), "Copy free.txt into course.zip");
    let outcome = go(&world, &plan, None);
    assert_eq!(outcome.lines[1], "3 skipped: name taken");
    let mut expected = crate::rewrite::names(&course());
    expected.push("free.txt".to_owned());
    assert_eq!(member_names(&world, &archive), expected);
}

#[test]
fn two_sources_of_one_name_are_settled() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    source(&world, "one/Week2/a.txt", b"first");
    source(&world, "two/week2/A.txt", b"second");
    source(&world, "two/week2/b.txt", b"b");
    let first = source_place(&world, "one/Week2");
    let second = source_place(&world, "two/week2");
    let plan = ready(&world, &copy(&archive, &[&first, &second]));
    assert_eq!(
        reasons(&plan),
        [pair("A.txt", "another source has its name")],
        "the folders merge, and only the second file is left out"
    );
    assert_eq!(plan.summary(), "Copy 2 items into course.zip");
    assert!(go(&world, &plan, None).changed);
    let now = members(&world, &archive);
    let new: Vec<_> = now[5..].iter().map(|m| (m.0.as_str(), &*m.1)).collect();
    assert_eq!(
        new,
        [
            ("Week2/", ""),
            ("Week2/a.txt", "first"),
            ("Week2/b.txt", "b"),
        ],
        "the first source's spelling"
    );
}

#[test]
fn a_file_and_a_folder_of_one_name_among_the_sources() {
    let world = World::plain();
    let file = source(&world, "one/a", b"a file");
    source(&world, "two/A/x", b"inside");
    let folder = source_place(&world, "two/A");
    for (sources, names, left_out) in [
        (
            [&file, &folder],
            vec!["a"],
            vec![
                pair("A", "a file has its name here"),
                pair("x", "a file has its name here"),
            ],
        ),
        (
            [&folder, &file],
            vec!["A/", "A/x"],
            vec![pair("a", "a folder has its name here")],
        ),
    ] {
        let archive = world.put("course.zip", &course());
        let plan = ready(&world, &copy(&archive, &sources));
        assert_eq!(reasons(&plan), left_out);
        assert!(go(&world, &plan, None).changed);
        assert_eq!(member_names(&world, &archive)[5..], names[..]);
    }
}

#[test]
fn a_source_chosen_twice_is_added_once() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let free = source(&world, "free.txt", b"free");
    let plan = ready(&world, &copy(&archive, &[&free, &free]));
    assert_eq!(plan.summary(), "Copy free.txt into course.zip");
    assert_eq!((plan.added, plan.skipped), (1, 0));
}

#[test]
fn nothing_to_add_is_refused_with_the_count() {
    let world = World::plain();
    let old = course();
    let archive = world.put("course.zip", &old);
    let readme = source(&world, "readme.txt", b"new");
    let week1 = source(&world, "Week1", b"a file");
    let request = all(copy(&archive, &[&readme, &week1]), ConflictAction::Skip);
    assert_eq!(
        refusal(&world, &request),
        "Nothing to add to course.zip: 2 skipped"
    );
    assert_eq!(
        refusal(&world, &copy(&archive, &[])),
        "Nothing to add to course.zip"
    );
    // A folder that is there already, with nothing new in it.
    let empty = source_place(&world, "again/week1");
    world.fake.add_folder(&empty);
    assert_eq!(
        refusal(&world, &copy(&archive, &[&empty])),
        "Nothing to add to course.zip"
    );
    assert_eq!(world.fake.contents(&archive).unwrap(), old);
}

#[test]
fn only_a_zip_by_name_and_bytes_is_added_to() {
    let world = World::plain();
    let free = source(&world, "free.txt", b"free");
    let refused = |archive: &Place| refusal(&world, &copy(archive, &[&free]));
    let sevenz = world.put("course.7z", &sevenz_of(&[("a.txt", b"a")], false, None));
    assert_eq!(refused(&sevenz), ZIP_ONLY);
    let tar = world.put("course.tar", &tar_of(&[("a.txt", b"a")]));
    assert_eq!(refused(&tar), ZIP_ONLY);
    let outer = world.put("outer.zip", &zip_of(&[("inner.zip", &course())]));
    assert_eq!(refused(&world.inside(&outer, "inner.zip")), NESTED_REFUSAL);
    let part = world.put("backup.zip.001", &course());
    assert_eq!(refused(&part), SPLIT_REFUSAL);
    let report = world.put("report.docx", &course());
    assert_eq!(
        refused(&report),
        "report.docx is not a .zip by name: read only"
    );
}

#[test]
fn a_zip_is_not_added_to_itself() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let itself = "course.zip cannot be added to itself";
    assert_eq!(refusal(&world, &copy(&archive, &[&archive])), itself);
    let root = archive.clone().into_archive();
    assert_eq!(refusal(&world, &copy(&archive, &[&root])), itself);
    for member in ["Week1", "Week1/plan.txt"] {
        let member = world.inside(&archive, member);
        assert_eq!(
            refusal(&world, &copy(&archive, &[&member])),
            "Source is inside course.zip"
        );
    }
    let outer = zip_of(&[("inner.zip", &zip_of(&[("a.txt", b"a")]))]);
    let outer = world.put("outer.zip", &outer);
    for nested in ["inner.zip", "inner.zip!", "inner.zip!a.txt"] {
        let nested = world.inside(&outer, nested);
        assert_eq!(
            refusal(&world, &copy(&outer, &[&nested])),
            "Source is inside outer.zip"
        );
    }
    if cfg!(windows) {
        let other_case = world.root.join("COURSE.ZIP").unwrap();
        assert_eq!(refusal(&world, &copy(&archive, &[&other_case])), itself);
    }
    // The folder that holds the zip goes in without it.
    world.put("beside.txt", b"beside");
    let plan = ready(&world, &copy(&archive, &[&world.root]));
    assert_eq!(reasons(&plan), [pair("course.zip", "the zip itself")]);
    let rows = plan.rows();
    assert!(rows.contains(&"Skips 1 item: cannot be added".to_owned()));
    let outcome = go(&world, &plan, None);
    assert_eq!(outcome.lines[1], "1 skipped: cannot be added");
    assert_eq!(leaves(&outcome.written), ["beside.txt", "outer.zip"]);
}

#[test]
fn a_special_entry_is_left_out_in_the_words_of_an_add() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let mut tar = tar_of(&[("a.txt", b"a")]);
    tar.truncate(1_024);
    tar.extend_from_slice(&tar_header(b"pipe", 0, b'6'));
    tar.extend_from_slice(&[0u8; 1_024]);
    let tar = world.put("pipes.tar", &tar);
    let plan = ready(
        &world,
        &copy(
            &archive,
            &[&world.inside(&tar, "a.txt"), &world.inside(&tar, "pipe")],
        ),
    );
    assert_eq!(
        reasons(&plan),
        [pair("pipe", "device or special entry, not added")]
    );
    assert_eq!(plan.not_addable, 1);
}

#[test]
fn an_unsafe_name_refuses_the_whole_plan() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let free = source(&world, "free.txt", b"free");
    // Dots and spaces alone climb or vanish on some systems.
    source(&world, "bad/. ./x.txt", b"x");
    let bad = source_place(&world, "bad");
    let line = refusal(&world, &copy(&archive, &[&free, &bad]));
    assert!(
        line.ends_with(" is not a safe name in course.zip"),
        "{line}"
    );
}

#[test]
fn a_folder_that_is_not_in_the_zip_is_refused() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let free = source(&world, "free.txt", b"free");
    for folder in ["week9", "readme.txt"] {
        assert_eq!(
            refusal(&world, &copy_into(&archive, folder, &[&free])),
            format!("{folder} is not in course.zip")
        );
    }
}

#[test]
fn a_missing_source_fails_the_plan() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let gone = source_place(&world, "gone.txt");
    let free = source(&world, "free.txt", b"free");
    assert_eq!(
        refusal(&world, &copy(&archive, &[&free, &gone])),
        diroxide_vfs::VfsError::NotFound.to_string()
    );
}

#[test]
fn the_room_counts_the_old_zip_and_the_new_files() {
    let world = World::plain();
    let old = course();
    let archive = world.put("course.zip", &old);
    let free = source(&world, "free.txt", &[7u8; 1_000]);
    let request = copy(&archive, &[&free]);
    let needed = old.len() as u64 + 1_000;
    world.fake.switches_mut().free_space = Some(needed);
    assert_eq!(ready(&world, &request).pack.room.needed, needed);
    world.fake.switches_mut().free_space = Some(needed - 1);
    let line = refusal(&world, &request);
    assert!(line.starts_with("Needs "), "{line}");
    assert!(line.contains(" free"), "{line}");
}

#[test]
fn both_limits_are_kept() {
    let entries = World::new(Limits {
        max_entries: 6,
        ..Limits::default()
    });
    let archive = entries.put("course.zip", &course());
    let one = source(&entries, "one.txt", b"1");
    let two = source(&entries, "two.txt", b"2");
    assert_eq!(ready(&entries, &copy(&archive, &[&one])).added, 1);
    let line = refusal(&entries, &copy(&archive, &[&one, &two]));
    assert_eq!(line, "Too many entries for course.zip: the limit is 6");
    assert!(diroxide_core::format::within_cells(
        &line,
        "Too many entries for course.zip"
    ));

    let bytes = World::new(Limits {
        max_total_bytes: 1_024,
        ..Limits::default()
    });
    let archive = bytes.put("course.zip", &course());
    let big = source(&bytes, "big.bin", &[0u8; 1_024]);
    assert_eq!(
        refusal(&bytes, &copy(&archive, &[&big])),
        "Too large for course.zip: the limit is 1 KiB"
    );
}

#[test]
fn many_skipped_names_are_capped_in_the_rows() {
    let world = World::plain();
    let names: Vec<String> = (0..25).map(|n| format!("f{n:02}.txt")).collect();
    let old: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
    let archive = world.put("course.zip", &zip_of(&old));
    let mut sources: Vec<Place> = names.iter().map(|n| source(&world, n, b"n")).collect();
    sources.push(source(&world, "free.txt", b"free"));
    let sources: Vec<&Place> = sources.iter().collect();
    let plan = ready(&world, &all(copy(&archive, &sources), ConflictAction::Skip));
    let rows = plan.rows();
    assert_eq!(rows[3], "Skips 25 files: name taken");
    let named = rows.iter().filter(|r| r.starts_with("Skipped f")).count();
    assert_eq!(named, 20);
    assert!(rows.contains(&"Skipped too: 5 more, not named here".to_owned()));
    assert_fits(&rows);
}

#[test]
fn a_replaced_one_of_two_case_twins_is_the_one_of_that_spelling() {
    let world = World::plain();
    let old = RawZip::new()
        .member(&RawMember::new("Notes.txt", b"upper", Method::Stored))
        .member(&RawMember::new("notes.txt", b"lower", Method::Stored))
        .finish(b"");
    let archive = world.put("twins.zip", &old);
    let notes = source(&world, "notes.txt", b"new");
    let plan = ready(
        &world,
        &all(copy(&archive, &[&notes]), ConflictAction::Replace),
    );
    assert!(go(&world, &plan, None).changed);
    let now = members(&world, &archive);
    let now: Vec<_> = now.iter().map(|m| (m.0.as_str(), &*m.1)).collect();
    assert_eq!(now, [("Notes.txt", "upper"), ("notes.txt", "new")]);
}
