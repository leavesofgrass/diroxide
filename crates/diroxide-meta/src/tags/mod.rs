//! Tag editing, the library half (alpha 6, lane RT; spike S4; ruling
//! R16): an audio file's editable tags read as rows, and written into a
//! verified copy beside the file.
//!
//! `lofty` writes over the file itself, and a write cut off part way left
//! every kind broken in spike S4, so the original is never opened for
//! writing. The order, ruling R16's:
//!
//! 1. **Before the form opens** ([`read_tags`]): the kind is one offered
//!    ([`OfferedKind`]): MP3 with ID3 version 2 or no tag, FLAC with
//!    Vorbis comments, Ogg Vorbis, M4A. An MP3 with an APE tag, a FLAC with
//!    ID3 in front, every other kind, a read-only file, a file that is not
//!    audio or is damaged, a file over its cap (256 MB for Ogg and M4A,
//!    2 GB for MP3 and FLAC), a file with other names (hard links, which
//!    would keep the old tags), and a folder with no room for a copy are
//!    refused in words that start with the file's name ([`TagRefused`]).
//! 2. **Write** ([`write_tags`]): the checks again; the original's fields,
//!    its sound's facts and a fingerprint of its audio read; the file
//!    copied beside itself under a plain new name, on Unix made with the
//!    original's mode from the start; the tags written into the copy
//!    (every writable tag it has, the ID3 version kept) and the copy
//!    flushed; the copy read afresh and its fields, facts and fingerprint
//!    compared; then the copy given the original's owner and group (Unix),
//!    its permissions, and its creation time (Windows). Any failure removes
//!    the copy and leaves the original as it was.
//! 3. **The swap** ([`tag_swap_plan`]), one engine job of kind
//!    `JobKind::EditTags` with one undo: the original renamed aside to a
//!    numbered name, the copy renamed to the original's name, and the old
//!    file to the trash last. Where there is no trash the old file stays
//!    under its numbered name, and the plan says so. Its undo is
//!    [`tag_swap_undo_plan`]. Both renames are in
//!    one folder, so a whole file is under some name at every moment; if
//!    the program ends between them, [`tag_leftover`] names what was left
//!    at the next start.
//!
//! The sound's own bytes are never changed. Image tags stay out of this
//! alpha (question 150).

mod fields;
mod kind;
#[cfg(test)]
mod tests;

use std::fs::{File, OpenOptions};
use std::io::{self, Seek};
use std::path::{Path, PathBuf};

use diroxide_core::job::ErrorPolicy;
use diroxide_core::names::display_name;
use diroxide_core::{ConflictPolicy, JobId, JobKind, Place};
use diroxide_ops::{JobReport, Plan, Step};
use diroxide_vfs::{LocalProvider, OpContext, Provider};
use lofty::config::WriteOptions;
use lofty::file::{AudioFile, TaggedFileExt};
use lofty::tag::{Tag, TagSupport, TagType};

pub use kind::{COPY_MARGIN_BYTES, MAX_STREAMED_BYTES, MAX_WHOLE_FILE_BYTES, OfferedKind};

use kind::{Sound, audio_print, id3v2_minor, kind_checks, offered, probe_kind, read_file};

/// One field the tag form offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TagField {
    /// The title.
    Title,
    /// The artist.
    Artist,
    /// The album.
    Album,
    /// The album's artist.
    AlbumArtist,
    /// The track number.
    Track,
    /// The disc number.
    Disc,
    /// The year.
    Year,
    /// The genre.
    Genre,
    /// A comment.
    Comment,
}

impl TagField {
    /// Every field, in the form's order.
    pub const ALL: [TagField; 9] = [
        TagField::Title,
        TagField::Artist,
        TagField::Album,
        TagField::AlbumArtist,
        TagField::Track,
        TagField::Disc,
        TagField::Year,
        TagField::Genre,
        TagField::Comment,
    ];

    /// The field's label, said first in its row: "Title: Ada Example".
    pub const fn label(self) -> &'static str {
        match self {
            TagField::Title => "Title",
            TagField::Artist => "Artist",
            TagField::Album => "Album",
            TagField::AlbumArtist => "Album artist",
            TagField::Track => "Track",
            TagField::Disc => "Disc",
            TagField::Year => "Year",
            TagField::Genre => "Genre",
            TagField::Comment => "Comment",
        }
    }

    /// The field's row in the form, its label first: "Title: Ada
    /// Example", "Artist: empty".
    pub fn tag_row(self, value: Option<&str>) -> String {
        format!("{}: {}", self.label(), value.unwrap_or("empty"))
    }

    /// What the field takes, when a typed value is refused: "Track takes
    /// a number, or 3 of 12" (32 cells).
    pub const fn tag_value_rule(self) -> &'static str {
        match self {
            TagField::Track => "Track takes a number, or 3 of 12",
            TagField::Disc => "Disc takes a number, or 1 of 2",
            TagField::Year => "Year takes four digits, as 2026",
            _ => "a tag holds no line break or control character",
        }
    }

    /// A typed value checked and made plain, the way it will be written
    /// and read back: "3/12" gives "3 of 12", an empty value `None` (the
    /// field emptied). A value the field cannot take gives
    /// [`TagField::tag_value_rule`].
    pub fn check_tag_value(self, value: Option<&str>) -> Result<Option<String>, &'static str> {
        fields::checked(self, value).map_err(|()| self.tag_value_rule())
    }

    /// The most bytes ID3 version 1 keeps of the field, when it keeps a
    /// cut text: 30 for the title, artist and album, 28 for the comment.
    const fn id3v1_bytes(self) -> Option<usize> {
        match self {
            TagField::Title | TagField::Artist | TagField::Album => Some(30),
            TagField::Comment => Some(28),
            _ => None,
        }
    }
}

/// A file's tags as the form shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Tags {
    /// The tag kind in the reader's words: "ID3 version 2"; for a file
    /// with no tag, the kind it will receive.
    pub kind: String,
    /// The file's kind of audio in the reader's words: "MPEG audio".
    pub audio: &'static str,
    /// Whether the file has a tag of [`Tags::kind`] already; `false` when
    /// a write will add one.
    pub has_tag: bool,
    /// The other tag kinds the file has, written the same: "ID3 version
    /// 1".
    pub others: Vec<&'static str>,
    /// Each field with its value; `None` is said "empty".
    pub fields: Vec<(TagField, Option<String>)>,
    /// The file's size in bytes.
    pub size: u64,
}

impl Tags {
    /// The form's rows, each field's label first: "Title: Ada Example".
    pub fn tag_rows(&self) -> Vec<String> {
        self.fields
            .iter()
            .map(|(field, value)| field.tag_row(value.as_deref()))
            .collect()
    }

    /// How many fields hold a value.
    pub fn filled(&self) -> usize {
        self.fields.iter().filter(|(_, v)| v.is_some()).count()
    }

    /// The note a value gets when a tag beside the main one keeps less of
    /// it: "Cut to 30 bytes in ID3 version 1" (32 cells), or `None`.
    pub fn tag_cut_note(&self, field: TagField, value: &str) -> Option<String> {
        let most = field.id3v1_bytes()?;
        (self.others.contains(&"ID3 version 1") && value.len() > most)
            .then(|| format!("Cut to {most} bytes in ID3 version 1"))
    }
}

/// Why a file's tags are not read for the form, or not written.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TagRefusal {
    /// A kind the form does not offer.
    KindNotWritten,
    /// Over the kind's size cap.
    OverCap(OfferedKind),
    /// The file is read-only.
    ReadOnly,
    /// Not audio read here.
    NotAudio,
    /// Damaged: its tags or its audio cannot be read whole.
    Damaged,
    /// The folder has no room for a copy.
    NoRoom,
    /// The copy did not read back as asked; the original is unchanged.
    FailedCheck,
    /// An MP3 with an APE tag, which `lofty` writes over the audio's end.
    ApeTag,
    /// A FLAC with an ID3 tag in front, which `lofty` cannot write back.
    Id3InFront,
    /// A typed value the field cannot take.
    BadValue(TagField),
    /// No field would change.
    NothingChanged,
    /// The file or its folder could not be reached; the system's words.
    Place(String),
    /// The file has other names (hard links); a copy put in this name's
    /// place would leave them with the old tags.
    OtherNames,
    /// The copy could not be given the original's permissions.
    RightsNotKept,
    /// The copy could not be given the original's owner or group (Unix).
    OwnerNotKept,
}

impl TagRefusal {
    /// An I/O error in words: a full disk is no room for the copy, a
    /// denied write is read-only, a short read is damage.
    pub(crate) fn from_io(error: &io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => TagRefusal::NoRoom,
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                TagRefusal::ReadOnly
            }
            io::ErrorKind::UnexpectedEof | io::ErrorKind::InvalidData => TagRefusal::Damaged,
            _ => TagRefusal::Place(error.to_string().to_lowercase()),
        }
    }
}

/// A refusal with the file's name, said with the name first.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{}", self.line())]
pub struct TagRefused {
    /// The file's name.
    pub name: String,
    /// Why.
    pub why: TagRefusal,
}

impl TagRefused {
    fn new(path: &Path, why: TagRefusal) -> Self {
        Self {
            name: file_name(path),
            why,
        }
    }

    /// The refusal in one line, the file's name first: "song.mp3 is
    /// read-only; not written." (spike S4's words).
    pub fn line(&self) -> String {
        let name = display_name(&self.name);
        match &self.why {
            TagRefusal::KindNotWritten => format!("{name}: this kind's tags not written."),
            TagRefusal::OverCap(kind) => {
                format!("{name} is over {}; not written.", kind.cap_words())
            }
            TagRefusal::ReadOnly => format!("{name} is read-only; not written."),
            TagRefusal::NotAudio => format!("{name} is not audio read here."),
            TagRefusal::Damaged => format!("{name} looks damaged; not written."),
            TagRefusal::NoRoom => format!("{name}: no room here for a copy."),
            TagRefusal::FailedCheck => format!("{name} failed its check; unchanged."),
            TagRefusal::ApeTag => format!("{name} has an APE tag; not written."),
            TagRefusal::Id3InFront => format!("{name} has ID3 in front; not written."),
            TagRefusal::BadValue(field) => format!("{name}: {}.", field.tag_value_rule()),
            TagRefusal::NothingChanged => format!("{name}: no tag changed."),
            TagRefusal::Place(why) => format!("{name}: {why}."),
            TagRefusal::OtherNames => format!("{name}: other names keep the old tags."),
            TagRefusal::RightsNotKept => format!("{name}: rights not kept; not written."),
            TagRefusal::OwnerNotKept => format!("{name}: owner not kept; not written."),
        }
    }
}

/// The file's last name, or its whole path when it has none.
fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// What the checks before the form found.
struct Checked {
    kind: OfferedKind,
    size: u64,
}

/// The checks before the form opens (commit 31), in the spike's order.
fn check(path: &Path) -> Result<Checked, TagRefusal> {
    let meta = std::fs::metadata(path).map_err(|e| TagRefusal::from_io(&e))?;
    if !meta.is_file() {
        return Err(TagRefusal::NotAudio);
    }
    let file_type = probe_kind(path)
        .map_err(|e| TagRefusal::from_io(&e))?
        .ok_or(TagRefusal::NotAudio)?;
    let kind = offered(file_type, &file_name(path)).ok_or(TagRefusal::KindNotWritten)?;
    if tag_link_count(path).is_some_and(|links| links >= 2) {
        return Err(TagRefusal::OtherNames);
    }
    if meta.permissions().readonly() {
        return Err(TagRefusal::ReadOnly);
    }
    let size = meta.len();
    if size > kind.cap() {
        return Err(TagRefusal::OverCap(kind));
    }
    let file = read_file(path)?;
    kind_checks(kind, &file, path)?;
    if audio_print(kind, path, false).is_none() {
        return Err(TagRefusal::Damaged);
    }
    room_for_copy(path, size)?;
    Ok(Checked { kind, size })
}

/// How many names (hard links) the file at `path` has, following a link
/// to its file as the checks do; `None` when it cannot be read. On Unix
/// the standard library's count; on Windows the local provider's, read
/// from the file's handle. A symbolic link on Windows gives `None`, since
/// the provider's count would be the link's own. A file with two or more
/// is refused: the copy put in this name's place would leave the other
/// names with the old tags.
pub fn tag_link_count(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::metadata(path).ok().map(|meta| meta.nlink())
    }
    #[cfg(windows)]
    {
        if std::fs::symlink_metadata(path)
            .ok()?
            .file_type()
            .is_symlink()
        {
            return None;
        }
        let place = Place::parse(&path.display().to_string()).ok()?;
        LocalProvider::new()
            .stat(&place, &OpContext::new())
            .ok()?
            .hard_links
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        None
    }
}

/// Whether the file's folder has room for a copy of it and a margin, as
/// the local provider reads its free space. A free space it cannot read
/// is left to the copy, which fails in words if the disk fills.
fn room_for_copy(path: &Path, size: u64) -> Result<(), TagRefusal> {
    let Some(folder) = path.parent() else {
        return Ok(());
    };
    let Ok(place) = Place::parse(&folder.display().to_string()) else {
        return Ok(());
    };
    let space = LocalProvider::new()
        .space(&place, &OpContext::new())
        .unwrap_or_default();
    match space.free_to_user {
        Some(free) if free < size.saturating_add(COPY_MARGIN_BYTES) => Err(TagRefusal::NoRoom),
        _ => match space.max_file_size {
            Some(max) if size > max => Err(TagRefusal::NoRoom),
            _ => Ok(()),
        },
    }
}

/// Reads a file's editable tags for the form, after the checks before the
/// form opens, or refuses in words that start with the file's name.
pub fn read_tags(path: &Path) -> Result<Tags, TagRefused> {
    read_checked(path).map_err(|why| TagRefused::new(path, why))
}

fn read_checked(path: &Path) -> Result<Tags, TagRefusal> {
    let checked = check(path)?;
    let file = read_file(path)?;
    let primary = file.primary_tag_type();
    let tag = file.primary_tag();
    let others = file
        .tags()
        .iter()
        .map(Tag::tag_type)
        .filter(|t| *t != primary)
        .map(kind::tag_kind_words)
        .collect();
    Ok(Tags {
        kind: kind::tag_kind_words(primary).to_owned(),
        audio: checked.kind.words(),
        has_tag: tag.is_some(),
        others,
        fields: fields::all(tag),
        size: checked.size,
    })
}

/// A copy with its tags written and checked, beside the file, waiting for
/// [`tag_swap_plan`] to put it in the file's place.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct StagedTags {
    /// The file.
    pub original: PathBuf,
    /// The checked copy beside it.
    pub staged: PathBuf,
    /// The fields the copy holds, as read back.
    pub fields: Vec<(TagField, Option<String>)>,
    /// The fields that changed, in the form's order.
    pub changed: Vec<TagField>,
}

impl StagedTags {
    /// "song.mp3: tags written and checked." (35 cells).
    pub fn line(&self) -> String {
        format!(
            "{}: tags written and checked.",
            display_name(&file_name(&self.original))
        )
    }
}

/// The staged copy's name for a file: `song.mp3.diro-tags.tmp`, then
/// `song.mp3.diro-tags-2.tmp` and on when it is taken.
pub fn staged_tag_name(name: &str, n: u32) -> String {
    match n {
        0 | 1 => format!("{name}.diro-tags.tmp"),
        n => format!("{name}.diro-tags-{n}.tmp"),
    }
}

/// The old file's name once it is renamed aside: `song.mp3.diro-old-1`.
pub fn old_tag_name(name: &str, n: u32) -> String {
    format!("{name}.diro-old-{}", n.max(1))
}

/// Writes the changed fields into a verified copy of `path` beside it, in
/// ruling R16's order (the module's documentation), and gives the copy for
/// the engine to put in the file's place. The original is never opened for
/// writing; any failure removes the copy this call made and says why.
pub fn write_tags(
    path: &Path,
    changes: &[(TagField, Option<String>)],
) -> Result<StagedTags, TagRefused> {
    write_checked(path, changes).map_err(|why| TagRefused::new(path, why))
}

fn write_checked(
    path: &Path,
    changes: &[(TagField, Option<String>)],
) -> Result<StagedTags, TagRefusal> {
    let checked = check(path)?;
    let mut asked: Vec<(TagField, Option<String>)> = Vec::new();
    for (field, value) in changes {
        let value =
            fields::checked(*field, value.as_deref()).map_err(|()| TagRefusal::BadValue(*field))?;
        asked.retain(|(f, _)| f != field);
        asked.push((*field, value));
    }
    // The original: its fields, its sound, its audio's fingerprint, its
    // ID3 version.
    let before = read_file(path)?;
    let before_fields = fields::all(before.primary_tag());
    let sound = Sound::of(&before);
    let print = audio_print(checked.kind, path, false).ok_or(TagRefusal::Damaged)?;
    let minor = id3v2_minor(path);
    let expected: Vec<(TagField, Option<String>)> = before_fields
        .iter()
        .map(|(field, value)| {
            let new = asked
                .iter()
                .find(|(f, _)| f == field)
                .map_or_else(|| value.clone(), |(_, v)| v.clone());
            (*field, new)
        })
        .collect();
    let changed: Vec<TagField> = expected
        .iter()
        .zip(&before_fields)
        .filter(|(a, b)| a.1 != b.1)
        .map(|(a, _)| a.0)
        .collect();
    if changed.is_empty() {
        return Err(TagRefusal::NothingChanged);
    }

    let original = std::fs::metadata(path).map_err(|e| TagRefusal::from_io(&e))?;
    let (staged, mut copy) = make_staged(path, &original)?;
    let written = (|| {
        let mut source = File::open(path).map_err(|e| TagRefusal::from_io(&e))?;
        io::copy(&mut source, &mut copy).map_err(|e| TagRefusal::from_io(&e))?;
        copy.sync_all().map_err(|e| TagRefusal::from_io(&e))?;
        drop(copy);
        write_into(&staged, &asked, minor)?;
        let fields = verify(&staged, checked.kind, &expected, sound, print)?;
        keep_original_rights(&staged, &original)?;
        Ok(fields)
    })();
    match written {
        Ok(fields) => Ok(StagedTags {
            original: path.to_owned(),
            staged,
            fields,
            changed,
        }),
        Err(why) => {
            // The copy is this call's own file: removed, the original
            // untouched.
            let _ = std::fs::remove_file(&staged);
            Err(match why {
                TagRefusal::NoRoom
                | TagRefusal::ReadOnly
                | TagRefusal::Place(_)
                | TagRefusal::RightsNotKept
                | TagRefusal::OwnerNotKept => why,
                _ => TagRefusal::FailedCheck,
            })
        }
    }
}

/// Gives the checked copy what the original has that a plain copy would
/// not, in this order: on Unix its owner and group (a change of owner
/// clears the set-id bits, so it comes first), then its permissions on
/// every system, then on Windows its creation time. The modified time
/// stays the time of the write. A creation time that cannot be set is
/// not a refusal; permissions, an owner or a group that cannot be kept
/// are.
fn keep_original_rights(staged: &Path, original: &std::fs::Metadata) -> Result<(), TagRefusal> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::os::unix::fs::chown(staged, Some(original.uid()), Some(original.gid()))
            .map_err(|_| TagRefusal::OwnerNotKept)?;
    }
    std::fs::set_permissions(staged, original.permissions())
        .map_err(|_| TagRefusal::RightsNotKept)?;
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileTimesExt;
        if let Ok(created) = original.created()
            && let Ok(file) = OpenOptions::new().write(true).open(staged)
        {
            let _ = file.set_times(std::fs::FileTimes::new().set_created(created));
        }
    }
    Ok(())
}

/// Makes the staged copy's file beside the original, never over a file
/// that exists. On Unix the copy is made with the original's mode (its
/// file-type bits masked off), so it is never more open than the
/// original while its bytes are written; the system's mask can only
/// narrow it.
fn make_staged(path: &Path, original: &std::fs::Metadata) -> Result<(PathBuf, File), TagRefusal> {
    let folder = path.parent().unwrap_or_else(|| Path::new(""));
    let name = file_name(path);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(original.permissions().mode() & 0o777);
    }
    #[cfg(not(unix))]
    let _ = original;
    for n in 1..1000 {
        let staged = folder.join(staged_tag_name(&name, n));
        match options.open(&staged) {
            Ok(file) => return Ok((staged, file)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(TagRefusal::from_io(&e)),
        }
    }
    Err(TagRefusal::Place("no free name for a copy".to_owned()))
}

/// Writes the asked fields into the copy, in place: every tag the copy has
/// that `lofty` writes, and the kind's main tag made when it has none; the
/// ID3 version 2.3 kept where the file had it. Then flushed to the disk.
fn write_into(
    staged: &Path,
    asked: &[(TagField, Option<String>)],
    minor: Option<u8>,
) -> Result<(), TagRefusal> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(staged)
        .map_err(|e| TagRefusal::from_io(&e))?;
    let mut tagged = lofty::read_from(&mut file).map_err(|_| TagRefusal::Damaged)?;
    if tagged.primary_tag().is_none() {
        tagged.insert_tag(Tag::new(tagged.primary_tag_type()));
    }
    let kinds: Vec<TagType> = tagged
        .tags()
        .iter()
        .map(Tag::tag_type)
        .filter(|t| tagged.tag_support(*t) == TagSupport::ReadWrite)
        .collect();
    for kind in kinds {
        if let Some(tag) = tagged.tag_mut(kind) {
            for (field, value) in asked {
                fields::set(tag, *field, value.as_deref());
            }
        }
    }
    let mut options = WriteOptions::default();
    if minor == Some(3) {
        options = options.use_id3v23(true);
    }
    file.rewind().map_err(|e| TagRefusal::from_io(&e))?;
    tagged
        .save_to(&mut file, options)
        .map_err(|_| TagRefusal::FailedCheck)?;
    file.sync_all().map_err(|e| TagRefusal::from_io(&e))
}

/// Reads the copy afresh and compares: every field as asked, the sound's
/// facts as before, the audio's fingerprint as before (and every Ogg
/// page's checksum right).
fn verify(
    staged: &Path,
    kind: OfferedKind,
    expected: &[(TagField, Option<String>)],
    sound: Sound,
    print: [u8; 32],
) -> Result<Vec<(TagField, Option<String>)>, TagRefusal> {
    let file = read_file(staged).map_err(|_| TagRefusal::FailedCheck)?;
    let back = fields::all(file.primary_tag());
    if back != expected {
        return Err(TagRefusal::FailedCheck);
    }
    if Sound::of(&file) != sound {
        return Err(TagRefusal::FailedCheck);
    }
    if file.properties().duration().is_zero() {
        return Err(TagRefusal::FailedCheck);
    }
    match audio_print(kind, staged, true) {
        Some(after) if after == print => Ok(back),
        _ => Err(TagRefusal::FailedCheck),
    }
}

/// The swap, as one engine job (`JobKind::EditTags`, one undo record): the
/// original renamed aside, the checked copy renamed to the original's
/// name, and the old file to the trash last, or kept under its numbered
/// name where `trash` is false (a place with no trash).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct TagSwap {
    /// The plan for the engine to run.
    pub plan: Plan,
    /// Where the old file goes before the trash.
    pub aside: Place,
    /// Whether the old file goes to the trash.
    pub trashed: bool,
    /// The file's name.
    pub name: String,
    /// The file's place.
    pub original: Place,
    /// The checked copy's place before the swap.
    pub staged: Place,
}

impl TagSwap {
    /// The plan's line about the old file: "Old file to the trash:
    /// song.mp3" (31 cells), or "Old file kept: song.mp3.diro-old-1" (34)
    /// where there is no trash.
    pub fn tag_swap_line(&self) -> String {
        if self.trashed {
            format!("Old file to the trash: {}", display_name(&self.name))
        } else {
            format!(
                "Old file kept: {}",
                display_name(self.aside.name().unwrap_or_default())
            )
        }
    }

    /// The line when an undo found the old file gone from the trash (the
    /// trash emptied since) and stopped before changing anything:
    /// "song.mp3: old file gone; nothing undone." (40 cells).
    pub fn tag_undo_gone_line(&self) -> String {
        format!(
            "{}: old file gone; nothing undone.",
            display_name(&self.name)
        )
    }

    /// After [`tag_swap_undo_plan`] ran: [`TagSwap::tag_undo_gone_line`]
    /// when its restore of the old file failed, or `None`.
    pub fn tag_undo_refused(&self, report: &JobReport) -> Option<String> {
        report
            .failed
            .iter()
            .any(|(place, _)| *place == self.aside)
            .then(|| self.tag_undo_gone_line())
    }
}

/// Plans the swap of a checked copy into its file's place (ruling R16):
/// rename the original to the first numbered name free beside it
/// (`song.mp3.diro-old-1`), rename the copy to the original's name, then
/// move the old file to the trash when `trash` is true. No step replaces a
/// file: the plan's conflicts are Skip, so a name taken since planning
/// stops that step and every file stays whole.
pub fn tag_swap_plan(job: JobId, staged: &StagedTags, trash: bool) -> Result<TagSwap, TagRefused> {
    let refuse = |why| TagRefused::new(&staged.original, why);
    let place = |path: &Path| {
        Place::parse(&path.display().to_string())
            .map_err(|e| refuse(TagRefusal::Place(e.to_string().to_lowercase())))
    };
    let name = file_name(&staged.original);
    let folder = staged.original.parent().unwrap_or_else(|| Path::new(""));
    let aside_path = (1..1000)
        .map(|n| folder.join(old_tag_name(&name, n)))
        .find(|p| std::fs::symlink_metadata(p).is_err())
        .ok_or_else(|| refuse(TagRefusal::Place("no free name for the old file".into())))?;
    let original = place(&staged.original)?;
    let copy = place(&staged.staged)?;
    let aside = place(&aside_path)?;
    let mut steps = vec![
        Step::Rename {
            from: original.clone(),
            to: aside.clone(),
        },
        Step::Rename {
            from: copy.clone(),
            to: original.clone(),
        },
    ];
    if trash {
        steps.push(Step::Trash {
            place: aside.clone(),
        });
    }
    let mut plan = Plan::new(job, JobKind::EditTags, steps, ConflictPolicy::Skip);
    // A rename that fails stops the job: never a later step over a name
    // the earlier one did not free.
    plan.facts.error_policy = ErrorPolicy::StopAtFirst;
    Ok(TagSwap {
        plan,
        aside,
        trashed: trash,
        name,
        original,
        staged: copy,
    })
}

/// The undo of a swap, as its own plan (`JobKind::Undo`): the old file
/// back from the trash under its numbered name, the written file renamed
/// back to the copy's name, the old file renamed to its own name, and the
/// written file to the trash where the old one went there. Every step is a
/// rename in one folder or a restore, and no step replaces a file.
///
/// The engine's own undo of the swap's record reverses the renames before
/// it restores what was trashed, so it cannot bring the old file back
/// while it is in the trash (a contract request to the lead, lane RT's
/// report); until that changes, the app undoes a tag write with this plan.
pub fn tag_swap_undo_plan(job: JobId, swap: &TagSwap) -> Plan {
    let mut steps = Vec::new();
    if swap.trashed {
        steps.push(Step::Restore {
            place: swap.aside.clone(),
        });
    }
    steps.push(Step::Rename {
        from: swap.original.clone(),
        to: swap.staged.clone(),
    });
    steps.push(Step::Rename {
        from: swap.aside.clone(),
        to: swap.original.clone(),
    });
    if swap.trashed {
        steps.push(Step::Trash {
            place: swap.staged.clone(),
        });
    }
    let mut plan = Plan::new(job, JobKind::Undo, steps, ConflictPolicy::Skip);
    plan.facts.origin = diroxide_core::JobOrigin::Undo;
    // A restore that fails (the trash emptied since) stops the undo before
    // any rename, so nothing changes.
    plan.facts.error_policy = ErrorPolicy::StopAtFirst;
    plan
}

/// A file a tag write left behind, found by its name at the next start.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum TagLeftover {
    /// A checked or half-written copy: `song.mp3.diro-tags.tmp`.
    Copy {
        /// The file it was a copy of.
        of: String,
    },
    /// The old file renamed aside: `song.mp3.diro-old-1`.
    Old {
        /// The file it was.
        of: String,
    },
}

impl TagLeftover {
    /// The line said at the start, the leftover's name first:
    /// "song.mp3.diro-old-1: left by a tag write" (40 cells).
    pub fn tag_leftover_line(&self, leftover_name: &str) -> String {
        format!("{}: left by a tag write", display_name(leftover_name))
    }
}

/// Whether a name is one a tag write leaves: a staged copy or an old file
/// renamed aside.
pub fn tag_leftover(name: &str) -> Option<TagLeftover> {
    if let Some(stem) = name.strip_suffix(".tmp")
        && let Some((of, n)) = stem.rsplit_once(".diro-tags")
        && !of.is_empty()
        && (n.is_empty() || n.strip_prefix('-').is_some_and(all_digits))
    {
        return Some(TagLeftover::Copy { of: of.to_owned() });
    }
    let (of, n) = name.rsplit_once(".diro-old-")?;
    (!of.is_empty() && all_digits(n)).then(|| TagLeftover::Old { of: of.to_owned() })
}

fn all_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}
