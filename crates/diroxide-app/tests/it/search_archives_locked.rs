//! Search locked archives (alpha 7, lane SA2), with real archives: after
//! a search that skipped locked archives, one command asks each one's
//! password in turn and adds what it finds to the results. No password is
//! kept, said or written.

use std::fs;
use std::path::{Path, PathBuf};

use diroxide_app::commands::ids;
use diroxide_app::{AppEvent, Dialog};
use diroxide_archive::{ArchiveFormat, PackRequest};
use diroxide_core::{Command, Secret};
use diroxide_vfs::{OpContext, Registry};

use crate::archives::pack_into;
use crate::search_archives::{rows, search};
use crate::support::{Session, Setup, place, temp};

const FIRST: &str = "canary-first-word";
const SECOND: &str = "canary-second-word";
const NONE: &str = "No locked archives in this search.";

/// The folder `work` with `a.7z`, whose names are locked and which holds
/// `inside/hidden.txt`; and `b.zip`, with `locked.txt` locked and
/// `open.txt` not. Each has a password of its own. `build` keeps a plain
/// `locked.txt` for the archives a test packs itself.
fn shelf(root: &Path) -> PathBuf {
    let work = root.join("work");
    let build = root.join("build");
    fs::create_dir_all(build.join("inside")).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(root.join("out")).unwrap();
    fs::write(build.join("inside").join("hidden.txt"), "the crow hides\n").unwrap();
    fs::write(build.join("locked.txt"), "one\nthe crow waits\n").unwrap();
    lock_names(&build.join("inside"), &work.join("a.7z"), FIRST);
    let zip = old_zip(&[
        ("locked.txt", "one\nthe crow waits\n", Some(SECOND)),
        ("open.txt", "the crow calls\n", None),
    ]);
    fs::write(work.join("b.zip"), zip).unwrap();
    work
}

/// Packs one item into a 7z whose names are locked too.
fn lock_names(item: &Path, archive: &Path, password: &str) {
    let mut request = PackRequest::new(vec![place(item)], place(archive), ArchiveFormat::SevenZ);
    request.password = Some(Secret::new(password.to_owned()));
    request.encrypt_names = true;
    diroxide_archive::pack(&request, &Registry::with_local(), &OpContext::new()).unwrap();
}

/// One step of the CRC-32 that zip uses, a bit at a time.
fn crc_step(crc: u32, byte: u8) -> u32 {
    (0..8).fold(crc ^ u32::from(byte), |c, _| {
        (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())
    })
}

fn crc(data: &[u8]) -> u32 {
    !data.iter().fold(u32::MAX, |c, &b| crc_step(c, b))
}

/// Zip's old encryption, for test archives only: diroxide reads it and
/// never writes it.
struct OldCipher([u32; 3]);

impl OldCipher {
    fn new(password: &str) -> Self {
        let mut cipher = Self([0x1234_5678, 0x2345_6789, 0x3456_7890]);
        for byte in password.bytes() {
            cipher.update(byte);
        }
        cipher
    }

    fn update(&mut self, plain: u8) {
        let [a, b, c] = &mut self.0;
        *a = crc_step(*a, plain);
        *b = b
            .wrapping_add(*a & 0xFF)
            .wrapping_mul(134_775_813)
            .wrapping_add(1);
        *c = crc_step(*c, (*b >> 24) as u8);
    }

    fn mask(&self) -> u8 {
        let t = (self.0[2] | 2) & 0xFFFF;
        (t.wrapping_mul(t ^ 1) >> 8) as u8
    }

    fn encrypt(&mut self, plain: u8) -> u8 {
        let out = plain ^ self.mask();
        self.update(plain);
        out
    }

    fn decrypt(&mut self, locked: u8) -> u8 {
        let plain = locked ^ self.mask();
        self.update(plain);
        plain
    }
}

/// A member's bytes under the old encryption: twelve bytes first, the
/// last of them the only check on a password.
fn old_locked(data: &[u8], password: &str) -> Vec<u8> {
    let mut cipher = OldCipher::new(password);
    let mut header = [7_u8; 12];
    header[11] = (crc(data) >> 24) as u8;
    header
        .iter()
        .chain(data)
        .map(|&b| cipher.encrypt(b))
        .collect()
}

/// A zip made by hand, each member stored: with a password, under zip's
/// old encryption; without one, open.
fn old_zip(members: &[(&str, &str, Option<&str>)]) -> Vec<u8> {
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for (name, text, password) in members {
        let data = match password {
            Some(password) => old_locked(text.as_bytes(), password),
            None => text.as_bytes().to_vec(),
        };
        let mut fields = Vec::new();
        fields.extend(20_u16.to_le_bytes());
        fields.extend(u16::from(password.is_some()).to_le_bytes());
        // Stored, at midnight on January 1, 2026.
        fields.extend([0, 0, 0, 0, 0x21, 0x5C]);
        fields.extend(crc(text.as_bytes()).to_le_bytes());
        fields.extend((data.len() as u32).to_le_bytes());
        fields.extend((text.len() as u32).to_le_bytes());
        fields.extend((name.len() as u16).to_le_bytes());
        fields.extend([0, 0]);
        let at = out.len() as u32;
        out.extend(b"PK\x03\x04");
        out.extend(&fields);
        out.extend(name.as_bytes());
        out.extend(data);
        central.extend(b"PK\x01\x02");
        central.extend(20_u16.to_le_bytes());
        central.extend(&fields);
        central.extend([0; 10]);
        central.extend(at.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let at = out.len() as u32;
    let count = (members.len() as u16).to_le_bytes();
    out.extend(&central);
    out.extend(b"PK\x05\x06");
    out.extend([0; 4]);
    out.extend(count);
    out.extend(count);
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}

fn session(root: &Path, work: &Path) -> Session {
    Session::open(
        place(work),
        place(&root.join("out")),
        Registry::with_local(),
        Setup::default(),
    )
}

fn last(said: &[String]) -> &str {
    said.last().map(String::as_str).unwrap_or_default()
}

/// The names the rows start with, in the list's order.
fn names(s: &Session) -> Vec<String> {
    rows(s)
        .iter()
        .map(|r| r.split(',').next().unwrap_or_default().to_owned())
        .collect()
}

fn sorted(mut names: Vec<String>) -> Vec<String> {
    names.sort();
    names
}

/// Neither password is in anything said, nor in what the app holds open.
fn assert_no_password(s: &Session) {
    let open = format!("{:?}", s.app.dialogs());
    for word in [FIRST, SECOND] {
        assert!(!open.contains(word));
        for message in &s.said {
            assert!(!message.text.contains(word), "{}", message.text);
        }
    }
}

/// Every prompt and line has its meaning in its first 40 characters.
fn head(line: &str) -> String {
    line.chars().take(40).collect()
}

#[test]
fn each_password_is_asked_in_turn_and_the_new_hits_join_the_results() {
    let dir = temp();
    let work = shelf(dir.path());
    let mut s = session(dir.path(), &work);
    let said = search(&mut s, "", "the crow", true);
    assert!(last(&said).starts_with("Done: 1 found in "), "{said:?}");
    assert!(last(&said).contains(" 2 locked archives skipped."));
    assert_eq!(names(&s), ["open.txt"]);

    let said = s.command(ids::SEARCH_LOCKED);
    assert_eq!(
        said,
        ["Searching 2 locked archives", "Password for a.7z (hidden):"]
    );
    s.type_text(FIRST);
    let said = s.key("enter");
    assert!(
        said.iter().any(|l| l == "Opened, 1 more found: a.7z"),
        "{said:?}"
    );
    assert_eq!(last(&said), "Password for b.zip (hidden):");
    s.type_text(SECOND);
    let said = s.key("enter");
    // The open member was listed already: one more, not two.
    assert!(
        said.iter().any(|l| l == "Opened, 1 more found: b.zip"),
        "{said:?}"
    );
    assert!(last(&said).starts_with("Done: 3 found in "), "{said:?}");
    assert!(!last(&said).contains("locked"), "{said:?}");
    assert!(!last(&said).contains("unreadable"), "{said:?}");
    assert_eq!(names(&s), ["open.txt", "hidden.txt", "locked.txt"]);
    assert!(
        rows(&s)[1].starts_with("hidden.txt, in 7z a.7z, line 1: the crow hides"),
        "{:?}",
        rows(&s)
    );
    // Nothing is left to ask about.
    assert_eq!(s.command(ids::SEARCH_LOCKED), [NONE]);

    // The passwords were forgotten: viewing a new hit asks again, and
    // Escape there leaves the results as they were.
    s.key("end");
    let said = s.key("enter");
    assert_eq!(last(&said), "Password for b.zip (hidden):", "{said:?}");
    s.type_text(SECOND);
    let said = s.key("enter");
    assert!(said.iter().any(|l| l.contains("locked.txt")), "{said:?}");
    assert!(!said.iter().any(|l| l.starts_with("Could not")), "{said:?}");
    s.key("escape");
    s.key("home");
    s.key("down");
    let said = s.key("enter");
    assert_eq!(last(&said), "Password for a.7z (hidden):", "{said:?}");
    s.key("escape");
    assert_no_password(&s);
}

#[test]
fn escape_at_a_prompt_skips_that_archive_alone() {
    let dir = temp();
    let work = shelf(dir.path());
    let mut s = session(dir.path(), &work);
    search(&mut s, "", "the crow", true);
    s.command(ids::SEARCH_LOCKED);
    let said = s.key("escape");
    assert!(
        said.iter().any(|l| l == "Skipped, no password: a.7z"),
        "{said:?}"
    );
    assert_eq!(last(&said), "Password for b.zip (hidden):");
    s.type_text(SECOND);
    let said = s.key("enter");
    assert!(last(&said).starts_with("Done: 2 found in "), "{said:?}");
    assert!(
        last(&said).contains(" 1 locked archive skipped."),
        "{said:?}"
    );
    assert_eq!(names(&s), ["open.txt", "locked.txt"]);
    // Run again, it asks about the one still locked alone.
    let said = s.command(ids::SEARCH_LOCKED);
    assert_eq!(
        said,
        ["Searching 1 locked archive", "Password for a.7z (hidden):"]
    );
    s.type_text(FIRST);
    let said = s.key("enter");
    assert!(last(&said).starts_with("Done: 3 found in "), "{said:?}");
    assert!(!last(&said).contains("locked"), "{said:?}");
    assert_no_password(&s);
}

#[test]
fn a_wrong_password_is_asked_again_three_times_at_most() {
    let dir = temp();
    let work = shelf(dir.path());
    let mut s = session(dir.path(), &work);
    search(&mut s, "", "the crow", true);
    s.command(ids::SEARCH_LOCKED);
    // a.7z: one wrong try, then the right one.
    s.type_text("not it");
    let said = s.key("enter");
    assert!(
        last(&said).starts_with("Wrong password for a.7z, or damaged data. Try again?"),
        "{said:?}"
    );
    let said = s.key("y");
    assert_eq!(last(&said), "Password for a.7z (hidden):");
    s.type_text(FIRST);
    let said = s.key("enter");
    assert!(
        said.iter().any(|l| l == "Opened, 1 more found: a.7z"),
        "{said:?}"
    );
    // b.zip: three wrong tries.
    for _ in 0..2 {
        s.type_text("not it");
        let said = s.key("enter");
        assert!(
            last(&said).starts_with("Wrong password for b.zip. Try again?"),
            "{said:?}"
        );
        s.key("y");
    }
    s.type_text("not it");
    let said = s.key("enter");
    assert!(
        said.iter()
            .any(|l| l == "Skipped, 3 wrong passwords: b.zip"),
        "{said:?}"
    );
    assert!(last(&said).starts_with("Done: 2 found in "), "{said:?}");
    assert!(
        last(&said).contains(" 1 locked archive skipped."),
        "{said:?}"
    );
    assert_no_password(&s);
}

/// Zip's old encryption checks one byte of a password, so one wrong
/// password in 256 passes it and only the data shows it is wrong. The
/// proof reads the data: such a password is asked again, and the search
/// never runs with it.
#[test]
fn a_wrong_password_that_passes_zips_one_byte_check_is_asked_again() {
    let dir = temp();
    let work = shelf(dir.path());
    fs::rename(work.join("a.7z"), dir.path().join("a.7z")).unwrap();
    let text = "one\nthe crow waits\n";
    let check = (crc(text.as_bytes()) >> 24) as u8;
    let locked = old_locked(text.as_bytes(), SECOND);
    let passes = (0..100_000)
        .map(|n| format!("wrong{n}"))
        .find(|word| {
            let mut cipher = OldCipher::new(word);
            let header: Vec<u8> = locked[..12].iter().map(|&b| cipher.decrypt(b)).collect();
            header[11] == check
        })
        .unwrap();
    let mut s = session(dir.path(), &work);
    search(&mut s, "", "the crow", true);
    s.command(ids::SEARCH_LOCKED);
    s.type_text(&passes);
    let said = s.key("enter");
    assert!(
        last(&said).starts_with("Wrong password for b.zip. Try again?"),
        "{said:?}"
    );
    s.key("y");
    s.type_text(SECOND);
    let said = s.key("enter");
    assert!(last(&said).starts_with("Done: 2 found in "), "{said:?}");
    assert_eq!(names(&s), ["open.txt", "locked.txt"]);
}

/// A search by name sees the names of a zip's locked members at once; an
/// archive with locked names inside another is asked about by its own
/// name, and one with locked members only is not locked for it.
#[test]
fn a_locked_archive_inside_an_archive_is_searched_too() {
    let dir = temp();
    let work = shelf(dir.path());
    let build = dir.path().join("build");
    fs::create_dir_all(build.join("docs")).unwrap();
    fs::rename(work.join("a.7z"), build.join("docs").join("a.7z")).unwrap();
    pack_into(&build, "outer.zip", &["docs"], None);
    fs::rename(build.join("outer.zip"), work.join("outer.zip")).unwrap();
    let mut s = session(dir.path(), &work);
    let said = search(&mut s, "*.txt", "", true);
    assert!(
        last(&said).contains(" 1 locked archive skipped."),
        "{said:?}"
    );
    assert_eq!(sorted(names(&s)), ["locked.txt", "open.txt"]);
    let said = s.command(ids::SEARCH_LOCKED);
    assert_eq!(last(&said), "Password for a.7z (hidden):");
    s.type_text(FIRST);
    let said = s.key("enter");
    assert!(last(&said).starts_with("Done: 3 found in "), "{said:?}");
    assert!(
        rows(&s)[2].starts_with("hidden.txt, in 7z a.7z, inside, in work/outer.zip/docs"),
        "{:?}",
        rows(&s)
    );
}

#[test]
fn a_locked_zip_inside_a_locked_zip_with_the_same_password_is_searched() {
    let dir = temp();
    let work = shelf(dir.path());
    let build = dir.path().join("build");
    pack_into(&build, "inner.zip", &["locked.txt"], Some(SECOND));
    pack_into(&build, "nest.zip", &["inner.zip"], Some(SECOND));
    fs::rename(build.join("nest.zip"), work.join("nest.zip")).unwrap();
    let mut s = session(dir.path(), &work);
    let said = search(&mut s, "", "crow waits", true);
    assert!(
        last(&said).contains(" 3 locked archives skipped."),
        "{said:?}"
    );
    s.command(ids::SEARCH_LOCKED);
    s.key("escape");
    let said = s.key("escape");
    assert_eq!(last(&said), "Password for nest.zip (hidden):");
    s.type_text(SECOND);
    let said = s.key("enter");
    assert!(
        said.iter().any(|l| l == "Opened, 1 more found: nest.zip"),
        "{said:?}"
    );
    assert!(
        rows(&s)[0].starts_with("locked.txt, in zip inner.zip, line 2: the crow waits"),
        "{:?}",
        rows(&s)
    );
}

#[test]
fn it_says_so_when_there_is_nothing_locked() {
    let dir = temp();
    let work = shelf(dir.path());
    let mut s = session(dir.path(), &work);
    assert_eq!(s.command(ids::SEARCH_LOCKED), [NONE]);
    assert!(s.dialog().is_none());
    search(&mut s, "a.7z", "", false);
    assert_eq!(s.command(ids::SEARCH_LOCKED), [NONE]);
    // The results' own menu offers it only when it can do something.
    s.key("shift+f10");
    assert!(
        !rows(&s)
            .iter()
            .any(|r| r.starts_with("Search locked archives")),
        "{:?}",
        rows(&s)
    );
    s.key("escape");
    s.key("escape");
    search(&mut s, "*.txt", "", true);
    s.key("shift+f10");
    assert!(
        rows(&s)
            .iter()
            .any(|r| r.starts_with("Search locked archives")),
        "{:?}",
        rows(&s)
    );
    s.key("escape");
}

/// From a panel, with the results closed: they open again first. The menu
/// over the results runs it on them.
#[test]
fn it_opens_the_results_again_from_a_panel_and_runs_from_the_menu() {
    let dir = temp();
    let work = shelf(dir.path());
    let mut s = session(dir.path(), &work);
    search(&mut s, "*.txt", "", true);
    s.key("escape");
    assert!(s.dialog().is_none());
    let said = s.command(ids::SEARCH_LOCKED);
    assert!(said[0].starts_with("Results: "), "{said:?}");
    assert_eq!(last(&said), "Password for a.7z (hidden):");
    let said = s.key("escape");
    assert!(
        last(&said).contains(" 1 locked archive skipped."),
        "{said:?}"
    );
    assert!(matches!(s.dialog(), Some(Dialog::Choose { .. })));
    s.key("f9");
    s.key("s");
    s.key("enter");
    assert_eq!(s.dialog_title().as_deref(), Some("Search menu"));
    let said = s.key("h");
    assert_eq!(last(&said), "Password for a.7z (hidden):", "{said:?}");
    s.type_text(FIRST);
    s.key("enter");
    assert_eq!(names(&s).last().map(String::as_str), Some("hidden.txt"));
}

/// While it runs the results run again: the command does not start twice,
/// and Escape stops it, what was found kept and the archives still locked.
#[test]
fn escape_in_the_results_stops_the_run() {
    let dir = temp();
    let work = shelf(dir.path());
    let mut s = session(dir.path(), &work);
    search(&mut s, "", "the crow", true);
    // The run is asked for and not carried out yet.
    let started = s
        .app
        .handle(AppEvent::Command(Command::new(ids::SEARCH_LOCKED)));
    let again = s
        .app
        .handle(AppEvent::Command(Command::new(ids::SEARCH_LOCKED)));
    assert_eq!(
        s.run_quiet(again),
        ["Still searching. Wait for the end, or press Escape."]
    );
    s.key_quiet("escape");
    let said = s.run(started);
    assert!(last(&said).starts_with("Stopped at 1 found."), "{said:?}");
    assert!(last(&said).contains(" 2 locked archives skipped."));
    assert_eq!(names(&s), ["open.txt"]);
    assert!(s.app.dialogs().len() == 1, "no prompt is left open");
    // It can be run again.
    let said = s.command(ids::SEARCH_LOCKED);
    assert_eq!(last(&said), "Password for a.7z (hidden):");
}

/// The depth limit counts from the search's own start, and the row cap
/// holds over both searches.
#[test]
fn the_scope_and_the_row_cap_of_the_first_search_still_hold() {
    let dir = temp();
    let work = shelf(dir.path());
    let mut settings = crate::support::settings();
    settings.search_row_cap = 1;
    let mut s = Session::open(
        place(&work),
        place(&dir.path().join("out")),
        Registry::with_local(),
        Setup {
            settings,
            ..Setup::default()
        },
    );
    search(&mut s, "", "the crow", true);
    s.command(ids::SEARCH_LOCKED);
    s.type_text(FIRST);
    s.key("enter");
    let said = s.key("escape");
    assert_eq!(names(&s), ["open.txt"]);
    assert!(last(&said).starts_with("Done: 2 found in "), "{said:?}");
    assert!(
        last(&said).contains(" Showing the first 1. Narrow the search."),
        "{said:?}"
    );
}

/// Every new line keeps its meaning in the first 40 characters, with an
/// archive of an ordinary length named whole or begun there.
#[test]
fn the_lines_carry_their_meaning_in_forty_characters() {
    let dir = temp();
    let work = dir.path().join("work");
    let build = dir.path().join("build");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(dir.path().join("out")).unwrap();
    fs::create_dir_all(&build).unwrap();
    fs::write(build.join("x.txt"), "the crow\n").unwrap();
    lock_names(
        &build.join("x.txt"),
        &work.join("quarterly-reports.7z"),
        FIRST,
    );
    let mut s = session(dir.path(), &work);
    search(&mut s, "", "the crow", true);
    let said = s.command(ids::SEARCH_LOCKED);
    assert_eq!(head(&said[0]), "Searching 1 locked archive");
    // The prompt shortens a long name in its middle, as everywhere.
    assert_eq!(said[1], "Password for quarterly...ts.7z (hidden):");
    let said = s.key("escape");
    let line = said.iter().find(|l| l.starts_with("Skipped")).unwrap();
    assert_eq!(head(line), "Skipped, no password: quarterly-reports.");
    s.command(ids::SEARCH_LOCKED);
    s.type_text(FIRST);
    let said = s.key("enter");
    let line = said.iter().find(|l| l.starts_with("Opened")).unwrap();
    assert_eq!(head(line), "Opened, 1 more found: quarterly-reports.");
    assert_eq!(head(NONE), NONE);
    assert_eq!(rows(&s).len(), 1);
}
