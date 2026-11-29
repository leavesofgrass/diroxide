//! The rules a new image is checked by before a byte is written: the
//! kinds and sizes, the volume label, and the names each kind can hold.
//! Every refusal is a line for the owner, what is wrong first and the
//! name or the limit after.
//!
//! - **ISO** keeps every name whole through Rock Ridge, up to 255 bytes;
//!   Joliet, the names Windows reads, keeps 64 letters of the Basic
//!   Multilingual Plane, so a longer name or a letter past it is said in
//!   the plan as shortened for Windows.
//! - **FAT** keeps long names of up to 255 UTF-16 units, none of
//!   `" * / : < > ? \ |` or a control character, and none ending in a dot
//!   or a space; two names in one folder that differ only by case are one
//!   name to FAT; a file holds at most 4 GiB less one byte.

use diroxide_core::format::human_size;

use crate::lines::make as words;
use crate::make::source::{Entry, Gathered, Kind, walk};

/// The kind field's choices, in the form's order.
pub const KIND_CHOICES: [&str; 5] = [
    "ISO image",
    "FAT floppy, 1.44 MB",
    "FAT, 64 MB",
    "FAT, 1 GB",
    "FAT, typed size",
];

/// A 1.44 MB floppy's bytes: 2,880 sectors of 512.
pub const FLOPPY_BYTES: u64 = 1_474_560;

/// The least a typed FAT size may be.
pub const MIN_FAT_BYTES: u64 = 64 * 1024;

/// The most a typed FAT size may be: what FAT32 addresses, rounded down.
pub const MAX_FAT_BYTES: u64 = 2_000_000_000_000;

/// The most one file on FAT holds.
pub const MAX_FAT_FILE: u64 = u32::MAX as u64;

/// The most bytes a Rock Ridge name holds.
pub const MAX_RR_NAME: usize = 255;

/// The most letters a Joliet name holds.
pub const MAX_JOLIET_NAME: usize = 64;

/// The most UTF-16 units a FAT long name holds.
pub const MAX_FAT_NAME: usize = 255;

/// The most letters a FAT volume label holds.
pub const MAX_FAT_LABEL: usize = 11;

/// The most letters an ISO volume name holds.
pub const MAX_ISO_LABEL: usize = 32;

/// A FAT image's size: its bytes and the words the plan says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FatSize {
    /// The image's bytes, whole 512-byte sectors.
    pub bytes: u64,
    /// The size in words: "1.44 MB floppy", "64 MB", "200 MB".
    pub words: String,
    /// The floppy's layout, as DOS laid it out.
    pub floppy: bool,
}

/// What kind of image to make.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageKind {
    /// ISO 9660 with Joliet and Rock Ridge.
    Iso,
    /// A FAT volume of a size.
    Fat(FatSize),
}

impl ImageKind {
    /// The kind in a refusal's words: "ISO", "FAT".
    pub fn short(&self) -> &'static str {
        match self {
            ImageKind::Iso => "ISO",
            ImageKind::Fat(_) => "FAT",
        }
    }

    /// The extension its name gets.
    pub fn extension(&self) -> &'static str {
        match self {
            ImageKind::Iso => "iso",
            ImageKind::Fat(_) => "img",
        }
    }
}

/// Reads the kind field's choice and the typed size; the refusal's line.
pub fn read_kind(choice: &str, typed: &str) -> Result<ImageKind, String> {
    const MIB: u64 = 1024 * 1024;
    let preset = |bytes: u64, words: &str, floppy: bool| {
        Ok(ImageKind::Fat(FatSize {
            bytes,
            words: words.to_owned(),
            floppy,
        }))
    };
    match KIND_CHOICES.iter().position(|c| *c == choice) {
        Some(0) | None => Ok(ImageKind::Iso),
        Some(1) => preset(FLOPPY_BYTES, "1.44 MB floppy", true),
        Some(2) => preset(64 * MIB, "64 MB", false),
        Some(3) => preset(1024 * MIB, "1 GB", false),
        Some(_) => {
            let bytes = parse_size(typed)?;
            Ok(ImageKind::Fat(FatSize {
                bytes,
                words: human_size(bytes),
                floppy: false,
            }))
        }
    }
}

/// A typed size, such as "200 MB", "1.5 GB" or "512 KiB": decimal units
/// as the app says them, binary ones by their own names; rounded down to
/// whole 512-byte sectors and checked against the least and the most.
pub fn parse_size(text: &str) -> Result<u64, String> {
    let text = text.trim();
    let split = text
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ','))
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let number = number.replace(',', "");
    let unit = unit.trim().to_ascii_lowercase();
    let scale: u64 = match unit.as_str() {
        "kb" | "k" => 1000,
        "mb" | "m" => 1000 * 1000,
        "gb" | "g" => 1000 * 1000 * 1000,
        "tb" | "t" => 1000 * 1000 * 1000 * 1000,
        "kib" => 1 << 10,
        "mib" => 1 << 20,
        "gib" => 1 << 30,
        "tib" => 1 << 40,
        _ => return Err(words::SIZE_NOT_READ.to_owned()),
    };
    let (whole, fraction) = number.split_once('.').unwrap_or((&number, ""));
    if whole.is_empty() && fraction.is_empty() {
        return Err(words::SIZE_NOT_READ.to_owned());
    }
    let whole: u64 = if whole.is_empty() {
        0
    } else {
        whole.parse().map_err(|_| words::SIZE_NOT_READ.to_owned())?
    };
    let mut bytes = whole.checked_mul(scale);
    if !fraction.is_empty() {
        if !fraction.bytes().all(|b| b.is_ascii_digit()) || fraction.len() > 6 {
            return Err(words::SIZE_NOT_READ.to_owned());
        }
        let digits: u64 = fraction
            .parse()
            .map_err(|_| words::SIZE_NOT_READ.to_owned())?;
        let part = u128::from(digits) * u128::from(scale) / 10u128.pow(fraction.len() as u32);
        bytes = bytes.and_then(|b| b.checked_add(u64::try_from(part).ok()?));
    }
    let Some(bytes) = bytes else {
        return Err(words::size_too_large(MAX_FAT_BYTES));
    };
    let bytes = bytes / 512 * 512;
    if bytes < MIN_FAT_BYTES {
        return Err(words::size_too_small(MIN_FAT_BYTES));
    }
    if bytes > MAX_FAT_BYTES {
        return Err(words::size_too_large(MAX_FAT_BYTES));
    }
    Ok(bytes)
}

/// A letter a volume label may hold, before it is upper-cased.
fn label_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == ' ' || c == '-' || c == '_'
}

/// The volume label the owner typed, or one made from the image's name
/// when the field is empty: upper case, at most the kind's letters. A
/// typed label with another letter, or too long, is refused.
pub fn read_label(typed: &str, image_name: &str, kind: &ImageKind) -> Result<String, String> {
    let most = match kind {
        ImageKind::Iso => MAX_ISO_LABEL,
        ImageKind::Fat(_) => MAX_FAT_LABEL,
    };
    let typed = typed.trim();
    let label = if typed.is_empty() {
        let stem = image_name
            .rsplit_once('.')
            .map_or(image_name, |(stem, _)| stem);
        let made: String = stem
            .chars()
            .map(|c| if label_char(c) { c } else { '_' })
            .take(most)
            .collect();
        made.trim().to_owned()
    } else {
        if typed.chars().count() > most || !typed.chars().all(label_char) {
            return Err(words::label_refused(most));
        }
        typed.to_owned()
    };
    let label = label.to_ascii_uppercase();
    Ok(match kind {
        // ISO's volume name is d-characters: letters, digits and `_`.
        ImageKind::Iso => label.replace([' ', '-'], "_"),
        ImageKind::Fat(_) => label,
    })
}

/// The image's own name, with the kind's extension added when it has
/// none; a name a folder cannot hold is refused.
pub fn image_name(typed: &str, kind: &ImageKind) -> Result<String, String> {
    let name = typed.trim();
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.starts_with(".diro-part-")
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| c.is_control() || "\"*/:<>?\\|".contains(c));
    if bad {
        return Err(words::image_name_refused(name));
    }
    if name.contains('.') {
        Ok(name.to_owned())
    } else {
        Ok(format!("{name}.{}", kind.extension()))
    }
}

/// What the rules found: problems stop the plan, notes are said with it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Findings {
    /// Lines that stop the image from being made.
    pub problems: Vec<String>,
    /// Lines said with the plan.
    pub notes: Vec<String>,
}

/// Why a FAT name is refused, if it is.
pub fn fat_name_refusal(name: &str) -> Option<String> {
    let not_allowed = name.is_empty()
        || name == "."
        || name == ".."
        || name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| (c as u32) < 0x20 || "\"*/:<>?\\|".contains(c));
    if not_allowed {
        return Some(words::name_not_allowed("FAT", name));
    }
    if name.encode_utf16().count() > MAX_FAT_NAME {
        return Some(words::name_too_long("FAT", name));
    }
    None
}

/// Why an ISO name is refused, if it is.
pub fn iso_name_refusal(name: &str) -> Option<String> {
    if name.is_empty() || name.contains(['\0', '/']) {
        return Some(words::name_not_allowed("ISO", name));
    }
    if name.len() > MAX_RR_NAME {
        return Some(words::name_too_long("ISO", name));
    }
    None
}

/// Whether Joliet keeps a name whole.
pub fn joliet_keeps(name: &str) -> bool {
    name.chars().count() <= MAX_JOLIET_NAME && name.chars().all(|c| (c as u32) <= 0xFFFF)
}

/// Checks the gathered tree against a kind's rules: what the walk left
/// out, every name, and every file's size. The FAT room is checked by the
/// FAT writer, which knows the volume's layout.
pub fn check(gathered: &Gathered, kind: &ImageKind) -> Findings {
    let mut out = Findings::default();
    for name in &gathered.odd_names {
        out.problems
            .push(words::name_not_allowed(kind.short(), name));
    }
    for name in &gathered.unreadable {
        out.problems.push(words::unreadable(name));
    }
    if gathered.too_many {
        out.problems
            .push(words::too_many(crate::make::source::MAX_ENTRIES));
    }
    if gathered.too_deep {
        out.problems
            .push(words::too_deep(crate::make::source::MAX_DEPTH as u64));
    }
    if gathered.links > 0 {
        out.notes.push(words::links_left_out(gathered.links));
    }
    if gathered.specials > 0 {
        out.notes.push(words::specials_left_out(gathered.specials));
    }
    let mut shortened = 0u64;
    walk(&gathered.top, &mut Vec::new(), &mut |_, entry| {
        let refusal = match kind {
            ImageKind::Iso => iso_name_refusal(&entry.name),
            ImageKind::Fat(_) => fat_name_refusal(&entry.name),
        };
        if let Some(line) = refusal {
            out.problems.push(line);
        }
        if *kind == ImageKind::Iso && !joliet_keeps(&entry.name) {
            shortened += 1;
        }
        if let (ImageKind::Fat(_), Kind::File { size, .. }) = (kind, &entry.kind)
            && *size > MAX_FAT_FILE
        {
            out.problems
                .push(words::file_too_large("FAT", MAX_FAT_FILE, &entry.name));
        }
    });
    if let ImageKind::Fat(_) = kind {
        clashes(&gathered.top, &mut out.problems);
    }
    if shortened > 0 {
        out.notes.push(words::shortened_for_windows(shortened));
    }
    out
}

/// Two names in one folder that FAT counts as one.
fn clashes(entries: &[Entry], problems: &mut Vec<String>) {
    let mut seen = std::collections::HashSet::new();
    for entry in entries {
        if !seen.insert(entry.name.to_lowercase()) {
            problems.push(words::names_clash(&entry.name));
        }
        if let Kind::Folder(children) = &entry.kind {
            clashes(children, problems);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn sizes_are_read_in_the_apps_units_and_checked() {
        assert_eq!(parse_size("64 MB"), Ok(64_000_000));
        // Whole sectors: 1.5 GB is 2,929,687 of them and a half.
        assert_eq!(parse_size("1.5 GB"), Ok(1_499_999_744));
        assert_eq!(parse_size("512 KiB"), Ok(524_288));
        assert_eq!(parse_size("2gib"), Ok(2 << 30));
        // Rounded down to whole sectors.
        assert_eq!(parse_size("100,000 KB"), Ok(99_999_744));
        assert_eq!(parse_size("100.0001 MB"), Ok(99_999_744));
        assert_eq!(parse_size("8 MB"), Ok(8_000_000));
        assert_eq!(parse_size("64"), Err(words::SIZE_NOT_READ.to_owned()));
        assert_eq!(parse_size("MB"), Err(words::SIZE_NOT_READ.to_owned()));
        assert_eq!(parse_size("1.2.3 MB"), Err(words::SIZE_NOT_READ.to_owned()));
        assert_eq!(
            parse_size("16 KB"),
            Err("Size too small: 65.5 KB is the least".to_owned())
        );
        assert_eq!(
            parse_size("3 TB"),
            Err("Size too large: 2.0 TB is the most".to_owned())
        );
        assert_eq!(
            parse_size("99999999999999999999 TB"),
            Err(words::SIZE_NOT_READ.to_owned())
        );
    }

    #[test]
    fn the_kinds_and_their_preset_words() {
        assert_eq!(read_kind("ISO image", ""), Ok(ImageKind::Iso));
        let ImageKind::Fat(floppy) = read_kind("FAT floppy, 1.44 MB", "").unwrap() else {
            panic!("not FAT");
        };
        assert_eq!(floppy.bytes, FLOPPY_BYTES);
        assert_eq!(floppy.words, "1.44 MB floppy");
        assert!(floppy.floppy);
        let ImageKind::Fat(typed) = read_kind("FAT, typed size", "200 MB").unwrap() else {
            panic!("not FAT");
        };
        assert_eq!(typed.words, "200 MB");
        assert!(read_kind("FAT, typed size", "").is_err());
    }

    #[test]
    fn labels_and_image_names() {
        let fat = read_kind("FAT, 64 MB", "").unwrap();
        assert_eq!(
            read_label("", "backup disk.img", &fat),
            Ok("BACKUP DISK".to_owned())
        );
        assert_eq!(read_label("", "a.b:c.img", &fat), Ok("A_B_C".to_owned()));
        assert_eq!(read_label("Photos", "x.img", &fat), Ok("PHOTOS".to_owned()));
        assert_eq!(
            read_label("Twelve chars", "x.img", &fat),
            Err(words::label_refused(11))
        );
        assert_eq!(
            read_label("a:b", "x.img", &fat),
            Err(words::label_refused(11))
        );
        assert_eq!(
            read_label("my photos-1", "x.iso", &ImageKind::Iso),
            Ok("MY_PHOTOS_1".to_owned())
        );
        assert_eq!(image_name("backup", &fat), Ok("backup.img".to_owned()));
        assert_eq!(
            image_name("disk.iso", &ImageKind::Iso),
            Ok("disk.iso".to_owned())
        );
        assert_eq!(
            image_name("a:b", &ImageKind::Iso),
            Err("Name not allowed: a:b".to_owned())
        );
        assert!(image_name("", &ImageKind::Iso).is_err());
        assert!(image_name("end.", &ImageKind::Iso).is_err());
    }

    #[test]
    fn names_each_kind_cannot_hold_are_problems_in_the_plan() {
        let p = PathBuf::from;
        let long = "x".repeat(300);
        let gathered = Gathered {
            top: vec![
                Entry::file("a:b.txt", p("a"), 1),
                Entry::file("Notes.txt", p("n"), 1),
                Entry::file("notes.TXT", p("n2"), 1),
                Entry::file(&long, p("l"), 1),
                Entry::folder("docs", vec![Entry::file("ends.", p("e"), 1)]),
                Entry::file("big.bin", p("b"), MAX_FAT_FILE + 1),
            ],
            links: 2,
            ..Gathered::default()
        };
        let fat = check(&gathered, &read_kind("FAT, 64 MB", "").unwrap());
        assert!(
            fat.problems
                .contains(&"Name not allowed in FAT: a:b.txt".to_owned())
        );
        assert!(
            fat.problems
                .contains(&"Name not allowed in FAT: ends.".to_owned())
        );
        assert!(
            fat.problems
                .contains(&"Names differ only by case: notes.TXT".to_owned())
        );
        assert!(
            fat.problems
                .contains(&format!("Name too long for FAT: {long}"))
        );
        assert!(
            fat.problems
                .contains(&"Too large for FAT, 4.3 GB most: big.bin".to_owned())
        );
        assert_eq!(fat.notes, ["2 links left out"]);
        let iso = check(&gathered, &ImageKind::Iso);
        assert_eq!(iso.problems, [format!("Name too long for ISO: {long}")]);
        assert_eq!(
            iso.notes,
            ["2 links left out", "1 name shortened for Windows"]
        );
        assert!(joliet_keeps("plain.txt"));
        assert!(!joliet_keeps("a\u{1F600}.txt"));
    }
}
