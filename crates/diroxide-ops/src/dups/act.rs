//! Acting on duplicates (alpha 6, lane XL): replace the marked copies with
//! links to the copies kept, or delete them for good behind the owner's
//! typed count. The trash stays the default action, through the engine's
//! ordinary trash plan.
//!
//! Each marked copy is one [`Step::Deduplicate`] of a job of kind
//! `JobKind::Deduplicate` (ruling R20). The plans here check what can be
//! known before the run (spike S5): one copy of every group always stays;
//! a pair on two volumes, a file system without hard links, a read-only
//! drive, a place with no trash, a file with too many names already, are
//! each left out in words, by group: "Not linked, other volume: 2 copies"
//! (34).
//!
//! Ruling R12 binds lane XL here: the act reads the kept and the marked
//! copy byte for byte immediately before it links or deletes, in the run
//! (`run/dedup.rs`), and never reads the hash cache ([`super::HashCache`]),
//! which serves only the search. Neither plan reads it either.
//!
//! Ruling R15 sets the order of a link in place: the link is made first,
//! under a temporary name beside the marked copy; the bytes are compared
//! (R12); only then does the link take the marked copy's place, and the
//! marked copy goes to the trash. A refused link leaves both files whole
//! and nothing in the trash. One job (`JobKind::Deduplicate`), one undo.
//!
//! Delete for good is never the default: it is planned only with the
//! owner's typed count, equal to the copies it deletes, and has no undo.

use std::collections::{BTreeMap, HashMap};

use diroxide_core::access::LinkKind;
use diroxide_core::{ConflictPolicy, Entry, EntryKind, JobKind, JobRequest, Place};
use diroxide_vfs::{LinkRequest, OpContext, VfsError};

use super::{DupEnv, DupResult, LeftOut, Selection, grouped_count};
use crate::engine::{Engine, JobControl};
use crate::error::OpsError;
use crate::plan::{Plan, Step};

/// What a delete for good would delete: each marked copy with its kept
/// copy, and the copies left out.
type DeletePreview = (Vec<(Place, Place)>, Vec<LeftOut>);

/// A plan to act on duplicates, with what it left out before the run.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ActPlan {
    /// The engine's plan.
    pub plan: Plan,
    /// The marked copies left out, by group and reason, each in words:
    /// "Not linked, other volume: 2 copies" (34). The place is the
    /// group's kept copy.
    pub left_out: Vec<LeftOut>,
}

impl ActPlan {
    /// The left-out lines, meaning first, each within 40 cells for a
    /// count under 1,000: "Not linked, other volume: 2 copies".
    pub fn left_out_lines(&self) -> Vec<String> {
        self.left_out.iter().map(|left| left.why.clone()).collect()
    }

    /// How many marked copies the plan acts on.
    pub fn copies(&self) -> usize {
        self.plan.steps.len()
    }

    /// What [`delete_plan`] would delete for good, read the same way and
    /// planning nothing (alpha 6, lane FA, the lead's ruling 9): each
    /// marked copy with the kept copy the engine chose for it, in the
    /// plan's order, and the copies left out, each in words ("Not
    /// deleted, gone: 1 copy"). The count of the pairs is the number the
    /// owner types. Nothing is changed; the run's byte compare still
    /// comes later, in the plan's own run.
    pub fn delete_preview(
        engine: &Engine,
        result: &DupResult,
        selection: &Selection,
        control: &JobControl,
    ) -> Result<DeletePreview, OpsError> {
        let mut left = BTreeMap::new();
        let pairs = pairs(engine, result, selection, control, &mut left)?;
        let listed = pairs
            .into_iter()
            .map(|pair| (pair.marked, pair.kept))
            .collect();
        Ok((listed, left_out_rows("Not deleted", left)))
    }
}

/// Why a marked copy is left out before the run.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Why {
    OtherVolume,
    /// The file system's name, as the system gives it: "exFAT".
    NoLinksOn(String),
    NoLinksThere,
    TooManyLinks,
    ReadOnly,
    NoTrash,
    SameFile,
    Gone,
    KeptGone,
}

impl Why {
    fn words(&self) -> String {
        match self {
            Why::OtherVolume => "other volume".to_owned(),
            Why::NoLinksOn(name) => format!("{name} drive"),
            Why::NoLinksThere => "no links there".to_owned(),
            Why::TooManyLinks => "too many links".to_owned(),
            Why::ReadOnly => "read-only drive".to_owned(),
            Why::NoTrash => "no trash there".to_owned(),
            Why::SameFile => "same file".to_owned(),
            Why::Gone => "gone".to_owned(),
            Why::KeptGone => "kept copy gone".to_owned(),
        }
    }
}

/// File systems that hold no hard links, by name, lowercase.
const NO_HARD_LINKS: [&str; 8] = [
    "fat", "fat12", "fat16", "fat32", "exfat", "vfat", "msdos", "msdosfs",
];

/// The most names a file may have, by file system, lowercase; any other
/// is not known, and the link is tried.
fn most_links(file_system: &str) -> Option<u64> {
    match file_system.to_ascii_lowercase().as_str() {
        "ntfs" | "ntfs3" => Some(1024),
        "ext2" | "ext3" | "ext4" => Some(65_000),
        _ => None,
    }
}

/// One marked copy and the copy kept for it.
struct Pair {
    group: usize,
    marked: Place,
    marked_entry: Entry,
    kept: Place,
    kept_entry: Entry,
}

/// The pairs of a selection: each marked copy with a kept copy of its
/// group, the one on its own volume first. A selection that would leave a
/// group without a copy is refused whole.
fn pairs(
    engine: &Engine,
    result: &DupResult,
    selection: &Selection,
    control: &JobControl,
    left: &mut BTreeMap<(usize, Why), (Place, u64)>,
) -> Result<Vec<Pair>, OpsError> {
    let ctx = OpContext::new().with_cancel(control.cancel.clone());
    let stat = |place: &Place| -> Result<Entry, VfsError> {
        engine.registry().resolve(place)?.stat(place, &ctx)
    };
    let mut pairs = Vec::new();
    for choice in selection.choices.iter().filter(|c| !c.mark.is_empty()) {
        control.cancel.check()?;
        let number = choice.group + 1;
        let group = result
            .groups
            .get(choice.group)
            .ok_or_else(|| OpsError::Refused(format!("Refused: group {number} is not found")))?;
        let root = |at: usize| group.files.get(at).map(|f| f.same_file_as.unwrap_or(at));
        let keeps_one = choice.keep.iter().any(|&at| at < group.files.len());
        let marks_fit = choice.mark.iter().all(|&at| at < group.files.len());
        let overlap = choice.mark.iter().any(|&at| choice.keep.contains(&at));
        if !keeps_one || !marks_fit || overlap {
            return Err(OpsError::Refused(format!(
                "Refused: group {number} would keep no copy"
            )));
        }
        // The kept copies that are there now, with their entries.
        let mut kept: Vec<(Place, Entry)> = Vec::new();
        for &at in &choice.keep {
            let place = &group.files[at].place;
            match stat(place) {
                Ok(entry) if entry.kind == EntryKind::File => kept.push((place.clone(), entry)),
                Ok(_) | Err(VfsError::NotFound) => {}
                Err(VfsError::Cancelled) => return Err(VfsError::Cancelled.into()),
                Err(_) => {}
            }
        }
        for &at in &choice.mark {
            let marked = group.files[at].place.clone();
            let mut leave = |why: Why| {
                let entry = left
                    .entry((choice.group, why))
                    .or_insert_with(|| (group.files[choice.keep[0]].place.clone(), 0));
                entry.1 += 1;
            };
            if root(at).is_some_and(|r| choice.keep.contains(&r)) {
                leave(Why::SameFile);
                continue;
            }
            if kept.is_empty() {
                leave(Why::KeptGone);
                continue;
            }
            let marked_entry = match stat(&marked) {
                Ok(entry) if entry.kind == EntryKind::File => entry,
                Err(VfsError::Cancelled) => return Err(VfsError::Cancelled.into()),
                _ => {
                    leave(Why::Gone);
                    continue;
                }
            };
            let (kept_place, kept_entry) = kept
                .iter()
                .find(|(_, e)| e.volume.is_some() && e.volume == marked_entry.volume)
                .unwrap_or(&kept[0])
                .clone();
            pairs.push(Pair {
                group: choice.group,
                marked,
                marked_entry,
                kept: kept_place,
                kept_entry,
            });
        }
    }
    Ok(pairs)
}

/// The left-out lines, by group then reason: "Not linked, other volume:
/// 2 copies".
fn left_out_rows(verb: &str, left: BTreeMap<(usize, Why), (Place, u64)>) -> Vec<LeftOut> {
    left.into_iter()
        .map(|((_, why), (place, copies))| LeftOut {
            place,
            why: format!(
                "{verb}, {}: {}",
                why.words(),
                grouped_count(copies, "copy", "copies")
            ),
        })
        .collect()
}

/// The plan of the steps, with the entries the run checks again.
fn act(request: &JobRequest, steps: Vec<(Step, &Pair)>, note: String) -> Plan {
    let mut plan = Plan::new(
        request.id,
        JobKind::Deduplicate,
        Vec::new(),
        ConflictPolicy::Skip,
    );
    for (step, pair) in steps {
        plan.facts.count(&pair.marked, &pair.marked_entry);
        plan.expected
            .insert(pair.marked.clone(), pair.marked_entry.clone());
        plan.expected
            .insert(pair.kept.clone(), pair.kept_entry.clone());
        plan.steps.push(step);
    }
    plan.facts.counted = true;
    plan.facts.items = plan.steps.len() as u64;
    plan.facts.origin = request.origin.clone();
    plan.facts.error_policy = request.errors;
    plan.note = Some(note);
    plan
}

/// Plans links in place of the marked copies: for each, a link of `kind`
/// (hard or symbolic) to the kept copy under a temporary name beside the
/// marked one, the bytes of both compared, and only then the link put in
/// the marked copy's place, the marked copy to the trash (ruling R15).
///
/// Before the run, by group and in words: a pair on two volumes, a file
/// system without hard links (by the volume's own flag where Windows
/// gives it, else by its name), a read-only drive, a place with no trash,
/// a kept file whose names would pass its file system's limit, a marked
/// name that is already the kept file, a copy gone. A symbolic link on
/// Windows without the right is refused by trying, in the run's words. A
/// junction is for folders and is refused.
pub fn link_plan(
    engine: &Engine,
    request: &JobRequest,
    result: &DupResult,
    selection: &Selection,
    kind: LinkKind,
    control: &JobControl,
    env: &DupEnv<'_>,
) -> Result<ActPlan, OpsError> {
    let _ = env;
    if kind == LinkKind::Junction {
        return Err(OpsError::Refused(
            "Not linked: junctions are for folders".to_owned(),
        ));
    }
    let verb = "Not linked";
    let mut left = BTreeMap::new();
    let pairs = pairs(engine, result, selection, control, &mut left)?;
    let ctx = OpContext::new().with_cancel(control.cancel.clone());
    // Names each kept file will have, as the plan adds links to it.
    let mut names: HashMap<Place, u64> = HashMap::new();
    let mut steps = Vec::new();
    for pair in &pairs {
        control.cancel.check()?;
        let provider = engine.registry().resolve(&pair.marked)?;
        let capabilities = provider.capabilities(&pair.marked);
        let volume = provider.volume(&pair.marked, &ctx).ok();
        let file_system = volume.as_ref().and_then(|v| v.file_system.clone());
        let mut why = None;
        if !capabilities.writable {
            why = Some(Why::ReadOnly);
        } else if kind == LinkKind::Hard
            && matches!(
                (pair.kept_entry.volume, pair.marked_entry.volume),
                (Some(a), Some(b)) if a != b
            )
        {
            why = Some(Why::OtherVolume);
        } else if kind == LinkKind::Hard
            && (volume.as_ref().and_then(|v| v.hard_links) == Some(false)
                || file_system
                    .as_deref()
                    .is_some_and(|fs| NO_HARD_LINKS.contains(&fs.to_ascii_lowercase().as_str())))
        {
            why = Some(match &file_system {
                Some(name) => Why::NoLinksOn(name.clone()),
                None => Why::NoLinksThere,
            });
        } else if !capabilities.can_link() {
            why = Some(Why::NoLinksThere);
        } else if !provider
            .trash_gate(&pair.marked, &ctx)
            .is_ok_and(|gate| gate.allows())
        {
            why = Some(Why::NoTrash);
        } else if kind == LinkKind::Hard {
            let count = names
                .entry(pair.kept.clone())
                .or_insert_with(|| pair.kept_entry.hard_links.unwrap_or(1));
            let most = file_system.as_deref().and_then(most_links);
            if most.is_some_and(|most| *count + 1 > most) {
                why = Some(Why::TooManyLinks);
            } else {
                *count += 1;
            }
        }
        if let Some(why) = why {
            let kept_of_group = pair.kept.clone();
            left.entry((pair.group, why))
                .or_insert_with(|| (kept_of_group, 0))
                .1 += 1;
            continue;
        }
        let link = LinkRequest {
            kind,
            target: pair.kept.to_string(),
            target_is_folder: false,
        };
        steps.push((
            Step::Deduplicate {
                place: pair.marked.clone(),
                kept: pair.kept.clone(),
                request: Some(link),
            },
            pair,
        ));
    }
    let note = format!(
        "Links in place: {}, one undo",
        grouped_count(steps.len() as u64, "copy", "copies")
    );
    let plan = act(request, steps, note);
    Ok(ActPlan {
        plan,
        left_out: left_out_rows(verb, left),
    })
}

/// Plans a delete for good of the marked copies after the same reread.
/// `typed` is the count the owner typed, which must equal the copies the
/// plan deletes, or nothing is planned. The run compares each marked copy
/// with its kept copy byte for byte immediately before it removes it, and
/// removes nothing when the kept copy cannot be read whole. No undo.
pub fn delete_plan(
    engine: &Engine,
    request: &JobRequest,
    result: &DupResult,
    selection: &Selection,
    typed: u64,
    control: &JobControl,
    env: &DupEnv<'_>,
) -> Result<ActPlan, OpsError> {
    let _ = env;
    let verb = "Not deleted";
    let mut left = BTreeMap::new();
    let pairs = pairs(engine, result, selection, control, &mut left)?;
    let steps: Vec<(Step, &Pair)> = pairs
        .iter()
        .map(|pair| {
            (
                Step::Deduplicate {
                    place: pair.marked.clone(),
                    kept: pair.kept.clone(),
                    request: None,
                },
                pair,
            )
        })
        .collect();
    let copies = steps.len() as u64;
    if typed != copies {
        return Err(OpsError::Refused(format!(
            "Typed {typed}, but {} would go",
            grouped_count(copies, "copy", "copies")
        )));
    }
    let note = format!(
        "Deletes {} for good. No undo.",
        grouped_count(copies, "copy", "copies")
    );
    let plan = act(request, steps, note);
    Ok(ActPlan {
        plan,
        left_out: left_out_rows(verb, left),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use diroxide_core::format::BRAILLE_CELLS;
    use diroxide_core::{JobId, JobKind, JobRequest};
    use diroxide_vfs::Registry;

    use super::super::{
        DupEnv, DupOptions, KeepRule, QuietSink, Sha256Hasher, find_duplicates, select,
    };
    use super::*;
    use crate::fake::FakeProvider;
    use crate::pace::FakePacer;
    use crate::testing::{Script, engine, p};

    fn fits(line: &str) -> bool {
        line.chars().count() <= BRAILLE_CELLS
    }

    fn tree() -> FakeProvider {
        let fake = FakeProvider::new();
        fake.add_file(&p("/keep/a.txt"), b"alpha bytes");
        fake.add_file(&p("/copies/a.txt"), b"alpha bytes");
        fake.add_file(&p("/copies/again/a.txt"), b"alpha bytes");
        fake
    }

    /// The search and the keep rule "the copies in /keep", over the fake.
    fn found(fake: &FakeProvider) -> (DupResult, Selection) {
        found_in(fake, &[p("/keep"), p("/copies")])
    }

    /// The same, over these roots: a folder on a second volume is a root
    /// of its own, since the walk does not cross into another drive.
    fn found_in(fake: &FakeProvider, roots: &[Place]) -> (DupResult, Selection) {
        let mut registry = Registry::new();
        registry.set_local(Arc::new(fake.clone()));
        let pacer = FakePacer::new();
        let env = DupEnv {
            registry: &registry,
            sink: &QuietSink,
            hasher: &Sha256Hasher,
            pacer: &pacer,
            cache: None,
        };
        let result =
            find_duplicates(roots, &DupOptions::default(), &JobControl::new(), &env).unwrap();
        let selection = select(&result, &KeepRule::InFolder(p("/keep")));
        (result, selection)
    }

    fn request() -> JobRequest {
        JobRequest::new(JobId::new(61), JobKind::Deduplicate, Vec::new())
    }

    fn with_env<T>(fake: &FakeProvider, f: impl FnOnce(&DupEnv<'_>) -> T) -> T {
        let mut registry = Registry::new();
        registry.set_local(Arc::new(fake.clone()));
        let pacer = FakePacer::new();
        let env = DupEnv {
            registry: &registry,
            sink: &QuietSink,
            hasher: &Sha256Hasher,
            pacer: &pacer,
            cache: None,
        };
        f(&env)
    }

    #[test]
    fn the_link_plan_links_every_marked_copy_and_keeps_one() {
        let fake = tree();
        let engine = engine(&fake);
        let (result, selection) = found(&fake);
        assert_eq!(selection.marked.len(), 2);
        let act = with_env(&fake, |env| {
            link_plan(
                &engine,
                &request(),
                &result,
                &selection,
                LinkKind::Hard,
                &JobControl::new(),
                env,
            )
        })
        .unwrap();
        assert_eq!(act.copies(), 2);
        assert!(act.left_out.is_empty());
        assert_eq!(act.plan.kind, JobKind::Deduplicate);
        let note = act.plan.note.clone().unwrap();
        assert_eq!(note, "Links in place: 2 copies, one undo");
        assert!(fits(&note), "{} cells", note.chars().count());
        let report = engine.run(&act.plan, &JobControl::new(), &Script::default());
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        let kept = fake.entry(&p("/keep/a.txt")).unwrap().inode;
        for copy in ["/copies/a.txt", "/copies/again/a.txt"] {
            assert_eq!(fake.entry(&p(copy)).unwrap().inode, kept, "{copy}");
        }
        assert_eq!(fake.trashed(), 2, "the copies are in the trash");
    }

    #[test]
    fn a_pair_on_two_volumes_is_left_out_in_words() {
        let fake = tree();
        fake.switches_mut().second_volume = Some(p("/copies/again"));
        let engine = engine(&fake);
        let (result, selection) = found_in(&fake, &[p("/keep"), p("/copies"), p("/copies/again")]);
        assert_eq!(selection.marked.len(), 2);
        let act = with_env(&fake, |env| {
            link_plan(
                &engine,
                &request(),
                &result,
                &selection,
                LinkKind::Hard,
                &JobControl::new(),
                env,
            )
        })
        .unwrap();
        assert_eq!(act.copies(), 1);
        let lines = act.left_out_lines();
        assert_eq!(lines, ["Not linked, other volume: 1 copy"]);
        assert!(lines.iter().all(|l| fits(l)));
        assert_eq!(act.left_out[0].place, p("/keep/a.txt"));
    }

    #[test]
    fn the_left_out_words_fit_forty_cells() {
        let words = [
            Why::OtherVolume,
            Why::NoLinksOn("exFAT".to_owned()),
            Why::NoLinksOn("FAT32".to_owned()),
            Why::NoLinksThere,
            Why::TooManyLinks,
            Why::ReadOnly,
            Why::NoTrash,
            Why::SameFile,
            Why::Gone,
            Why::KeptGone,
        ];
        let mut left = BTreeMap::new();
        for (group, why) in words.into_iter().enumerate() {
            left.insert((group, why), (p("/k"), 999));
        }
        let rows = left_out_rows("Not deleted", left);
        assert_eq!(rows[0].why, "Not deleted, other volume: 999 copies");
        for row in &rows {
            assert!(
                fits(&row.why),
                "{} is {} cells",
                row.why,
                row.why.chars().count()
            );
        }
        assert!(most_links("NTFS") == Some(1024) && most_links("ext4") == Some(65_000));
        assert_eq!(most_links("btrfs"), None);
    }

    #[test]
    fn no_link_on_a_place_without_links_and_a_junction_is_refused() {
        let fake = tree();
        fake.switches_mut().no_links = true;
        let engine = engine(&fake);
        let (result, selection) = found(&fake);
        let act = with_env(&fake, |env| {
            link_plan(
                &engine,
                &request(),
                &result,
                &selection,
                LinkKind::Hard,
                &JobControl::new(),
                env,
            )
        })
        .unwrap();
        assert_eq!(act.copies(), 0);
        assert_eq!(
            act.left_out_lines(),
            ["Not linked, no links there: 2 copies"]
        );
        let junction = with_env(&fake, |env| {
            link_plan(
                &engine,
                &request(),
                &result,
                &selection,
                LinkKind::Junction,
                &JobControl::new(),
                env,
            )
        });
        let Err(OpsError::Refused(line)) = junction else {
            panic!("a junction is refused: {junction:?}");
        };
        assert_eq!(line, "Not linked: junctions are for folders");
        assert!(fits(&line), "{} cells", line.chars().count());
    }

    #[test]
    fn a_selection_that_keeps_no_copy_is_refused_whole() {
        let fake = tree();
        let engine = engine(&fake);
        let (result, mut selection) = found(&fake);
        let choice = &mut selection.choices[0];
        choice.mark.append(&mut choice.keep);
        let refused = with_env(&fake, |env| {
            delete_plan(
                &engine,
                &request(),
                &result,
                &selection,
                3,
                &JobControl::new(),
                env,
            )
        });
        assert_eq!(
            refused.unwrap_err(),
            OpsError::Refused("Refused: group 1 would keep no copy".to_owned())
        );
        assert_eq!(fake.trashed(), 0);
        assert!(fake.exists(&p("/keep/a.txt")));
    }

    #[test]
    fn delete_for_good_needs_the_typed_count_and_keeps_one() {
        let fake = tree();
        let engine = engine(&fake);
        let (result, selection) = found(&fake);
        let wrong = with_env(&fake, |env| {
            delete_plan(
                &engine,
                &request(),
                &result,
                &selection,
                1,
                &JobControl::new(),
                env,
            )
        });
        let Err(OpsError::Refused(line)) = wrong else {
            panic!("a wrong count plans nothing: {wrong:?}");
        };
        assert_eq!(line, "Typed 1, but 2 copies would go");
        assert!(fits(&line));
        let act = with_env(&fake, |env| {
            delete_plan(
                &engine,
                &request(),
                &result,
                &selection,
                2,
                &JobControl::new(),
                env,
            )
        })
        .unwrap();
        let note = act.plan.note.clone().unwrap();
        assert_eq!(note, "Deletes 2 copies for good. No undo.");
        assert!(fits(&note));
        let report = engine.run(&act.plan, &JobControl::new(), &Script::default());
        assert!(report.failed.is_empty(), "{:?}", report.failed);
        assert!(fake.exists(&p("/keep/a.txt")), "one copy always stays");
        assert!(!fake.exists(&p("/copies/a.txt")));
        assert_eq!(fake.trashed(), 0, "for good: nothing in the trash");
    }

    /// The places a delete plan removes, each with its kept copy.
    fn deleted_pairs(plan: &Plan) -> Vec<(Place, Place)> {
        plan.steps
            .iter()
            .filter_map(|step| match step {
                Step::Deduplicate { place, kept, .. } => Some((place.clone(), kept.clone())),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_delete_preview_lists_what_the_plan_deletes_and_changes_nothing() {
        let fake = tree();
        // A copy gone since the search is left out in words, by both.
        let engine = engine(&fake);
        let (result, selection) = found(&fake);
        fake.vanish(&p("/copies/again/a.txt"));
        let before = fake.snapshot();
        let (listed, left) =
            ActPlan::delete_preview(&engine, &result, &selection, &JobControl::new()).unwrap();
        assert_eq!(fake.snapshot(), before, "the preview changes nothing");
        assert_eq!(listed, vec![(p("/copies/a.txt"), p("/keep/a.txt"))]);
        let left: Vec<&str> = left.iter().map(|l| l.why.as_str()).collect();
        assert_eq!(left, ["Not deleted, gone: 1 copy"]);
        assert_eq!(left[0].chars().count(), 25);
        // The plan for the preview's count deletes exactly those places.
        let act = with_env(&fake, |env| {
            delete_plan(
                &engine,
                &request(),
                &result,
                &selection,
                listed.len() as u64,
                &JobControl::new(),
                env,
            )
        })
        .unwrap();
        assert_eq!(deleted_pairs(&act.plan), listed);
        assert_eq!(act.copies(), listed.len());
        assert_eq!(act.left_out_lines(), left);
        // The selection's own count is not the number: it counts the
        // copy that is gone.
        assert_eq!(selection.marked.len(), 2);
    }

    #[test]
    fn the_delete_preview_refuses_a_group_left_with_no_copy() {
        let fake = tree();
        let engine = engine(&fake);
        let (result, mut selection) = found(&fake);
        let choice = &mut selection.choices[0];
        choice.mark.append(&mut choice.keep);
        let refused = ActPlan::delete_preview(&engine, &result, &selection, &JobControl::new());
        assert_eq!(
            refused.unwrap_err(),
            OpsError::Refused("Refused: group 1 would keep no copy".to_owned())
        );
    }
}
