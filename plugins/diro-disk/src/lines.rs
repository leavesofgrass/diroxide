//! Every line the plugin says or hands the host, in one place, so each is
//! tested at 40 cells with its meaning first (the owner reads one line of
//! a 40-cell Braille display at a time). Words before symbols; sizes in
//! the app's decimal units ([`human_size`]); a cause is lowercase words
//! for the host's "Could not VERB OBJECT: CAUSE." line, and a next step is
//! a sentence of its own.

use diroxide_core::format::{count, human_size};

/// The extra key a row's words travel under: "Partition 2, home, ext4,
/// 40.0 GB" for a partition, a note such as "compressed by NTFS, read it
/// with 7-Zip" for a file.
pub const ABOUT: &str = "disk.about";

/// What a partition holds, for its row: a label, the table's type words,
/// and the file system found in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartitionWords<'a> {
    /// Its number, from 1, in table order (logical MBR partitions from 5).
    pub number: u32,
    /// The partition's name in the table, or the file system's label.
    pub label: Option<&'a str>,
    /// The table's type in words: "EFI System", "Linux filesystem".
    pub kind: Option<&'a str>,
    /// The file system found in it: "ext4", "FAT32", "NTFS".
    pub file_system: Option<&'a str>,
    /// Its size in bytes.
    pub size: u64,
    /// Locked by encryption (BitLocker, LUKS, FileVault): shown, never
    /// opened.
    pub locked: bool,
}

/// A partition's row, number first: "Partition 2, home, ext4, 40.0 GB",
/// "Partition 1, EFI System, FAT32, 537 MB", "Partition 3, BitLocker,
/// 40.0 GB, locked". The label wins over the type words; the type words
/// are left out when the file system says the same.
pub fn partition_row(words: &PartitionWords<'_>) -> String {
    let mut parts = vec![format!("Partition {}", words.number)];
    if words.locked {
        // What locks it and that it is locked, inside 40 cells; the
        // table's words would push "locked" past the line.
        parts.push(words.file_system.unwrap_or("encryption").to_owned());
        parts.push(human_size(words.size));
        parts.push("locked".to_owned());
        return parts.join(", ");
    }
    let label = words.label.map(str::trim).filter(|l| !l.is_empty());
    match (label, words.kind) {
        (Some(label), _) => parts.push(label.to_owned()),
        (None, Some(kind)) if Some(kind) != words.file_system => parts.push(kind.to_owned()),
        _ => {}
    }
    if let Some(fs) = words.file_system
        && !parts.iter().any(|p| p == fs)
    {
        parts.push(fs.to_owned());
    }
    parts.push(human_size(words.size));
    parts.join(", ")
}

/// A volume's name for the volumes list, without the size the host adds:
/// "Partition 2, home, ext4".
pub fn partition_volume(words: &PartitionWords<'_>) -> String {
    let row = partition_row(&PartitionWords {
        locked: false,
        ..words.clone()
    });
    match row.rsplit_once(", ") {
        Some((name, _size)) => name.to_owned(),
        None => row,
    }
}

/// The title line inside a partition: "Partition 2, in disk.img".
pub fn partition_title(number: u32, image: &str) -> String {
    format!("Partition {number}, in {image}")
}

/// The title line of a folder in an image: "EFI, in fedora.iso".
pub fn folder_title(folder: &str, image: &str) -> String {
    format!("{folder}, in {image}")
}

/// The details' first row: "Disk image: GPT, 2 partitions, 8.0 GB", or
/// for one file system with no table "Disk image: ISO 9660, 4.7 GB".
pub fn details_first(layout: &str, partitions: Option<usize>, size: u64) -> String {
    match partitions {
        Some(n) => format!(
            "Disk image: {layout}, {}, {}",
            count(n as u64, "partition", "partitions"),
            human_size(size)
        ),
        None => format!("Disk image: {layout}, {}", human_size(size)),
    }
}

/// Said when an image opens: "Opened disk.vhdx: 3 partitions, 120.0 GB",
/// or "Opened fedora.iso: ISO 9660, 2.1 GB".
pub fn opened(image: &str, layout: &str, partitions: Option<usize>, size: u64) -> String {
    match partitions {
        Some(n) => format!(
            "Opened {image}: {}, {}",
            count(n as u64, "partition", "partitions"),
            human_size(size)
        ),
        None => format!("Opened {image}: {layout}, {}", human_size(size)),
    }
}

/// The sparse guard's line, both figures: "Sparse: claims 2.2 TB, holds
/// 1.1 GB". The longest two sizes still fit 40 cells.
pub fn sparse(claimed: u64, held: u64) -> String {
    format!(
        "Sparse: claims {}, holds {}",
        human_size(claimed),
        human_size(held)
    )
}

/// Images inside images past the limit: "Nested too deep: 4 levels
/// allowed".
pub fn nested_too_deep(most: usize) -> String {
    format!(
        "Nested too deep: {} allowed",
        count(most as u64, "level", "levels")
    )
}

/// The image's size or time changed under an open place.
pub const IMAGE_CHANGED: &str = "Image changed since it was opened";

/// A listing that came from 7-Zip, said once an image.
pub const READ_WITH_7ZIP: &str = "Read with 7-Zip: no built-in reader";

/// 7-Zip is needed and is not there.
pub const NEEDS_7ZIP: &str = "Needs 7-Zip for this image: not found";

/// A folder that leads back to one it is inside was left out.
pub const LOOP_SKIPPED: &str = "Skipped a loop in the image";

/// A file NTFS compressed: its row's note.
pub const NTFS_COMPRESSED: &str = "compressed by NTFS, read it with 7-Zip";

/// A file NTFS encrypted: its row's note.
pub const NTFS_ENCRYPTED: &str = "encrypted by NTFS, not readable here";

/// Names a listing left out because the rules refused them: "3 names
/// skipped", "1 name skipped".
pub fn names_skipped(n: usize) -> String {
    format!("{} skipped", count(n as u64, "name", "names"))
}

/// Loops and names left out of one listing, said once after it: "Skipped
/// a loop in the image", "3 names skipped", or both in one short line, "3
/// names and a loop skipped".
pub fn listing_notes(loops: usize, names: usize) -> Option<String> {
    match (loops, names) {
        (0, 0) => None,
        (_, 0) => Some(LOOP_SKIPPED.to_owned()),
        (0, n) => Some(names_skipped(n)),
        (_, n) => Some(format!(
            "{} and a loop skipped",
            count(n as u64, "name", "names")
        )),
    }
}

/// An NTFS file's other streams, in its row's note: "Has alternate
/// streams: 2".
pub fn alternate_streams(n: usize) -> String {
    format!("Has alternate streams: {n}")
}

/// A link's row note, its target spelled out: "Link to: ../lib/x".
pub fn link_to(target: &str) -> String {
    format!("Link to: {}", diroxide_core::names::display_name(target))
}

/// The lines of "Create disk image" and "Convert disk image" (alpha 6,
/// lane DI): the plan first, each problem with what it is first and the
/// name after, the result last. A count and a size are in the app's
/// decimal units, but a preset size keeps its own words ("1.44 MB
/// floppy", "64 MB").
pub mod make {
    use diroxide_core::format::{count, grouped, human_size};

    /// The form's and the question's title.
    pub const TITLE: &str = "Create disk image";

    /// The convert form's title.
    pub const CONVERT_TITLE: &str = "Convert disk image";

    /// The kind field's label.
    pub const KIND_LABEL: &str = "Kind of image";

    /// The size field's label.
    pub const SIZE_LABEL: &str = "Size, for a typed size";

    /// The name field's label.
    pub const NAME_LABEL: &str = "Image name";

    /// The label field's label.
    pub const VOLUME_LABEL: &str = "Volume label";

    /// The convert form's format field.
    pub const FORMAT_LABEL: &str = "Convert to";

    /// The button that makes the image.
    pub const MAKE_BUTTON: &str = "Make image";

    /// The button that converts.
    pub const CONVERT_BUTTON: &str = "Convert";

    /// The form's summary: where the image goes.
    pub fn summary(into: &str) -> String {
        format!("Into {into}. Nothing is overwritten.")
    }

    /// The ISO plan: "Make ISO image: 120 files, 1.2 GB".
    pub fn iso_plan(files: u64, bytes: u64) -> String {
        format!(
            "Make ISO image: {}, {}",
            count(files, "file", "files"),
            human_size(bytes)
        )
    }

    /// The FAT plan: "Make FAT image: 64 MB, 12 files".
    pub fn fat_plan(size: &str, files: u64) -> String {
        format!("Make FAT image: {size}, {}", count(files, "file", "files"))
    }

    /// The FAT plan's second line: "FAT16, 2 KB clusters, 61.1 MB free".
    pub fn fat_layout(fat: &str, cluster: u64, free: u64) -> String {
        format!(
            "{fat}, {} clusters, {} free",
            cluster_words(cluster),
            human_size(free)
        )
    }

    fn cluster_words(bytes: u64) -> String {
        if bytes >= 1024 && bytes.is_multiple_of(1024) {
            format!("{} KB", bytes / 1024)
        } else {
            format!("{bytes}-byte")
        }
    }

    /// What the image is made of, in the question: "From 3 folders and
    /// 120 files".
    pub fn contents(folders: u64, files: u64) -> String {
        format!(
            "From {} and {}",
            count(folders, "folder", "folders"),
            count(files, "file", "files")
        )
    }

    /// Where it goes and its name: "Named disk.iso, in backups".
    pub fn named(name: &str, folder: &str) -> String {
        format!("Named {name}, in {folder}")
    }

    /// Said when the image is whole, checked and in place: "Image
    /// written and read back, 1.2 GB".
    pub fn written(bytes: u64) -> String {
        format!("Image written and read back, {}", human_size(bytes))
    }

    /// Said after [`written`]: its name and folder.
    pub fn made_as(name: &str) -> String {
        format!("Made {name}")
    }

    /// The progress while writing: "Writing 40 percent of disk.iso".
    pub fn writing(percent: u64, name: &str) -> String {
        format!("Writing {percent} percent of {name}")
    }

    /// The progress while reading back: "Checking 40 percent of disk.iso".
    pub fn checking(percent: u64, name: &str) -> String {
        format!("Checking {percent} percent of {name}")
    }

    /// Escape, a No, or a cancel: nothing was made.
    pub const CANCELLED: &str = "Cancelled: no image made";

    /// Nothing to put in the image.
    pub const NOTHING: &str = "Nothing to put in the image";

    /// The other panel is not a folder on this computer.
    pub const NEEDS_LOCAL: &str = "Needs a folder here in the other panel";

    /// The next step after [`NEEDS_LOCAL`].
    pub const NEEDS_LOCAL_HINT: &str = "Open a folder on this computer there.";

    /// The source is not on this computer.
    pub const SOURCE_NOT_LOCAL: &str = "Only files on this computer go in";

    /// The image's name is taken: "Exists already: disk.iso".
    pub fn exists(name: &str) -> String {
        format!("Exists already: {name}")
    }

    /// The next step after [`exists`].
    pub const CHOOSE_ANOTHER: &str = "Choose another name; none is replaced.";

    /// The image's own name is not one a folder holds: "Name not
    /// allowed: a:b.iso".
    pub fn image_name_refused(name: &str) -> String {
        format!("Name not allowed: {name}")
    }

    /// A typed size that is not read: the line, then the example. It
    /// names FAT, since the size is read only for "FAT, typed size" (37).
    pub const SIZE_NOT_READ: &str = "FAT size not read: type 64 MB or 2 GB";

    /// A size under the least: "Size too small: 64 KB is the least".
    pub fn size_too_small(least: u64) -> String {
        format!("Size too small: {} is the least", human_size(least))
    }

    /// A size over the most: "Size too large: 2.0 TB is the most".
    pub fn size_too_large(most: u64) -> String {
        format!("Size too large: {} is the most", human_size(most))
    }

    /// A volume label the kind cannot hold: "Label not allowed: 11
    /// letters at most".
    pub fn label_refused(most: usize) -> String {
        format!("Label not allowed: {most} letters at most")
    }

    /// The next step after [`label_refused`].
    pub const LABEL_HINT: &str = "Use letters, digits, spaces, - and _.";

    /// A name the kind's rules cannot hold: "Name not allowed in FAT:
    /// a:b.txt".
    pub fn name_not_allowed(kind: &str, name: &str) -> String {
        format!("Name not allowed in {kind}: {name}")
    }

    /// A name longer than the kind holds: "Name too long for ISO: NAME".
    pub fn name_too_long(kind: &str, name: &str) -> String {
        format!("Name too long for {kind}: {name}")
    }

    /// Two names in one folder that FAT counts as one: "Names differ
    /// only by case: Notes.txt".
    pub fn names_clash(name: &str) -> String {
        format!("Names differ only by case: {name}")
    }

    /// A file over what the kind holds: "Too large for FAT, 4.3 GB most:
    /// NAME".
    pub fn file_too_large(kind: &str, most: u64, name: &str) -> String {
        format!("Too large for {kind}, {} most: {name}", human_size(most))
    }

    /// Too many names in FAT's fixed top folder: "Too many at the top:
    /// 224 most".
    pub fn top_too_full(most: u64) -> String {
        format!("Too many at the top: {} most", grouped(most))
    }

    /// Too many entries to make an image of: "Too many entries: 200,000
    /// most".
    pub fn too_many(most: u64) -> String {
        format!("Too many entries: {} most", grouped(most))
    }

    /// Folders nested past the cap: "Too deep: 64 folders most".
    pub fn too_deep(most: u64) -> String {
        format!("Too deep: {} folders most", grouped(most))
    }

    /// The files are more than the image holds: "No room: needs 70.0 MB,
    /// holds 64.0 MB"; the longest sizes still fit 40 cells.
    pub fn will_not_fit(needs: u64, holds: u64) -> String {
        format!(
            "No room: needs {}, holds {}",
            human_size(needs),
            human_size(holds)
        )
    }

    /// The first file past the room: "First that will not fit: NAME".
    pub fn first_not_fitting(name: &str) -> String {
        format!("First that will not fit: {name}")
    }

    /// Joliet's names, which Windows reads, shortened to 64 letters or
    /// with a letter past its range: "3 names shortened for Windows".
    pub fn shortened_for_windows(n: u64) -> String {
        format!("{} shortened for Windows", count(n, "name", "names"))
    }

    /// Links are not put in an image: "2 links left out".
    pub fn links_left_out(n: u64) -> String {
        format!("{} left out", count(n, "link", "links"))
    }

    /// Entries that are neither files nor folders: "1 special file left
    /// out".
    pub fn specials_left_out(n: u64) -> String {
        format!("{} left out", count(n, "special file", "special files"))
    }

    /// An entry that could not be read: "Cannot read: NAME".
    pub fn unreadable(name: &str) -> String {
        format!("Cannot read: {name}")
    }

    /// The plan's problems stop it: "Not made: 3 problems, said above".
    pub fn not_made(problems: u64) -> String {
        format!(
            "Not made: {}, said above",
            count(problems, "problem", "problems")
        )
    }

    /// More problems than are said one by one: "And 12 more problems".
    pub fn more_problems(n: u64) -> String {
        let noun = if n == 1 { "problem" } else { "problems" };
        format!("And {} more {noun}", grouped(n))
    }

    /// The image made is not what was asked, and is not kept: "Not kept:
    /// FAT32 made, FAT16 planned".
    pub fn fat_type_differs(made: &str, planned: &str) -> String {
        format!("Not kept: {made} made, {planned} planned")
    }

    /// The read back found a difference, and the image is not kept: "Not
    /// kept: read back differs at NAME".
    pub fn read_back_differs(name: &str) -> String {
        format!("Not kept: read back differs at {name}")
    }

    /// The image just made does not open in the plugin's own reader, and
    /// is not kept (33).
    pub const IMAGE_NOT_OPEN: &str = "Not kept: the image does not open";

    /// The image's top folder cannot be read back as it went in, and the
    /// image is not kept (32).
    pub const TOP_DIFFERS: &str = "Not kept: the top folder differs";

    /// Writing failed; nothing is left under the image's name: "Not made:
    /// CAUSE".
    pub fn failed(cause: &str) -> String {
        format!("Not made: {cause}")
    }

    /// `qemu-img` is needed for a convert and is not there.
    pub const NEEDS_QEMU: &str = "Needs qemu-img, not found";

    /// The next step after [`NEEDS_QEMU`].
    pub const GET_QEMU: &str = "Install QEMU's tools to convert images.";

    /// Convert takes one image file.
    pub const ONE_IMAGE: &str = "Convert takes one image file";

    /// The convert plan: "Convert to QCOW2: disk.img, 1.2 GB".
    pub fn convert_plan(format: &str, name: &str, bytes: u64) -> String {
        format!("Convert to {format}: {name}, {}", human_size(bytes))
    }

    /// The convert's result: "Converted to QCOW2: disk.qcow2".
    pub fn converted(format: &str, name: &str) -> String {
        format!("Converted to {format}: {name}")
    }

    /// The convert's source is already in the format asked.
    pub fn already(format: &str) -> String {
        format!("Already {format}: nothing to convert")
    }
}

/// The causes, lowercase, for the host's "Could not VERB OBJECT: CAUSE."
/// line, each ending with a period when a next step follows it.
pub mod cause {
    use diroxide_core::format::human_size;

    /// No reader in the plugin and no 7-Zip either.
    pub fn needs_7zip(what: &str) -> String {
        format!("it needs 7-Zip to read {what}.")
    }

    /// The next step after [`needs_7zip`].
    pub const GET_7ZIP: &str = "Get 7-Zip from Manage optional components.";

    /// Nothing the plugin knows is in the image.
    pub const NOT_AN_IMAGE: &str = "no reader knows this image";

    /// A partition that holds no files (swap, a BIOS boot area).
    pub fn no_files(what: &str) -> String {
        format!("it holds {what}, which has no files")
    }

    /// A locked partition, never opened.
    pub fn locked(by: &str) -> String {
        format!("it is locked by {by}, and diroxide does not unlock it")
    }

    /// A header or table that does not add up, in words: "its GPT is
    /// damaged: the header's checksum is wrong".
    pub fn damaged(what: &str, why: &str) -> String {
        format!("its {what} is damaged: {why}")
    }

    /// A claim larger than the guard allows: "its block map claims 3.0
    /// GB, over the 268.4 MB limit".
    pub fn claims_too_much(what: &str, claimed: u64, limit: u64) -> String {
        format!(
            "its {what} claims {}, over the {} limit",
            human_size(claimed),
            human_size(limit)
        )
    }

    /// The 7-Zip fallback or a convert would write more than the spool
    /// budget allows.
    pub fn too_large_to_unpack(claimed: u64, held: u64) -> String {
        format!(
            "it is too large to unpack here: claims {}, holds {}",
            human_size(claimed),
            human_size(held)
        )
    }

    /// A feature the reader refuses, in its words.
    pub fn uses(what: &str) -> String {
        format!("it uses {what}, which this plugin does not read")
    }

    /// The image is nested past the limit.
    pub fn nested(most: usize) -> String {
        format!("images are nested more than {most} levels deep")
    }

    /// The image changed under an open place.
    pub const CHANGED: &str = "the image changed since it was opened";

    /// A path goes deeper than the cap.
    pub fn too_deep(most: usize) -> String {
        format!("it is more than {most} folders deep in the image")
    }

    /// A folder lists more entries than the limit.
    pub fn too_many_entries(most: usize) -> String {
        format!(
            "the folder has more than {} entries",
            diroxide_core::format::grouped(most as u64)
        )
    }

    /// Reading the image itself failed, with the cause in words.
    pub fn read_failed(why: &str) -> String {
        format!("reading failed: {why}")
    }

    /// A file NTFS compressed, which the built-in reader cannot read.
    pub const NTFS_COMPRESSED: &str = "NTFS compressed it, and only 7-Zip reads that.";

    /// A password-protected image through 7-Zip: 7-Zip reads a password
    /// from a pipe (spike DS4), and this plugin asks none.
    pub const PASSWORD: &str = "it is encrypted, and this plugin asks no password";

    /// 7-Zip is older than extraction allows.
    pub fn old_7zip(found: &str, needs: &str) -> String {
        format!("7-Zip {found} is too old: needs {needs}")
    }
}

#[cfg(test)]
mod tests {
    use diroxide_core::format::{BRAILLE_CELLS, within_cells};

    use super::*;

    fn fits(line: &str) {
        assert!(
            line.chars().count() <= BRAILLE_CELLS,
            "{line:?} is {} cells",
            line.chars().count()
        );
    }

    #[test]
    fn partition_rows_say_the_number_first_and_fit_40_cells() {
        let home = PartitionWords {
            number: 2,
            label: Some("home"),
            kind: Some("Linux filesystem"),
            file_system: Some("ext4"),
            size: 40_000_000_000,
            locked: false,
        };
        assert_eq!(partition_row(&home), "Partition 2, home, ext4, 40.0 GB");
        assert_eq!(partition_volume(&home), "Partition 2, home, ext4");
        let efi = PartitionWords {
            number: 1,
            label: None,
            kind: Some("EFI System"),
            file_system: Some("FAT32"),
            size: 536_870_912,
            locked: false,
        };
        assert_eq!(
            partition_row(&efi),
            "Partition 1, EFI System, FAT32, 537 MB"
        );
        let locked = PartitionWords {
            number: 3,
            label: None,
            kind: Some("Microsoft basic data"),
            file_system: Some("BitLocker"),
            size: 40_000_000_000,
            locked: true,
        };
        assert_eq!(
            partition_row(&locked),
            "Partition 3, BitLocker, 40.0 GB, locked"
        );
        assert!(within_cells(&partition_row(&locked), "locked"));
        for line in [
            partition_row(&home),
            partition_row(&efi),
            partition_row(&locked),
        ] {
            fits(&line);
        }
        let bare = PartitionWords {
            number: 4,
            size: 1_000_000,
            ..PartitionWords::default()
        };
        assert_eq!(partition_row(&bare), "Partition 4, 1.0 MB");
        let same = PartitionWords {
            number: 1,
            kind: Some("NTFS"),
            file_system: Some("NTFS"),
            size: 1_000_000,
            ..PartitionWords::default()
        };
        assert_eq!(partition_row(&same), "Partition 1, NTFS, 1.0 MB");
    }

    #[test]
    fn titles_details_and_the_opened_line_fit_40_cells() {
        let lines = [
            (folder_title("EFI", "fedora.iso"), "EFI, in fedora.iso"),
            (partition_title(2, "disk.img"), "Partition 2, in disk.img"),
            (
                details_first("GPT", Some(2), 8_000_000_000),
                "Disk image: GPT, 2 partitions, 8.0 GB",
            ),
            (
                details_first("ISO 9660", None, 4_700_000_000),
                "Disk image: ISO 9660, 4.7 GB",
            ),
            (
                opened("disk.vhdx", "GPT", Some(3), 120_000_000_000),
                "Opened disk.vhdx: 3 partitions, 120 GB",
            ),
            (
                sparse(2_199_023_255_552, 1_073_741_824),
                "Sparse: claims 2.2 TB, holds 1.1 GB",
            ),
            (nested_too_deep(4), "Nested too deep: 4 levels allowed"),
            (names_skipped(3), "3 names skipped"),
            (names_skipped(1), "1 name skipped"),
            (alternate_streams(2), "Has alternate streams: 2"),
            (link_to("../lib/x"), "Link to: ../lib/x"),
        ];
        for (line, want) in lines {
            assert_eq!(line, want);
            fits(&line);
        }
        for line in [
            IMAGE_CHANGED,
            READ_WITH_7ZIP,
            NEEDS_7ZIP,
            LOOP_SKIPPED,
            NTFS_COMPRESSED,
            NTFS_ENCRYPTED,
        ] {
            fits(line);
        }
        // The longest sizes still fit.
        fits(&sparse(999_900_000_000_000, 999_900_000));
        assert_eq!(listing_notes(0, 0), None);
        assert_eq!(listing_notes(1, 0).as_deref(), Some(LOOP_SKIPPED));
        assert_eq!(
            listing_notes(1, 3).as_deref(),
            Some("3 names and a loop skipped")
        );
        fits(&listing_notes(2, 999_999).unwrap_or_default());
    }

    #[test]
    fn the_image_making_lines_say_their_meaning_first_in_40_cells() {
        use super::make::*;
        // Each line, its words, and its cells.
        let lines = [
            (
                iso_plan(120, 1_200_000_000),
                "Make ISO image: 120 files, 1.2 GB",
                33,
            ),
            (fat_plan("64 MB", 12), "Make FAT image: 64 MB, 12 files", 31),
            (
                fat_plan("1.44 MB floppy", 1),
                "Make FAT image: 1.44 MB floppy, 1 file",
                38,
            ),
            (
                fat_layout("FAT16", 2048, 61_100_000),
                "FAT16, 2 KB clusters, 61.1 MB free",
                34,
            ),
            (
                fat_layout("FAT12", 512, 1_457_664),
                "FAT12, 512-byte clusters, 1.5 MB free",
                37,
            ),
            (contents(3, 120), "From 3 folders and 120 files", 28),
            (
                written(1_200_000_000),
                "Image written and read back, 1.2 GB",
                35,
            ),
            (made_as("disk.iso"), "Made disk.iso", 13),
            (
                writing(40, "disk.iso"),
                "Writing 40 percent of disk.iso",
                30,
            ),
            (
                checking(40, "disk.iso"),
                "Checking 40 percent of disk.iso",
                31,
            ),
            (CANCELLED.to_owned(), "Cancelled: no image made", 24),
            (NOTHING.to_owned(), "Nothing to put in the image", 27),
            (
                NEEDS_LOCAL.to_owned(),
                "Needs a folder here in the other panel",
                38,
            ),
            (
                NEEDS_LOCAL_HINT.to_owned(),
                "Open a folder on this computer there.",
                37,
            ),
            (
                SOURCE_NOT_LOCAL.to_owned(),
                "Only files on this computer go in",
                33,
            ),
            (exists("disk.iso"), "Exists already: disk.iso", 24),
            (
                CHOOSE_ANOTHER.to_owned(),
                "Choose another name; none is replaced.",
                38,
            ),
            (image_name_refused("a:b"), "Name not allowed: a:b", 21),
            (
                SIZE_NOT_READ.to_owned(),
                "FAT size not read: type 64 MB or 2 GB",
                37,
            ),
            (
                size_too_small(65_536),
                "Size too small: 65.5 KB is the least",
                36,
            ),
            (
                size_too_large(2_000_000_000_000),
                "Size too large: 2.0 TB is the most",
                34,
            ),
            (
                label_refused(11),
                "Label not allowed: 11 letters at most",
                37,
            ),
            (
                LABEL_HINT.to_owned(),
                "Use letters, digits, spaces, - and _.",
                37,
            ),
            (
                name_not_allowed("FAT", "a:b"),
                "Name not allowed in FAT: a:b",
                28,
            ),
            (name_too_long("ISO", "x"), "Name too long for ISO: x", 24),
            (names_clash("a.txt"), "Names differ only by case: a.txt", 32),
            (
                file_too_large("FAT", 4_294_967_295, "a"),
                "Too large for FAT, 4.3 GB most: a",
                33,
            ),
            (top_too_full(224), "Too many at the top: 224 most", 29),
            (too_many(200_000), "Too many entries: 200,000 most", 30),
            (too_deep(64), "Too deep: 64 folders most", 25),
            (
                will_not_fit(70_000_000, 64_000_000),
                "No room: needs 70.0 MB, holds 64.0 MB",
                37,
            ),
            (
                first_not_fitting("a.bin"),
                "First that will not fit: a.bin",
                30,
            ),
            (
                shortened_for_windows(3),
                "3 names shortened for Windows",
                29,
            ),
            (links_left_out(2), "2 links left out", 16),
            (specials_left_out(1), "1 special file left out", 23),
            (unreadable("a"), "Cannot read: a", 14),
            (not_made(3), "Not made: 3 problems, said above", 32),
            (more_problems(12), "And 12 more problems", 20),
            (
                fat_type_differs("FAT32", "FAT16"),
                "Not kept: FAT32 made, FAT16 planned",
                35,
            ),
            (
                read_back_differs("a"),
                "Not kept: read back differs at a",
                32,
            ),
            (
                IMAGE_NOT_OPEN.to_owned(),
                "Not kept: the image does not open",
                33,
            ),
            (
                TOP_DIFFERS.to_owned(),
                "Not kept: the top folder differs",
                32,
            ),
            (failed("no room"), "Not made: no room", 17),
            (NEEDS_QEMU.to_owned(), "Needs qemu-img, not found", 25),
            (
                GET_QEMU.to_owned(),
                "Install QEMU's tools to convert images.",
                39,
            ),
            (ONE_IMAGE.to_owned(), "Convert takes one image file", 28),
            (
                convert_plan("QCOW2", "disk.img", 1_200_000_000),
                "Convert to QCOW2: disk.img, 1.2 GB",
                34,
            ),
            (
                converted("QCOW2", "disk.qcow2"),
                "Converted to QCOW2: disk.qcow2",
                30,
            ),
            (already("VHD"), "Already VHD: nothing to convert", 31),
        ];
        for (line, want, cells) in lines {
            assert_eq!(line, want);
            assert_eq!(line.chars().count(), cells, "{line}");
            fits(&line);
        }
        fits(&will_not_fit(999_900_000_000, 999_900_000_000));
        fits(&fat_layout("FAT32", 32768, 999_900_000_000));
        fits(&written(999_900_000_000_000));
    }

    #[test]
    fn causes_read_after_could_not_open_with_the_meaning_first() {
        // The shortest object leaves the cause 18 cells; a longer name
        // pushes the cause along, as every "Could not" line does.
        let could = |cause: &str| format!("Could not open a.vhd: {}", cause);
        for (cause, needle) in [
            (cause::needs_7zip("exFAT"), "it needs 7-Zip"),
            (cause::NOT_AN_IMAGE.to_owned(), "no reader knows"),
            (cause::no_files("Linux swap"), "it holds Linux"),
            (cause::locked("BitLocker"), "it is locked by"),
            (
                cause::damaged("GPT", "the header's checksum is wrong"),
                "its GPT is damaged",
            ),
            (
                cause::claims_too_much("block map", 3_000_000_000, 268_435_456),
                "its block map",
            ),
            (
                cause::too_large_to_unpack(2_199_023_255_552, 1_000_000),
                "it is too large",
            ),
            (cause::uses("inline data"), "it uses inline"),
            (cause::nested(4), "images are nested"),
            (cause::CHANGED.to_owned(), "the image changed"),
            (cause::too_many_entries(1_000_000), "the folder has"),
            (cause::read_failed("timed out"), "reading failed"),
            (cause::NTFS_COMPRESSED.to_owned(), "NTFS compressed it"),
            (cause::PASSWORD.to_owned(), "it is encrypted"),
            (cause::old_7zip("24.08", "25.01"), "7-Zip 24.08 is too"),
        ] {
            let line = could(&cause);
            assert!(within_cells(&line, needle), "{line}");
        }
        assert!(within_cells(cause::GET_7ZIP, "Get 7-Zip from"));
        assert_eq!(
            cause::too_many_entries(1_000_000),
            "the folder has more than 1,000,000 entries"
        );
    }
}
