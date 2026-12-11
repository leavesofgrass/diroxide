//! The extended-attribute editor, its types in the app (alpha 6, lane XA):
//! the list of a file's extended items ("Streams of f1.txt: 2, 1 by the
//! system" on Windows, "Extended attributes of f1.txt: 3" elsewhere), Add,
//! Edit value and Remove, each one job (`JobKind::EditExtended`) with one
//! undo, over the file system crate's extended items and the engine's
//! plan of extended steps.
//!
//! [`ExtendedAsk`] travels as [`Request::Extended`](crate::Request::Extended)
//! to the runtime, which answers in `runtime/extended.rs`, and
//! [`ExtendedNote`] comes back as
//! [`AppEvent::Extended`](crate::AppEvent::Extended), handled in
//! `app/extended.rs`.
//!
//! The safety rules live here, as plain functions the app and the worker
//! both call, so the check before the question and the check again on a
//! fresh listing right before the plan are one rule:
//!
//! - a system item is never changed: [`extended_is_system`] (ruling R30);
//! - a new name is checked before anything is written:
//!   [`extended_name_problem`] (R30);
//! - only text is edited, and text means valid UTF-8 with no control
//!   character at all and no U+FEFF: [`extended_text`] (R31);
//! - bytes are shown read only, the size first, then hex in lines of 8,
//!   at most the first 4,096 bytes: [`extended_hex_lines`] (R32);
//! - an item over the engine's cap is never changed, since Undo could not
//!   keep it: [`EXTENDED_MOST_BYTES`].

use diroxide_core::format::{grouped, human_size};
use diroxide_core::names::display_name;
use diroxide_core::{JobId, Place};
use diroxide_vfs::{ExtendedItem, ExtendedKind};

/// The most bytes an item may hold to be changed or removed with Undo:
/// the same number as the engine's own `MOST_EXTENDED_BYTES` in
/// `crates/diroxide-ops/src/run/extended.rs`, which is not exported. The
/// engine refuses a larger item; the editor refuses it first, in words.
pub const EXTENDED_MOST_BYTES: usize = 1 << 20;

/// The most bytes of a value shown as hex (ruling R32).
pub const EXTENDED_HEX_SHOWN: usize = 4096;

/// The bytes on one hex line: 8, so a full line is 23 cells (ruling R32
/// said 16, 47 cells; the lead overruled it for a 40-cell display).
const HEX_LINE: usize = 8;

/// The longest new name, in bytes (ruling R30).
pub const EXTENDED_NAME_MOST_BYTES: usize = 255;

/// Said when the place keeps no extended items: a remote place, or a
/// drive that keeps none (FAT, exFAT). 34 cells.
pub const EXTENDED_NOT_HERE: &str = "Extended items: not available here";

/// Said when several entries are marked: the editor opens for the focused
/// one only. 40 cells.
pub const EXTENDED_SEVERAL: &str = "Several marked; showing the focused one.";

/// Said when an editor command is given with no list of items open.
pub const EXTENDED_NO_LIST: &str = "Open Extended attributes first.";

/// Said when there is no entry to read.
pub const EXTENDED_NO_ENTRY: &str = "No entry to read attributes of.";

/// What the app asks the runtime for extended items.
#[derive(Clone, Debug, PartialEq)]
pub enum ExtendedAsk {
    /// Read the items of one entry, and each value up to the cap, as one
    /// cancellable job.
    List {
        /// The job, for Cancel.
        job: JobId,
        /// The entry.
        place: Place,
    },
    /// Check one change again on a fresh listing, then build its plan.
    Change {
        /// The job the plan will run as.
        job: JobId,
        /// The change.
        change: ExtendedChange,
    },
}

/// What the editor does to one item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtendedAction {
    /// A new item; never over one that is there.
    Add,
    /// A new value for an item the owner read.
    Edit,
    /// The item removed.
    Remove,
}

/// One change, as the owner asked for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtendedChange {
    /// What is done.
    pub action: ExtendedAction,
    /// The entry.
    pub place: Place,
    /// The item's name.
    pub name: String,
    /// The new value; `None` to remove.
    pub value: Option<Vec<u8>>,
    /// The value the owner read, for Edit and Remove: the change is
    /// refused when the item holds something else by then.
    pub was: Option<Vec<u8>>,
}

impl ExtendedChange {
    /// The entry's name as said.
    pub fn file(&self) -> String {
        entry_name(&self.place)
    }
}

/// What one listed item holds, as read for the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtendedValue {
    /// Text by ruling R31.
    Text(String),
    /// Anything else: shown as bytes, read only.
    Bytes(Vec<u8>),
    /// Over the cap: neither read nor changed.
    TooLarge,
    /// The read failed, with the reason in words.
    Unreadable(String),
}

/// One item of the list with its value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtendedRow {
    /// The item as the file system crate lists it.
    pub item: ExtendedItem,
    /// Its value.
    pub value: ExtendedValue,
}

impl ExtendedRow {
    /// Whether the item is the system's.
    pub fn is_system(&self) -> bool {
        extended_is_system(&self.item)
    }

    /// The bytes the owner read, when they were read.
    pub fn bytes(&self) -> Option<Vec<u8>> {
        match &self.value {
            ExtendedValue::Text(text) => Some(text.as_bytes().to_vec()),
            ExtendedValue::Bytes(bytes) => Some(bytes.clone()),
            ExtendedValue::TooLarge | ExtendedValue::Unreadable(_) => None,
        }
    }

    /// The row in the list, the name first so typing a letter finds it:
    /// "user.note, text, 12 bytes" (25).
    pub fn line(&self) -> String {
        let name = display_name(&self.item.name);
        let size = human_size(self.item.size);
        if self.is_system() {
            return format!("{name}, system, read only");
        }
        match &self.value {
            ExtendedValue::Text(_) => format!("{name}, text, {size}"),
            ExtendedValue::Bytes(_) => format!("{name}, bytes, {size}, read only"),
            ExtendedValue::TooLarge => format!("{name}, too large, {size}, read only"),
            ExtendedValue::Unreadable(why) => format!("{name}, cannot be read: {why}"),
        }
    }

    /// Why Edit value is refused, in words; `None` when it may go on.
    pub fn edit_refusal(&self) -> Option<String> {
        if let Some(line) = self.change_refusal() {
            return Some(line);
        }
        match &self.value {
            ExtendedValue::Text(_) => None,
            _ => Some(format!(
                "Bytes, read only: {}",
                display_name(&self.item.name)
            )),
        }
    }

    /// Why Remove (or any change) is refused, in words; `None` when it
    /// may go on.
    pub fn change_refusal(&self) -> Option<String> {
        if self.is_system() {
            return Some(system_line(&self.item.name));
        }
        match &self.value {
            ExtendedValue::TooLarge => Some(too_large_line(self.item.size)),
            ExtendedValue::Unreadable(why) => Some(format!("Cannot be read: {why}")),
            _ => None,
        }
    }
}

/// The items of one entry, as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtendedListing {
    /// The items, in the system's order.
    pub rows: Vec<ExtendedRow>,
}

impl ExtendedListing {
    /// The item of this name.
    pub fn row(&self, name: &str) -> Option<&ExtendedRow> {
        self.rows.iter().find(|row| row.item.name == name)
    }

    /// The list's name: "Streams of f1.txt: 2, 1 by the system" (37) on
    /// Windows, "Extended attributes of f1.txt: 3" (32) elsewhere.
    pub fn title(&self, file: &str) -> String {
        let streams = if self.rows.is_empty() {
            cfg!(windows)
        } else {
            self.rows
                .iter()
                .all(|r| r.item.kind == ExtendedKind::Stream)
        };
        let head = if streams {
            "Streams"
        } else {
            "Extended attributes"
        };
        let system = self.rows.iter().filter(|r| r.is_system()).count();
        match (self.rows.len(), system) {
            (0, _) => format!("{head} of {file}: none"),
            (n, 0) => format!("{head} of {file}: {n}"),
            (n, s) => format!("{head} of {file}: {n}, {s} by the system"),
        }
    }
}

/// Why reading or checking stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ExtendedProblem {
    /// The place keeps no extended items.
    NotHere,
    /// The owner cancelled.
    Cancelled,
    /// Refused or failed, in words, the meaning first.
    Refused(String),
}

impl ExtendedProblem {
    /// The words said.
    pub fn line(&self) -> String {
        match self {
            ExtendedProblem::NotHere => EXTENDED_NOT_HERE.to_owned(),
            ExtendedProblem::Cancelled => "Stopped; nothing was changed.".to_owned(),
            ExtendedProblem::Refused(line) => line.clone(),
        }
    }
}

/// What the runtime answers an [`ExtendedAsk`].
#[derive(Debug)]
pub enum ExtendedNote {
    /// The items of an entry.
    Listed {
        /// The job.
        job: JobId,
        /// The entry.
        place: Place,
        /// The items, or why not.
        result: Result<ExtendedListing, ExtendedProblem>,
    },
    /// A change checked again, with its plan, or refused.
    Checked {
        /// The job.
        job: JobId,
        /// The change.
        change: ExtendedChange,
        /// The plan to run as it is, or why not.
        result: Result<Box<diroxide_ops::Plan>, ExtendedProblem>,
    },
}

/// The entry's name as said.
pub fn entry_name(place: &Place) -> String {
    place
        .name()
        .map(|n| display_name(n).into_owned())
        .unwrap_or_else(|| place.to_string())
}

/// Whether an item is the system's: by the file system crate's flag, or
/// by the platform's own rule for its name (ruling R30).
pub fn extended_is_system(item: &ExtendedItem) -> bool {
    item.system_managed || diroxide_vfs::extended_name_is_managed(&item.name)
}

/// "System item, read only: security.selinux" (40).
pub fn system_line(name: &str) -> String {
    format!("System item, read only: {}", display_name(name))
}

/// "Too large to change with Undo: 5.0 MB".
pub fn too_large_line(size: u64) -> String {
    format!("Too large to change with Undo: {}", human_size(size))
}

/// "Value too large: over 1,048,576 bytes" (37).
pub fn value_too_large_line() -> String {
    format!(
        "Value too large: over {} bytes",
        grouped(EXTENDED_MOST_BYTES as u64)
    )
}

/// The value as text by ruling R31: valid UTF-8 with no control character
/// at all (a tab, a line feed and a carriage return among them) and no
/// U+FEFF; `None` for anything else.
pub fn extended_text(bytes: &[u8]) -> Option<&str> {
    let text = std::str::from_utf8(bytes).ok()?;
    let plain = !text.chars().any(|c| c.is_control() || c == '\u{feff}');
    plain.then_some(text)
}

/// The value read for the editor: text, bytes, or over the cap.
pub fn extended_value(bytes: Vec<u8>) -> ExtendedValue {
    if bytes.len() > EXTENDED_MOST_BYTES {
        return ExtendedValue::TooLarge;
    }
    match String::from_utf8(bytes) {
        Ok(text) if extended_text(text.as_bytes()).is_some() => ExtendedValue::Text(text),
        Ok(text) => ExtendedValue::Bytes(text.into_bytes()),
        Err(error) => ExtendedValue::Bytes(error.into_bytes()),
    }
}

fn is_private_use(c: char) -> bool {
    matches!(
        u32::from(c),
        0xE000..=0xF8FF | 0xF_0000..=0xF_FFFD | 0x10_0000..=0x10_FFFD
    )
}

/// Why a new item's name is refused, in words, before any plan (ruling
/// R30); `None` when it may be made. The platform's own rule for a
/// system name is asked too.
pub fn extended_name_problem(name: &str) -> Option<String> {
    if name.is_empty() {
        return Some("No name typed; nothing was added.".to_owned());
    }
    if name.len() > EXTENDED_NAME_MOST_BYTES {
        return Some(format!(
            "Name too long: over {EXTENDED_NAME_MOST_BYTES} bytes"
        ));
    }
    let shown = diroxide_core::names::spell_out(name);
    if name.chars().any(|c| c.is_control()) {
        return Some(format!("Name has a hidden character: {shown}"));
    }
    if name.chars().any(is_private_use) {
        return Some(format!("Name has a private character: {shown}"));
    }
    for (c, word) in [(':', "a colon"), ('/', "a slash"), ('\\', "a backslash")] {
        if name.contains(c) {
            return Some(format!("Name has {word}: {shown}"));
        }
    }
    if diroxide_vfs::extended_name_is_managed(name) {
        return Some(format!("System name, refused: {shown}"));
    }
    None
}

/// "Already there: user.note. Use Edit value" (40): Add never replaces.
pub fn already_there_line(name: &str) -> String {
    format!("Already there: {}. Use Edit value", display_name(name))
}

/// A value shown read only (ruling R32): the size first, then hex in
/// lines of 8 bytes (23 cells), at most the first 4,096 bytes (512
/// lines), then how many more.
pub fn extended_hex_lines(bytes: &[u8]) -> Vec<String> {
    let mut lines = vec![format!(
        "Bytes, read only: {}",
        human_size(bytes.len() as u64)
    )];
    let shown = &bytes[..bytes.len().min(EXTENDED_HEX_SHOWN)];
    for chunk in shown.chunks(HEX_LINE) {
        let hex: Vec<String> = chunk.iter().map(|b| format!("{b:02x}")).collect();
        lines.push(hex.join(" "));
    }
    let more = bytes.len() - shown.len();
    if more > 0 {
        lines.push(format!("{} more bytes not shown", grouped(more as u64)));
    }
    lines
}

/// The result line of a change that was done: "Changed user.note on
/// f1.txt." (28).
pub fn done_line(action: ExtendedAction, name: &str, file: &str) -> String {
    let name = display_name(name);
    match action {
        ExtendedAction::Add => format!("Added {name} to {file}."),
        ExtendedAction::Edit => format!("Changed {name} on {file}."),
        ExtendedAction::Remove => format!("Removed {name} from {file}."),
    }
}

/// The line said when a change starts: "Changing user.note on f1.txt".
pub fn start_line(action: ExtendedAction, name: &str, file: &str) -> String {
    let name = display_name(name);
    match action {
        ExtendedAction::Add => format!("Adding {name} to {file}"),
        ExtendedAction::Edit => format!("Changing {name} on {file}"),
        ExtendedAction::Remove => format!("Removing {name} from {file}"),
    }
}

/// The Remove question, before [`crate::dialog::with_default_no`]:
/// "Remove user.note from f1.txt?" (29).
pub fn remove_question(name: &str, file: &str) -> String {
    format!("Remove {} from {file}?", display_name(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The line is `n` cells long, so its meaning, at its start, is
    /// inside the display's 40 when `n` is at most 40.
    fn cells(line: &str, n: usize) {
        assert_eq!(line.chars().count(), n, "{line}");
    }

    fn row(name: &str, value: &[u8]) -> ExtendedRow {
        ExtendedRow {
            item: ExtendedItem::new(name, value.len() as u64, ExtendedKind::Attribute),
            value: extended_value(value.to_vec()),
        }
    }

    #[test]
    fn the_cap_is_the_engines_number() {
        assert_eq!(EXTENDED_MOST_BYTES, 1_048_576);
        let line = value_too_large_line();
        assert_eq!(line, "Value too large: over 1,048,576 bytes");
        cells(&line, 37);
        assert_eq!(
            extended_value(vec![b'a'; EXTENDED_MOST_BYTES + 1]),
            ExtendedValue::TooLarge
        );
    }

    #[test]
    fn text_is_utf8_with_no_control_character_and_no_byte_order_mark() {
        assert_eq!(extended_text(b"hello there"), Some("hello there"));
        assert_eq!(extended_text("caf\u{e9}".as_bytes()), Some("caf\u{e9}"));
        assert_eq!(extended_text(b""), Some(""));
        // A tab, a line feed, a carriage return, a NUL: not text.
        for bad in [&b"a\tb"[..], b"a\nb", b"a\rb", b"a\0b", b"\x1b[0m"] {
            assert_eq!(extended_text(bad), None, "{bad:?}");
        }
        // A Zone.Identifier stream: a byte order mark and line breaks.
        let zone = "\u{feff}[ZoneTransfer]\r\nZoneId=3\r\n".as_bytes();
        assert_eq!(extended_text(zone), None);
        assert_eq!(extended_text("\u{feff}x".as_bytes()), None);
        // Not UTF-8 at all.
        assert_eq!(extended_text(&[0xff, 0xfe, 0x00]), None);
        assert!(matches!(
            extended_value(zone.to_vec()),
            ExtendedValue::Bytes(_)
        ));
    }

    #[test]
    fn rows_put_the_name_first_and_say_what_can_be_done() {
        let text = row("user.note", b"hello there!");
        assert_eq!(text.line(), "user.note, text, 12 bytes");
        cells(&text.line(), 25);
        assert_eq!(text.edit_refusal(), None);
        assert_eq!(text.change_refusal(), None);

        let bytes = row("user.icon", &[0, 1, 2, 3]);
        assert_eq!(bytes.line(), "user.icon, bytes, 4 bytes, read only");
        cells(&bytes.line(), 36);
        assert_eq!(
            bytes.edit_refusal().as_deref(),
            Some("Bytes, read only: user.icon")
        );
        assert_eq!(bytes.change_refusal(), None);

        let system = ExtendedRow {
            item: ExtendedItem::new("security.selinux", 20, ExtendedKind::Attribute).managed(),
            value: ExtendedValue::Text("system_u".to_owned()),
        };
        assert_eq!(system.line(), "security.selinux, system, read only");
        cells(&system.line(), 35);
        let refused = system.edit_refusal().unwrap();
        assert_eq!(refused, "System item, read only: security.selinux");
        cells(&refused, 40);
        assert_eq!(system.change_refusal().unwrap(), refused);

        let large = ExtendedRow {
            item: ExtendedItem::new("user.big", 5_000_000, ExtendedKind::Attribute),
            value: ExtendedValue::TooLarge,
        };
        assert_eq!(large.line(), "user.big, too large, 5.0 MB, read only");
        cells(&large.line(), 38);
        let refused = large.change_refusal().unwrap();
        assert_eq!(refused, "Too large to change with Undo: 5.0 MB");
        cells(&refused, 37);
        assert_eq!(large.edit_refusal().unwrap(), refused);
    }

    #[test]
    fn the_title_uses_the_details_views_words() {
        let stream = |name: &str, managed: bool| {
            let item = ExtendedItem::new(name, 3, ExtendedKind::Stream);
            ExtendedRow {
                item: if managed { item.managed() } else { item },
                value: ExtendedValue::Text("abc".to_owned()),
            }
        };
        let windows = ExtendedListing {
            rows: vec![stream("Zone.Identifier", false), stream("summary", true)],
        };
        let title = windows.title("f1.txt");
        // The count of the system's items follows the platform's own rule
        // for a name as well as the listed mark (ruling R30): on Linux and
        // the other Unix systems a name without the `user.` lead, such as
        // these two made-up stream names, is the system's; on a Mac only a
        // `com.apple.` name is, so there only the marked one counts.
        let by_system = if cfg!(windows) || cfg!(target_vendor = "apple") {
            1
        } else {
            2
        };
        assert_eq!(
            title,
            format!("Streams of f1.txt: 2, {by_system} by the system")
        );
        cells(&title, 37);
        let attributes = ExtendedListing {
            rows: vec![
                row("user.a", b"1"),
                row("user.b", b"2"),
                row("user.c", b"3"),
            ],
        };
        let title = attributes.title("f1.txt");
        assert_eq!(title, "Extended attributes of f1.txt: 3");
        cells(&title, 32);
        let empty = ExtendedListing { rows: Vec::new() }.title("f1.txt");
        assert!(empty.ends_with(" of f1.txt: none"), "{empty}");
    }

    #[test]
    fn a_new_name_is_checked_before_anything_is_written() {
        assert_eq!(extended_name_problem("user.note"), None);
        let refusals = [
            ("", "No name typed; nothing was added.", 33),
            ("user.a:b", "Name has a colon: user.a:b", 26),
            ("user.a/b", "Name has a slash: user.a/b", 26),
            ("user.a\\b", "Name has a backslash: user.a\\b", 30),
        ];
        for (name, line, n) in refusals {
            let got = extended_name_problem(name).unwrap();
            assert_eq!(got, line);
            cells(&got, n);
        }
        let long = format!("user.{}", "a".repeat(251));
        let got = extended_name_problem(&long).unwrap();
        assert_eq!(got, "Name too long: over 255 bytes");
        cells(&got, 29);
        // 255 bytes is not too long.
        let most = format!("user.{}", "a".repeat(250));
        assert_eq!(most.len(), 255);
        assert!(
            !extended_name_problem(&most).is_some_and(|line| line.starts_with("Name too long"))
        );
        let hidden = extended_name_problem("user.a\u{7}b").unwrap();
        assert!(
            hidden.starts_with("Name has a hidden character: "),
            "{hidden}"
        );
        let nul = extended_name_problem("user.a\0b").unwrap();
        assert!(nul.starts_with("Name has a hidden character: "), "{nul}");
        let private = extended_name_problem("user.a\u{f03a}b").unwrap();
        assert!(
            private.starts_with("Name has a private character: "),
            "{private}"
        );
    }

    #[test]
    fn a_system_name_is_refused_by_the_platforms_own_rule() {
        // The same function the file system crate marks items with.
        let name = if cfg!(windows) {
            "summary\u{5}"
        } else if cfg!(target_vendor = "apple") {
            "com.apple.system"
        } else {
            "security.selinux"
        };
        assert!(diroxide_vfs::extended_name_is_managed(name));
        assert!(extended_name_problem(name).is_some());
        let item = ExtendedItem::new(name, 1, ExtendedKind::Attribute);
        assert!(extended_is_system(&item), "by name, even unmarked");
        if !cfg!(windows) && !cfg!(target_vendor = "apple") {
            let line = extended_name_problem(name).unwrap();
            assert_eq!(line, "System name, refused: security.selinux");
            cells(&line, 38);
        }
    }

    #[test]
    fn bytes_are_shown_as_hex_in_lines_of_8_up_to_4096() {
        let lines = extended_hex_lines(&[0x00, 0x41, 0xff]);
        assert_eq!(lines, ["Bytes, read only: 3 bytes", "00 41 ff"]);
        cells(&lines[0], 25);
        let bytes: Vec<u8> = (0..=255u8).cycle().take(5000).collect();
        let lines = extended_hex_lines(&bytes);
        assert_eq!(lines[0], "Bytes, read only: 5.0 KB");
        // 4,096 bytes are 512 lines of 8, then the count of the rest.
        assert_eq!(lines.len(), 1 + 512 + 1);
        assert_eq!(lines[1], "00 01 02 03 04 05 06 07");
        assert_eq!(lines[2], "08 09 0a 0b 0c 0d 0e 0f");
        let last = lines.last().unwrap();
        assert_eq!(last, "904 more bytes not shown");
        cells(last, 24);
        // A full line of 8 bytes is 23 cells, well inside the display.
        cells(&lines[1], 23);
    }

    #[test]
    fn the_result_and_question_lines_fit_the_display() {
        let cases = [
            (
                done_line(ExtendedAction::Edit, "user.note", "f1.txt"),
                "Changed user.note on f1.txt.",
                28,
            ),
            (
                done_line(ExtendedAction::Remove, "user.note", "f1.txt"),
                "Removed user.note from f1.txt.",
                30,
            ),
            (
                done_line(ExtendedAction::Add, "user.note", "f1.txt"),
                "Added user.note to f1.txt.",
                26,
            ),
            (
                start_line(ExtendedAction::Edit, "user.note", "f1.txt"),
                "Changing user.note on f1.txt",
                28,
            ),
            (
                start_line(ExtendedAction::Remove, "user.note", "f1.txt"),
                "Removing user.note from f1.txt",
                30,
            ),
            (
                start_line(ExtendedAction::Add, "user.note", "f1.txt"),
                "Adding user.note to f1.txt",
                26,
            ),
            (
                remove_question("user.note", "f1.txt"),
                "Remove user.note from f1.txt?",
                29,
            ),
            (
                already_there_line("user.note"),
                "Already there: user.note. Use Edit value",
                40,
            ),
        ];
        for (got, want, n) in cases {
            assert_eq!(got, want);
            cells(&got, n);
        }
        cells(EXTENDED_NOT_HERE, 34);
        cells(EXTENDED_SEVERAL, 40);
        cells(EXTENDED_NO_LIST, 31);
        cells(EXTENDED_NO_ENTRY, 31);
        cells(&ExtendedProblem::Cancelled.line(), 29);
    }
}
