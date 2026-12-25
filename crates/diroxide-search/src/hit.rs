//! Hits: what a search found, and the rows a results list shows for them.
//! Each row says the name first, then what the hit is, then where:
//! "notes.txt, in Documents/q3, 4 KB", "report.txt, line 42: total due,
//! 3 more, in Documents/q3", "q3, folder, in Documents". A hit inside an
//! archive says so right after its name: "notes.txt, in zip course.zip,
//! week1, in work, 4.0 KB". The list model adds the position last.

use std::ops::Range;

use diroxide_core::format::human_size;
use diroxide_core::names::{display_name, split_part};
use diroxide_core::{Entry, EntryKind, ListRow, Place};

/// A matching line in a file.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ContentMatch {
    /// The line number, from one.
    pub line_number: u64,
    /// The line's text, trimmed, with tabs as spaces and hidden
    /// characters as question marks; a long line is cut to a stretch
    /// around the match.
    pub text: String,
    /// Where the first match is in `text`, in bytes.
    pub matched: Range<usize>,
    /// Where the first match starts in the whole line, in characters from
    /// one: what the viewer needs to open at the match.
    pub column: u64,
}

impl ContentMatch {
    /// A line with no match position known.
    pub fn new(line_number: u64, text: impl Into<String>) -> Self {
        Self {
            line_number,
            text: text.into(),
            matched: 0..0,
            column: 1,
        }
    }

    /// The line in words, for a row: "line 42: total due".
    pub fn words(&self) -> String {
        if self.text.is_empty() {
            format!("line {}", self.line_number)
        } else {
            format!("line {}: {}", self.line_number, self.text)
        }
    }
}

/// One result.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SearchHit {
    /// Where it is.
    pub place: Place,
    /// What it is.
    pub entry: Entry,
    /// The first matching line, for a content search; in one-row-per-line
    /// results, this row's line.
    pub line: Option<ContentMatch>,
    /// How many other lines of the file match (one row per file).
    pub more: u64,
    /// How many folders below the start it is: direct children are 1.
    pub depth: u32,
}

impl SearchHit {
    /// A hit by name: no line, depth unknown (0).
    pub fn new(place: Place, entry: Entry) -> Self {
        Self {
            place,
            entry,
            line: None,
            more: 0,
            depth: 0,
        }
    }

    /// The same hit with a matching line and the count of the others.
    pub fn with_line(mut self, line: ContentMatch, more: u64) -> Self {
        self.line = Some(line);
        self.more = more;
        self
    }

    /// The same hit at a depth.
    pub fn with_depth(mut self, depth: u32) -> Self {
        self.depth = depth;
        self
    }

    /// A stable identity for the row: the place, and the line number in
    /// one-row-per-line results, so two rows of one file differ.
    pub fn id(&self) -> String {
        match &self.line {
            Some(line) => format!("{}#{}", self.place, line.line_number),
            None => self.place.to_string(),
        }
    }

    /// Where the hit is, from the search's start: "in Documents/q3" for a
    /// file two levels down in a search of Documents, "in Documents" for
    /// a direct child. With no start known, the whole folder: "in
    /// D:\docs\q3".
    pub fn folder_words(&self, root: Option<&Place>) -> String {
        self.place
            .parent()
            .map_or_else(String::new, |parent| words_from(parent, root))
    }

    /// The nearest archive that holds the hit and the hit's folder inside
    /// it, `/` between names and empty at the archive's top; `None` for a
    /// hit that is not a member of an archive.
    fn holder(&self) -> Option<(&Place, &str)> {
        let (archive, member) = self.place.archive()?;
        if member.is_empty() {
            return None;
        }
        Some((archive, member.rsplit_once('/').map_or("", |(f, _)| f)))
    }

    /// The archive that holds the hit, said right after its name: "in zip
    /// course.zip", "in 7z set.7z", "in tar tape.tar.gz", or "in archive
    /// old.rar" for every other kind. An archive inside an archive names
    /// the nearest one. `None` for a hit that is not in an archive.
    pub fn archive_words(&self) -> Option<String> {
        let (archive, _) = self.holder()?;
        let name = archive.name().unwrap_or_default();
        Some(format!("in {} {}", archive_word(name), display_name(name)))
    }

    /// Where the hit is, in the order said after its name and its line:
    /// the folder words, or for a member of an archive its folder inside
    /// the archive, when it has one, then the folder that holds the
    /// archive. A search started inside that archive leaves the holding
    /// folder out: it lies outside the search.
    fn where_words(&self, root: Option<&Place>) -> Vec<String> {
        let Some((archive, folder)) = self.holder() else {
            return vec![self.folder_words(root)];
        };
        let mut words = Vec::new();
        if !folder.is_empty() {
            let names: Vec<_> = folder.split('/').map(display_name).collect();
            words.push(names.join("/"));
        }
        let inside = archive.clone().into_archive();
        if !root.is_some_and(|root| root.is_within(&inside))
            && let Some(parent) = archive.parent()
        {
            words.push(words_from(parent, root));
        }
        words
    }

    /// Where a flat view's row is, below the flat view's folder and
    /// without that folder's own name (alpha 6, lane FA): "in b/deep" for
    /// `work\b\deep\readme.txt` in a flat view of `work`, and nothing for
    /// a file directly in it. With no start known, or a hit outside it,
    /// the words are [`SearchHit::folder_words`]'s.
    pub fn flat_folder_words(&self, root: Option<&Place>) -> String {
        let Some(parent) = self.place.parent() else {
            return String::new();
        };
        let Some(start) = root.filter(|root| parent.is_within(root)) else {
            return self.folder_words(root);
        };
        let mut names = Vec::new();
        let mut current = Some(parent);
        while let Some(place) = current {
            if place == *start {
                break;
            }
            names.push(display_name(place.name().unwrap_or_default()).into_owned());
            current = place.parent();
        }
        if names.is_empty() {
            return String::new();
        }
        names.reverse();
        format!("in {}", names.join("/"))
    }

    /// The row's details after the name, in the order said: the archive
    /// that holds it, the line or the kind, where it is, the size.
    pub fn details(&self, root: Option<&Place>) -> Vec<String> {
        self.details_at(self.archive_words(), self.where_words(root))
    }

    /// The details with the archive's words and the places' words given.
    fn details_at(&self, archive: Option<String>, places: Vec<String>) -> Vec<String> {
        let mut details: Vec<String> = archive.into_iter().collect();
        match &self.line {
            Some(line) => {
                details.push(line.words());
                if self.more > 0 {
                    details.push(format!("{} more", self.more));
                }
                details.extend(places);
            }
            None => {
                let kind = self.entry.kind;
                if kind != EntryKind::File {
                    details.push(kind.word().to_owned());
                }
                details.extend(places);
                if matches!(kind, EntryKind::File | EntryKind::Archive)
                    && let Some(size) = self.entry.size
                {
                    details.push(human_size(size));
                }
            }
        }
        details.retain(|d| !d.is_empty());
        details
    }

    /// The row a results list shows: the name, then what the hit is, then
    /// where.
    pub fn row(&self, root: Option<&Place>) -> ListRow {
        ListRow::new(self.id(), self.entry.display_name()).with_details(self.details(root))
    }

    /// The row of a flat view, whose folder is `root`: the folder words
    /// without that folder's own name ([`SearchHit::flat_folder_words`]),
    /// and no words for an archive, since a flat view never leaves the
    /// folder, or the archive, it is of.
    pub fn flat_row(&self, root: Option<&Place>) -> ListRow {
        let details = self.details_at(None, vec![self.flat_folder_words(root)]);
        ListRow::new(self.id(), self.entry.display_name()).with_details(details)
    }
}

/// The word for an archive by its name's family: "zip", "7z" or "tar"
/// (compressed or not), "archive" for every other kind. A part of a
/// split archive goes by the whole set's name.
fn archive_word(name: &str) -> &'static str {
    let lower = name.to_lowercase();
    let base = split_part(&lower).map_or(lower.as_str(), |part| part.base);
    let tars = [".tar", ".tar.gz", ".tgz", ".tar.xz", ".txz"];
    if base.ends_with(".zip") {
        "zip"
    } else if base.ends_with(".7z") {
        "7z"
    } else if tars.iter().any(|ext| base.ends_with(ext)) {
        "tar"
    } else {
        "archive"
    }
}

/// A folder's words from a search's start: "in Documents/q3", or the
/// whole folder when no start is known or the folder is outside it.
fn words_from(parent: Place, root: Option<&Place>) -> String {
    let Some(root) = root.filter(|root| parent.is_within(root)) else {
        return format!("in {}", display_name(&parent.to_string()));
    };
    let mut names = Vec::new();
    let mut current = Some(parent);
    while let Some(place) = current {
        if place == *root {
            names.push(top_name(&place));
            break;
        }
        names.push(place.name().unwrap_or_default().to_owned());
        current = place.parent();
    }
    names.reverse();
    let mut text = String::from("in ");
    for (index, name) in names.iter().enumerate() {
        if index > 0 && !text.ends_with(['/', '\\']) {
            text.push('/');
        }
        text.push_str(&display_name(name));
    }
    text
}

/// A start's name for "in ...": its own name, or the drive or share
/// itself at a top.
fn top_name(place: &Place) -> String {
    match place.name() {
        Some(name) => name.to_owned(),
        None => place.to_string(),
    }
}

/// A line's text for a row: tabs as spaces, hidden characters as question
/// marks, leading and trailing spaces trimmed, and a long line cut to
/// `width` characters around the match. Returns the text and the match's
/// place in it.
pub(crate) fn excerpt(line: &str, matched: Range<usize>, width: usize) -> (String, Range<usize>) {
    let start = matched.start.min(line.len());
    let end = matched.end.clamp(start, line.len());
    // Characters before the match kept in a cut line.
    const LEAD: usize = 20;
    let total = line.chars().count();
    let (from, to) = if total <= width {
        (0, line.len())
    } else {
        let before = line[..start].chars().count();
        let first = before.saturating_sub(LEAD);
        let from = line.char_indices().nth(first).map_or(0, |(i, _)| i);
        let to = line[from..]
            .char_indices()
            .nth(width)
            .map_or(line.len(), |(i, _)| from + i);
        (from, to)
    };
    let mut text = String::with_capacity(to - from);
    let mut new_start = None;
    let mut new_end = None;
    for (index, c) in line[from..to].char_indices() {
        let at = from + index;
        if at == start {
            new_start = Some(text.len());
        }
        if at == end {
            new_end = Some(text.len());
        }
        let shown = if c == '\t' { ' ' } else { c };
        text.push_str(&display_name(shown.encode_utf8(&mut [0; 4])));
    }
    let new_start = new_start.unwrap_or(text.len());
    let new_end = new_end.unwrap_or(text.len()).max(new_start);
    let trimmed_start = text.len() - text.trim_start().len();
    let trimmed = text.trim().to_owned();
    let shift = |at: usize| at.saturating_sub(trimmed_start).min(trimmed.len());
    let range = shift(new_start)..shift(new_end);
    (trimmed, range)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(text: &str) -> Place {
        Place::parse_with(text, diroxide_core::place::PathStyle::Windows).unwrap()
    }

    #[test]
    fn rows_say_the_name_then_what_then_where() {
        let root = place(r"D:\Users\ada\Documents");
        let file = SearchHit::new(
            place(r"D:\Users\ada\Documents\q3\notes.txt"),
            Entry::new("notes.txt", EntryKind::File).with_size(4_000),
        );
        assert_eq!(
            file.row(Some(&root)).spoken(),
            "notes.txt, in Documents/q3, 4.0 KB"
        );
        let folder = SearchHit::new(
            place(r"D:\Users\ada\Documents\q3"),
            Entry::new("q3", EntryKind::Folder),
        );
        assert_eq!(folder.row(Some(&root)).spoken(), "q3, folder, in Documents");
        let content = SearchHit::new(
            place(r"D:\Users\ada\Documents\q3\report.txt"),
            Entry::new("report.txt", EntryKind::File).with_size(900),
        )
        .with_line(ContentMatch::new(42, "total due"), 3);
        assert_eq!(
            content.row(Some(&root)).spoken(),
            "report.txt, line 42: total due, 3 more, in Documents/q3"
        );
        assert_eq!(content.id(), r"D:\Users\ada\Documents\q3\report.txt#42");
        assert_eq!(file.folder_words(None), r"in D:\Users\ada\Documents\q3");
        let drive = place(r"D:\");
        let top = SearchHit::new(place(r"D:\a\b.txt"), Entry::new("b.txt", EntryKind::File));
        assert_eq!(top.folder_words(Some(&drive)), r"in D:\a");
    }

    /// Alpha 7, lane SA1: a member's row says its archive right after its
    /// name, then the line, its folder inside, the folder outside and the
    /// size.
    #[test]
    fn a_member_says_its_archive_right_after_its_name() {
        let root = place(r"D:\work");
        let notes = |text: &str| {
            SearchHit::new(
                place(text),
                Entry::new("notes.txt", EntryKind::File).with_size(4_000),
            )
        };
        let spoken = |hit: &SearchHit| hit.row(Some(&root)).spoken();
        let member = notes(r"D:\work\course.zip!week1/notes.txt");
        assert_eq!(
            spoken(&member),
            "notes.txt, in zip course.zip, week1, in work, 4.0 KB"
        );
        assert_eq!(
            spoken(&notes(r"D:\work\outer.zip!docs/inner.zip!notes.txt")),
            "notes.txt, in zip inner.zip, in work/outer.zip/docs, 4.0 KB"
        );
        assert_eq!(
            spoken(
                &member
                    .clone()
                    .with_line(ContentMatch::new(42, "the text"), 0)
            ),
            "notes.txt, in zip course.zip, line 42: the text, week1, in work"
        );
        assert_eq!(
            spoken(&member.with_line(ContentMatch::new(42, "the text"), 3)),
            "notes.txt, in zip course.zip, line 42: the text, 3 more, week1, in work"
        );
        // A folder inside an archive says the archive, then its kind.
        let folder = SearchHit::new(
            place(r"D:\work\course.zip!week1"),
            Entry::new("week1", EntryKind::Folder),
        );
        assert_eq!(spoken(&folder), "week1, in zip course.zip, folder, in work");
        // The archive itself is a file of its folder, as before.
        let archive = SearchHit::new(
            place(r"D:\work\course.zip"),
            Entry::new("course.zip", EntryKind::Archive).with_size(4_000),
        );
        assert_eq!(spoken(&archive), "course.zip, archive, in work, 4.0 KB");
        // With no start known, the whole folder that holds the archive.
        assert_eq!(
            notes(r"D:\work\course.zip!notes.txt").row(None).spoken(),
            r"notes.txt, in zip course.zip, in D:\work, 4.0 KB"
        );
    }

    #[test]
    fn a_search_started_inside_an_archive_leaves_the_outside_out() {
        let hit = SearchHit::new(
            place(r"D:\work\course.zip!week1/deep/notes.txt"),
            Entry::new("notes.txt", EntryKind::File),
        );
        for start in [r"D:\work\course.zip!", r"D:\work\course.zip!week1"] {
            assert_eq!(
                hit.row(Some(&place(start))).spoken(),
                "notes.txt, in zip course.zip, week1/deep"
            );
        }
    }

    #[test]
    fn the_archives_word_is_its_family() {
        for (name, words) in [
            ("course.zip", "in zip course.zip"),
            ("COURSE.ZIP", "in zip COURSE.ZIP"),
            ("set.7z", "in 7z set.7z"),
            ("set.7z.001", "in 7z set.7z.001"),
            ("tape.tar", "in tar tape.tar"),
            ("tape.tar.gz", "in tar tape.tar.gz"),
            ("tape.tgz", "in tar tape.tgz"),
            ("tape.tar.xz", "in tar tape.tar.xz"),
            ("tape.txz", "in tar tape.txz"),
            ("notes.xz", "in archive notes.xz"),
            ("old.rar", "in archive old.rar"),
            ("disc.iso", "in archive disc.iso"),
        ] {
            let hit = SearchHit::new(
                place(&format!(r"D:\work\{name}!a.txt")),
                Entry::new("a.txt", EntryKind::File),
            );
            assert_eq!(hit.archive_words().as_deref(), Some(words));
        }
    }

    /// Up to a name of 20 characters, the words that say "this is inside
    /// an archive" are on the first 40-cell line.
    #[test]
    fn a_member_says_in_zip_within_the_first_forty_characters() {
        for length in 1..=20 {
            let name = "n".repeat(length);
            let hit = SearchHit::new(
                place(&format!(
                    r"D:\work\a-course-with-a-very-long-name.zip!week1/{name}"
                )),
                Entry::new(name.as_str(), EntryKind::File).with_size(4_000),
            );
            let row = hit.row(None).spoken();
            let head: String = row
                .chars()
                .take(diroxide_core::format::BRAILLE_CELLS)
                .collect();
            assert!(head.starts_with(&format!("{name}, in zip ")), "{row}");
        }
    }

    #[test]
    fn a_flat_view_inside_an_archive_keeps_its_short_rows() {
        let root = place(r"D:\work\course.zip!week1");
        let hit = SearchHit::new(
            place(r"D:\work\course.zip!week1/deep/notes.txt"),
            Entry::new("notes.txt", EntryKind::File).with_size(4_000),
        );
        assert_eq!(
            hit.flat_row(Some(&root)).spoken(),
            "notes.txt, in deep, 4.0 KB"
        );
        let top = SearchHit::new(
            place(r"D:\work\course.zip!week1/notes.txt"),
            Entry::new("notes.txt", EntryKind::File).with_size(4_000),
        );
        assert_eq!(top.flat_row(Some(&root)).spoken(), "notes.txt, 4.0 KB");
    }

    #[test]
    fn a_flat_views_words_drop_its_own_folders_name() {
        let root = place(r"D:\work");
        let deep = SearchHit::new(
            place(r"D:\work\b\deep\readme.txt"),
            Entry::new("readme.txt", EntryKind::File),
        );
        let words = deep.flat_folder_words(Some(&root));
        assert_eq!(words, "in b/deep");
        let row = format!("readme.txt, {words}");
        assert_eq!(row, "readme.txt, in b/deep");
        assert_eq!(row.chars().count(), 21);
        // A file directly in the flat view's folder: its name alone.
        let top = SearchHit::new(
            place(r"D:\work\readme.txt"),
            Entry::new("readme.txt", EntryKind::File),
        );
        assert_eq!(top.flat_folder_words(Some(&root)), "");
        assert_eq!("readme.txt".chars().count(), 10);
        // Every other list keeps its words, the start's name first.
        assert_eq!(deep.folder_words(Some(&root)), "in work/b/deep");
        assert_eq!(top.folder_words(Some(&root)), "in work");
        // No start, or outside it: the whole folder, as before.
        assert_eq!(deep.flat_folder_words(None), r"in D:\work\b\deep");
        let other = place(r"D:\other");
        assert_eq!(deep.flat_folder_words(Some(&other)), r"in D:\work\b\deep");
        // A drive as the start: the folders below it.
        let drive = place(r"D:\");
        let near = SearchHit::new(place(r"D:\a\b.txt"), Entry::new("b.txt", EntryKind::File));
        assert_eq!(near.flat_folder_words(Some(&drive)), "in a");
    }

    #[test]
    fn long_lines_are_cut_around_the_match() {
        let line = format!("{}total due{}", "x".repeat(500), "y".repeat(500));
        let (text, range) = excerpt(&line, 500..509, 120);
        assert_eq!(&text[range.clone()], "total due");
        assert!(text.chars().count() <= 120);
        assert_eq!(range.start, 20);
        let (text, range) = excerpt("\t  total\tdue\u{202e}  ", 3..12, 120);
        assert_eq!(text, "total due?");
        assert_eq!(&text[range], "total due");
    }
}
