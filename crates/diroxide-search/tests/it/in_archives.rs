//! Search inside archives on the fake archives: what is entered, what a
//! member's row and contents give, and with the option off nothing inside.

use std::sync::Arc;

use diroxide_core::{FixedClock, Place, UtcOffset};
use diroxide_search::{
    FnSink, Scope, SearchControl, SearchHit, SearchQuery, SearchSummary, run_search,
};
use diroxide_vfs::{Registry, VfsError};

use crate::fake::{Fake, WHEN};
use crate::fake_archives::FakeArchives;

/// Runs a search over the fake place's `/work`; the hits in place order.
fn search(
    registry: &Registry,
    filter: &str,
    scope: impl Fn(Scope) -> Scope,
) -> (Vec<SearchHit>, SearchSummary) {
    search_with(registry, filter, scope, &SearchControl::new())
}

fn search_with(
    registry: &Registry,
    filter: &str,
    scope: impl Fn(Scope) -> Scope,
    control: &SearchControl,
) -> (Vec<SearchHit>, SearchSummary) {
    let root = Fake::place("/work");
    let query = SearchQuery::parse(root.clone(), filter)
        .unwrap()
        .with_scope(scope(Scope::new(root)));
    let mut hits = Vec::new();
    let mut sink = FnSink(|hit| hits.push(hit));
    let clock = FixedClock::new(WHEN.plus_seconds(86_400), UtcOffset::from_hours(0));
    let summary = run_search(&query, registry, &clock, control, &mut sink).unwrap();
    hits.sort_by_key(|hit| hit.place.to_string());
    (hits, summary)
}

fn places(hits: &[SearchHit]) -> Vec<String> {
    hits.iter().map(|hit| hit.place.to_string()).collect()
}

/// `/work/course.zip` with `week1/notes.txt`, `/work/plain.txt`, and
/// `/work/outer.zip` with `docs/inner.zip`, which holds `notes.txt`.
fn shelf() -> (Arc<Fake>, Arc<FakeArchives>) {
    let fake = Fake::new();
    let archives = FakeArchives::new();
    fake.file("/work/course.zip", b"zip");
    fake.file("/work/outer.zip", b"zip");
    fake.file("/work/plain.txt", b"the crow walks\n");
    archives.member(
        &course(),
        "week1/notes.txt",
        b"first line\nthe crow lands\n",
    );
    archives.member(&outer(), "docs/inner.zip", b"zip");
    archives.member(&inner(), "notes.txt", b"the crow sleeps\n");
    (fake, archives)
}

fn course() -> Place {
    Fake::place("/work/course.zip")
}

fn outer() -> Place {
    Fake::place("/work/outer.zip")
}

fn inner() -> Place {
    outer()
        .into_archive()
        .join("docs")
        .unwrap()
        .join("inner.zip")
        .unwrap()
}

#[test]
fn members_are_found_by_name_and_by_contents_in_nested_archives_too() {
    let (fake, archives) = shelf();
    let registry = archives.registry(&fake);
    let (hits, summary) = search(&registry, "name notes*", |s| s.with_archives(true));
    let both = [
        "fake://box/work/course.zip!week1/notes.txt",
        "fake://box/work/outer.zip!docs/inner.zip!notes.txt",
    ];
    assert_eq!(places(&hits), both, "{summary:?}");
    let (hits, summary) = search(&registry, "content \"the crow\"", |s| s.with_archives(true));
    assert_eq!(
        places(&hits),
        [both[0], both[1], "fake://box/work/plain.txt"],
        "{summary:?}"
    );
    assert_eq!(hits[0].line.as_ref().unwrap().line_number, 2);
}

#[test]
fn with_the_option_off_no_archive_is_opened() {
    let (fake, archives) = shelf();
    let registry = archives.registry(&fake);
    let (hits, _) = search(&registry, "name notes*", |s| s);
    assert!(hits.is_empty(), "{hits:?}");
    let (hits, _) = search(&registry, "name course*", |s| s);
    assert_eq!(places(&hits), ["fake://box/work/course.zip"]);
    assert!(archives.listed().is_empty(), "{:?}", archives.listed());
}

/// The skip sentences of a summary.
fn skips(summary: &SearchSummary) -> Vec<String> {
    summary.skip_sentences()
}

#[test]
fn a_locked_archive_counts_once_and_its_other_members_are_searched() {
    let (fake, archives) = shelf();
    // Names locked: nothing inside is seen.
    archives.refuse_list(&outer(), VfsError::PasswordRequired);
    // Two members locked, one not.
    archives.refuse_read(&course(), "week1/notes.txt", VfsError::PasswordRequired);
    archives.member(&course(), "week1/also.txt", b"the crow hides");
    archives.refuse_read(&course(), "week1/also.txt", VfsError::PasswordRequired);
    archives.member(&course(), "open.txt", b"the crow calls\n");
    let registry = archives.registry(&fake);
    let (hits, summary) = search(&registry, "content \"the crow\"", |s| s.with_archives(true));
    assert_eq!(
        places(&hits),
        [
            "fake://box/work/course.zip!open.txt",
            "fake://box/work/plain.txt"
        ],
        "{summary:?}"
    );
    assert_eq!(summary.skipped.locked_archives, [course(), outer()]);
    assert_eq!(summary.unreadable, 0);
    assert_eq!(summary.skipped.unreadable_files, 0);
    assert!(summary.unknown.is_empty(), "{summary:?}");
    assert!(
        skips(&summary).contains(&"2 locked archives skipped.".to_owned()),
        "{summary:?}"
    );
    assert!(summary.is_partial());
    // By name nothing has to be read, so only the locked names are told.
    let (hits, summary) = search(&registry, "name notes*", |s| s.with_archives(true));
    assert_eq!(hits.len(), 1);
    assert_eq!(skips(&summary), ["1 locked archive skipped."]);
}

#[test]
fn an_archive_locked_inside_another_counts_as_the_outer_one() {
    let (fake, archives) = shelf();
    archives.refuse_list(&inner(), VfsError::PasswordRequired);
    let registry = archives.registry(&fake);
    // The inner archive has a password of its own.
    let (_, summary) = search(&registry, "name notes*", |s| s.with_archives(true));
    assert_eq!(summary.skipped.locked_archives, [inner()]);
    // The inner archive is a locked member: the outer one's password.
    archives.refuse_read(&outer(), "docs/inner.zip", VfsError::PasswordRequired);
    let (_, summary) = search(&registry, "name notes*", |s| s.with_archives(true));
    assert_eq!(summary.skipped.locked_archives, [outer()]);
}

#[test]
fn an_archive_that_needs_7_zip_or_lies_too_deep_says_so() {
    let (fake, archives) = shelf();
    archives.refuse_list(
        &course(),
        VfsError::NeedsHelper {
            what: "7-Zip".to_owned(),
        },
    );
    archives.refuse_list(
        &inner(),
        VfsError::LimitReached {
            what: "nesting".to_owned(),
            limit: "1 archives deep".to_owned(),
        },
    );
    let registry = archives.registry(&fake);
    let (hits, summary) = search(&registry, "name notes*", |s| s.with_archives(true));
    assert!(hits.is_empty(), "{hits:?}");
    assert_eq!(
        skips(&summary),
        [
            "1 archive needs 7-Zip, skipped.",
            "1 archive too deep, not entered."
        ]
    );
    assert_eq!(summary.skipped.seven_zip_archives, [course()]);
    assert_eq!(summary.unreadable, 0);
    assert!(summary.is_partial());
}

#[test]
fn a_member_past_a_limit_is_too_large_and_a_damaged_archive_unreadable() {
    let (fake, archives) = shelf();
    let limit = VfsError::LimitReached {
        what: "one member's size".to_owned(),
        limit: "8 GB".to_owned(),
    };
    archives.refuse_read(&course(), "week1/notes.txt", limit);
    archives.refuse_list(
        &outer(),
        VfsError::Corrupt {
            what: "the central directory".to_owned(),
        },
    );
    let registry = archives.registry(&fake);
    let (_, summary) = search(&registry, "content \"the crow\"", |s| s.with_archives(true));
    assert_eq!(summary.skipped.large_members, 1);
    assert_eq!(summary.unreadable, 1);
    assert!(
        skips(&summary).contains(&"1 file in an archive too large to read.".to_owned()),
        "{summary:?}"
    );
}

#[test]
fn an_archive_marked_skip_in_searches_is_not_entered() {
    let (fake, archives) = shelf();
    let registry = archives.registry(&fake);
    // The mark may be on the archive file or on the place inside it.
    for mark in [course(), course().into_archive()] {
        let (hits, summary) = search(&registry, "name notes*", |s| {
            s.with_archives(true).with_skip_places(vec![mark.clone()])
        });
        assert_eq!(
            places(&hits),
            ["fake://box/work/outer.zip!docs/inner.zip!notes.txt"]
        );
        assert_eq!(
            skips(&summary),
            ["1 place marked Skip in searches skipped."]
        );
        assert!(!summary.is_partial());
    }
    assert!(
        !archives.listed().iter().any(|a| a.contains("course")),
        "{:?}",
        archives.listed()
    );
    // The archive file is still a file of its folder.
    let (hits, _) = search(&registry, "name course*", |s| {
        s.with_archives(true).with_skip_places(vec![course()])
    });
    assert_eq!(places(&hits), ["fake://box/work/course.zip"]);
}

#[test]
fn a_depth_the_person_set_is_not_counted_and_the_walks_own_is() {
    let (fake, archives) = shelf();
    let registry = archives.registry(&fake);
    let (_, summary) = search(&registry, "name notes*", |s| {
        s.with_archives(true).with_max_depth(Some(1))
    });
    assert_eq!(skips(&summary), Vec::<String>::new());
    // 255 folders below /work, then an archive at level 256.
    let deep = format!("/work{}/last.zip", "/d".repeat(255));
    fake.file(&deep, b"zip");
    archives.member(&Fake::place(&deep), "notes.txt", b"far down");
    let (_, summary) = search(&registry, "name notes*", |s| s.with_archives(true));
    assert_eq!(skips(&summary), ["1 archive too deep, not entered."]);
    assert_eq!(summary.skipped.too_deep, 0);
}

/// Alpha 7, lane SA2: a search kept to one archive gives that archive's
/// hits as the whole search does, places and depths alike, and counts
/// nothing on the way to it.
#[test]
fn a_search_kept_to_one_archive_finds_what_the_whole_search_finds_there() {
    let (fake, archives) = shelf();
    fake.file("/work/.hidden", b"x");
    let registry = archives.registry(&fake);
    let (whole, _) = search(&registry, "size over 0 bytes", |s| s.with_archives(true));
    for archive in [course(), outer(), inner()] {
        let control = SearchControl::new().with_only_in(archive.clone());
        let (hits, summary) = search_with(
            &registry,
            "size over 0 bytes",
            |s| s.with_archives(true),
            &control,
        );
        let inside = archive.clone().into_archive();
        let expected: Vec<(String, u32)> = whole
            .iter()
            .filter(|hit| hit.place.is_within(&inside))
            .map(|hit| (hit.place.to_string(), hit.depth))
            .collect();
        let found: Vec<(String, u32)> = hits
            .iter()
            .map(|hit| (hit.place.to_string(), hit.depth))
            .collect();
        assert!(!found.is_empty(), "{archive}");
        assert_eq!(found, expected, "{archive}");
        assert_eq!(summary.skipped.hidden, 0, "{summary:?}");
    }
}

#[test]
fn a_search_kept_to_one_archive_keeps_the_depth_limit_and_the_marks() {
    let (fake, archives) = shelf();
    let registry = archives.registry(&fake);
    // The archive is at depth 1, week1 at 2, notes.txt at 3.
    let only = || SearchControl::new().with_only_in(course());
    for (depth, found) in [(1, 0), (2, 0), (3, 1)] {
        let scope = |s: Scope| s.with_archives(true).with_max_depth(Some(depth));
        let (hits, _) = search_with(&registry, "name notes*", scope, &only());
        assert_eq!(hits.len(), found, "depth {depth}");
    }
    let scope = |s: Scope| s.with_archives(true).with_skip_places(vec![course()]);
    let (hits, _) = search_with(&registry, "name notes*", scope, &only());
    assert!(hits.is_empty());
    // An archive outside the scope is not searched at all.
    let control = SearchControl::new().with_only_in(Fake::place("/other/a.zip"));
    let (hits, summary) = search_with(
        &registry,
        "size over 0 bytes",
        |s| s.with_archives(true),
        &control,
    );
    assert!(hits.is_empty());
    assert_eq!(summary.folders, 0, "{summary:?}");
}
