//! Search inside archives on the fake archives: what is entered, what a
//! member's row and contents give, and with the option off nothing inside.

use std::sync::Arc;

use diroxide_core::{FixedClock, Place, UtcOffset};
use diroxide_search::{
    FnSink, Scope, SearchControl, SearchHit, SearchQuery, SearchSummary, run_search,
};
use diroxide_vfs::Registry;

use crate::fake::{Fake, WHEN};
use crate::fake_archives::FakeArchives;

/// Runs a search over the fake place's `/work`; the hits in place order.
fn search(
    registry: &Registry,
    filter: &str,
    scope: impl Fn(Scope) -> Scope,
) -> (Vec<SearchHit>, SearchSummary) {
    let root = Fake::place("/work");
    let query = SearchQuery::parse(root.clone(), filter)
        .unwrap()
        .with_scope(scope(Scope::new(root)));
    let mut hits = Vec::new();
    let mut sink = FnSink(|hit| hits.push(hit));
    let clock = FixedClock::new(WHEN.plus_seconds(86_400), UtcOffset::from_hours(0));
    let summary = run_search(&query, registry, &clock, &SearchControl::new(), &mut sink).unwrap();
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
