//! Search inside archives in the app, with real archives (alpha 7, lane
//! SA1): with "Inside archives" on, a search by name and by contents finds
//! the members of a zip, a 7z and a tar.gz, and enters an archive inside
//! an archive; with it off, the archive file alone is a result. Every
//! archive is packed at test time in the test's own folder.

use std::fs;
use std::path::{Path, PathBuf};

use diroxide_app::Dialog;
use diroxide_vfs::Registry;

use crate::archives::pack_into;
use crate::support::{Session, Setup, place, temp};

/// The folder `work` with `course.zip`, `set.7z` and `tape.tar.gz`, each
/// holding `week1/notes.txt` and `top.txt`, and `outer.zip` holding
/// `docs/inner.zip`, which holds `deep.txt`; and an empty `out` beside it.
pub fn shelf(root: &Path) -> PathBuf {
    let work = root.join("work");
    let build = root.join("build");
    fs::create_dir_all(build.join("week1")).unwrap();
    fs::create_dir_all(build.join("docs")).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(root.join("out")).unwrap();
    fs::write(
        build.join("week1").join("notes.txt"),
        "first line\nthe crow lands\n",
    )
    .unwrap();
    fs::write(build.join("top.txt"), "nothing here\n").unwrap();
    fs::write(build.join("deep.txt"), "the crow sleeps\n").unwrap();
    for archive in ["course.zip", "set.7z", "tape.tar.gz"] {
        pack_into(&build, archive, &["week1", "top.txt"], None);
        fs::rename(build.join(archive), work.join(archive)).unwrap();
    }
    pack_into(&build, "inner.zip", &["deep.txt"], None);
    fs::rename(
        build.join("inner.zip"),
        build.join("docs").join("inner.zip"),
    )
    .unwrap();
    pack_into(&build, "outer.zip", &["docs"], None);
    fs::rename(build.join("outer.zip"), work.join("outer.zip")).unwrap();
    work
}

/// A session with `work` on the left and `out` on the right.
pub fn session(root: &Path, work: &Path) -> Session {
    Session::open(
        place(work),
        place(&root.join("out")),
        Registry::with_local(),
        Setup::default(),
    )
}

/// Searches the left panel's folder from the search dialog: the filter,
/// the text the files hold, and whether the archives row is switched on.
/// Returns what was said once the search ended.
pub fn search(s: &mut Session, filter: &str, content: &str, inside: bool) -> Vec<String> {
    s.key("ctrl+f");
    // The dialog keeps the last search's switches, so look before the
    // switch is changed.
    let on = rows(s).iter().any(|r| r == "Inside archives: searched");
    if inside != on {
        s.key("home");
        for _ in 0..7 {
            s.key("down");
        }
        let said = s.key("enter");
        let state = if inside { "searched" } else { "not searched" };
        assert_eq!(
            said.last().cloned().unwrap_or_default(),
            format!("Search, Inside archives: {state}, 8 of 11")
        );
    }
    s.key("home");
    s.key("down");
    if !content.is_empty() {
        s.key("down");
        s.type_text(content);
        // The field's Enter starts the search when no filter is asked.
        return s.key("enter");
    }
    s.type_text(filter);
    s.key("enter")
}

/// The rows of the open list, as spoken.
pub fn rows(s: &Session) -> Vec<String> {
    match s.dialog() {
        Some(Dialog::Choose { list, .. }) => list.rows().iter().map(|r| r.spoken()).collect(),
        other => panic!("not a list: {other:?}"),
    }
}

/// The places of the open list's rows, in name order, as their text below
/// the folder `work`, with `/` between names. A contents row's line number
/// is left out.
fn places(s: &Session, work: &Path) -> Vec<String> {
    let top = place(work).to_string();
    let mut places: Vec<String> = match s.dialog() {
        Some(Dialog::Choose { list, .. }) => list
            .rows()
            .iter()
            .map(|r| {
                let id = r.id.split('#').next().unwrap_or_default();
                id.strip_prefix(&top)
                    .unwrap_or(id)
                    .trim_start_matches(std::path::MAIN_SEPARATOR)
                    .to_owned()
            })
            .collect(),
        other => panic!("not a list: {other:?}"),
    };
    places.sort();
    places
}

#[test]
fn a_name_search_finds_members_of_a_zip_a_7z_and_a_tar_gz() {
    let dir = temp();
    let work = shelf(dir.path());
    let mut s = session(dir.path(), &work);
    let said = search(&mut s, "notes*", "", true);
    assert_eq!(
        places(&s, &work),
        [
            "course.zip!week1/notes.txt",
            "set.7z!week1/notes.txt",
            "tape.tar.gz!week1/notes.txt",
        ],
        "{said:?}"
    );
    assert!(
        said.last()
            .is_some_and(|l| l.starts_with("Done: 3 found in ")),
        "{said:?}"
    );
}

#[test]
fn a_contents_search_finds_a_line_in_a_member_of_each() {
    let dir = temp();
    let work = shelf(dir.path());
    let mut s = session(dir.path(), &work);
    let said = search(&mut s, "", "crow lands", true);
    assert_eq!(
        places(&s, &work),
        [
            "course.zip!week1/notes.txt",
            "set.7z!week1/notes.txt",
            "tape.tar.gz!week1/notes.txt",
        ],
        "{said:?}"
    );
    for row in rows(&s) {
        assert!(row.starts_with("notes.txt, "), "{row}");
        assert!(row.contains("line 2: the crow lands"), "{row}");
    }
}

#[test]
fn an_archive_inside_an_archive_is_entered() {
    let dir = temp();
    let work = shelf(dir.path());
    let mut s = session(dir.path(), &work);
    let said = search(&mut s, "deep*", "", true);
    assert_eq!(
        places(&s, &work),
        ["outer.zip!docs/inner.zip!deep.txt"],
        "{said:?}"
    );
    s.key("escape");
    let said = search(&mut s, "", "crow sleeps", true);
    assert_eq!(
        places(&s, &work),
        ["outer.zip!docs/inner.zip!deep.txt"],
        "{said:?}"
    );
}

#[test]
fn with_the_option_off_the_archive_alone_is_a_result() {
    let dir = temp();
    let work = shelf(dir.path());
    let mut s = session(dir.path(), &work);
    let said = search(&mut s, "notes*", "", false);
    assert_eq!(places(&s, &work), Vec::<String>::new(), "{said:?}");
    s.key("escape");
    let said = search(&mut s, "course*", "", false);
    assert_eq!(places(&s, &work), ["course.zip"], "{said:?}");
    s.key("escape");
    // With the option on the archive file is still a result of its own.
    let said = search(&mut s, "course*", "", true);
    assert_eq!(places(&s, &work), ["course.zip"], "{said:?}");
}
