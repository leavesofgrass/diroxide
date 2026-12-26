//! What a Move into a zip does to its sources (alpha 7, lane AR2; the
//! owner's answers 194, 195, 197 and 199): one module for two callers, the
//! program and the command line. Nothing here knows the app or the
//! runtime: every function works on a registry, a plan and its outcome.
//!
//! In order:
//!
//! 1. [`from_archive`], before anything is planned: a Move out of an
//!    archive into a zip is refused.
//! 2. [`SourceTrash::look`], while planning: whether each source's place
//!    has a trash. [`no_undo_row`] and [`SourceTrash::row`] say it before
//!    the question.
//! 3. [`refuse_move`], once the plan is ready and before its question: no
//!    source may be the zip under another path, a drive root or a
//!    protected folder.
//! 4. [`remove_sources`], after the run: the files and links that are in
//!    the new zip go, then the chosen folders that are empty. A link is
//!    removed, never followed, and a folder with contents always stays.
//! 5. [`settle_undo`], for the program only: what Undo can bring back.

use std::collections::{HashMap, HashSet};

use diroxide_archive::rewrite::OLD_TO_TRASH;
use diroxide_archive::{AddOutcome, AddPlan, PackItem};
use diroxide_core::names::spell_out;
use diroxide_core::{Entry, EntryKind, Place};
use diroxide_ops::UndoRecord;
use diroxide_vfs::{OpContext, Provider, Registry, TrashCheck, VfsError};

/// A Move whose sources are inside an archive (the owner's answer 197).
pub const MOVE_FROM_ARCHIVE: &str = "Move from an archive is refused. Use Copy.";

/// The first row when a source would be removed for good: the add is not
/// recorded for Undo.
pub const NO_UNDO_SOURCES: &str = "No Undo: sources removed for good";

/// The first row when the old zip is not kept: the add is not recorded for
/// Undo.
pub const NO_UNDO_OLD_COPY: &str = "No Undo: old copy is not kept";

/// The row of a Move with a source whose place has no trash.
pub const SOURCES_FOR_GOOD: &str = "Sources: removed for good, no trash";

/// The old copy's row when the settings keep none.
const OLD_COPY_GOES: &str = "Old copy: not kept, as the settings say";

/// The old copy's row when it is kept and the add has no Undo.
const OLD_COPY_IN_TRASH: &str = "Old copy: to the trash, without Undo";

/// The most sources named one by one when they could not be removed.
const MAX_NAMED: usize = 20;

/// The refusal of a Move of members of an archive, `None` when no source
/// is inside one. Ask it first: before a question and before the plan.
pub fn from_archive(sources: &[Place]) -> Option<&'static str> {
    sources
        .iter()
        .any(|place| place.archive().is_some())
        .then_some(MOVE_FROM_ARCHIVE)
}

/// Whether the place of each chosen source has a trash.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceTrash {
    /// Each chosen source, as chosen, and whether the trash takes it.
    chosen: Vec<(Place, bool)>,
}

impl SourceTrash {
    /// Asks each source's place whether its trash takes the source, with
    /// all it holds. A source that is not there is no error: the plan says
    /// it. Where the trash cannot be asked, the place's own word counts,
    /// so nothing is removed for good on a doubt.
    pub fn look(registry: &Registry, sources: &[Place], ctx: &OpContext) -> Self {
        let has_trash = |place: &Place| {
            registry.resolve(place).is_ok_and(|provider| {
                provider
                    .trash_gate(place, ctx)
                    .map_or_else(|_| provider.capabilities(place).trash, |gate| gate.allows())
            })
        };
        Self {
            chosen: sources
                .iter()
                .map(|place| (place.clone(), has_trash(place)))
                .collect(),
        }
    }

    /// Whether any source would be removed for good.
    pub fn any_for_good(&self) -> bool {
        self.chosen.iter().any(|(_, trash)| !trash)
    }

    /// The row that says so, before the job.
    pub fn row(&self) -> Option<&'static str> {
        self.any_for_good().then_some(SOURCES_FOR_GOOD)
    }

    /// Whether the trash takes what lies in the chosen source that holds
    /// `place`; `None` when it is in none of them.
    fn trash_of(&self, place: &Place) -> Option<bool> {
        self.chosen
            .iter()
            .find(|(chosen, _)| place == chosen || place.is_within(chosen))
            .map(|(_, trash)| *trash)
    }
}

/// The question's first row when the add is not recorded for Undo: a
/// source would be removed for good, or the old zip is not kept in the
/// trash (`old_kept` false). For a Copy, `sources` is `None`.
pub fn no_undo_row(sources: Option<&SourceTrash>, old_kept: bool) -> Option<&'static str> {
    if sources.is_some_and(SourceTrash::any_for_good) {
        Some(NO_UNDO_SOURCES)
    } else if old_kept {
        None
    } else {
        Some(NO_UNDO_OLD_COPY)
    }
}

/// The plan's rows for the question, its summary left out, with the old
/// copy's row made true: the plan knows the place only, not the setting
/// that keeps no old copy (`old_kept`), nor that a source goes for good.
/// Show [`no_undo_row`] and [`SourceTrash::row`] before them.
pub fn plan_rows(plan: &AddPlan, sources: Option<&SourceTrash>, old_kept: bool) -> Vec<String> {
    let summary = plan.summary();
    let undone = no_undo_row(sources, old_kept).is_none();
    plan.rows()
        .into_iter()
        .filter(|row| *row != summary)
        .map(|row| match row.as_str() {
            OLD_TO_TRASH if !old_kept => OLD_COPY_GOES.to_owned(),
            OLD_TO_TRASH if !undone => OLD_COPY_IN_TRASH.to_owned(),
            _ => row,
        })
        .collect()
}

/// Whether two entries are one entry on a disk, by volume and file number;
/// `None` when a side does not know its own.
fn same_identity(a: &Entry, b: &Entry) -> Option<bool> {
    Some(a.volume.zip(a.inode)? == b.volume.zip(b.inode)?)
}

/// Whether `other` is the zip: by identity, or, where a place gives no
/// identity, by its name, size and time.
fn is_the_zip(zip: &Entry, other: &Entry) -> bool {
    same_identity(zip, other).unwrap_or_else(|| {
        zip.name.to_lowercase() == other.name.to_lowercase()
            && zip.size == other.size
            && zip.modified == other.modified
    })
}

/// A place's name, hidden characters spelled out.
fn name_of(place: &Place) -> String {
    let name = place
        .name()
        .map_or_else(|| place.to_string(), str::to_owned);
    spell_out(&name).into_owned()
}

/// Why a chosen source is never moved away: a drive or file-system root, a
/// mounted drive, or a protected folder or one that holds one, as the copy
/// engine refuses them. `protected` is the caller's list, the home folder
/// among it.
fn anchored(
    registry: &Registry,
    source: &Place,
    protected: &[Place],
    ctx: &OpContext,
) -> Option<String> {
    let mounted = || {
        registry
            .resolve(source)
            .and_then(|provider| provider.volume(source, ctx))
            .is_ok_and(|v| v.root.is_within(source) && source.is_within(&v.root))
    };
    if source.is_root() || mounted() {
        return Some(format!("Not moved: {} is a whole drive", name_of(source)));
    }
    protected
        .iter()
        .any(|guarded| guarded.is_within(source))
        .then(|| format!("Not moved, protected: {}", name_of(source)))
}

/// Why this Move must not run, in words, `None` when it may: a source that
/// is the zip itself, or a folder that reaches it, by another path (a
/// link, a junction, a mapped drive, a second name): "Source reaches
/// course.zip: not moved"; or a source no Move may take away. Ask it when
/// the plan is ready, before its question.
pub fn refuse_move(
    registry: &Registry,
    plan: &AddPlan,
    sources: &SourceTrash,
    protected: &[Place],
    ctx: &OpContext,
) -> Option<String> {
    for (source, _) in &sources.chosen {
        if let Some(refusal) = anchored(registry, source, protected, ctx) {
            return Some(refusal);
        }
    }
    let reaches = || {
        Some(format!(
            "Source reaches {}: not moved",
            spell_out(&plan.archive_name())
        ))
    };
    let stat = |place: &Place| registry.resolve(place).and_then(|p| p.stat(place, ctx));
    // A zip that cannot be looked at cannot be told from a source.
    let Ok(zip) = stat(&plan.archive) else {
        return reaches();
    };
    // The same file has the same size, so few sources need a look.
    let added = new_items(plan)
        .filter(|item| item.kind == EntryKind::File && item.size == plan.archive_bytes)
        .map(|item| &item.source);
    // By its own path the zip is left out already, and stays.
    let left_out = plan
        .pack
        .left_out
        .iter()
        .map(|(place, _)| place)
        .filter(|place| **place != plan.archive);
    for place in added.chain(left_out) {
        if stat(place).is_ok_and(|entry| is_the_zip(&zip, &entry)) {
            return reaches();
        }
    }
    // A link to a folder the zip is in: removing it would leave the zip,
    // but the zip would then hold a link to where it was itself.
    let chain: Vec<Place> =
        std::iter::successors(Some(plan.archive.clone()), Place::parent).collect();
    let through = |link: &Place| {
        let mut below: Vec<&str> = Vec::new();
        chain.iter().any(|place| {
            let Some(name) = place.name() else {
                return false;
            };
            below.push(name);
            let target = below
                .iter()
                .rev()
                .try_fold(link.clone(), |at, &name| at.join(name));
            target.is_ok_and(|place| stat(&place).is_ok_and(|entry| is_the_zip(&zip, &entry)))
        })
    };
    if new_items(plan)
        .filter(|item| item.kind == EntryKind::Link)
        .any(|item| through(&item.source))
    {
        return reaches();
    }
    None
}

/// The plan's new entries, in the order they are written: the items that
/// do not come out of the old zip.
pub fn new_items(plan: &AddPlan) -> impl Iterator<Item = &PackItem> {
    plan.pack.items.iter().filter(|item| {
        item.source
            .archive()
            .is_none_or(|(container, _)| *container != plan.archive)
    })
}

/// What became of a Move's sources.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Removed {
    /// The places now in the trash: folders before their files, the
    /// shallowest first, so a restore in this order finds each parent.
    pub trashed: Vec<Place>,
    /// The places removed for good, where there is no trash.
    pub for_good: Vec<Place>,
    /// The places that are gone and that the trash does not hold.
    pub lost: Vec<Place>,
    /// The places that could not be removed, with the reason in words.
    pub not_removed: Vec<(Place, String)>,
}

impl Removed {
    /// The lines said after the job, the problem first: "Not removed:
    /// notes.txt", up to twenty, then "Not removed too: 5 more". Empty
    /// when every source went.
    pub fn lines(&self) -> Vec<String> {
        let mut lines = named("Not removed", self.not_removed.iter().map(|(p, _)| p));
        lines.extend(named("Not in the trash", self.lost.iter()));
        lines
    }
}

/// "Not removed: notes.txt" for each place, up to [`MAX_NAMED`], then the
/// count of the rest.
fn named<'a>(what: &str, places: impl Iterator<Item = &'a Place>) -> Vec<String> {
    let places: Vec<&Place> = places.collect();
    let mut lines: Vec<String> = places
        .iter()
        .take(MAX_NAMED)
        .map(|place| format!("{what}: {}", name_of(place)))
        .collect();
    if places.len() > MAX_NAMED {
        lines.push(format!("{what} too: {} more", places.len() - MAX_NAMED));
    }
    lines
}

/// Removes the sources of a Move that ran: each file and link in
/// [`AddOutcome::written`], then each chosen folder, and each folder in
/// it, that is empty by then, the deepest first. They go to the trash
/// where [`SourceTrash`] found one, and for good only where it found none.
///
/// Stays where it is: a file that was skipped, one that changed since it
/// was read, anything that is the new zip, a folder with contents (hidden
/// ones count), and a folder the plan left out, with every folder above
/// it. Nothing goes after a Copy, or when the zip did not change. A cancel
/// of `ctx` stops it, and what is left is said as not removed.
pub fn remove_sources(
    registry: &Registry,
    plan: &AddPlan,
    outcome: &AddOutcome,
    sources: &SourceTrash,
    ctx: &OpContext,
) -> Removed {
    let mut removed = Removed::default();
    if !plan.moving || !outcome.changed {
        return removed;
    }
    // Asked without the job's token, so a cancel is told from a fault.
    let zip = registry
        .resolve(&plan.archive)
        .and_then(|p| p.stat(&plan.archive, &OpContext::new()));
    let sizes: HashMap<&Place, u64> = new_items(plan)
        .filter(|item| item.kind == EntryKind::File)
        .map(|item| (&item.source, item.size))
        .collect();
    for place in &outcome.written {
        if ctx.cancel.is_cancelled() {
            removed.not_removed.push((place.clone(), "stopped".into()));
            continue;
        }
        let entry = match registry.resolve(place).and_then(|p| p.stat(place, ctx)) {
            Ok(entry) => entry,
            // Gone already, by another hand: nothing to remove or restore.
            Err(VfsError::NotFound) => continue,
            Err(error) => {
                removed.not_removed.push((place.clone(), error.to_string()));
                continue;
            }
        };
        let kept = match &zip {
            Ok(zip) if is_the_zip(zip, &entry) => Some("it is the zip"),
            Err(_) => Some("the zip could not be looked at"),
            _ if entry.kind == EntryKind::Folder && entry.link.is_none() => {
                Some("a folder is there now")
            }
            _ if sizes
                .get(place)
                .is_some_and(|&size| entry.size.unwrap_or(0) != size) =>
            {
                Some("it changed since it was read")
            }
            _ => None,
        };
        match kept {
            Some(why) => removed.not_removed.push((place.clone(), why.into())),
            None => remove_one(registry, place, sources, ctx, &mut removed),
        }
    }
    let files = std::mem::take(&mut removed.trashed);
    remove_empty_folders(registry, plan, sources, ctx, &mut removed);
    // Removed deepest first, restored shallowest first.
    removed.trashed.reverse();
    removed.trashed.sort_by_key(depth);
    removed.trashed.extend(files);
    removed
}

/// How many folders a place lies under.
fn depth(place: &Place) -> usize {
    std::iter::successors(place.parent(), Place::parent).count()
}

/// Removes one file, link or empty folder, to the trash or for good, and
/// notes what became of it.
fn remove_one(
    registry: &Registry,
    place: &Place,
    sources: &SourceTrash,
    ctx: &OpContext,
    removed: &mut Removed,
) {
    let provider = match registry.resolve(place) {
        Ok(provider) => provider,
        Err(error) => {
            removed.not_removed.push((place.clone(), error.to_string()));
            return;
        }
    };
    let done = match sources.trash_of(place) {
        // Not one of the chosen sources: never touched.
        None => Err("not a chosen source".to_owned()),
        Some(false) => provider
            .remove(place, ctx)
            .map(|()| removed.for_good.push(place.clone()))
            .map_err(|error| error.to_string()),
        Some(true) => match provider.trash(place, ctx) {
            Ok(TrashCheck::GoneNotInTrash) => {
                removed.lost.push(place.clone());
                Ok(())
            }
            Ok(TrashCheck::InTrash | TrashCheck::NotChecked) if !is_there(&*provider, place) => {
                removed.trashed.push(place.clone());
                Ok(())
            }
            Ok(_) => Err("still there after the trash".to_owned()),
            Err(error) => Err(error.to_string()),
        },
    };
    if let Err(why) = done {
        removed.not_removed.push((place.clone(), why));
    }
}

/// Whether an entry is at a place, whatever the job's token says.
fn is_there(provider: &dyn Provider, place: &Place) -> bool {
    provider.stat(place, &OpContext::new()).is_ok()
}

/// The chosen folders, and the folders in them, that are empty now go, the
/// deepest first. Each is listed again right before it goes.
fn remove_empty_folders(
    registry: &Registry,
    plan: &AddPlan,
    sources: &SourceTrash,
    ctx: &OpContext,
    removed: &mut Removed,
) {
    // The folders the plan left out are not in the zip: they stay, and so
    // does every folder above them.
    let mut stays: HashSet<Place> = HashSet::new();
    for (place, _) in &plan.pack.left_out {
        let mut at = Some(place.clone());
        while let Some(place) = at {
            at = place.parent();
            if !stays.insert(place) {
                break;
            }
        }
    }
    for (chosen, _) in &sources.chosen {
        let Ok(provider) = registry.resolve(chosen) else {
            continue;
        };
        let real_folder = |entry: &Entry| entry.kind == EntryKind::Folder && entry.link.is_none();
        if !provider.stat(chosen, ctx).is_ok_and(|e| real_folder(&e)) {
            continue;
        }
        // Every folder after the one that holds it.
        let mut folders = vec![chosen.clone()];
        let mut next = 0;
        while let Some(folder) = folders.get(next).cloned() {
            next += 1;
            let Ok(entries) = provider.list(&folder, ctx) else {
                continue;
            };
            folders.extend(
                entries
                    .iter()
                    .filter(|entry| real_folder(entry))
                    .filter_map(|entry| folder.join(&entry.name).ok()),
            );
        }
        for folder in folders.iter().rev().filter(|f| !stays.contains(*f)) {
            if provider.list(folder, ctx).is_ok_and(|held| held.is_empty()) {
                remove_one(registry, folder, sources, ctx, removed);
            }
        }
    }
}

/// Makes the job's Undo record true after the removal. With every source
/// in the trash and the old zip too, the record brings all of them back.
/// Otherwise it is emptied: an Undo would put the new zip in the trash,
/// and with it the only copy of what was removed for good.
pub fn settle_undo(
    undo: &mut UndoRecord,
    sources: Option<&SourceTrash>,
    old_in_trash: bool,
    removed: &Removed,
) {
    let complete = no_undo_row(sources, old_in_trash).is_none()
        && removed.for_good.is_empty()
        && removed.lost.is_empty();
    if complete {
        undo.trashed.extend(removed.trashed.iter().cloned());
    } else {
        *undo = UndoRecord {
            job: undo.job,
            kind: undo.kind,
            origin: undo.origin.clone(),
            ..UndoRecord::default()
        };
    }
}
