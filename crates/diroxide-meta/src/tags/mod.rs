//! Tag editing, the library half (alpha 6, lane RT): an audio file's
//! editable tags read as rows, and written into a staged copy beside the
//! file that is read back before the engine puts it in the file's place
//! (`JobKind::EditTags`, the old file to the trash first, one undo).
//!
//! Reserved by the contract step (lane P6): the shapes the app (lane GA)
//! calls, [`read_tags`] and [`write_tags`] saying tag editing is not built
//! until lane RT fills them. Lane RT owns this folder and may add, rename
//! or reshape anything inside it; the crate's `lib.rs` names only the
//! module. Image tags stay out of this alpha (question 150).

use std::path::{Path, PathBuf};

use crate::reader::MetaError;

/// The words of the not-built refusal until lane RT fills this module.
const NOT_BUILT: &str = "tag editing is not built yet";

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
}

/// A file's tags as the form shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Tags {
    /// The tag kind in the reader's words: "ID3 version 2".
    pub kind: String,
    /// Each field with its value; `None` is said "empty".
    pub fields: Vec<(TagField, Option<String>)>,
}

/// Reads a file's editable tags, or refuses in words that start with the
/// file's name (a kind that cannot be written, a file over the size cap).
pub fn read_tags(path: &Path) -> Result<Tags, MetaError> {
    let _ = path;
    Err(MetaError::unreadable(NOT_BUILT))
}

/// Writes the changed fields into a staged copy of `path` beside it, reads
/// the copy back, and gives the copy's path for the engine to put in the
/// file's place.
pub fn write_tags(
    path: &Path,
    changes: &[(TagField, Option<String>)],
) -> Result<PathBuf, MetaError> {
    let _ = (path, changes);
    Err(MetaError::unreadable(NOT_BUILT))
}
