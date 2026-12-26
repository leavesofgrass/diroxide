//! Passwords in an add (alpha 7, the owner's answers 194 and 195): when
//! new files are locked, that each old one stays as it was, and that every
//! source archive has a password of its own.

use diroxide_archive::add::NEW_FILES_LOCKED;
use diroxide_archive::rewrite::PASSWORD_ONCE;
use diroxide_archive::{AddPlanned, plan_add};
use diroxide_core::{ConflictAction, JobId};
use diroxide_vfs::OpContext;

use crate::add_rig::{all, copy, course, go, leaves, ready, source};
use crate::build::{sevenz_of, zip_of, zipcrypto_zip};
use crate::prompt::{Answer, Prompt, aes_link_zip, aes_zip, mixed_zip};
use crate::rewrite::{assert_fits, locked_member, plain_member};
use crate::world::World;

fn mixed() -> Vec<u8> {
    mixed_zip(
        &[
            ("open.txt", b"for everyone", false),
            ("secret.txt", b"for a few", true),
        ],
        "right",
    )
}

#[test]
fn new_files_are_locked_beside_a_locked_one() {
    let world = World::plain();
    let archive = world.put("mixed.zip", &mixed());
    let new = source(&world, "new.txt", b"new");
    let plan = ready(&world, &copy(&archive, &[&new]));
    assert!(plan.locked);
    let rows = plan.rows();
    assert!(rows.contains(&"New files locked with the zip's password".to_owned()));
    assert!(rows.contains(&PASSWORD_ONCE.to_owned()));
    assert_fits(&rows);
    let prompt = Prompt::new(vec![Answer::Type("wrong"), Answer::Type("right")]);
    let outcome = go(&world, &plan, Some(prompt.clone()));
    assert!(outcome.changed, "{:?}", outcome.lines);
    assert_eq!(prompt.asked().len(), 2, "one wrong try, then the right one");
    let now = world.fake.contents(&archive).unwrap();
    assert_eq!(plain_member(&now, "open.txt"), b"for everyone");
    assert_eq!(locked_member(&now, "secret.txt", "right"), b"for a few");
    assert_eq!(locked_member(&now, "new.txt", "right"), b"new");
}

#[test]
fn three_wrong_passwords_leave_the_zip_unchanged() {
    let world = World::plain();
    let old = mixed();
    let archive = world.put("mixed.zip", &old);
    let new = source(&world, "new.txt", b"new");
    let plan = ready(&world, &copy(&archive, &[&new]));
    let prompt = Prompt::always("wrong");
    let outcome = go(&world, &plan, Some(prompt.clone()));
    assert_eq!(prompt.asked().len(), 3);
    assert!(!outcome.changed && outcome.written.is_empty());
    assert!(
        outcome.lines[0].starts_with("Could not change mixed.zip: "),
        "{:?}",
        outcome.lines
    );
    assert_eq!(outcome.lines[1], "mixed.zip is unchanged");
    assert_eq!(world.fake.contents(&archive).unwrap(), old);
}

#[test]
fn replacing_the_only_locked_file_keeps_the_zip_locked() {
    let aes = mixed();
    let weak = zipcrypto_zip("secret.txt", b"for a few", "right");
    for old in [aes, weak] {
        let world = World::plain();
        let archive = world.put("mixed.zip", &old);
        let secret = source(&world, "secret.txt", b"a new secret");
        let request = all(copy(&archive, &[&secret]), ConflictAction::Replace);
        let plan = ready(&world, &request);
        assert!(plan.locked);
        assert!(plan.rows().contains(&NEW_FILES_LOCKED.to_owned()));
        let refused = go(&world, &plan, Some(Prompt::always("wrong")));
        assert!(!refused.changed, "proven on the file that goes");
        assert_eq!(world.fake.contents(&archive).unwrap(), old);
        let prompt = Prompt::new(vec![Answer::Type("right")]);
        let outcome = go(&world, &plan, Some(prompt.clone()));
        assert!(outcome.changed, "{:?}", outcome.lines);
        assert_eq!(prompt.asked().len(), 1);
        let now = world.fake.contents(&archive).unwrap();
        assert_eq!(locked_member(&now, "secret.txt", "right"), b"a new secret");
    }
}

#[test]
fn a_zip_with_only_a_locked_link_asks_but_locks_nothing_new() {
    let world = World::plain();
    let old = aes_link_zip(&[("notes.txt", b"notes")], "link", "notes.txt", "pw");
    let archive = world.put("link.zip", &old);
    let new = source(&world, "new.txt", b"new");
    let plan = ready(&world, &copy(&archive, &[&new]));
    assert!(plan.locked, "the link's target needs the password");
    let rows = plan.rows();
    assert!(rows.contains(&PASSWORD_ONCE.to_owned()));
    assert!(!rows.contains(&NEW_FILES_LOCKED.to_owned()));
    let prompt = Prompt::new(vec![Answer::Type("pw")]);
    let outcome = go(&world, &plan, Some(prompt.clone()));
    assert!(outcome.changed, "{:?}", outcome.lines);
    assert_eq!(prompt.asked().len(), 1);
    let now = world.fake.contents(&archive).unwrap();
    assert_eq!(plain_member(&now, "new.txt"), b"new");
    assert_eq!(plain_member(&now, "link"), b"notes.txt");
}

#[test]
fn locked_sources_go_unlocked_into_a_plain_zip() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let week1 = world.put(
        "week1.zip",
        &mixed_zip(
            &[
                ("a.txt", b"a", true),
                ("b.txt", b"b", true),
                ("c.txt", b"c", false),
            ],
            "one",
        ),
    );
    let member = |name: &str| world.inside(&week1, name);
    let (a, b, c) = (member("a.txt"), member("b.txt"), member("c.txt"));
    let single = ready(&world, &copy(&archive, &[&a])).rows();
    assert!(single.contains(&"1 locked file is written unlocked".to_owned()));
    let plan = ready(&world, &copy(&archive, &[&a, &b, &c]));
    assert!(!plan.locked, "the zip itself has no password");
    let rows = plan.rows();
    assert!(rows.contains(&"2 locked files are written unlocked".to_owned()));
    assert!(rows.contains(&"Also asks the password of week1.zip".to_owned()));
    assert_fits(&rows);
    let prompt = Prompt::new(vec![Answer::Type("wrong"), Answer::Type("one")]);
    let outcome = go(&world, &plan, Some(prompt.clone()));
    assert!(outcome.changed, "{:?}", outcome.lines);
    let asked = prompt.asked();
    assert_eq!(asked.len(), 2, "once for the archive, and one wrong try");
    assert!(asked.iter().all(|r| r.subject == "week1.zip"));
    let now = world.fake.contents(&archive).unwrap();
    for name in ["a.txt", "b.txt", "c.txt"] {
        assert_eq!(plain_member(&now, name), &name.as_bytes()[..1]);
    }
}

#[test]
fn each_archive_has_its_own_password() {
    let world = World::plain();
    let archive = world.put("mixed.zip", &mixed());
    let one = world.put(
        "one.zip",
        &aes_zip(&[("1.txt", b"1"), ("2.txt", b"2")], "one"),
    );
    let two = world.put("two.zip", &aes_zip(&[("3.txt", b"3")], "two"));
    let sources = [
        world.inside(&one, "1.txt"),
        world.inside(&two, "3.txt"),
        world.inside(&one, "2.txt"),
    ];
    let plan = ready(
        &world,
        &copy(&archive, &[&sources[0], &sources[1], &sources[2]]),
    );
    let rows = plan.rows();
    assert!(rows.contains(&"Also asks 2 source passwords".to_owned()));
    assert!(rows.contains(&NEW_FILES_LOCKED.to_owned()));
    assert!(!rows.iter().any(|r| r.contains("written unlocked")));
    assert_fits(&rows);
    let prompt = Prompt::new(vec![
        Answer::Type("right"),
        Answer::Type("one"),
        Answer::Type("two"),
    ]);
    let outcome = go(&world, &plan, Some(prompt.clone()));
    assert!(outcome.changed, "{:?}", outcome.lines);
    let subjects: Vec<String> = prompt.asked().into_iter().map(|r| r.subject).collect();
    assert_eq!(subjects, ["mixed.zip", "one.zip", "two.zip"]);
    assert_eq!(leaves(&outcome.written), ["1.txt", "3.txt", "2.txt"]);
    let now = world.fake.contents(&archive).unwrap();
    for name in ["1.txt", "2.txt", "3.txt"] {
        assert_eq!(
            locked_member(&now, name, "right"),
            &name.as_bytes()[..1],
            "locked with the zip's password, not its source's"
        );
    }
}

#[test]
fn a_7z_with_hidden_names_is_opened_with_the_prompt_of_the_plan() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let secret = world.put(
        "secret.7z",
        &sevenz_of(&[("3.txt", b"3")], false, Some("two")),
    );
    let request = copy(&archive, &[&world.inside(&secret, "3.txt")]);
    let prompt = Prompt::always("two");
    let ctx = OpContext::new().with_secrets(prompt.clone());
    let plan = match plan_add(&world.provider, &request, JobId::new(41), &ctx).unwrap() {
        AddPlanned::Ready(plan) => plan,
        AddPlanned::Clashes(clashes) => panic!("{clashes:?}"),
    };
    assert_eq!(prompt.asked().len(), 1, "its names need the password");
    let outcome = go(&world, &plan, Some(prompt.clone()));
    assert!(outcome.changed, "{:?}", outcome.lines);
    assert_eq!(prompt.asked().len(), 1, "the opened 7z keeps it");
    let now = world.fake.contents(&archive).unwrap();
    assert_eq!(plain_member(&now, "3.txt"), b"3");
}

#[test]
fn a_source_that_stays_locked_changes_nothing() {
    let old = course();
    for (answers, asked, cause) in [
        (
            vec![Answer::Type("wrong"); 5],
            3,
            "the password is wrong, or the data is damaged",
        ),
        (vec![Answer::Escape], 1, "a password is needed"),
    ] {
        let world = World::plain();
        let archive = world.put("course.zip", &old);
        let one = world.put("one.zip", &aes_zip(&[("1.txt", b"1")], "one"));
        let free = source(&world, "free.txt", b"free");
        let locked = world.inside(&one, "1.txt");
        let plan = ready(&world, &copy(&archive, &[&free, &locked]));
        let prompt = Prompt::new(answers);
        let outcome = go(&world, &plan, Some(prompt.clone()));
        assert_eq!(prompt.asked().len(), asked);
        assert_eq!(
            outcome.lines,
            [
                format!("Could not unlock one.zip: {cause}"),
                "course.zip is unchanged".to_owned(),
            ]
        );
        assert!(outcome.written.is_empty() && outcome.report.done.is_empty());
        assert_eq!(world.fake.contents(&archive).unwrap(), old);
    }
}

#[test]
fn a_skipped_locked_source_asks_nothing() {
    let world = World::plain();
    let archive = world.put("course.zip", &course());
    let one = world.put("one.zip", &aes_zip(&[("readme.txt", b"1")], "one"));
    let locked = world.inside(&one, "readme.txt");
    let free = source(&world, "free.txt", b"free");
    let plan = ready(
        &world,
        &all(copy(&archive, &[&locked, &free]), ConflictAction::Skip),
    );
    assert!(!plan.rows().iter().any(|r| r.contains("password")));
    let prompt = Prompt::always("one");
    assert!(go(&world, &plan, Some(prompt.clone())).changed);
    assert!(prompt.asked().is_empty());
}

#[test]
fn two_passwords_in_one_zip_change_nothing() {
    // Two locked members, each under its own password.
    let world = World::plain();
    let old = {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, password) in [("a.txt", "one"), ("b.txt", "two")] {
            let options = zip::write::SimpleFileOptions::default()
                .with_aes_encryption(zip::AesMode::Aes256, password);
            writer.start_file(name, options).unwrap();
            std::io::Write::write_all(&mut writer, b"secret").unwrap();
        }
        writer.finish().unwrap().into_inner()
    };
    let archive = world.put("two.zip", &old);
    let new = source(&world, "new.txt", b"new");
    let plan = ready(&world, &copy(&archive, &[&new]));
    let outcome = go(&world, &plan, Some(Prompt::always("one")));
    assert!(!outcome.changed && outcome.written.is_empty());
    assert_eq!(outcome.lines[1], "two.zip is unchanged");
    assert_eq!(world.fake.contents(&archive).unwrap(), old);
}

#[test]
fn a_plain_zip_asks_nothing() {
    let world = World::plain();
    let archive = world.put("course.zip", &zip_of(&[("a.txt", b"a")]));
    let new = source(&world, "new.txt", b"new");
    let prompt = Prompt::always("pw");
    let outcome = go(
        &world,
        &ready(&world, &copy(&archive, &[&new])),
        Some(prompt.clone()),
    );
    assert!(outcome.changed);
    assert!(prompt.asked().is_empty());
    let now = world.fake.contents(&archive).unwrap();
    assert_eq!(plain_member(&now, "new.txt"), b"new");
}
