//! FAT images in pure Rust, through `fatfs` (spike S2 of Wave 9): no
//! outside tool at run time.
//!
//! - **A dry run first.** The volume is formatted once in memory, sparse,
//!   so the plan knows the FAT type, the cluster size and the room before
//!   a byte is written; the crate's options are made here, never from
//!   the owner's text, so none of its asserts can be reached.
//! - **The type made is checked.** `fatfs` takes the FAT type as a hint
//!   and picks by the cluster count; the image is kept only when the type
//!   it holds is the type the plan said.
//! - **Two repairs**, the spike's: the crate writes a long-name entry
//!   before each new folder's `.` and `..`, so this rewrites a folder's
//!   first four slots as `.`, `..` and two deleted entries; and on FAT32
//!   a top folder's `..` names the root as cluster 0, as the format asks.
//!   Counting the free clusters before the unmount fills in FAT32's
//!   free count.

use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::Arc;

use diroxide_core::{Timestamp, UtcOffset};
use fatfs::{FatType, FormatVolumeOptions, FsOptions, TimeProvider};

use crate::make::rules::FatSize;
use crate::make::source::{Entry, Kind};
use crate::make::{Meter, Stopped};

/// FAT's type in words.
pub fn type_words(fat: FatType) -> &'static str {
    match fat {
        FatType::Fat12 => "FAT12",
        FatType::Fat16 => "FAT16",
        FatType::Fat32 => "FAT32",
    }
}

/// What the dry run found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The FAT type the crate picked.
    pub fat_type: FatType,
    /// A cluster's bytes.
    pub cluster: u64,
    /// Clusters free once formatted.
    pub free_clusters: u64,
    /// Entries the fixed top folder holds (FAT12 and FAT16); 0 on FAT32,
    /// whose top folder grows.
    pub root_entries: u64,
}

impl Layout {
    /// The bytes free once formatted.
    pub fn free_bytes(&self) -> u64 {
        self.free_clusters * self.cluster
    }
}

/// The volume label as the boot sector holds it.
pub fn label_bytes(label: &str) -> [u8; 11] {
    let mut out = *b"NO NAME    ";
    if !label.is_empty() {
        out = [b' '; 11];
        for (slot, byte) in out.iter_mut().zip(label.bytes()) {
            *slot = byte;
        }
    }
    out
}

/// The crate's options for a size and a label: the floppy as DOS laid it
/// out, every other size with the crate's own choices.
pub fn options(size: &FatSize, label: &str, volume_id: u32) -> FormatVolumeOptions {
    let options = FormatVolumeOptions::new()
        .volume_id(volume_id)
        .volume_label(label_bytes(label));
    if size.floppy {
        options
            .fat_type(FatType::Fat12)
            .bytes_per_cluster(512)
            .max_root_dir_entries(224)
            .media(0xF0)
            .sectors_per_track(18)
            .heads(2)
    } else {
        options
    }
}

/// A sparse disk in memory for the dry run: only blocks written with
/// something other than zeros take memory.
struct Sparse {
    len: u64,
    pos: u64,
    blocks: HashMap<u64, Vec<u8>>,
}

const BLOCK: u64 = 4096;

impl Read for Sparse {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut done = 0;
        while done < buf.len() && self.pos < self.len {
            let block = self.pos / BLOCK;
            let off = (self.pos % BLOCK) as usize;
            let room = usize::try_from(self.len - self.pos).unwrap_or(usize::MAX);
            let n = (BLOCK as usize - off).min(buf.len() - done).min(room);
            match self.blocks.get(&block) {
                Some(b) => buf[done..done + n].copy_from_slice(&b[off..off + n]),
                None => buf[done..done + n].fill(0),
            }
            done += n;
            self.pos += n as u64;
        }
        Ok(done)
    }
}

impl Write for Sparse {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut done = 0;
        while done < buf.len() {
            if self.pos >= self.len {
                return Err(io::Error::new(io::ErrorKind::WriteZero, "past the end"));
            }
            let block = self.pos / BLOCK;
            let off = (self.pos % BLOCK) as usize;
            let n = (BLOCK as usize - off).min(buf.len() - done);
            let part = &buf[done..done + n];
            if let Some(b) = self.blocks.get_mut(&block) {
                b[off..off + n].copy_from_slice(part);
            } else if part.iter().any(|&x| x != 0) {
                let mut b = vec![0u8; BLOCK as usize];
                b[off..off + n].copy_from_slice(part);
                self.blocks.insert(block, b);
            }
            done += n;
            self.pos += n as u64;
        }
        Ok(done)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Seek for Sparse {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(n) => i128::from(n),
            SeekFrom::End(d) => i128::from(self.len) + i128::from(d),
            SeekFrom::Current(d) => i128::from(self.pos) + i128::from(d),
        };
        self.pos = u64::try_from(at)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "before the start"))?;
        Ok(self.pos)
    }
}

fn caught<T>(f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(result) => result,
        Err(_) => Err(io::Error::other("the FAT writer stopped on these options")),
    }
}

/// The dry run: the volume formatted in memory, and what it holds.
pub fn dry_run(size: &FatSize, label: &str) -> io::Result<Layout> {
    caught(|| {
        let mut disk = Sparse {
            len: size.bytes,
            pos: 0,
            blocks: HashMap::new(),
        };
        fatfs::format_volume(&mut disk, options(size, label, 0))?;
        disk.seek(SeekFrom::Start(0))?;
        let mut boot = [0u8; 512];
        disk.read_exact(&mut boot)?;
        disk.seek(SeekFrom::Start(0))?;
        let fs = fatfs::FileSystem::new(&mut disk, FsOptions::new())?;
        let stats = fs.stats()?;
        Ok(Layout {
            fat_type: fs.fat_type(),
            cluster: u64::from(stats.cluster_size()),
            free_clusters: u64::from(stats.free_clusters()),
            root_entries: u64::from(u16::from_le_bytes([boot[17], boot[18]])),
        })
    })
}

/// The directory entries a name takes: its short entry and the long-name
/// entries of 13 letters each, counted as if every name needs them.
fn slots(name: &str) -> u64 {
    1 + (name.encode_utf16().count() as u64).div_ceil(13)
}

/// What the files need that the volume does not hold: the bytes needed,
/// the bytes free, and the first file past the room; `None` when all fit.
pub fn room(top: &[Entry], layout: &Layout) -> Result<(), RoomShort> {
    let cluster = layout.cluster.max(1);
    let clusters = |bytes: u64| bytes.div_ceil(cluster);
    let top_slots: u64 = 1 + top.iter().map(|e| slots(&e.name)).sum::<u64>();
    if layout.root_entries > 0 && top_slots > layout.root_entries {
        return Err(RoomShort::TopFull(layout.root_entries));
    }
    let mut used = if layout.root_entries == 0 {
        clusters(top_slots * 32).saturating_sub(1)
    } else {
        0
    };
    let mut first = None;
    fn visit(
        entries: &[Entry],
        clusters: &dyn Fn(u64) -> u64,
        used: &mut u64,
        free: u64,
        first: &mut Option<String>,
    ) {
        for entry in entries {
            match &entry.kind {
                Kind::File { size, .. } => *used += clusters(*size),
                Kind::Folder(children) => {
                    let bytes = 32 * (2 + children.iter().map(|e| slots(&e.name)).sum::<u64>());
                    *used += clusters(bytes).max(1);
                    visit(children, clusters, used, free, first);
                }
            }
            if *used > free && first.is_none() {
                *first = Some(entry.name.clone());
            }
        }
    }
    visit(top, &clusters, &mut used, layout.free_clusters, &mut first);
    match first {
        None => Ok(()),
        Some(first) => Err(RoomShort::Files {
            needs: used * cluster,
            holds: layout.free_bytes(),
            first,
        }),
    }
}

/// Why the files do not fit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomShort {
    /// The fixed top folder holds this many entries, fewer than needed.
    TopFull(u64),
    /// The files need more than the volume holds.
    Files {
        /// Bytes needed, in whole clusters.
        needs: u64,
        /// Bytes free.
        holds: u64,
        /// The first file past the room.
        first: String,
    },
}

/// The clock new entries are stamped with: now, in UTC, kept within the
/// years FAT counts.
#[derive(Debug)]
struct Now;

fn fat_time(at: Timestamp) -> fatfs::DateTime {
    let civil = at.to_civil(UtcOffset::UTC);
    let (year, month, day, hour, min, sec) = if civil.year < 1980 {
        (1980, 1, 1, 0, 0, 0)
    } else if civil.year > 2107 {
        (2107, 12, 31, 23, 59, 58)
    } else {
        (
            civil.year as u16,
            u16::from(civil.month),
            u16::from(civil.day),
            u16::from(civil.hour),
            u16::from(civil.minute),
            u16::from(civil.second),
        )
    };
    fatfs::DateTime {
        date: fatfs::Date { year, month, day },
        time: fatfs::Time {
            hour,
            min,
            sec,
            millis: 0,
        },
    }
}

impl TimeProvider for Now {
    fn get_current_date(&self) -> fatfs::Date {
        self.get_current_date_time().date
    }

    fn get_current_date_time(&self) -> fatfs::DateTime {
        let at = STAMP
            .with(std::cell::Cell::get)
            .unwrap_or_else(|| Timestamp::from_system_time(std::time::SystemTime::now()));
        fat_time(at)
    }
}

static NOW: Now = Now;

thread_local! {
    /// The time the entry being written on this thread is stamped with:
    /// its own time at its source. The crate stamps from its clock, and a
    /// command writes on one thread, so two images made at once never
    /// see each other's times.
    static STAMP: std::cell::Cell<Option<Timestamp>> = const { std::cell::Cell::new(None) };
}

/// While alive, entries written on this thread are stamped `at`.
struct Stamped;

impl Stamped {
    fn at(at: Option<Timestamp>) -> Self {
        STAMP.with(|s| s.set(at));
        Self
    }
}

impl Drop for Stamped {
    fn drop(&mut self) {
        STAMP.with(|s| s.set(None));
    }
}

/// Why writing a FAT image stopped.
#[derive(Debug)]
pub enum Failure {
    /// The command was cancelled.
    Cancelled,
    /// Reading a file or writing the image failed, in words.
    Io(String),
    /// The type made is not the type planned.
    TypeDiffers(FatType),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        if error.get_ref().is_some_and(|e| e.is::<Stopped>()) {
            return Failure::Cancelled;
        }
        Failure::Io(crate::error::lowercase_first(&error.to_string()))
    }
}

/// Writes a FAT image of `size` holding `top` into `file`, a new empty
/// file: sized, formatted, filled, counted, unmounted, repaired, and its
/// type checked against `planned`.
pub fn write(
    file: &mut std::fs::File,
    size: &FatSize,
    label: &str,
    volume_id: u32,
    top: &[Entry],
    planned: FatType,
    meter: &Arc<Meter>,
) -> Result<(), Failure> {
    file.set_len(size.bytes)?;
    caught(|| fatfs::format_volume(&mut *file, options(size, label, volume_id)))?;
    file.seek(SeekFrom::Start(0))?;
    let made = {
        let fs = fatfs::FileSystem::new(&mut *file, FsOptions::new().time_provider(&NOW))?;
        fill(&fs.root_dir(), top, meter)?;
        // Counting fills in FAT32's free count before the unmount.
        let _ = fs.stats()?;
        let made = fs.fat_type();
        fs.unmount()?;
        made
    };
    repair(file)?;
    if made != planned {
        return Err(Failure::TypeDiffers(made));
    }
    Ok(())
}

fn fill<T: fatfs::ReadWriteSeek>(
    dir: &fatfs::Dir<'_, T>,
    entries: &[Entry],
    meter: &Arc<Meter>,
) -> Result<(), Failure> {
    for entry in entries {
        if meter.stopped() {
            return Err(Failure::Cancelled);
        }
        match &entry.kind {
            Kind::Folder(children) => {
                let sub = {
                    let _stamp = Stamped::at(entry.modified);
                    dir.create_dir(&entry.name)?
                };
                fill(&sub, children, meter)?;
            }
            Kind::File { from, size } => {
                let _stamp = Stamped::at(entry.modified);
                let mut out = dir.create_file(&entry.name)?;
                let source = std::fs::File::open(from)?;
                let mut reader = meter.reader(Box::new(source));
                let copied = io::copy(&mut (&mut reader).take(*size), &mut out)?;
                if copied != *size {
                    return Err(Failure::Io(format!(
                        "{} changed while it was read",
                        entry.name
                    )));
                }
                out.flush()?;
            }
        }
    }
    Ok(())
}

fn le16(b: &[u8], at: usize) -> u64 {
    u64::from(u16::from_le_bytes([b[at], b[at + 1]]))
}

fn le32(b: &[u8], at: usize) -> u64 {
    u64::from(u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]]))
}

/// The volume's geometry, read from its boot sector.
struct Geometry {
    root_at: u64,
    cluster: u64,
    fat_at: u64,
    first_data: u64,
    root_entries: u64,
    root_cluster: u64,
    fat_type: FatType,
    clusters: u64,
}

impl Geometry {
    fn read(file: &mut (impl Read + Seek)) -> io::Result<Self> {
        let mut boot = [0u8; 512];
        file.seek(SeekFrom::Start(0))?;
        file.read_exact(&mut boot)?;
        let bps = le16(&boot, 11);
        let spc = u64::from(boot[13]);
        let reserved = le16(&boot, 14);
        let fats = u64::from(boot[16]);
        let root_entries = le16(&boot, 17);
        let total = match le16(&boot, 19) {
            0 => le32(&boot, 32),
            n => n,
        };
        let fat_size = match le16(&boot, 22) {
            0 => le32(&boot, 36),
            n => n,
        };
        if bps == 0 || spc == 0 {
            return Err(io::Error::other("its boot sector has no layout"));
        }
        let root_sectors = (root_entries * 32).div_ceil(bps);
        let first_data = reserved + fats * fat_size + root_sectors;
        let clusters = total.saturating_sub(first_data) / spc;
        let fat_type = if clusters < 4085 {
            FatType::Fat12
        } else if clusters < 65525 {
            FatType::Fat16
        } else {
            FatType::Fat32
        };
        Ok(Self {
            root_at: (reserved + fats * fat_size) * bps,
            cluster: spc * bps,
            fat_at: reserved * bps,
            first_data: first_data * bps,
            root_entries,
            root_cluster: if root_entries == 0 {
                le32(&boot, 44)
            } else {
                0
            },
            fat_type,
            clusters,
        })
    }

    fn cluster_at(&self, cluster: u64) -> u64 {
        self.first_data + (cluster - 2) * self.cluster
    }

    fn next(&self, file: &mut (impl Read + Seek), cluster: u64) -> io::Result<Option<u64>> {
        let (at, end) = match self.fat_type {
            FatType::Fat12 => (cluster + cluster / 2, 0xFF8),
            FatType::Fat16 => (cluster * 2, 0xFFF8),
            FatType::Fat32 => (cluster * 4, 0x0FFF_FFF8),
        };
        let mut raw = [0u8; 4];
        file.seek(SeekFrom::Start(self.fat_at + at))?;
        let width = if self.fat_type == FatType::Fat32 {
            4
        } else {
            2
        };
        file.read_exact(&mut raw[..width])?;
        let value = match self.fat_type {
            FatType::Fat12 => {
                let v = u64::from(u16::from_le_bytes([raw[0], raw[1]]));
                if cluster.is_multiple_of(2) {
                    v & 0xFFF
                } else {
                    v >> 4
                }
            }
            FatType::Fat16 => u64::from(u16::from_le_bytes([raw[0], raw[1]])),
            FatType::Fat32 => u64::from(u32::from_le_bytes(raw)) & 0x0FFF_FFFF,
        };
        Ok((2..end).contains(&value).then_some(value))
    }

    /// A folder's clusters, in order, at most as many as the volume has.
    fn chain(&self, file: &mut (impl Read + Seek), first: u64) -> io::Result<Vec<u64>> {
        let mut out = Vec::new();
        let mut at = Some(first);
        while let Some(cluster) = at {
            if cluster < 2 || cluster >= self.clusters + 2 || out.len() as u64 > self.clusters {
                break;
            }
            out.push(cluster);
            at = self.next(file, cluster)?;
        }
        Ok(out)
    }

    /// A folder's bytes: the fixed top folder, or a chain of clusters.
    fn folder(&self, file: &mut (impl Read + Seek), first: Option<u64>) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        match first {
            None => {
                let at = self.root_at;
                out.resize(usize::try_from(self.root_entries * 32).unwrap_or(0), 0);
                file.seek(SeekFrom::Start(at))?;
                file.read_exact(&mut out)?;
            }
            Some(first) => {
                for cluster in self.chain(file, first)? {
                    let mut part = vec![0u8; usize::try_from(self.cluster).unwrap_or(0)];
                    file.seek(SeekFrom::Start(self.cluster_at(cluster)))?;
                    file.read_exact(&mut part)?;
                    out.extend_from_slice(&part);
                }
            }
        }
        Ok(out)
    }
}

/// The spike's two repairs, on every folder of the volume: `.` and `..`
/// moved to slots 0 and 1 with the long-name entries before them made
/// deleted entries, and on FAT32 a `..` that names the root as the root's
/// cluster number written as 0. A folder whose slots are already right is
/// left as it is.
pub fn repair(file: &mut (impl Read + Write + Seek)) -> io::Result<()> {
    let geometry = Geometry::read(file)?;
    let top = if geometry.root_entries == 0 {
        Some(geometry.root_cluster)
    } else {
        None
    };
    let mut todo = vec![top];
    let mut seen = HashSet::new();
    while let Some(first) = todo.pop() {
        let region = geometry.folder(file, first)?;
        for entry in region.chunks_exact(32) {
            if entry[0] == 0 {
                break;
            }
            let attr = entry[11];
            if entry[0] == 0xE5 || attr == 0x0F || attr & 0x10 == 0 || entry[0] == b'.' {
                continue;
            }
            let cluster = (le16(entry, 20) << 16) | le16(entry, 26);
            if cluster < 2 || !seen.insert(cluster) {
                continue;
            }
            fix_dots(file, &geometry, cluster)?;
            todo.push(Some(cluster));
        }
    }
    file.flush()
}

fn fix_dots(
    file: &mut (impl Read + Write + Seek),
    geometry: &Geometry,
    cluster: u64,
) -> io::Result<()> {
    let at = geometry.cluster_at(cluster);
    let mut head = [0u8; 128];
    file.seek(SeekFrom::Start(at))?;
    file.read_exact(&mut head)?;
    let long = |i: usize| head[i * 32 + 11] == 0x0F;
    let named = |i: usize, n: &[u8; 11]| &head[i * 32..i * 32 + 11] == n;
    let mut fixed = head;
    if long(0) && named(1, b".          ") && long(2) && named(3, b"..         ") {
        fixed[..32].copy_from_slice(&head[32..64]);
        fixed[32..64].copy_from_slice(&head[96..128]);
        fixed[64..96].copy_from_slice(&head[..32]);
        fixed[96..128].copy_from_slice(&head[64..96]);
        fixed[64] = 0xE5;
        fixed[96] = 0xE5;
    } else if !(named(0, b".          ") && named(1, b"..         ")) {
        // Not the crate's pattern: left as written.
        return Ok(());
    }
    if geometry.root_entries == 0 {
        let up = (le16(&fixed, 52) << 16) | le16(&fixed, 58);
        if up == geometry.root_cluster {
            for i in [52, 53, 58, 59] {
                fixed[i] = 0;
            }
        }
    }
    if fixed != head {
        file.seek(SeekFrom::Start(at))?;
        file.write_all(&fixed)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::path::PathBuf;

    use super::*;
    use crate::make::rules::{FLOPPY_BYTES, ImageKind, read_kind};

    fn fat(choice: &str, typed: &str) -> FatSize {
        match read_kind(choice, typed).unwrap() {
            ImageKind::Fat(size) => size,
            ImageKind::Iso => panic!("not FAT"),
        }
    }

    #[test]
    fn the_dry_run_says_each_presets_layout() {
        let floppy = dry_run(&fat("FAT floppy, 1.44 MB", ""), "FLOPPY").unwrap();
        assert_eq!(floppy.fat_type, FatType::Fat12);
        assert_eq!(floppy.cluster, 512);
        assert_eq!(floppy.root_entries, 224);
        assert_eq!(floppy.free_clusters, 2847);
        let small = dry_run(&fat("FAT, 64 MB", ""), "").unwrap();
        assert_eq!(small.fat_type, FatType::Fat16);
        let big = dry_run(&fat("FAT, 1 GB", ""), "").unwrap();
        assert_eq!(big.fat_type, FatType::Fat32);
        assert_eq!(big.root_entries, 0);
        assert_eq!(FLOPPY_BYTES, 2880 * 512);
    }

    #[test]
    fn the_room_names_the_first_file_that_will_not_fit() {
        let layout = dry_run(&fat("FAT floppy, 1.44 MB", ""), "").unwrap();
        let p = PathBuf::from;
        let fits = vec![Entry::file("a.bin", p("a"), 1_000_000)];
        assert_eq!(room(&fits, &layout), Ok(()));
        let over = vec![
            Entry::file("a.bin", p("a"), 1_000_000),
            Entry::file("b.bin", p("b"), 1_000_000),
        ];
        match room(&over, &layout) {
            Err(RoomShort::Files {
                first,
                needs,
                holds,
            }) => {
                assert_eq!(first, "b.bin");
                assert!(needs > holds);
            }
            other => panic!("{other:?}"),
        }
        let many: Vec<Entry> = (0..300)
            .map(|i| Entry::file(&format!("f{i}"), p("x"), 0))
            .collect();
        assert_eq!(room(&many, &layout), Err(RoomShort::TopFull(224)));
    }

    #[test]
    fn the_repair_moves_the_dots_and_zeroes_the_fat32_root() {
        const MIB: u64 = 1024 * 1024;
        let size = FatSize {
            bytes: 64 * MIB,
            words: "64 MB".to_owned(),
            floppy: false,
        };
        // FAT32 forced on 64 MiB, as the spike made it.
        let options = options(&size, "F32", 7)
            .fat_type(FatType::Fat32)
            .bytes_per_cluster(512);
        let mut disk = Cursor::new(vec![0u8; (64 * MIB) as usize]);
        fatfs::format_volume(&mut disk, options).unwrap();
        disk.set_position(0);
        {
            let fs = fatfs::FileSystem::new(&mut disk, FsOptions::new()).unwrap();
            {
                let sub = fs.root_dir().create_dir("Sub folder").unwrap();
                // Enough files that the folder takes a second cluster.
                for i in 0..40 {
                    sub.create_file(&format!("a long file name number {i}.txt"))
                        .unwrap();
                }
                sub.create_dir("Inner one").unwrap();
            }
            fs.unmount().unwrap();
        }
        repair(&mut disk).unwrap();
        let geometry = Geometry::read(&mut disk).unwrap();
        let root = geometry
            .folder(&mut disk, Some(geometry.root_cluster))
            .unwrap();
        let sub = root
            .chunks_exact(32)
            .find(|e| e[11] & 0x10 != 0 && e[11] != 0x0F && e[0] != 0xE5)
            .unwrap();
        let cluster = (le16(sub, 20) << 16) | le16(sub, 26);
        let chain = geometry.chain(&mut disk, cluster).unwrap();
        assert!(chain.len() > 1, "the folder spans clusters");
        let head = geometry.folder(&mut disk, Some(cluster)).unwrap();
        assert_eq!(&head[..11], b".          ");
        assert_eq!(&head[32..43], b"..         ");
        assert_eq!(le16(&head, 52) << 16 | le16(&head, 58), 0, "the root is 0");
        assert_eq!(head[64], 0xE5);
        // The folder past the first cluster was walked and repaired too.
        let inner = head
            .chunks_exact(32)
            .skip(2)
            .find(|e| e[11] & 0x10 != 0 && e[11] != 0x0F && e[0] != 0xE5)
            .unwrap();
        let inner = (le16(inner, 20) << 16) | le16(inner, 26);
        let inner_head = geometry.folder(&mut disk, Some(inner)).unwrap();
        assert_eq!(&inner_head[..11], b".          ");
        assert_eq!(
            le16(&inner_head, 52) << 16 | le16(&inner_head, 58),
            cluster,
            "an inner folder's parent is its folder"
        );
        // The crate still reads it, and a second repair changes nothing.
        let before = disk.get_ref().clone();
        repair(&mut disk).unwrap();
        assert_eq!(&before, disk.get_ref());
        disk.set_position(0);
        let fs = fatfs::FileSystem::new(&mut disk, FsOptions::new()).unwrap();
        let names: Vec<String> = fs
            .root_dir()
            .open_dir("Sub folder")
            .unwrap()
            .iter()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert!(names.contains(&"Inner one".to_owned()));
        assert_eq!(names.iter().filter(|n| n.starts_with("a long")).count(), 40);
    }

    #[test]
    fn fat_times_stay_in_fats_years() {
        let early = fat_time(Timestamp::from_unix(0, 0));
        assert_eq!(early.date.year, 1980);
        let noon = Timestamp::from_civil(2026, 11, 28, 12, 0, 0, UtcOffset::UTC).unwrap();
        let t = fat_time(noon);
        assert_eq!(
            (t.date.year, t.date.month, t.date.day, t.time.hour),
            (2026, 11, 28, 12)
        );
        assert_eq!(label_bytes(""), *b"NO NAME    ");
        assert_eq!(label_bytes("PHOTOS"), *b"PHOTOS     ");
    }
}
