//! ext2, ext3 and ext4 through `ext4-view` (R30 commit 90), read only by
//! the crate's own design, over positional reads.
//!
//! - **Its own thread.** The crate's volume counts its references without
//!   atomics, so it lives on a thread of its own ([`Pinned`]) and is
//!   loaded once (the superblock, the group descriptors, the journal).
//! - **Refusals in words, never a panic:** a feature the crate does not
//!   read ("incompatible filesystem: ...") or an encrypted folder says so;
//!   a damaged volume says what is damaged.
//! - **The words** come from the superblock, read here: ext4 when it has
//!   extents, 64-bit numbers or flexible groups, ext3 when it has a
//!   journal, else ext2; its label; and its free space.
//! - **No allocation by a claimed size.** Before the crate loads, the
//!   superblock's claims are checked ([`check_claims`]): the crate
//!   reserves memory for every group descriptor and for blocks of the
//!   claimed size before it reads one, so a block over 64 KiB, a table
//!   over the index limit, or a table that runs past the image is
//!   refused in words here (the nightly fuzz run of Sunday, December 6,
//!   2026). The block size is checked for a volume that claims no block
//!   groups too (the nightly fuzz run of Tuesday, December 15, 2026).

use std::sync::Arc;

use diroxide_vfs::archive::limits::Limits;
use ext4_view::{Ext4, Ext4Error, Ext4Read};

use crate::error::{DiskError, HostIo};
use crate::image::fs::pinned::Pinned;
use crate::image::fs::{Facts, FileSystem, Node, NodeKind};
use crate::image::source::{Backing, read_exact_at, read_vec};
use crate::image::table::{le16, le32};
use crate::lines::cause;

/// An ext volume.
pub struct Ext {
    fs: Pinned<Ext4>,
    facts: Facts,
    limits: Limits,
}

/// The volume's bytes for the crate: exactly the bytes asked, or an
/// error.
struct Reader(Arc<dyn Backing>);

impl Ext4Read for Reader {
    fn read(
        &mut self,
        start_byte: u64,
        dst: &mut [u8],
    ) -> Result<(), Box<dyn std::error::Error + Send + Sync + 'static>> {
        read_exact_at(self.0.as_ref(), start_byte, dst).map_err(|e| Box::new(e) as _)
    }
}

fn from_ext4(error: &Ext4Error) -> DiskError {
    match error {
        Ext4Error::NotFound => DiskError::NotFound,
        Ext4Error::IsADirectory => DiskError::IsAFolder,
        Ext4Error::NotADirectory => DiskError::NotAFolder,
        Ext4Error::Encrypted => DiskError::uses("an encrypted folder"),
        Ext4Error::Incompatible(why) => DiskError::uses(&format!("ext features {why}")),
        Ext4Error::Io(inner) => match inner.downcast_ref::<std::io::Error>() {
            Some(io) => match io.get_ref().and_then(|e| e.downcast_ref::<HostIo>()) {
                Some(HostIo(disk)) => disk.clone(),
                None => DiskError::from_io(io),
            },
            None => DiskError::Io(inner.to_string()),
        },
        other => DiskError::damaged("ext", other.to_string()),
    }
}

/// The superblock's words, label and free space, from its bytes.
fn facts_of(sb: &[u8]) -> Facts {
    let compat = le32(sb, 0x5c);
    let incompat = le32(sb, 0x60);
    let words = if incompat & (0x40 | 0x80 | 0x200) != 0 {
        "ext4"
    } else if compat & 0x4 != 0 {
        "ext3"
    } else {
        "ext2"
    };
    let label = sb
        .get(0x78..0x88)
        .map(|l| {
            String::from_utf8_lossy(l)
                .trim_end_matches('\0')
                .trim()
                .to_owned()
        })
        .filter(|l| !l.is_empty());
    let block = 1024u64.checked_shl(le32(sb, 0x18)).unwrap_or(0);
    let mut free_blocks = u64::from(le32(sb, 0x0c));
    if incompat & 0x80 != 0 {
        free_blocks |= u64::from(le32(sb, 0x158)) << 32;
    }
    Facts {
        words: words.to_owned(),
        label,
        case_sensitive: true,
        free: Some(free_blocks.saturating_mul(block)),
    }
}

/// The incompatible features `ext4-view` 1.0.0 opens: the bits it knows
/// less the ones it refuses (its `superblock.rs`, `check_incompat_features`,
/// and `features.rs`): file types in folder entries, recovery, extents,
/// 64-bit, flexible groups, the checksum seed, encrypted inodes.
const CRATE_OPENS_INCOMPAT: u32 = 0x2 | 0x4 | 0x40 | 0x80 | 0x200 | 0x2000 | 0x1_0000;

/// The incompatible feature `ext4-view` 1.0.0 requires (the same place):
/// file types in folder entries.
const CRATE_NEEDS_INCOMPAT: u32 = 0x2;

/// The largest block the plugin opens: 64 KiB, a block log of 6.
const MAX_BLOCK_LOG: u32 = 6;

/// What the superblock claims about its group descriptor table, as the
/// crate computes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Geometry {
    /// The block log: the block is 1,024 bytes shifted by it.
    log: u32,
    /// Block groups.
    groups: u64,
    /// Bytes per group descriptor.
    desc: u64,
}

impl Geometry {
    /// The superblock's claims, or `None` wherever the crate would refuse
    /// it by its own validation before it allocates (so the crate's words
    /// stay). The crate's order, in its `superblock.rs`: the block log
    /// under 22, the magic, the incompatible features, a first data block
    /// within the count, blocks per group not 0, at most `u32::MAX`
    /// groups, inodes per group not 0, a 64-bit descriptor of at least 64
    /// bytes. No groups at all is not among them: the crate takes such a
    /// superblock and makes its block cache, so it is answered here, with
    /// `groups` 0.
    fn of(sb: &[u8]) -> Option<Self> {
        if sb.len() < 1024 {
            return None;
        }
        let log = le32(sb, 0x18);
        if log >= 22 || le16(sb, 0x38) != 0xef53 {
            return None;
        }
        let incompat = le32(sb, 0x60);
        if incompat & !CRATE_OPENS_INCOMPAT != 0 || incompat & CRATE_NEEDS_INCOMPAT == 0 {
            return None;
        }
        // The crate joins the high word always, 64-bit or not.
        let blocks = u64::from(le32(sb, 0x04)) | u64::from(le32(sb, 0x150)) << 32;
        let data = blocks.checked_sub(u64::from(le32(sb, 0x14)))?;
        let per_group = u64::from(le32(sb, 0x20));
        if per_group == 0 {
            return None;
        }
        let groups = data.div_ceil(per_group);
        if groups > u64::from(u32::MAX) || le32(sb, 0x28) == 0 {
            return None;
        }
        let desc = if incompat & 0x80 != 0 {
            let size = le16(sb, 0xfe);
            if size < 64 {
                return None;
            }
            u64::from(size)
        } else {
            32
        };
        Some(Self { log, groups, desc })
    }

    /// The table's length: groups times descriptor size.
    fn table_bytes(self) -> u64 {
        self.groups.saturating_mul(self.desc)
    }

    /// Where the last descriptor ends, by the crate's own placement
    /// (`block_group.rs`, `get_start_byte`): from block 2 for a 1 KiB
    /// block, else block 1, a whole number of descriptors to a block.
    /// `None` when a descriptor is larger than a block, which the crate
    /// reports itself, and when there are no groups, so no table.
    fn table_end(self) -> Option<u64> {
        let block = 1024u64 << self.log;
        let per_block = block / self.desc;
        if per_block == 0 {
            return None;
        }
        let start = if block == 1024 { 2 } else { 1 };
        let last = self.groups.checked_sub(1)?;
        Some(
            (start + last / per_block)
                .saturating_mul(block)
                .saturating_add((last % per_block) * self.desc)
                .saturating_add(self.desc),
        )
    }
}

/// Refuses, before the crate loads, what it would otherwise reserve
/// memory for by a claimed size: a block over 64 KiB, a group descriptor
/// table over the index limit, and a table that runs past the volume's
/// `len` bytes. The block size is checked first, with block groups or
/// without; a volume with no groups has no table, so it then goes to the
/// crate. Whatever the crate refuses by its own validation first is left
/// to it.
fn check_claims(sb: &[u8], len: u64, limits: &Limits) -> Result<(), DiskError> {
    let Some(geometry) = Geometry::of(sb) else {
        return Ok(());
    };
    if geometry.log > MAX_BLOCK_LOG {
        return Err(DiskError::damaged("ext", "its block size is over 64 KiB"));
    }
    if geometry.groups == 0 {
        return Ok(());
    }
    let table = geometry.table_bytes();
    if table > limits.max_index_bytes {
        return Err(DiskError::Refused(cause::claims_too_much(
            "group descriptor table",
            table,
            limits.max_index_bytes,
        )));
    }
    match geometry.table_end() {
        Some(end) if end > len => Err(DiskError::damaged(
            "ext",
            "its group descriptors run past the image",
        )),
        _ => Ok(()),
    }
}

/// Opens an ext volume.
pub fn open(backing: Arc<dyn Backing>, limits: &Limits) -> Result<Box<dyn FileSystem>, DiskError> {
    let sb = read_vec(backing.as_ref(), 1024, 1024).unwrap_or_default();
    check_claims(&sb, backing.len(), limits)?;
    let facts = facts_of(&sb);
    let reader = Reader(Arc::clone(&backing));
    let fs = Pinned::spawn("disk-ext4", move || {
        Ext4::load(Box::new(reader)).map_err(|e| from_ext4(&e))
    })?;
    Ok(Box::new(Ext {
        fs,
        facts,
        limits: *limits,
    }))
}

/// A stored path as the crate's absolute path bytes: `/a/b`.
fn absolute(path: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for name in path {
        out.push(b'/');
        out.extend_from_slice(name);
    }
    if out.is_empty() {
        out.push(b'/');
    }
    out
}

impl FileSystem for Ext {
    fn facts(&self) -> Facts {
        self.facts.clone()
    }

    fn list(&mut self, path: &[Vec<u8>], _folder: &Node) -> Result<Vec<Node>, DiskError> {
        let dir = absolute(path);
        let most = self.limits.max_entries;
        self.fs.run(move |fs| -> Result<Vec<Node>, DiskError> {
            let mut nodes = Vec::new();
            let entries = fs.read_dir(dir.as_slice()).map_err(|e| from_ext4(&e))?;
            for entry in entries {
                let entry = entry.map_err(|e| from_ext4(&e))?;
                let name = entry.file_name().as_ref().to_vec();
                if name == b"." || name == b".." {
                    continue;
                }
                let file_type = entry.file_type().map_err(|e| from_ext4(&e))?;
                let kind = if file_type.is_dir() {
                    NodeKind::Folder
                } else if file_type.is_symlink() {
                    NodeKind::Link
                } else if file_type.is_regular_file() {
                    NodeKind::File
                } else {
                    NodeKind::Special
                };
                let mut node = Node::new(name, kind);
                let metadata = entry.metadata().map_err(|e| from_ext4(&e))?;
                if kind == NodeKind::File {
                    node.size = Some(metadata.len());
                }
                node.mode = Some(u32::from(metadata.mode()) & 0o7777);
                let modified = metadata.modified();
                node.modified = Some(diroxide_core::Timestamp::from_unix(
                    modified.seconds(),
                    modified.nanoseconds(),
                ));
                if kind == NodeKind::Link {
                    let target = fs
                        .read_link(entry.path().as_ref())
                        .map_err(|e| from_ext4(&e))?;
                    node.link = Some(target.as_ref().to_vec());
                }
                nodes.push(node);
                if nodes.len() > most {
                    break;
                }
            }
            Ok(nodes)
        })?
    }

    fn read(
        &mut self,
        path: &[Vec<u8>],
        _node: &Node,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>, DiskError> {
        let file = absolute(path);
        self.fs.run(move |fs| -> Result<Vec<u8>, DiskError> {
            let mut handle = fs.open(file.as_slice()).map_err(|e| from_ext4(&e))?;
            handle.seek_to(offset).map_err(|e| from_ext4(&e))?;
            let size = handle.metadata().len();
            let want = usize::try_from(size.saturating_sub(offset).min(length as u64)).unwrap_or(0);
            let mut out = vec![0u8; want];
            let mut done = 0;
            while done < want {
                match handle
                    .read_bytes(&mut out[done..])
                    .map_err(|e| from_ext4(&e))?
                {
                    0 => break,
                    n => done += n,
                }
            }
            out.truncate(done);
            Ok(out)
        })?
    }
}

/// The claims check's arithmetic at its edges (lane FZ8, after the nightly
/// fuzz run of Sunday, December 6, 2026). Superblocks only, written by
/// hand; nothing here opens the crate.
#[cfg(test)]
mod tests {
    use super::*;

    /// A superblock: the blocks count (both words), first data block,
    /// blocks per group, block log, incompatible features and descriptor
    /// size; the magic and 32 inodes per group.
    fn sb(blocks: u64, first: u32, per_group: u32, log: u32, incompat: u32, desc: u16) -> Vec<u8> {
        let mut sb = vec![0u8; 1024];
        let mut put = |at: usize, bytes: &[u8]| sb[at..at + bytes.len()].copy_from_slice(bytes);
        put(0x04, &(blocks as u32).to_le_bytes());
        put(0x14, &first.to_le_bytes());
        put(0x18, &log.to_le_bytes());
        put(0x20, &per_group.to_le_bytes());
        put(0x28, &32u32.to_le_bytes());
        put(0x38, &0xef53u16.to_le_bytes());
        put(0x60, &incompat.to_le_bytes());
        put(0xfe, &desc.to_le_bytes());
        put(0x150, &((blocks >> 32) as u32).to_le_bytes());
        sb
    }

    /// The plain 1 KiB volume of the tests' `ext2()`: one group.
    fn small() -> Vec<u8> {
        sb(1024, 1, 8192, 0, 0x2, 0)
    }

    fn geometry(sb: &[u8]) -> Geometry {
        Geometry::of(sb).unwrap()
    }

    const BIG: u64 = 1 << 40;

    #[test]
    fn one_group_of_1_kib_blocks_ends_after_its_one_descriptor() {
        let g = geometry(&small());
        assert_eq!(
            g,
            Geometry {
                log: 0,
                groups: 1,
                desc: 32
            }
        );
        assert_eq!(g.table_bytes(), 32);
        assert_eq!(g.table_end(), Some(2 * 1024 + 32));
        assert_eq!(check_claims(&small(), 2080, &Limits::strict()), Ok(()));
        assert_eq!(
            check_claims(&small(), 2079, &Limits::strict()),
            Err(DiskError::damaged(
                "ext",
                "its group descriptors run past the image"
            ))
        );
    }

    #[test]
    fn the_u32_maximum_of_groups_is_checked_and_one_more_is_the_crates() {
        let most = u64::from(u32::MAX);
        let at_most = sb(most, 0, 1, 0, 0x2, 0);
        assert_eq!(geometry(&at_most).groups, most);
        // The strict limit, 16 MiB: the table claims about 137 GB.
        assert_eq!(
            check_claims(&at_most, BIG, &Limits::strict()),
            Err(DiskError::Refused(
                "its group descriptor table claims 137 GB, over the 16.8 MB limit".to_owned()
            ))
        );
        let over = sb(most + 1, 0, 1, 0, 0x2, 0);
        assert_eq!(Geometry::of(&over), None);
        assert_eq!(check_claims(&over, 0, &Limits::strict()), Ok(()));
    }

    #[test]
    fn descriptor_sizes_32_64_and_1024_place_as_the_crate_does() {
        // 32: four 1 KiB blocks' worth of groups, 32 to a block.
        let g = geometry(&sb(64 * 8192, 0, 8192, 0, 0x2, 0));
        assert_eq!((g.groups, g.desc), (64, 32));
        assert_eq!(g.table_end(), Some(2 * 1024 + 64 * 32));
        // 64 (64-bit), 4 KiB blocks from block 1: 64 to a block.
        let g = geometry(&sb(65 * 32768, 0, 32768, 2, 0x2 | 0x80, 64));
        assert_eq!((g.groups, g.desc), (65, 64));
        assert_eq!(g.table_end(), Some(2 * 4096 + 64));
        // 1,024 (64-bit), 1 KiB blocks: one to a block.
        let g = geometry(&sb(3 * 8192, 0, 8192, 0, 0x2 | 0x80, 1024));
        assert_eq!((g.groups, g.desc), (3, 1024));
        assert_eq!(g.table_end(), Some(5 * 1024));
    }

    #[test]
    fn a_descriptor_size_that_does_not_divide_the_block_leaves_a_gap() {
        // 96 bytes in a 1 KiB block: ten to a block, 64 bytes unused, so
        // the eleventh starts the next block. Groups times size would say
        // 2,048 + 1,056; the crate reads up to 3 * 1,024 + 96.
        let g = geometry(&sb(11 * 8192, 0, 8192, 0, 0x2 | 0x80, 96));
        assert_eq!(g.groups, 11);
        assert_eq!(g.table_end(), Some(3 * 1024 + 96));
        let raw = sb(11 * 8192, 0, 8192, 0, 0x2 | 0x80, 96);
        assert_eq!(check_claims(&raw, 3 * 1024 + 96, &Limits::strict()), Ok(()));
        assert!(check_claims(&raw, 3 * 1024 + 95, &Limits::strict()).is_err());
    }

    #[test]
    fn a_descriptor_larger_than_its_block_is_left_to_the_crate() {
        let raw = sb(8192, 0, 8192, 0, 0x2 | 0x80, 2048);
        assert_eq!(geometry(&raw).table_end(), None);
        assert_eq!(check_claims(&raw, 1, &Limits::strict()), Ok(()));
    }

    #[test]
    fn blocks_of_64_kib_open_and_larger_are_refused() {
        // 64 KiB: the table starts at block 1.
        let raw = sb(16384, 0, 16384, 6, 0x2, 0);
        assert_eq!(geometry(&raw).table_end(), Some(65536 + 32));
        assert_eq!(check_claims(&raw, 65536 + 32, &Limits::strict()), Ok(()));
        for log in [7, 21] {
            let raw = sb(16384, 0, 16384, log, 0x2, 0);
            assert_eq!(
                check_claims(&raw, BIG, &Limits::strict()),
                Err(DiskError::damaged("ext", "its block size is over 64 KiB")),
                "log {log}"
            );
        }
    }

    /// The nightly fuzz run of Tuesday, December 15, 2026 (target
    /// `image`): no block groups (the blocks count equals the first data
    /// block) and 1 GiB blocks. The crate takes this superblock and
    /// reserves eight blocks and a read buffer, 9 GiB, before it reads a
    /// descriptor. Nothing here hands it to the crate.
    #[test]
    fn no_groups_with_1_gib_blocks_is_refused() {
        let raw = sb(1, 1, 8192, 20, 0x2, 0);
        assert_eq!(
            check_claims(&raw, BIG, &Limits::strict()),
            Err(DiskError::damaged("ext", "its block size is over 64 KiB"))
        );
    }

    /// No groups at the block size's edges: 64 KiB passes, 128 KiB to
    /// 2 GiB are refused, and a block log of 22 is the crate's own.
    #[test]
    fn no_groups_at_the_block_size_edges() {
        assert_eq!(
            check_claims(&sb(1, 1, 8192, 6, 0x2, 0), 0, &Limits::strict()),
            Ok(())
        );
        for log in [7, 20, 21] {
            assert_eq!(
                check_claims(&sb(1, 1, 8192, log, 0x2, 0), BIG, &Limits::strict()),
                Err(DiskError::damaged("ext", "its block size is over 64 KiB")),
                "log {log}"
            );
        }
        let crates = sb(1, 1, 8192, 22, 0x2, 0);
        assert_eq!(Geometry::of(&crates), None);
        assert_eq!(check_claims(&crates, BIG, &Limits::strict()), Ok(()));
    }

    /// No block groups is not refused by the crate: such a volume with a
    /// block of 64 KiB or less goes to it as before, with no table to
    /// place.
    #[test]
    fn no_groups_with_a_small_block_is_left_to_the_crate() {
        let raw = sb(1, 1, 8192, 0, 0x2, 0);
        let g = geometry(&raw);
        assert_eq!(g.groups, 0);
        assert_eq!(g.table_bytes(), 0);
        assert_eq!(g.table_end(), None);
        assert_eq!(check_claims(&raw, 0, &Limits::strict()), Ok(()));
    }

    #[test]
    fn what_the_crate_refuses_first_is_left_to_it() {
        let mut cases: Vec<(&str, Vec<u8>)> = vec![
            ("short", small()[..1023].to_vec()),
            ("block log 22", sb(16384, 0, 16384, 22, 0x2, 0)),
            ("blocks per group 0", sb(1024, 1, 0, 0, 0x2, 0)),
            (
                "first data block past the count",
                sb(1024, 1025, 8192, 0, 0x2, 0),
            ),
            (
                "64-bit descriptor of 32",
                sb(1024, 1, 8192, 0, 0x2 | 0x80, 32),
            ),
            ("meta block groups", sb(1024, 1, 8192, 0, 0x2 | 0x10, 0)),
            (
                "an unknown feature",
                sb(1024, 1, 8192, 0, 0x2 | 0x10_0000, 0),
            ),
            (
                "no file types in folder entries",
                sb(1024, 1, 8192, 0, 0, 0),
            ),
        ];
        let mut magic = small();
        magic[0x38] = 0;
        cases.push(("magic", magic));
        let mut inodes = small();
        inodes[0x28..0x2c].copy_from_slice(&[0; 4]);
        cases.push(("inodes per group 0", inodes));
        for (name, raw) in cases {
            assert_eq!(Geometry::of(&raw), None, "{name}");
            assert_eq!(check_claims(&raw, 0, &Limits::strict()), Ok(()), "{name}");
        }
    }

    #[test]
    fn the_high_word_of_the_blocks_count_is_joined_without_64_bit() {
        // As the crate does, so a plain ext2 superblock can claim over a
        // billion groups: the nightly run's shape.
        let raw = sb(3000 << 32 | 1024, 1, 8192, 0, 0x2, 0);
        assert_eq!(geometry(&raw).groups, 1_572_864_001);
        assert_eq!(
            check_claims(&raw, BIG, &Limits::default()),
            Err(DiskError::Refused(
                "its group descriptor table claims 50.3 GB, over the 268 MB limit".to_owned()
            ))
        );
    }
}
