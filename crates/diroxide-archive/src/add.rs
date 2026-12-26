//! Adding files to a zip (alpha 7, the owner's answers 194 and 195): Copy
//! and Move into a zip, by the same rewrite as [`crate::rewrite`]. The old
//! members come first, in their order and read by record, the replaced
//! ones left out; the new files come last, read from their own places. The
//! new zip is written beside the old one, tested, and only then put in its
//! place, the old one to the trash.
//!
//! The plan is made in rounds: [`plan_add`] gives every name that is taken
//! and has no answer yet ([`AddPlanned::Clashes`]); the caller asks, and
//! calls again with the answers, until the plan is ready. So every
//! question is asked before the job starts.
//!
//! Folders merge; a file is never put where a folder is, nor a folder
//! where a file is: the second one is left out, with all it holds, and
//! said. Names are compared without regard to case, and a new file takes
//! the zip's own spelling of a folder or of a file it replaces.
//!
//! In a zip that holds a locked file, every new file is locked with the
//! zip's password, asked once. Locked sources are unlocked with their own
//! archive's password, asked once for each source archive, and never with
//! the zip's.
//!
//! No source is ever removed here. After a Move, [`AddOutcome::written`]
//! says which files and links are in the new zip; only those may go.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Read;

use diroxide_core::format::{count, grouped, human_size};
use diroxide_core::names::spell_out;
use diroxide_core::{
    ConflictAction, ConflictKind, Entry, EntryKind, JobId, Message, Place, Secret,
};
use diroxide_ops::{Conflict, JobReport};
use diroxide_vfs::names::{numbered_name, unused_name};
use diroxide_vfs::{OpContext, VfsError};

use crate::error::ArchiveError;
use crate::format::ArchiveFormat;
use crate::index::{Index, ROOT, RecordFlags, RecordKind, is_locked};
use crate::job::JobEnv;
use crate::limits::limit_words;
use crate::pack::{Excludes, PackItem, PackPlan, SourceWalk, walk_sources};
use crate::provider::ArchiveProvider;
use crate::request::StorePaths;
use crate::rewrite::{
    Beside, OLD_NOT_KEPT, OLD_TO_TRASH, build_items, fates, finished, leaf, member_place,
    not_kept_line, not_started, open_for_rewrite, pack_over, safe_path, trashed_line, unlock,
};
use crate::run_pack::{SourceContexts, run_pack_with};
use crate::secrets::JobSecrets;
use crate::unpack::skipped_line;
use crate::write::WriteItem;

/// The refusal of an answer an add cannot carry out: rename, replace only
/// if newer, or cancel.
pub const ANSWER_REFUSED: &str = "Only replace, skip or keep both here";

/// The row of a Move: when the sources go.
pub const SOURCES_REMOVED: &str = "Sources removed after the zip is tested";

/// The row when the zip holds a locked file, so new files are locked too.
pub const NEW_FILES_LOCKED: &str = "New files locked with the zip's password";

/// Why a file was skipped: its name is in the zip, and the answer was to
/// skip it.
const NAME_TAKEN: &str = "name taken";
/// Why a file was skipped: a folder has its name.
const FOLDER_THERE: &str = "a folder has its name here";
/// Why a folder and all it holds were skipped: a file has its name.
const FILE_THERE: &str = "a file has its name here";
/// Why a file was skipped: an earlier source has its name.
const SOURCE_THERE: &str = "another source has its name";
/// Why a file was skipped: there is no numbered name left for it.
const NO_FREE_NAME: &str = "no free numbered name after 999 tries";

/// The most skipped entries the question's rows name one by one.
const MAX_SKIPPED_ROWS: usize = 20;

/// What to add, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddRequest {
    /// The files and folders to add, from any provider, a member of
    /// another archive included. A folder comes with all it holds.
    pub sources: Vec<Place>,
    /// The zip they go into.
    pub archive: Place,
    /// The folder inside the zip, `/` between names; empty for its top.
    pub folder: String,
    /// Whether this is a Move. It changes the words only: the caller
    /// removes the sources, by [`AddOutcome::written`].
    pub moving: bool,
    /// The answers to the clashes met so far.
    pub answers: AddAnswers,
}

/// The answers to the names that are taken. Replace, Skip and Keep both
/// are carried out; any other action is refused ([`ANSWER_REFUSED`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddAnswers {
    /// One answer by the taken path in the zip ([`AddClash::path`]).
    pub by_path: HashMap<String, ConflictAction>,
    /// The answer for every clash with none of its own.
    pub rest: Option<ConflictAction>,
}

/// One name that is taken in the zip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddClash {
    /// The path of the member that has the name, as the zip spells it: the
    /// key of its answer in [`AddAnswers::by_path`].
    pub path: String,
    /// The clash as the copy engine's question takes it. Its
    /// `keep_both_name` is the name that Keep both will write, or empty
    /// when no numbered name is free (the file is then skipped).
    pub conflict: Conflict,
}

/// What [`plan_add`] gives back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddPlanned {
    /// These names are taken and have no answer yet: ask, then plan again
    /// with the answers. Never empty.
    Clashes(Vec<AddClash>),
    /// Everything is settled: ask the plan's question, then run it.
    Ready(Box<AddPlan>),
}

/// An add decided before it starts: the pack plan that runs it, and what
/// the question and the rows say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddPlan {
    /// The pack plan the runner writes: the old members that stay, then
    /// the new ones.
    pub pack: PackPlan,
    /// The zip added to.
    pub archive: Place,
    /// Its size: what is written again.
    pub archive_bytes: u64,
    /// Whether this is a Move.
    pub moving: bool,
    /// The folder inside the zip, as the zip spells it; empty for the top.
    pub folder: String,
    /// The files and links added under a name that was free.
    pub added: u64,
    /// The bytes those hold.
    pub added_bytes: u64,
    /// The members replaced.
    pub replaced: u64,
    /// The sources skipped because of their name: the files and links, or
    /// the folders when only empty folders were.
    pub skipped: u64,
    /// The sources that cannot be added: a device, a link that cannot be
    /// read.
    pub not_addable: u64,
    /// What the rewrite loses or changes beyond the request, in words,
    /// each within 40 cells.
    pub notes: Vec<String>,
    /// Whether the zip's password is asked.
    pub locked: bool,
    /// Whether the old zip goes to the trash, so Undo restores it.
    pub keeps_old: bool,
    /// The new files that are written locked.
    new_locked: u64,
    /// The locked sources that are written unlocked.
    unlocked: u64,
    /// The new folders.
    folders: u64,
    /// Whether `skipped` counts folders, no file having been skipped.
    only_folders_skipped: bool,
    /// The names of the chosen sources that put something in the zip.
    items: Vec<String>,
    /// The member the password is tried on, and whether to read it whole.
    proof: Option<(u32, bool)>,
    /// Each source archive that needs its password, and a member of it to
    /// try the password on.
    locked_sources: Vec<(Place, Place)>,
    /// The number of the first new item.
    first_new: usize,
}

/// The sources left out, each with the reason in words.
type LeftOut = Vec<(Place, String)>;

/// A source entry the walk found.
struct Found {
    item: PackItem,
    write_item: WriteItem,
    entry: Entry,
    /// Which of the chosen sources it came with.
    source: usize,
}

/// What has a name in a folder of the new zip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Held {
    /// A folder of the old zip, by record.
    OldFolder(u32),
    /// A file, a link or a special entry of the old zip, by record.
    OldFile(u32),
    /// A new folder, by its number in [`Tree::dirs`].
    NewFolder(usize),
    /// A new file, or a name kept for one.
    NewFile,
}

/// A folder of the new zip.
struct Dir {
    /// Its path as it is written; empty for the top.
    path: String,
    /// What it holds, by lowercase name. A zip may hold names that differ
    /// by case only, so one key may have several.
    names: BTreeMap<String, Vec<(String, Held)>>,
}

impl Dir {
    fn join(&self, name: &str) -> String {
        if self.path.is_empty() {
            name.to_owned()
        } else {
            format!("{}/{name}", self.path)
        }
    }

    fn hold(&mut self, name: &str, held: Held) {
        self.names
            .entry(name.to_lowercase())
            .or_default()
            .push((name.to_owned(), held));
    }

    /// What has this name, whatever its case: `wanted` chooses the kind,
    /// and the exact spelling wins over another one.
    fn find(&self, name: &str, wanted: impl Fn(Held) -> bool) -> Option<Held> {
        let held = self.names.get(&name.to_lowercase())?;
        let mut fitting = held.iter().filter(|(_, held)| wanted(*held));
        let first = fitting.next()?;
        if first.0 == name {
            return Some(first.1);
        }
        Some(
            fitting
                .find(|(spelling, _)| spelling == name)
                .unwrap_or(first)
                .1,
        )
    }

    /// The free numbered name next to everything here, old and new.
    fn free_name(&self, name: &str) -> Option<String> {
        // Only the names that start as the numbered ones do can be in the
        // way, so a large folder is not read again for every clash.
        let (two, three) = (numbered_name(name, 2), numbered_name(name, 3));
        let start: String = two
            .chars()
            .zip(three.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a)
            .collect::<String>()
            .to_lowercase();
        let near: Vec<&str> = self
            .names
            .range(start.clone()..)
            .map(|(name, _)| name.as_str())
            .take_while(|name| name.starts_with(&start))
            .collect();
        unused_name(name, &near)
    }
}

/// The folders of the new zip, read from the old one as they are needed.
struct Tree<'a> {
    index: &'a Index,
    dirs: Vec<Dir>,
    old: HashMap<u32, usize>,
}

impl Tree<'_> {
    /// The number of an old folder.
    fn old_folder(&mut self, id: u32) -> usize {
        if let Some(&at) = self.old.get(&id) {
            return at;
        }
        let mut dir = Dir {
            path: if id == ROOT {
                String::new()
            } else {
                self.index.path(id)
            },
            names: BTreeMap::new(),
        };
        for &child in self.index.children(id) {
            let folder = self
                .index
                .record(child)
                .is_some_and(|r| r.kind == RecordKind::Folder);
            dir.hold(
                self.index.name(child),
                if folder {
                    Held::OldFolder(child)
                } else {
                    Held::OldFile(child)
                },
            );
        }
        self.dirs.push(dir);
        self.old.insert(id, self.dirs.len() - 1);
        self.dirs.len() - 1
    }

    /// Puts a source folder in folder `at`: the number of the folder its
    /// members go into, and its path when it is a new one. `Err` with the
    /// reason when a file has its name.
    fn folder(&mut self, at: usize, name: &str) -> Result<(usize, Option<String>), &'static str> {
        let dir = &self.dirs[at];
        match dir.find(name, |h| {
            matches!(h, Held::OldFolder(_) | Held::NewFolder(_))
        }) {
            Some(Held::OldFolder(id)) => return Ok((self.old_folder(id), None)),
            Some(Held::NewFolder(at)) => return Ok((at, None)),
            _ => {}
        }
        if dir.find(name, |_| true).is_some() {
            return Err(FILE_THERE);
        }
        let path = dir.join(name);
        self.dirs.push(Dir {
            path: path.clone(),
            names: BTreeMap::new(),
        });
        let made = self.dirs.len() - 1;
        self.dirs[at].hold(name, Held::NewFolder(made));
        Ok((made, Some(path)))
    }

    /// Puts a source file or link in folder `at`.
    fn file(&mut self, at: usize, name: &str) -> Step {
        let dir = &mut self.dirs[at];
        if dir.find(name, |h| h == Held::NewFile).is_some() {
            return Step::Skip(SOURCE_THERE);
        }
        if let Some(Held::OldFile(id)) = dir.find(name, |h| matches!(h, Held::OldFile(_))) {
            dir.hold(name, Held::NewFile);
            return Step::Clash { at, id };
        }
        if dir.find(name, |_| true).is_some() {
            return Step::Skip(FOLDER_THERE);
        }
        dir.hold(name, Held::NewFile);
        Step::Write(dir.join(name))
    }
}

/// What becomes of one source entry.
enum Step {
    /// Written at this path, a free one.
    Write(String),
    /// A folder that is there already: nothing to write.
    Merge,
    /// Its name, in folder `at`, is that of the old member `id`.
    Clash { at: usize, id: u32 },
    /// Skipped, with the reason.
    Skip(&'static str),
}

/// The number of the folder in the zip the sources go into.
fn target_folder(index: &Index, folder: &str, spoken: &str) -> Result<u32, ArchiveError> {
    let folder = folder.trim_matches('/');
    index
        .find(folder)
        .filter(|&id| {
            id == ROOT
                || index
                    .record(id)
                    .is_some_and(|r| r.kind == RecordKind::Folder)
        })
        .ok_or_else(|| ArchiveError::Refused(format!("{} is not in {spoken}", spell_out(folder))))
}

/// Walks the sources, and checks every name found.
fn find_sources(
    archives: &ArchiveProvider,
    request: &AddRequest,
    spoken: &str,
    ctx: &OpContext,
) -> Result<(Vec<Found>, LeftOut), ArchiveError> {
    let registry = archives.registry()?;
    let excludes = Excludes::new(&[])?;
    let walk = SourceWalk {
        destination: &request.archive,
        excludes: &excludes,
        store_paths: StorePaths::Relative,
        keep_owner: false,
        files_only: None,
        adding: true,
    };
    let mut found = Vec::new();
    let mut left_out = LeftOut::new();
    let mut seen = HashSet::new();
    for (source, place) in request.sources.iter().enumerate() {
        if !seen.insert(place) {
            continue;
        }
        let walked = walk_sources(&registry, std::slice::from_ref(place), &walk, ctx)?;
        left_out.extend(walked.left_out);
        for ((item, write_item), entry) in walked
            .items
            .into_iter()
            .zip(walked.write_items)
            .zip(walked.entries)
        {
            safe_path(&item.name, spoken)?;
            found.push(Found {
                item,
                write_item,
                entry,
                source,
            });
        }
    }
    Ok((found, left_out))
}

/// Settles where every source entry goes, in the order found, a folder
/// before its members.
fn settle(tree: &mut Tree<'_>, found: &[Found], base: usize) -> Vec<Step> {
    let mut steps = Vec::with_capacity(found.len());
    // Where the members of each folder of the current source go, by the
    // folder's path in the source.
    let mut homes: HashMap<&str, Result<usize, &'static str>> = HashMap::new();
    let mut source = None;
    for one in found {
        if source != Some(one.source) {
            homes.clear();
            source = Some(one.source);
        }
        let path = one.item.name.as_str();
        let home = match path.rsplit_once('/') {
            Some((parent, _)) => homes.get(parent).copied().unwrap_or(Err(FILE_THERE)),
            None => Ok(base),
        };
        let folder = one.item.kind == EntryKind::Folder;
        steps.push(match home {
            Err(reason) => {
                if folder {
                    homes.insert(path, Err(reason));
                }
                Step::Skip(reason)
            }
            Ok(at) if folder => match tree.folder(at, leaf(path)) {
                Ok((inside, made)) => {
                    homes.insert(path, Ok(inside));
                    made.map_or(Step::Merge, Step::Write)
                }
                Err(reason) => {
                    homes.insert(path, Err(reason));
                    Step::Skip(reason)
                }
            },
            Ok(at) => tree.file(at, leaf(path)),
        });
    }
    steps
}

/// Plans an add: opens the zip, walks the sources, and settles every name.
/// Gives the names that are taken and have no answer, or the plan. Nothing
/// is read but the listings, and nothing is written. Refused in words: any
/// archive a rewrite refuses, one that is a zip by its bytes only, a
/// source that is the zip or lies inside it, a name that is not safe, an
/// old member that cannot be read and so not kept, a result over the
/// limits, too little room for a second copy, and nothing to add.
pub fn plan_add(
    archives: &ArchiveProvider,
    request: &AddRequest,
    job: JobId,
    ctx: &OpContext,
) -> Result<AddPlanned, ArchiveError> {
    let refuse = |line: String| Err(ArchiveError::Refused(line));
    let archive = &request.archive;
    let answers = &request.answers;
    if answers.by_path.values().chain(&answers.rest).any(|action| {
        !matches!(
            action,
            ConflictAction::Replace | ConflictAction::Skip | ConflictAction::KeepBoth
        )
    }) {
        return refuse(ANSWER_REFUSED.to_owned());
    }
    let (spoken, opened) = open_for_rewrite(archives, archive, ctx)?;
    if opened.sniffed().by_name != Some(ArchiveFormat::Zip) {
        return refuse(format!("{spoken} is not a .zip by name: read only"));
    }
    let root = archive.clone().into_archive();
    for source in &request.sources {
        // The parent of an archive's top is the folder the archive is in,
        // so the zip and its top are looked for each by itself.
        let inside = source.is_within(&root);
        if source.is_within(archive) || (inside && root.is_within(source)) {
            return refuse(format!("{spoken} cannot be added to itself"));
        }
        if inside {
            return refuse(format!("Source is inside {spoken}"));
        }
    }
    let index = opened.index();
    let into = target_folder(index, &request.folder, &spoken)?;
    let (found, mut left_out) = find_sources(archives, request, &spoken, ctx)?;
    let not_addable = left_out.len() as u64;

    let mut tree = Tree {
        index,
        dirs: Vec::new(),
        old: HashMap::new(),
    };
    let base = tree.old_folder(into);
    let folder = tree.dirs[base].path.clone();
    let steps = settle(&mut tree, &found, base);

    // Every new name has its place now, so the numbered names are free
    // beside all of them. Each clash keeps its own, whatever its answer,
    // so the name in the question is the name written.
    let mut clashes = Vec::new();
    let mut written: Vec<(usize, String)> = Vec::new();
    let mut replaced = HashSet::new();
    let (mut skipped_files, mut skipped_folders) = (0u64, 0u64);
    for (n, (one, step)) in found.iter().zip(steps).enumerate() {
        let mut skip = |reason: &str| {
            if one.item.kind == EntryKind::Folder {
                skipped_folders += 1;
            } else {
                skipped_files += 1;
            }
            left_out.push((one.item.source.clone(), reason.to_owned()));
        };
        match step {
            Step::Merge => {}
            Step::Write(path) => written.push((n, path)),
            Step::Skip(reason) => skip(reason),
            Step::Clash { at, id } => {
                let dir = &mut tree.dirs[at];
                let numbered = dir.free_name(leaf(&one.item.name));
                if let Some(name) = &numbered {
                    dir.hold(name, Held::NewFile);
                }
                let path = index.path(id);
                match answers.by_path.get(&path).or(answers.rest.as_ref()) {
                    Some(ConflictAction::Replace) => {
                        replaced.insert(id);
                        written.push((n, path));
                    }
                    Some(ConflictAction::KeepBoth) => match numbered {
                        Some(name) => written.push((n, dir.join(&name))),
                        None => skip(NO_FREE_NAME),
                    },
                    Some(_) => skip(NAME_TAKEN),
                    None => clashes.push(AddClash {
                        conflict: Conflict {
                            kind: ConflictKind::FileOverFile,
                            source: one.item.source.clone(),
                            target: member_place(archive, &path),
                            source_entry: one.entry.clone(),
                            target_entry: index.entry(id).ok_or(VfsError::NotFound)?,
                            keep_both_name: numbered.unwrap_or_default(),
                        },
                        path,
                    }),
                }
            }
        }
    }
    if !clashes.is_empty() {
        return Ok(AddPlanned::Clashes(clashes));
    }
    let skipped = if skipped_files > 0 {
        skipped_files
    } else {
        skipped_folders
    };
    if written.is_empty() {
        let nothing = format!("Nothing to add to {spoken}");
        return refuse(match skipped + not_addable {
            0 => nothing,
            n => format!("{nothing}: {n} skipped"),
        });
    }

    let fates = fates(index, &replaced, &HashMap::new());
    let mut built = build_items(index, &fates, archive, &[], &spoken, &|id| {
        opened.stored(id)
    })?;
    // A locked file, a replaced one too, makes this a zip with a password.
    // It is proven on one that stays, where there is one.
    let locked_files = || {
        (0..index.len() as u32).filter(|&id| {
            index.record(id).is_some_and(|r| {
                r.kind == RecordKind::File && r.flags.contains(RecordFlags::ENCRYPTED)
            })
        })
    };
    let locked_file = locked_files()
        .find(|id| !replaced.contains(id))
        .map(|id| (id, false))
        .or_else(|| locked_files().next().map(|id| (id, true)));
    // A locked link that stays needs the password too, for its target; it
    // locks nothing new.
    let proof = locked_file.or(built.locked.map(|id| (id, false)));

    let first_new = built.items.len();
    let mut plan_items: Vec<String> = Vec::new();
    let mut last_source = None;
    let (mut added, mut added_bytes, mut folders) = (0u64, 0u64, 0u64);
    let (mut new_locked, mut unlocked, mut new_bytes) = (0u64, 0u64, 0u64);
    let mut locked_sources: Vec<(Place, Place)> = Vec::new();
    let mut asked = HashSet::new();
    let mut found: Vec<Option<Found>> = found.into_iter().map(Some).collect();
    let replaced_paths: HashSet<String> = replaced.iter().map(|&id| index.path(id)).collect();
    for (n, path) in written {
        let Some(one) = found.get_mut(n).and_then(Option::take) else {
            continue;
        };
        if last_source != Some(one.source) {
            last_source = Some(one.source);
            let source = &request.sources[one.source];
            plan_items.push(source.name().unwrap_or("item").to_owned());
        }
        if one.item.kind == EntryKind::Folder {
            folders += 1;
        } else {
            new_bytes += one.item.size;
            if !replaced_paths.contains(&path) {
                added += 1;
                added_bytes += one.item.size;
            }
        }
        if one.item.kind == EntryKind::File {
            new_locked += u64::from(locked_file.is_some());
            if let Some((container, _)) = one.item.source.archive()
                && is_locked(&one.entry)
            {
                unlocked += u64::from(locked_file.is_none());
                if asked.insert(container.clone()) {
                    locked_sources.push((container.clone(), one.item.source.clone()));
                }
            }
        }
        built.push_new(
            PackItem {
                name: path.clone(),
                ..one.item
            },
            WriteItem {
                name: path,
                plain: locked_file.is_none(),
                ..one.write_item
            },
        );
    }

    let limits = archives.limits();
    if built.items.len() > limits.max_entries {
        return refuse(format!(
            "Too many entries for {spoken}: the limit is {}",
            grouped(limits.max_entries as u64)
        ));
    }
    let total = built
        .items
        .iter()
        .fold(0u64, |sum, item| sum.saturating_add(item.size));
    if total > limits.max_total_bytes {
        return refuse(format!(
            "Too large for {spoken}: the limit is {}",
            limit_words(limits.max_total_bytes)
        ));
    }
    let archive_bytes = opened.key().size;
    let beside = Beside::of(
        archives,
        archive,
        archive_bytes.saturating_add(new_bytes),
        ctx,
    )?;
    let notes = built.notes(proof.is_some());
    let keeps_old = beside.keeps_old;
    let mut pack = pack_over(
        job,
        archive,
        &opened,
        built,
        beside,
        proof.is_some(),
        Some(first_new),
    )?;
    pack.left_out = left_out;
    Ok(AddPlanned::Ready(Box::new(AddPlan {
        pack,
        archive: archive.clone(),
        archive_bytes,
        moving: request.moving,
        folder,
        added,
        added_bytes,
        replaced: replaced.len() as u64,
        skipped,
        not_addable,
        notes,
        locked: proof.is_some(),
        keeps_old,
        new_locked,
        unlocked,
        folders,
        only_folders_skipped: skipped_files == 0,
        items: plan_items,
        proof,
        locked_sources,
        first_new,
    })))
}

impl AddPlan {
    /// The zip's name.
    pub fn archive_name(&self) -> String {
        self.archive
            .name()
            .map_or_else(|| self.archive.to_string(), str::to_owned)
    }

    fn spoken(&self) -> String {
        spell_out(&self.archive_name()).into_owned()
    }

    /// What goes in and where: "3 items into course.zip", or "notes.txt
    /// into course.zip" for one.
    fn what(&self) -> String {
        let items = match self.items.as_slice() {
            [one] => spell_out(one).into_owned(),
            several => count(several.len() as u64, "item", "items"),
        };
        format!("{items} into {}", self.spoken())
    }

    /// The add in one line, the verb first: "Copy 3 items into
    /// course.zip", "Move notes.txt into course.zip". A source of which
    /// nothing goes in is not counted.
    pub fn summary(&self) -> String {
        let verb = if self.moving { "Move" } else { "Copy" };
        format!("{verb} {}", self.what())
    }

    /// The question before the start, which starts on No: "Copy 3 items
    /// into course.zip? y or n".
    pub fn question(&self) -> Message {
        Message::question(&self.summary())
    }

    /// The cost, said with the question: "Rewrites all of course.zip: 1.2
    /// GB".
    pub fn cost_line(&self) -> String {
        format!(
            "Rewrites all of {}: {}",
            self.spoken(),
            human_size(self.archive_bytes)
        )
    }

    /// The rows of the question's dialog, each with its meaning in its
    /// first 40 cells: the add, the cost, the folder, what is added,
    /// replaced and skipped (the first skipped ones by name), what is
    /// locked and unlocked, when a Move removes its sources, what the
    /// rewrite loses, and where the old copy goes.
    pub fn rows(&self) -> Vec<String> {
        let mut rows = vec![self.summary(), self.cost_line()];
        if !self.folder.is_empty() {
            rows.push(format!("Into folder {}", spell_out(&self.folder)));
        }
        if self.added > 0 {
            rows.push(format!(
                "Adds {}, {}",
                count(self.added, "file", "files"),
                human_size(self.added_bytes)
            ));
        } else if self.folders > 0 {
            rows.push(format!("Adds {}", count(self.folders, "folder", "folders")));
        }
        if self.replaced > 0 {
            rows.push(format!(
                "Replaces {} in the zip",
                count(self.replaced, "file", "files")
            ));
        }
        if self.skipped > 0 {
            let skipped = if self.only_folders_skipped {
                count(self.skipped, "folder", "folders")
            } else {
                count(self.skipped, "file", "files")
            };
            rows.push(format!("Skips {skipped}: name taken"));
        }
        if self.not_addable > 0 {
            rows.push(format!(
                "Skips {}: cannot be added",
                count(self.not_addable, "item", "items")
            ));
        }
        for (place, reason) in self.pack.left_out.iter().take(MAX_SKIPPED_ROWS) {
            let name = place
                .name()
                .map_or_else(|| place.to_string(), str::to_owned);
            rows.push(skipped_line(&name, reason));
        }
        if self.pack.left_out.len() > MAX_SKIPPED_ROWS {
            let more = self.pack.left_out.len() - MAX_SKIPPED_ROWS;
            rows.push(format!("Skipped too: {more} more, not named here"));
        }
        if self.new_locked > 0 {
            rows.push(NEW_FILES_LOCKED.to_owned());
        }
        if self.unlocked > 0 {
            let are = if self.unlocked == 1 { "is" } else { "are" };
            rows.push(format!(
                "{} {are} written unlocked",
                count(self.unlocked, "locked file", "locked files")
            ));
        }
        match self.locked_sources.as_slice() {
            [] => {}
            [(archive, _)] => rows.push(format!(
                "Also asks the password of {}",
                spell_out(archive.name().unwrap_or("the source"))
            )),
            several => rows.push(format!("Also asks {} source passwords", several.len())),
        }
        if self.moving {
            rows.push(SOURCES_REMOVED.to_owned());
        }
        rows.extend(self.notes.iter().cloned());
        rows.push(if self.keeps_old {
            OLD_TO_TRASH.to_owned()
        } else {
            OLD_NOT_KEPT.to_owned()
        });
        rows
    }

    /// The first line after an add that finished: "Copied 3 items into
    /// course.zip", "Moved notes.txt into course.zip".
    pub fn done_line(&self) -> String {
        let verb = if self.moving { "Moved" } else { "Copied" };
        format!("{verb} {}", self.what())
    }

    /// The lines after it for what was skipped: "1 skipped: name taken",
    /// "2 skipped: cannot be added". Empty when nothing was.
    pub fn skipped_lines(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if self.skipped > 0 {
            lines.push(format!("{} skipped: name taken", self.skipped));
        }
        if self.not_addable > 0 {
            lines.push(format!("{} skipped: cannot be added", self.not_addable));
        }
        lines
    }

    /// The line after an add that sent the old zip to the trash: "Old copy
    /// of course.zip is in the trash".
    pub fn trashed_line(&self) -> String {
        trashed_line(&self.spoken())
    }

    /// The line after an add that replaced the old zip without the trash:
    /// "Old copy of course.zip was not kept".
    pub fn not_kept_line(&self) -> String {
        not_kept_line(&self.spoken())
    }
}

/// What an add did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddOutcome {
    /// The report. Its `done` holds the new entries' sources, folders
    /// included, and none of the old members; its undo record holds the
    /// new zip, and the old one in the trash, so Undo restores it.
    pub report: JobReport,
    /// The result first, then what was skipped, the check and the trash:
    /// "Copied 3 items into course.zip", "1 skipped: name taken",
    /// "Checked 9 of 9 entries, all good.", "Old copy of course.zip is in
    /// the trash". On a failure, the cause, then "course.zip is
    /// unchanged".
    pub lines: Vec<String>,
    /// Whether the new zip took the old one's place.
    pub changed: bool,
    /// Whether the old zip is in the trash.
    pub old_in_trash: bool,
    /// The source files and links that are in the new zip, never a folder;
    /// empty unless the new zip took the old one's place. After a Move,
    /// these may be removed, and nothing else: a source folder only when
    /// it is empty afterward, never with what it still holds, since the
    /// walk drops some names without a word.
    pub written: Vec<Place>,
}

/// Asks the password of every source archive that holds a locked source,
/// each once and tried on one member, three tries at most. The first one
/// that stays locked ends it, with its archive.
fn unlock_sources(
    plan: &AddPlan,
    env: &JobEnv<'_>,
) -> Result<SourceContexts, Box<(Place, VfsError)>> {
    let mut contexts = SourceContexts {
        archives: HashMap::new(),
        plain: env.context(JobSecrets::new(env.secrets.clone())),
    };
    for (archive, member) in &plan.locked_sources {
        let secrets = JobSecrets::new(env.secrets.clone());
        let ctx = env.context(secrets.clone());
        secrets
            .with_tries(&ctx, |ctx| {
                let mut reader = env.provider(member)?.read(member, ctx)?;
                reader
                    .read(&mut [0u8; 1])
                    .map(drop)
                    .map_err(|e| ArchiveError::Vfs(crate::guard::from_io(e)))
            })
            .map_err(|error| Box::new((archive.clone(), error.into_vfs())))?;
        contexts.archives.insert(archive.clone(), ctx);
    }
    Ok(contexts)
}

/// Runs an add: the zip's password asked once when it needs one, then the
/// password of each locked source archive, then the pack runner over the
/// old members and the new files. A cancel or a failure at any step leaves
/// the old zip as it was and [`AddOutcome::written`] empty. `password` is
/// the zip's own, when it was already typed.
pub fn run_add(plan: &AddPlan, password: Option<Secret>, env: &JobEnv<'_>) -> AddOutcome {
    let spoken = plan.spoken();
    let outcome = |done: crate::rewrite::RewriteOutcome| {
        let mut written = Vec::new();
        if done.changed {
            let mut seen = HashSet::new();
            for item in plan.pack.items.iter().skip(plan.first_new) {
                if item.kind != EntryKind::Folder && seen.insert(&item.source) {
                    written.push(item.source.clone());
                }
            }
        }
        AddOutcome {
            report: done.report,
            lines: done.lines,
            changed: done.changed,
            old_in_trash: done.old_in_trash,
            written,
        }
    };
    let mut secret = None;
    if let Some((id, whole)) = plan.proof {
        match unlock(&plan.archive, id, whole, password, env) {
            Ok(proven) => secret = Some(proven),
            Err(error) => return outcome(not_started(&plan.archive, &spoken, &error, env)),
        }
    }
    let sources = match unlock_sources(plan, env) {
        Ok(sources) => sources,
        Err(locked) => {
            let (archive, error) = *locked;
            let mut stopped = not_started(&archive, &spoken, &error, env);
            if let Some(first) = stopped.lines.first_mut()
                && !stopped.report.cancelled
            {
                let name = archive.name().unwrap_or("the source").to_owned();
                *first = format!("Could not unlock {}: {error}", spell_out(&name));
            }
            return outcome(stopped);
        }
    };
    let packed = run_pack_with(&plan.pack, secret.as_ref(), Some(&sources), env);
    let mut done = vec![plan.done_line()];
    done.extend(plan.skipped_lines());
    outcome(finished(packed, &plan.archive, &spoken, done, env))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fixed_lines_fit_the_display() {
        for line in [ANSWER_REFUSED, SOURCES_REMOVED, NEW_FILES_LOCKED] {
            assert!(line.chars().count() <= 40, "{line}");
        }
        for reason in [
            NAME_TAKEN,
            FOLDER_THERE,
            FILE_THERE,
            SOURCE_THERE,
            NO_FREE_NAME,
        ] {
            assert!(reason.chars().count() <= 40, "{reason}");
        }
    }

    #[test]
    fn a_free_name_is_beside_old_and_new_names() {
        let mut dir = Dir {
            path: "week1".to_owned(),
            names: BTreeMap::new(),
        };
        dir.hold("notes.txt", Held::OldFile(0));
        dir.hold("NOTES (2).TXT", Held::OldFile(1));
        dir.hold("notes (3).txt", Held::NewFile);
        dir.hold("other.txt", Held::OldFile(2));
        assert_eq!(dir.free_name("notes.txt").unwrap(), "notes (4).txt");
        assert_eq!(dir.free_name("other.txt").unwrap(), "other (2).txt");
        assert_eq!(dir.free_name(".profile").unwrap(), ".profile (2)");
        assert_eq!(dir.join("a.txt"), "week1/a.txt");
        for n in 4..1000 {
            dir.hold(&format!("notes ({n}).txt"), Held::OldFile(n));
        }
        assert_eq!(dir.free_name("notes.txt"), None);
    }

    #[test]
    fn the_exact_spelling_wins_over_another_case() {
        let mut dir = Dir {
            path: String::new(),
            names: BTreeMap::new(),
        };
        dir.hold("Notes.txt", Held::OldFile(1));
        dir.hold("notes.txt", Held::OldFile(2));
        let any = |_| true;
        assert_eq!(dir.find("notes.txt", any), Some(Held::OldFile(2)));
        assert_eq!(dir.find("NOTES.TXT", any), Some(Held::OldFile(1)));
        assert_eq!(dir.find("other.txt", any), None);
    }
}
