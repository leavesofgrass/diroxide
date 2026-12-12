//! FAT12, FAT16 and FAT32 with long names, through `fatfs` behind a
//! read-only wrapper (R30 commit 89): the crate asks for a storage it may
//! write, and every write the wrapper is given is refused, so the image
//! is never changed, not even its dirty flag. exFAT is not FAT to this
//! crate and goes to 7-Zip.
//!
//! A folder is found by walking its path name by name from the root, the
//! long name as stored; a folder's listing stops one entry past the
//! limit, so a cluster chain that runs in a circle ends at the limit
//! instead of never. The crate's volume is mounted for each call (two
//! sectors, from the block cache after the first), because its options
//! hold references that may not cross threads, and the plugin serves
//! sixteen requests at once.

use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

use diroxide_vfs::archive::limits::Limits;
use fatfs::{FatType, FileAttributes, FsOptions};

use crate::error::DiskError;
use crate::image::fs::{Facts, FileSystem, Node, NodeKind, civil};
use crate::image::source::{Backing, ReadOnly, Source};

type Fs = fatfs::FileSystem<ReadOnly>;
type Dir<'a> = fatfs::Dir<'a, ReadOnly>;

/// A FAT volume.
pub struct Fat {
    backing: Arc<dyn Backing>,
    fat_type: FatType,
    label: Option<String>,
    limits: Limits,
}

fn mount(backing: &Arc<dyn Backing>) -> Result<Fs, DiskError> {
    check_numbers(backing)?;
    let storage = ReadOnly(Source::new(Arc::clone(backing)));
    fatfs::FileSystem::new(storage, FsOptions::new()).map_err(|e| damaged(&e))
}

fn damaged(error: &std::io::Error) -> DiskError {
    match DiskError::from_io(error) {
        DiskError::Io(why) => DiskError::damaged("FAT", why),
        other => other,
    }
}

/// Whether arithmetic overflow panics in this build. Rust 1.96 has no
/// stable `cfg(overflow_checks)`, and in this repository's profiles (and
/// in the fuzz builds) overflow checks go with debug assertions.
const OVERFLOW_PANICS: bool = cfg!(debug_assertions);

/// The boot sector's numbers, checked before `fatfs` sees the volume:
/// one read of the first sector, on every mount.
fn check_numbers(backing: &Arc<dyn Backing>) -> Result<(), DiskError> {
    let mut sector = [0u8; 512];
    match backing.read_at(0, &mut sector) {
        Ok(512) => check_boot(&sector, backing.len(), OVERFLOW_PANICS),
        // A short image or a failed read: the crate says why.
        _ => Ok(()),
    }
}

/// Refuses a boot sector on which `fatfs` 0.3.6 would do arithmetic that
/// overflows a `u32`: in `BiosParameterBlock`, the count of FATs times
/// the sectors per FAT (`boot_sector.rs` 311), the first data sector
/// (317) and the FAT's entries (253); and, reached from the root folder,
/// the FAT32 root folder's first cluster (`fs.rs` 448, 334) and the
/// active FAT's first sector (`fs.rs` 641). Wherever the crate refuses
/// by its own validation first, the check lets the crate speak. Sums are
/// done in `u64`, so the check itself cannot overflow.
///
/// `image` is the backing's length (a container's virtual length);
/// `overflow_panics` says whether the crate's own arithmetic panics on
/// overflow in this build.
fn check_boot(sector: &[u8; 512], image: u64, overflow_panics: bool) -> Result<(), DiskError> {
    let u16_at = |at: usize| u64::from(u16::from_le_bytes([sector[at], sector[at + 1]]));
    let u32_at = |at: usize| {
        u64::from(u32::from_le_bytes([
            sector[at],
            sector[at + 1],
            sector[at + 2],
            sector[at + 3],
        ]))
    };
    let bytes_per_sector = u16_at(11);
    let sectors_per_cluster = u64::from(sector[13]);
    let reserved = u16_at(14);
    let fats = u64::from(sector[16]);
    let root_entries = u16_at(17);
    let total_16 = u16_at(19);
    let fat32 = u16_at(22) == 0;
    let total_32 = u32_at(32);
    let (sectors_per_fat, ext_flags, version, root_cluster, info, backup) = if fat32 {
        (
            u32_at(36),
            u16_at(40),
            u16_at(42),
            u32_at(44),
            u16_at(48),
            u16_at(50),
        )
    } else {
        (u16_at(22), 0, 0, 0, 0, 0)
    };
    let total = if total_16 == 0 { total_32 } else { total_16 };

    // What the crate refuses before it adds anything up: its words.
    let crate_refuses = sector[510..] != [0x55, 0xAA]
        || !bytes_per_sector.is_power_of_two()
        || !(512..=4096).contains(&bytes_per_sector)
        || !sectors_per_cluster.is_power_of_two()
        || reserved == 0
        || fats == 0
        || fat32 == (root_entries != 0)
        || (fat32 && total_16 != 0)
        || (total_16 == 0) == (total_32 == 0)
        || (fat32 && sectors_per_fat == 0)
        || version != 0;
    if crate_refuses {
        return Ok(());
    }

    let max = u64::from(u32::MAX);
    let all_fats = fats * sectors_per_fat;
    if all_fats > max {
        return Err(DiskError::damaged(
            "FAT",
            "its FATs are larger than any volume",
        ));
    }
    let root_sectors = (root_entries * 32).div_ceil(bytes_per_sector);
    let first_data = reserved + all_fats + root_sectors;
    if first_data > max {
        return Err(DiskError::damaged(
            "FAT",
            "its data starts past any volume's end",
        ));
    }

    // From here the crate's numbers are exact: what it refuses next, it
    // refuses in its own words.
    if total <= first_data || (fat32 && (backup >= reserved || info >= reserved)) {
        return Ok(());
    }
    let clusters = (total - first_data) / sectors_per_cluster;
    let bits = match clusters {
        0..4085 => 12,
        4085..65525 => 16,
        _ => 32,
    };
    if fat32 != (bits == 32) || clusters > 0x0FFF_FFFF {
        return Ok(());
    }
    if sectors_per_fat * bytes_per_sector * 8 > max {
        // A FAT of 512 MiB or more. A valid FAT32 volume of 2^27 clusters
        // or more has one, and a release build reads it: the wrapped
        // number reaches only the crate's warning.
        if (reserved + all_fats) * bytes_per_sector > image {
            return Err(DiskError::damaged("FAT", "its FAT runs past the image"));
        }
        if overflow_panics {
            return Err(DiskError::uses(
                "a FAT of 512 MiB or more in a checked build",
            ));
        }
    }

    // Reached from the root folder, after the crate has opened.
    if fat32 && !(2..clusters + 2).contains(&root_cluster) {
        return Err(DiskError::damaged(
            "FAT",
            "its root folder is outside the volume",
        ));
    }
    if fat32 && ext_flags & 0x80 != 0 && ext_flags & 0x0F >= fats {
        return Err(DiskError::damaged(
            "FAT",
            "its active FAT is not one of its FATs",
        ));
    }
    Ok(())
}

/// Opens a FAT volume.
pub fn open(backing: Arc<dyn Backing>, limits: &Limits) -> Result<Box<dyn FileSystem>, DiskError> {
    let fs = mount(&backing)?;
    let label = fs.volume_label();
    let label = label.trim();
    let label = (!label.is_empty() && label != "NO NAME").then(|| label.to_owned());
    let fat_type = fs.fat_type();
    drop(fs);
    Ok(Box::new(Fat {
        backing,
        fat_type,
        label,
        limits: *limits,
    }))
}

fn time(dt: fatfs::DateTime) -> Option<diroxide_core::Timestamp> {
    civil(
        i32::from(dt.date.year),
        u8::try_from(dt.date.month).ok()?,
        u8::try_from(dt.date.day).ok()?,
        u8::try_from(dt.time.hour).ok()?,
        u8::try_from(dt.time.min).ok()?,
        u8::try_from(dt.time.sec).ok()?,
    )
}

/// The folder at a path of stored names, walked from the root.
fn folder<'a>(fs: &'a Fs, path: &[Vec<u8>]) -> Result<Dir<'a>, DiskError> {
    let mut dir = fs.root_dir();
    for name in path {
        let mut next = None;
        for entry in dir.iter() {
            let entry = entry.map_err(|e| damaged(&e))?;
            if entry.is_dir() && entry.file_name().as_bytes() == name.as_slice() {
                next = Some(entry.to_dir());
                break;
            }
        }
        dir = next.ok_or(DiskError::NotFound)?;
    }
    Ok(dir)
}

impl FileSystem for Fat {
    fn facts(&self) -> Facts {
        let words = match self.fat_type {
            FatType::Fat12 => "FAT12",
            FatType::Fat16 => "FAT16",
            FatType::Fat32 => "FAT32",
        };
        Facts {
            words: words.to_owned(),
            label: self.label.clone(),
            case_sensitive: false,
            free: None,
        }
    }

    fn list(&mut self, path: &[Vec<u8>], _folder: &Node) -> Result<Vec<Node>, DiskError> {
        let fs = mount(&self.backing)?;
        let dir = folder(&fs, path)?;
        let mut nodes = Vec::new();
        for entry in dir.iter() {
            let entry = entry.map_err(|e| damaged(&e))?;
            let attributes = entry.attributes();
            if attributes.contains(FileAttributes::VOLUME_ID) {
                continue;
            }
            let kind = if entry.is_dir() {
                NodeKind::Folder
            } else {
                NodeKind::File
            };
            let mut node = Node::new(entry.file_name().into_bytes(), kind);
            if kind == NodeKind::File {
                node.size = Some(entry.len());
            }
            node.modified = time(entry.modified());
            for (flag, word) in [
                (FileAttributes::READ_ONLY, "read_only"),
                (FileAttributes::HIDDEN, "hidden"),
                (FileAttributes::SYSTEM, "system"),
                (FileAttributes::ARCHIVE, "archive"),
            ] {
                if attributes.contains(flag) {
                    node.attributes.push(word);
                }
            }
            nodes.push(node);
            if nodes.len() > self.limits.max_entries {
                break;
            }
        }
        Ok(nodes)
    }

    fn read(
        &mut self,
        path: &[Vec<u8>],
        node: &Node,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>, DiskError> {
        let (name, parent) = path.split_last().ok_or(DiskError::IsAFolder)?;
        let fs = mount(&self.backing)?;
        let dir = folder(&fs, parent)?;
        let mut file = None;
        for entry in dir.iter() {
            let entry = entry.map_err(|e| damaged(&e))?;
            if entry.is_file() && entry.file_name().as_bytes() == name.as_slice() {
                file = Some(entry.to_file());
                break;
            }
        }
        let mut file = file.ok_or(DiskError::NotFound)?;
        let size = node.size.unwrap_or(0);
        if offset >= size {
            return Ok(Vec::new());
        }
        let want = usize::try_from((size - offset).min(length as u64)).unwrap_or(0);
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| damaged(&e))?;
        let mut out = vec![0u8; want];
        let mut done = 0;
        while done < want {
            match file.read(&mut out[done..]).map_err(|e| damaged(&e))? {
                0 => break,
                n => done += n,
            }
        }
        out.truncate(done);
        Ok(out)
    }
}
