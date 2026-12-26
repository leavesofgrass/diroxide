//! How a search went, in words: the status line ("Done: 214 found in
//! 3,120 folders", "Stopped at 214 found."), then one sentence for each
//! thing it skipped, so nothing is filtered silently ("214 found. Hidden
//! files skipped.").

use std::collections::HashSet;

use diroxide_core::Place;
use diroxide_core::filter::Unknown;
use diroxide_core::format::{grouped, human_size};
use diroxide_vfs::VfsError;

/// A count in words with the number grouped by three: "no folders", "1
/// folder", "3,120 folders".
pub(crate) fn counted(n: u64, one: &str, many: &str) -> String {
    match n {
        0 => format!("no {many}"),
        1 => format!("1 {one}"),
        _ => format!("{} {many}", grouped(n)),
    }
}

/// What a search did not look at, and why. Each count becomes a sentence
/// of the summary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Skips {
    /// Hidden entries not searched (a hidden folder counts once; what is
    /// inside it is not counted).
    pub hidden: u64,
    /// Whether ignore files were read, so what they list was skipped.
    pub ignore_files: bool,
    /// Links to folders not followed, because the scope says not to.
    pub links_not_followed: u64,
    /// Links not followed because they lead out of the search.
    pub links_outside: u64,
    /// Folders not entered again: a link or a mount that leads back.
    pub loops: u64,
    /// Folders on another drive, not entered.
    pub other_drives: u64,
    /// Snapshot folders, not entered.
    pub snapshots: u64,
    /// Folders deeper than the walk's limit of 256 levels.
    pub too_deep: u64,
    /// Places marked to be skipped in searches.
    pub marked: u64,
    /// Files skipped as binary: a NUL byte, as ripgrep decides (a UTF-16
    /// file without a byte-order mark is one).
    pub binary: u64,
    /// Online-only files whose contents were not read.
    pub online_only: u64,
    /// Their size, in bytes.
    pub online_only_bytes: u64,
    /// Files whose contents could not be read.
    pub unreadable_files: u64,
    /// Entries whose name a place cannot hold, such as a name that reads
    /// as a path inside an archive.
    pub odd_names: u64,
    /// Archives that need a password, each once, in place order: the
    /// names are locked, or a member the search had to read is. The rest
    /// of such an archive is still searched. Kept as places, so they can
    /// be searched again once the passwords are known.
    pub locked_archives: Vec<Place>,
    /// Archives that open only through 7-Zip (or a plugin that is not
    /// there), each once, in place order.
    pub seven_zip_archives: Vec<Place>,
    /// Archives not entered because they lie too deep: inside more
    /// archives than the nesting limit allows, or past the walk's limit
    /// of 256 levels.
    pub archives_too_deep: u64,
    /// Files in archives whose contents were not read, because a limit
    /// for archives was reached.
    pub large_members: u64,
}

/// Adds a place to a list that holds each place once. The members of one
/// archive come one after another, so the last place is looked at first.
fn note(list: &mut Vec<Place>, place: &Place) {
    if list.last() != Some(place) && !list.contains(place) {
        list.push(place.clone());
    }
}

/// Adds the places of another list that this one does not hold.
fn merge(list: &mut Vec<Place>, other: &[Place]) {
    let fresh: Vec<Place> = {
        let have: HashSet<&Place> = list.iter().collect();
        other
            .iter()
            .filter(|place| !have.contains(place))
            .cloned()
            .collect()
    };
    list.extend(fresh);
}

impl Skips {
    /// Adds another thread's counts.
    pub(crate) fn add(&mut self, other: &Skips) {
        self.hidden += other.hidden;
        self.ignore_files |= other.ignore_files;
        self.links_not_followed += other.links_not_followed;
        self.links_outside += other.links_outside;
        self.loops += other.loops;
        self.other_drives += other.other_drives;
        self.snapshots += other.snapshots;
        self.too_deep += other.too_deep;
        self.marked += other.marked;
        self.binary += other.binary;
        self.online_only += other.online_only;
        self.online_only_bytes += other.online_only_bytes;
        self.unreadable_files += other.unreadable_files;
        self.odd_names += other.odd_names;
        merge(&mut self.locked_archives, &other.locked_archives);
        merge(&mut self.seven_zip_archives, &other.seven_zip_archives);
        self.archives_too_deep += other.archives_too_deep;
        self.large_members += other.large_members;
    }

    /// Puts the lists of places in order, so the threads' order does not
    /// show.
    pub(crate) fn sort(&mut self) {
        for list in [&mut self.locked_archives, &mut self.seven_zip_archives] {
            list.sort_by_cached_key(ToString::to_string);
        }
    }

    /// Counts a file whose contents could not be read: `archive` is the
    /// archive it is in, when it is a member of one. A password that does
    /// not fit leaves an archive as locked as none does.
    pub(crate) fn unread_file(&mut self, archive: Option<&Place>, error: &VfsError) {
        match (archive, error) {
            (Some(archive), VfsError::PasswordRequired | VfsError::WrongPassword) => {
                note(&mut self.locked_archives, archive);
            }
            (Some(archive), VfsError::NeedsHelper { .. }) => {
                note(&mut self.seven_zip_archives, archive);
            }
            (Some(_), VfsError::LimitReached { .. }) => self.large_members += 1,
            _ => self.unreadable_files += 1,
        }
    }

    /// Counts an archive that could not be listed, when the reason is one
    /// the summary says on its own; `false` for any other reason.
    pub(crate) fn unlisted_archive(&mut self, archive: &Place, error: &VfsError) -> bool {
        match error {
            VfsError::PasswordRequired | VfsError::WrongPassword => {
                note(&mut self.locked_archives, archive);
            }
            VfsError::NeedsHelper { .. } => note(&mut self.seven_zip_archives, archive),
            VfsError::LimitReached { what, .. } if what == "nesting" => {
                self.archives_too_deep += 1;
            }
            _ => return false,
        }
        true
    }
}

/// How a search went.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct SearchSummary {
    /// Hits found, past the row cap too.
    pub hits: u64,
    /// Hits delivered to the sink: at most the row cap.
    pub shown: u64,
    /// Folders read.
    pub folders: u64,
    /// Entries looked at.
    pub entries: u64,
    /// Folders that could not be read.
    pub unreadable: u64,
    /// Whether it was cancelled.
    pub cancelled: bool,
    /// Folders still being read when a cancelled search returned: a read
    /// blocked on a dead share cannot be interrupted, so its thread is
    /// left to finish on its own.
    pub still_reading: u64,
    /// Files whose contents were read.
    pub files_read: u64,
    /// Bytes of contents read.
    pub bytes_read: u64,
    /// Milliseconds the search took.
    pub elapsed_ms: u64,
    /// The row cap the search had.
    pub row_cap: Option<u64>,
    /// What was skipped.
    pub skipped: Skips,
    /// Entries a test could not decide, by reason, most common first. A
    /// read skipped as binary, online only or unreadable answers with
    /// that reason ([`Unknown::Binary`], [`Unknown::OnlineOnly`],
    /// [`Unknown::Unreadable`]) and is counted once, in `skipped`, whose
    /// sentences say which.
    pub unknown: Vec<(Unknown, u64)>,
}

impl SearchSummary {
    /// The summary in words: "12 found in 40 folders, 1 folder unreadable".
    pub fn describe(&self) -> String {
        let mut text = format!(
            "{} found in {}",
            grouped(self.hits),
            counted(self.folders, "folder", "folders")
        );
        if self.unreadable > 0 {
            text.push_str(&format!(
                ", {} unreadable",
                counted(self.unreadable, "folder", "folders")
            ));
        }
        if self.cancelled {
            text.push_str(", cancelled");
        }
        text
    }

    /// The status line when the search ends: "Done: 214 found in 3,120
    /// folders", or "Stopped at 214 found." after a cancel.
    pub fn status_line(&self) -> String {
        if self.cancelled {
            format!("Stopped at {} found.", grouped(self.hits))
        } else {
            format!(
                "Done: {} found in {}",
                grouped(self.hits),
                counted(self.folders, "folder", "folders")
            )
        }
    }

    /// One sentence for each thing skipped or left undecided, in the order
    /// said: the row cap, hidden files, ignore files, links, other drives,
    /// unreadable folders and files, archives not searched and why, binary
    /// and online-only files, unknown answers, and the folders still being
    /// read after a stop.
    pub fn skip_sentences(&self) -> Vec<String> {
        let s = &self.skipped;
        let mut sentences = Vec::new();
        if let Some(cap) = self.row_cap
            && self.hits > self.shown
        {
            sentences.push(format!(
                "Showing the first {}. Narrow the search.",
                grouped(cap)
            ));
        }
        if s.hidden > 0 {
            sentences.push("Hidden files skipped.".to_owned());
        }
        if s.ignore_files {
            sentences.push("Files in ignore files skipped.".to_owned());
        }
        if s.links_not_followed > 0 {
            sentences.push(format!(
                "{} not followed.",
                capital(&counted(
                    s.links_not_followed,
                    "link to a folder",
                    "links to folders"
                ))
            ));
        }
        if s.links_outside > 0 {
            let verb = if s.links_outside == 1 {
                "leads"
            } else {
                "lead"
            };
            sentences.push(format!(
                "{} {verb} out of the search, not followed.",
                capital(&counted(s.links_outside, "link", "links"))
            ));
        }
        let folder_skips = [
            (s.loops, "loop", "loops", "skipped"),
            (
                s.other_drives,
                "folder on another drive",
                "folders on other drives",
                "skipped",
            ),
            (
                s.snapshots,
                "snapshot folder",
                "snapshot folders",
                "skipped",
            ),
            (
                s.too_deep,
                "folder over 256 levels deep",
                "folders over 256 levels deep",
                "skipped",
            ),
            (
                s.marked,
                "place marked Skip in searches",
                "places marked Skip in searches",
                "skipped",
            ),
            (self.unreadable, "folder", "folders", "unreadable"),
            (s.unreadable_files, "file", "files", "unreadable"),
            (
                s.locked_archives.len() as u64,
                "locked archive",
                "locked archives",
                "skipped",
            ),
            (
                s.seven_zip_archives.len() as u64,
                "archive needs 7-Zip,",
                "archives need 7-Zip,",
                "skipped",
            ),
            (
                s.archives_too_deep,
                "archive too deep,",
                "archives too deep,",
                "not entered",
            ),
            (
                s.large_members,
                "file in an archive",
                "files in archives",
                "too large to read",
            ),
            (s.binary, "binary file", "binary files", "skipped"),
            (
                s.odd_names,
                "name that reads as an archive path",
                "names that read as archive paths",
                "skipped",
            ),
        ];
        for (n, one, many, what) in folder_skips {
            if n > 0 {
                sentences.push(format!("{} {what}.", capital(&counted(n, one, many))));
            }
        }
        if s.online_only > 0 {
            sentences.push(format!(
                "{} skipped, {}.",
                capital(&counted(
                    s.online_only,
                    "online-only file",
                    "online-only files"
                )),
                human_size(s.online_only_bytes)
            ));
        }
        if let Some(sentence) = self.unknown_sentence() {
            sentences.push(sentence);
        }
        if self.still_reading > 0 {
            let verb = if self.still_reading == 1 { "is" } else { "are" };
            sentences.push(format!(
                "{} {verb} still being read.",
                capital(&counted(self.still_reading, "folder", "folders"))
            ));
        }
        sentences
    }

    /// The undecided part, meaning first: "3 unknown, folder size not
    /// counted.", or with several reasons "5 unknown, 3 folder size not
    /// counted, 2 type not checked."
    pub fn unknown_sentence(&self) -> Option<String> {
        let total: u64 = self.unknown.iter().map(|(_, n)| n).sum();
        match self.unknown.as_slice() {
            [] => None,
            [(why, _)] => Some(format!("{} unknown, {why}.", grouped(total))),
            many => {
                let parts: Vec<String> = many
                    .iter()
                    .map(|(why, n)| format!("{} {why}", grouped(*n)))
                    .collect();
                Some(format!("{} unknown, {}.", grouped(total), parts.join(", ")))
            }
        }
    }

    /// The whole summary as said once the search ends: the count, then
    /// what was skipped: "214 found. Hidden files skipped.", or "Stopped
    /// at 214 found. 1 folder is still being read."
    pub fn sentence(&self) -> String {
        let mut parts = vec![if self.cancelled {
            format!("Stopped at {} found.", grouped(self.hits))
        } else {
            format!("{} found.", grouped(self.hits))
        }];
        parts.extend(self.skip_sentences());
        parts.join(" ")
    }

    /// Whether only part of the place was searched: a folder, a file or an
    /// archive could not be read, or a read was left behind. `diro search`
    /// exits with 3.
    pub fn is_partial(&self) -> bool {
        let s = &self.skipped;
        self.unreadable > 0
            || s.unreadable_files > 0
            || !s.locked_archives.is_empty()
            || !s.seven_zip_archives.is_empty()
            || s.archives_too_deep > 0
            || s.large_members > 0
            || self.still_reading > 0
    }

    /// Takes in the search of one locked `archive`, made again with its
    /// password ([`crate::SearchControl::with_only_in`]), which found
    /// `found` hits this summary has not counted, `shown` of them listed.
    ///
    /// The archive leaves the locked ones, unless the search says part of
    /// it is still locked, and the locked archives found inside it join
    /// them. The folders and skips inside it are added only when
    /// `names_were_locked`: then the first search saw nothing of it. When
    /// only its members were locked, the first search has counted them. A
    /// search that was stopped adds its hits and nothing else.
    pub fn take_in(
        &mut self,
        archive: &Place,
        again: &SearchSummary,
        names_were_locked: bool,
        found: u64,
        shown: u64,
    ) {
        self.hits += found;
        self.shown += shown;
        if again.cancelled {
            return;
        }
        self.skipped.locked_archives.retain(|p| p != archive);
        if names_were_locked {
            self.folders += again.folders;
            self.entries += again.entries;
            self.unreadable += again.unreadable;
            self.files_read += again.files_read;
            self.bytes_read += again.bytes_read;
            for (why, n) in &again.unknown {
                self.add_unknown(*why, *n);
            }
            self.skipped.add(&again.skipped);
        } else {
            merge(
                &mut self.skipped.locked_archives,
                &again.skipped.locked_archives,
            );
            merge(
                &mut self.skipped.seven_zip_archives,
                &again.skipped.seven_zip_archives,
            );
        }
        self.skipped.sort();
    }

    /// Counts an undecided entry.
    pub(crate) fn add_unknown(&mut self, why: Unknown, n: u64) {
        match self.unknown.iter_mut().find(|(w, _)| *w == why) {
            Some((_, count)) => *count += n,
            None => self.unknown.push((why, n)),
        }
        self.unknown
            .sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    }
}

/// Text with its first letter capitalized, for a count that starts a
/// sentence ("no links" becomes "No links").
fn capital(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use diroxide_core::format::BRAILLE_CELLS;

    /// So many archives in one folder.
    fn archives(count: usize) -> Vec<Place> {
        (0..count)
            .map(|n| Place::parse(&format!("fake://box/a{n}.zip")).unwrap())
            .collect()
    }

    /// Alpha 7, lane SA1: each reason an archive was not searched has a
    /// line of its own, singular and plural, whole within 40 characters,
    /// and each makes the search partial.
    #[test]
    fn archives_not_searched_say_why_within_forty_characters() {
        type Case = (fn(usize) -> Skips, [&'static str; 2]);
        let cases: [Case; 4] = [
            (
                |n| Skips {
                    locked_archives: archives(n),
                    ..Skips::default()
                },
                ["1 locked archive skipped.", "2 locked archives skipped."],
            ),
            (
                |n| Skips {
                    seven_zip_archives: archives(n),
                    ..Skips::default()
                },
                [
                    "1 archive needs 7-Zip, skipped.",
                    "2 archives need 7-Zip, skipped.",
                ],
            ),
            (
                |n| Skips {
                    archives_too_deep: n as u64,
                    ..Skips::default()
                },
                [
                    "1 archive too deep, not entered.",
                    "2 archives too deep, not entered.",
                ],
            ),
            (
                |n| Skips {
                    large_members: n as u64,
                    ..Skips::default()
                },
                [
                    "1 file in an archive too large to read.",
                    "2 files in archives too large to read.",
                ],
            ),
        ];
        for (skips, lines) in cases {
            for (n, line) in lines.into_iter().enumerate() {
                let summary = SearchSummary {
                    skipped: skips(n + 1),
                    ..SearchSummary::default()
                };
                assert_eq!(summary.skip_sentences(), [line]);
                assert!(line.chars().count() <= BRAILLE_CELLS, "{line}");
                assert!(summary.is_partial(), "{line}");
            }
        }
    }

    #[test]
    fn an_archive_met_by_two_threads_counts_once() {
        let one = archives(3);
        let mut first = Skips::default();
        first.unread_file(Some(&one[2]), &VfsError::PasswordRequired);
        first.unread_file(Some(&one[2]), &VfsError::PasswordRequired);
        first.unread_file(Some(&one[0]), &VfsError::PasswordRequired);
        let mut second = Skips::default();
        second.unread_file(Some(&one[0]), &VfsError::PasswordRequired);
        assert!(second.unlisted_archive(&one[1], &VfsError::PasswordRequired));
        first.add(&second);
        first.sort();
        assert_eq!(first.locked_archives, one);
        // The same errors outside an archive are files not read, and any
        // other listing error is the caller's to count.
        first.unread_file(None, &VfsError::PasswordRequired);
        assert_eq!(first.unreadable_files, 1);
        assert!(!first.unlisted_archive(&one[1], &VfsError::PermissionDenied));
        assert_eq!(first.locked_archives.len(), 3);
    }

    /// Alpha 7, lane SA2: a locked archive searched again leaves the
    /// locked count; what the first search counted is not counted twice.
    #[test]
    fn a_locked_archive_searched_again_joins_the_first_summary() {
        let all = archives(3);
        let first = SearchSummary {
            hits: 5,
            shown: 5,
            folders: 4,
            skipped: Skips {
                binary: 1,
                locked_archives: all[..2].to_vec(),
                ..Skips::default()
            },
            ..SearchSummary::default()
        };
        let again = SearchSummary {
            hits: 3,
            shown: 3,
            folders: 2,
            skipped: Skips {
                binary: 2,
                locked_archives: vec![all[2].clone()],
                ..Skips::default()
            },
            ..SearchSummary::default()
        };
        // Its names were open: only the hits and the lists are new.
        let mut summary = first.clone();
        summary.take_in(&all[0], &again, false, 1, 1);
        assert_eq!((summary.hits, summary.shown, summary.folders), (6, 6, 4));
        assert_eq!(summary.skipped.binary, 1);
        assert_eq!(summary.skipped.locked_archives, all[1..]);
        // Its names were locked: all of it is new.
        let mut summary = first.clone();
        summary.take_in(&all[0], &again, true, 3, 3);
        assert_eq!((summary.hits, summary.shown, summary.folders), (8, 8, 6));
        assert_eq!(summary.skipped.binary, 3);
        assert_eq!(summary.skipped.locked_archives, all[1..]);
        // Part of it is still locked, or it was stopped: it stays.
        for cancelled in [false, true] {
            let mut again = again.clone();
            again.cancelled = cancelled;
            again.skipped.locked_archives = vec![all[0].clone()];
            let mut summary = first.clone();
            summary.take_in(&all[0], &again, false, 1, 0);
            assert_eq!((summary.hits, summary.shown), (6, 5));
            assert_eq!(summary.skipped.locked_archives, all[..2]);
            assert!(!summary.cancelled);
        }
    }

    #[test]
    fn a_wrong_password_leaves_an_archive_locked() {
        let one = archives(2);
        let mut skips = Skips::default();
        skips.unread_file(Some(&one[0]), &VfsError::WrongPassword);
        assert!(skips.unlisted_archive(&one[1], &VfsError::WrongPassword));
        assert_eq!(skips.locked_archives, one);
        assert_eq!(skips.unreadable_files, 0);
    }

    #[test]
    fn the_lines_say_the_count_first() {
        let mut summary = SearchSummary {
            hits: 214,
            shown: 214,
            folders: 3_120,
            ..SearchSummary::default()
        };
        assert_eq!(summary.status_line(), "Done: 214 found in 3,120 folders");
        summary.skipped.hidden = 12;
        assert_eq!(summary.sentence(), "214 found. Hidden files skipped.");
        summary.cancelled = true;
        summary.still_reading = 1;
        assert_eq!(summary.status_line(), "Stopped at 214 found.");
        assert_eq!(
            summary.sentence(),
            "Stopped at 214 found. Hidden files skipped. 1 folder is still being read."
        );
        assert!(summary.is_partial());
    }

    #[test]
    fn every_skip_has_its_sentence_and_its_meaning_early() {
        let mut summary = SearchSummary {
            hits: 120_000,
            shown: 100_000,
            row_cap: Some(100_000),
            folders: 1,
            unreadable: 2,
            skipped: Skips {
                hidden: 1,
                ignore_files: true,
                links_not_followed: 3,
                links_outside: 1,
                loops: 1,
                other_drives: 2,
                snapshots: 1,
                too_deep: 1,
                marked: 2,
                binary: 4,
                online_only: 12,
                online_only_bytes: 1_400_000_000,
                unreadable_files: 3,
                odd_names: 1,
                locked_archives: archives(2),
                seven_zip_archives: archives(1),
                archives_too_deep: 1,
                large_members: 3,
            },
            ..SearchSummary::default()
        };
        summary.add_unknown(Unknown::TypeNotChecked, 2);
        summary.add_unknown(Unknown::SizeNotCounted, 3);
        let sentences = summary.skip_sentences();
        assert_eq!(
            sentences,
            [
                "Showing the first 100,000. Narrow the search.",
                "Hidden files skipped.",
                "Files in ignore files skipped.",
                "3 links to folders not followed.",
                "1 link leads out of the search, not followed.",
                "1 loop skipped.",
                "2 folders on other drives skipped.",
                "1 snapshot folder skipped.",
                "1 folder over 256 levels deep skipped.",
                "2 places marked Skip in searches skipped.",
                "2 folders unreadable.",
                "3 files unreadable.",
                "2 locked archives skipped.",
                "1 archive needs 7-Zip, skipped.",
                "1 archive too deep, not entered.",
                "3 files in archives too large to read.",
                "4 binary files skipped.",
                "1 name that reads as an archive path skipped.",
                "12 online-only files skipped, 1.4 GB.",
                "5 unknown, 3 folder size not counted, 2 type not checked.",
            ]
        );
        // The count and the kind of skip come within the first cells.
        for sentence in &sentences {
            let head: String = sentence.chars().take(BRAILLE_CELLS).collect();
            assert!(head.split_whitespace().count() >= 2, "{sentence}");
        }
        assert!(summary.is_partial());
        assert_eq!(
            summary.describe(),
            "120,000 found in 1 folder, 2 folders unreadable"
        );
    }
}
