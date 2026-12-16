//! Images written in pure Rust by the tests, on every system (R29 1.10):
//! never downloaded, never made by a tool the system may lack.

// Each reader's tests use some of the builders.
#![allow(dead_code)]

use std::io::Cursor;
use std::sync::Arc;

use diro_disk::host::Stamp;
use diro_disk::image::Image;
use diro_disk::image::source::{Backing, Counted, Memory};
use diroxide_vfs::archive::limits::Limits;
use hadris_iso::joliet::JolietLevel;
use hadris_iso::read::PathSeparator;
use hadris_iso::rrip::RripOptions;
use hadris_iso::write::options::{BaseIsoLevel, CreationFeatures, IsoFormatOptions};
use hadris_iso::write::{InputEntry, InputTree, IsoImageWriter};

/// Which names an ISO is written with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IsoNames {
    /// Rock Ridge and Joliet both.
    Both,
    /// Joliet only.
    Joliet,
    /// Plain ISO 9660 names only.
    Plain,
}

/// An ISO of `entries`, with the names asked for.
pub fn iso_with(entries: Vec<InputEntry>, names: IsoNames) -> Vec<u8> {
    let features = match names {
        IsoNames::Both => CreationFeatures {
            filenames: BaseIsoLevel::Level1 {
                supports_lowercase: false,
                supports_rrip: true,
            },
            joliet: Some(JolietLevel::Level3),
            rock_ridge: Some(RripOptions::default()),
            ..CreationFeatures::default()
        },
        IsoNames::Joliet => CreationFeatures::joliet(JolietLevel::Level3),
        IsoNames::Plain => CreationFeatures::default(),
    };
    let options = IsoFormatOptions {
        volume_name: "FEDORA_TEST".to_string(),
        system_id: None,
        volume_set_id: None,
        publisher_id: None,
        preparer_id: None,
        application_id: None,
        sector_size: 2048,
        path_separator: PathSeparator::ForwardSlash,
        strict_charset: false,
        features,
    };
    let tree = InputTree::new(PathSeparator::ForwardSlash, entries);
    let data =
        IsoImageWriter::create(Cursor::new(vec![0; 4 * 1024 * 1024]), tree, options).unwrap();
    data.into_inner()
}

/// The ISO most tests use: an EFI tree, a readme, a long name, a link
/// and a file of 300 KB.
pub fn fedora_iso(names: IsoNames) -> Vec<u8> {
    let big: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
    let mut entries = vec![
        InputEntry::directory(
            "EFI",
            vec![InputEntry::directory(
                "BOOT",
                vec![InputEntry::file("BOOTX64.EFI", b"boot loader".to_vec())],
            )],
        ),
        InputEntry::file("README.TXT", b"Read me first.".to_vec()),
        InputEntry::file("BIG.BIN", big),
    ];
    if names != IsoNames::Plain {
        entries.push(InputEntry::file(
            "a rather long name for a plain ISO.txt",
            b"long".to_vec(),
        ));
    }
    if names == IsoNames::Both {
        entries.push(InputEntry::symlink("latest", "README.TXT"));
    }
    iso_with(entries, names)
}

/// An image opened from bytes in memory, the reads counted.
pub fn opened(bytes: Vec<u8>, name: &str) -> (Image, Arc<Counted>) {
    let counted = Arc::new(Counted::new(Arc::new(Memory::new(bytes))));
    let stamp = Stamp {
        size: counted.len(),
        modified: None,
    };
    let image = Image::open(
        Arc::clone(&counted) as Arc<dyn Backing>,
        name,
        stamp,
        &Limits::default(),
        &|_| Err(diro_disk::error::DiskError::NotFound),
    )
    .unwrap();
    (image, counted)
}

/// A FAT volume of `sectors` 512-byte sectors, with folders and files
/// at their paths, written by `fatfs`.
pub fn fat_volume(
    fat_type: fatfs::FatType,
    sectors: u32,
    label: &[u8; 11],
    folders: &[&str],
    files: &[(&str, &[u8])],
) -> Vec<u8> {
    use std::io::Write;
    let mut cur = Cursor::new(vec![0u8; sectors as usize * 512]);
    let options = fatfs::FormatVolumeOptions::new()
        .fat_type(fat_type)
        .total_sectors(sectors)
        .bytes_per_cluster(512)
        .volume_label(*label);
    fatfs::format_volume(&mut cur, options).unwrap();
    cur.set_position(0);
    {
        let fs = fatfs::FileSystem::new(&mut cur, fatfs::FsOptions::new()).unwrap();
        let root = fs.root_dir();
        for folder in folders {
            root.create_dir(folder).unwrap();
        }
        for (path, bytes) in files {
            let mut file = root.create_file(path).unwrap();
            file.write_all(bytes).unwrap();
        }
    }
    cur.into_inner()
}

/// A GPT disk of `size` bytes holding `volumes` in order, each with its
/// type GUID and name, the first at 1 MiB, written by `gptman`.
pub fn gpt_with(size: usize, volumes: &[([u8; 16], &str, &[u8])]) -> Vec<u8> {
    use std::io::{Seek, SeekFrom, Write};
    let sector = 512u64;
    let mut cur = Cursor::new(vec![0u8; size]);
    let mut gpt = gptman::GPT::new_from(&mut cur, sector, [0x5a; 16]).unwrap();
    let mut lba = 2048u64;
    let mut places = Vec::new();
    for (i, (kind, name, bytes)) in volumes.iter().enumerate() {
        let sectors = (bytes.len() as u64).div_ceil(sector);
        gpt[i as u32 + 1] = gptman::GPTPartitionEntry {
            partition_type_guid: *kind,
            unique_partition_guid: [i as u8 + 1; 16],
            starting_lba: lba,
            ending_lba: lba + sectors - 1,
            attribute_bits: 0,
            partition_name: (*name).into(),
        };
        places.push((lba * sector, *bytes));
        lba += sectors.next_multiple_of(2048);
    }
    gptman::GPT::write_protective_mbr_into(&mut cur, sector).unwrap();
    gpt.write_into(&mut cur).unwrap();
    for (at, bytes) in places {
        cur.seek(SeekFrom::Start(at)).unwrap();
        cur.write_all(bytes).unwrap();
    }
    cur.into_inner()
}

/// GPT type GUIDs as stored, for the tests.
pub mod guid {
    /// EFI System.
    pub const EFI: [u8; 16] = [
        0x28, 0x73, 0x2a, 0xc1, 0x1f, 0xf8, 0xd2, 0x11, 0xba, 0x4b, 0x00, 0xa0, 0xc9, 0x3e, 0xc9,
        0x3b,
    ];
    /// Linux filesystem.
    pub const LINUX: [u8; 16] = [
        0xaf, 0x3d, 0xc6, 0x0f, 0x83, 0x84, 0x72, 0x47, 0x8e, 0x79, 0x3d, 0x69, 0xd8, 0x47, 0x7d,
        0xe4,
    ];
    /// Microsoft basic data.
    pub const BASIC_DATA: [u8; 16] = [
        0xa2, 0xa0, 0xd0, 0xeb, 0xe5, 0xb9, 0x33, 0x44, 0x87, 0xc0, 0x68, 0xb6, 0xb7, 0x26, 0x99,
        0xc7,
    ];
}

/// A small ext2 volume written by hand (no tool makes one on every
/// system, and the development image has no `mke2fs`): 1 KiB blocks, one
/// group, 32 inodes, block maps, file types in folder entries. It holds
/// `docs/inner.txt`, `hello.txt`, a fast link `link` to `hello.txt`, and
/// the label "home".
pub fn ext2() -> Vec<u8> {
    const BLOCK: usize = 1024;
    let mut img = vec![0u8; 1024 * BLOCK];
    let put16 =
        |img: &mut Vec<u8>, at: usize, v: u16| img[at..at + 2].copy_from_slice(&v.to_le_bytes());
    let put32 =
        |img: &mut Vec<u8>, at: usize, v: u32| img[at..at + 4].copy_from_slice(&v.to_le_bytes());
    // Superblock at 1024.
    let sb = 1024;
    put32(&mut img, sb, 32); // inodes
    put32(&mut img, sb + 0x4, 1024); // blocks
    put32(&mut img, sb + 0xc, 1024 - 13); // free blocks
    put32(&mut img, sb + 0x10, 32 - 15); // free inodes
    put32(&mut img, sb + 0x14, 1); // first data block
    put32(&mut img, sb + 0x20, 8192); // blocks per group
    put32(&mut img, sb + 0x24, 8192); // clusters per group
    put32(&mut img, sb + 0x28, 32); // inodes per group
    put16(&mut img, sb + 0x38, 0xef53);
    put16(&mut img, sb + 0x3a, 1); // clean
    put16(&mut img, sb + 0x3c, 1);
    put32(&mut img, sb + 0x4c, 1); // dynamic revision
    put32(&mut img, sb + 0x54, 11); // first inode
    put16(&mut img, sb + 0x58, 128); // inode size
    put32(&mut img, sb + 0x60, 0x2); // file type in folder entries
    img[sb + 0x68..sb + 0x78].copy_from_slice(&[7u8; 16]);
    img[sb + 0x78..sb + 0x7c].copy_from_slice(b"home");
    // Group descriptor at block 2.
    let gd = 2 * BLOCK;
    put32(&mut img, gd, 3); // block bitmap
    put32(&mut img, gd + 4, 4); // inode bitmap
    put32(&mut img, gd + 8, 5); // inode table
    put16(&mut img, gd + 12, 1024 - 13);
    put16(&mut img, gd + 14, 32 - 15);
    put16(&mut img, gd + 16, 2);
    // Bitmaps: blocks 1 to 12 used (bit 0 is block 1), inodes 1 to 15.
    for b in 0..12 {
        img[3 * BLOCK + b / 8] |= 1 << (b % 8);
    }
    for b in 1023..8192 {
        // Blocks past the volume are marked used, as mke2fs does.
        img[3 * BLOCK + b / 8] |= 1 << (b % 8);
    }
    for i in 0..15 {
        img[4 * BLOCK + i / 8] |= 1 << (i % 8);
    }
    for i in 32..(BLOCK * 8) {
        img[4 * BLOCK + i / 8] |= 1 << (i % 8);
    }
    let inode = |n: usize| 5 * BLOCK + (n - 1) * 128;
    let file = |img: &mut Vec<u8>, n: usize, mode: u16, size: u32, links: u16, block: u32| {
        let at = inode(n);
        put16(img, at, mode);
        put32(img, at + 4, size);
        put32(img, at + 0x10, 1_700_000_000); // modified
        put16(img, at + 0x1a, links);
        put32(img, at + 0x1c, if block == 0 { 0 } else { 2 });
        if block != 0 {
            put32(img, at + 0x28, block);
        }
    };
    file(&mut img, 2, 0o040_755, 1024, 3, 9); // root
    file(&mut img, 12, 0o040_755, 1024, 2, 10); // docs
    file(&mut img, 13, 0o100_644, 13, 1, 11); // hello.txt
    file(&mut img, 15, 0o100_600, 6, 1, 12); // docs/inner.txt
    // A fast link: the target in the block pointers.
    file(&mut img, 14, 0o120_777, 9, 1, 0);
    let link = inode(14) + 0x28;
    img[link..link + 9].copy_from_slice(b"hello.txt");
    // Folder entries.
    let entries = |img: &mut Vec<u8>, block: usize, list: &[(u32, &[u8], u8)]| {
        let mut at = block * BLOCK;
        for (i, (ino, name, kind)) in list.iter().enumerate() {
            let len = (8 + name.len()).next_multiple_of(4);
            let rec = if i + 1 == list.len() {
                block * BLOCK + BLOCK - at
            } else {
                len
            };
            img[at..at + 4].copy_from_slice(&ino.to_le_bytes());
            img[at + 4..at + 6].copy_from_slice(&(rec as u16).to_le_bytes());
            img[at + 6] = name.len() as u8;
            img[at + 7] = *kind;
            img[at + 8..at + 8 + name.len()].copy_from_slice(name);
            at += rec;
        }
    };
    entries(
        &mut img,
        9,
        &[
            (2, b".", 2),
            (2, b"..", 2),
            (12, b"docs", 2),
            (13, b"hello.txt", 1),
            (14, b"link", 7),
        ],
    );
    entries(
        &mut img,
        10,
        &[(12, b".", 2), (2, b"..", 2), (15, b"inner.txt", 1)],
    );
    img[11 * BLOCK..11 * BLOCK + 13].copy_from_slice(b"Hello, world.");
    img[12 * BLOCK..12 * BLOCK + 6].copy_from_slice(b"inside");
    img
}

/// The tests' `ext2()` with 32-bit superblock fields set, each at its
/// offset in the superblock: `(0x150, 3000)` sets the blocks count's high
/// word.
pub fn ext2_with(fields: &[(usize, u32)]) -> Vec<u8> {
    let mut img = ext2();
    for (at, value) in fields {
        let at = 1024 + at;
        img[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    img
}

/// Superblocks that claim what `ext4-view` would reserve tens of GiB for
/// before it reads a descriptor (the nightly fuzz run of Sunday, December
/// 6, 2026, target `image`), each on the tests' `ext2()`, by name:
/// - "over a billion groups": the blocks count's high word 3000, so
///   1,572,864,001 groups;
/// - "blocks per group 1": with a blocks count of `u32::MAX`, so
///   4,294,967,294 groups;
/// - "block log 21": 2 GiB blocks;
/// - "no groups, block log 20": a blocks count of 1, the first data
///   block, so no block groups, and 1 GiB blocks (the nightly fuzz run of
///   Tuesday, December 15, 2026: 9 GiB in pieces of 1 GiB).
pub fn ext_claims() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("over a billion groups", ext2_with(&[(0x150, 3000)])),
        (
            "blocks per group 1",
            ext2_with(&[(0x04, u32::MAX), (0x20, 1)]),
        ),
        ("block log 21", ext2_with(&[(0x18, 21)])),
        (
            "no groups, block log 20",
            ext2_with(&[(0x04, 1), (0x18, 20)]),
        ),
    ]
}

/// Two tebibytes, what each sparse bomb claims.
pub const TWO_TIB: u64 = 2 << 40;

/// A QCOW2 that claims 2 TiB and holds `disk` in its first clusters:
/// version 2, 64 KiB clusters, one L2 table.
pub fn qcow2_bomb(disk: &[u8]) -> Vec<u8> {
    const CLUSTER: usize = 64 * 1024;
    let clusters = disk.len().div_ceil(CLUSTER);
    let mut img = vec![0u8; (3 + clusters) * CLUSTER];
    img[..4].copy_from_slice(b"QFI\xfb");
    img[4..8].copy_from_slice(&2u32.to_be_bytes());
    img[20..24].copy_from_slice(&16u32.to_be_bytes());
    img[24..32].copy_from_slice(&TWO_TIB.to_be_bytes());
    img[36..40].copy_from_slice(&4096u32.to_be_bytes()); // L1 entries
    img[40..48].copy_from_slice(&(CLUSTER as u64).to_be_bytes()); // L1 offset
    // L1 entry 0 points at the L2 table in cluster 2.
    let l1 = CLUSTER;
    img[l1..l1 + 8].copy_from_slice(&((2 * CLUSTER) as u64 | 1 << 63).to_be_bytes());
    for i in 0..clusters {
        let data = (3 + i) * CLUSTER;
        let l2 = 2 * CLUSTER + i * 8;
        img[l2..l2 + 8].copy_from_slice(&(data as u64 | 1 << 63).to_be_bytes());
        let from = i * CLUSTER;
        let to = (from + CLUSTER).min(disk.len());
        img[data..data + (to - from)].copy_from_slice(&disk[from..to]);
    }
    img
}

/// A dynamic VDI that claims 2 TiB with 1 MiB blocks (a block map of
/// 8 MiB) and holds `disk` in its first blocks.
pub fn vdi_bomb(disk: &[u8]) -> Vec<u8> {
    const BLOCK: usize = 1024 * 1024;
    let blocks = (TWO_TIB / BLOCK as u64) as usize;
    let map_at = 512usize;
    let data_at = (map_at + blocks * 4).next_multiple_of(BLOCK);
    let used = disk.len().div_ceil(BLOCK);
    let mut img = vec![0u8; data_at + used * BLOCK];
    img[..40].copy_from_slice(b"<<< Oracle VM VirtualBox Disk Image >>>\n");
    img[64..68].copy_from_slice(&[0x7f, 0x10, 0xda, 0xbe]);
    img[68..72].copy_from_slice(&0x0001_0001u32.to_le_bytes());
    img[72..76].copy_from_slice(&400u32.to_le_bytes());
    img[76..80].copy_from_slice(&1u32.to_le_bytes());
    img[340..344].copy_from_slice(&(map_at as u32).to_le_bytes());
    img[344..348].copy_from_slice(&(data_at as u32).to_le_bytes());
    img[368..376].copy_from_slice(&TWO_TIB.to_le_bytes());
    img[376..380].copy_from_slice(&(BLOCK as u32).to_le_bytes());
    img[384..388].copy_from_slice(&(blocks as u32).to_le_bytes());
    img[388..392].copy_from_slice(&(used as u32).to_le_bytes());
    for i in 0..blocks {
        let slot = if i < used { i as u32 } else { u32::MAX };
        img[map_at + i * 4..map_at + i * 4 + 4].copy_from_slice(&slot.to_le_bytes());
    }
    img[data_at..data_at + disk.len()].copy_from_slice(disk);
    img
}

/// A dynamic VHD that claims 2 TiB with 2 MiB blocks (a table of 4 MiB),
/// nothing allocated.
pub fn vhd_bomb() -> Vec<u8> {
    let entries = (TWO_TIB / (2 << 20)) as usize;
    let table_at = 512 + 1024;
    let mut img = vec![0u8; table_at + entries * 4 + 512];
    let mut footer = vec![0u8; 512];
    footer[..8].copy_from_slice(b"conectix");
    footer[8..12].copy_from_slice(&2u32.to_be_bytes());
    footer[12..16].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    footer[16..24].copy_from_slice(&512u64.to_be_bytes());
    footer[40..48].copy_from_slice(&TWO_TIB.to_be_bytes());
    footer[48..56].copy_from_slice(&TWO_TIB.to_be_bytes());
    footer[60..64].copy_from_slice(&3u32.to_be_bytes());
    let sum = !footer.iter().map(|b| u32::from(*b)).sum::<u32>();
    footer[64..68].copy_from_slice(&sum.to_be_bytes());
    let header = &mut img[512..512 + 1024];
    header[..8].copy_from_slice(b"cxsparse");
    header[8..16].copy_from_slice(&u64::MAX.to_be_bytes());
    header[16..24].copy_from_slice(&(table_at as u64).to_be_bytes());
    header[24..28].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    header[28..32].copy_from_slice(&(entries as u32).to_be_bytes());
    header[32..36].copy_from_slice(&(2u32 << 20).to_be_bytes());
    let sum = !header.iter().map(|b| u32::from(*b)).sum::<u32>();
    header[36..40].copy_from_slice(&sum.to_be_bytes());
    for i in 0..entries {
        img[table_at + i * 4..table_at + i * 4 + 4].copy_from_slice(&u32::MAX.to_be_bytes());
    }
    let end = img.len() - 512;
    img[..512].copy_from_slice(&footer);
    img[end..].copy_from_slice(&footer);
    img
}

/// The ext2 volume with ext4's extents: the superblock says so and
/// `hello.txt` is stored by an extent, not a block map, so the words say
/// "ext4" and the read takes ext4's own path.
pub fn ext4() -> Vec<u8> {
    let mut img = ext2();
    let sb = 1024;
    let incompat = u32::from_le_bytes(img[sb + 0x60..sb + 0x64].try_into().unwrap()) | 0x40;
    img[sb + 0x60..sb + 0x64].copy_from_slice(&incompat.to_le_bytes());
    // hello.txt is inode 13; its flags say extents and its block field
    // holds an extent header and one extent of one block, block 11.
    let inode = 5 * 1024 + 12 * 128;
    img[inode + 0x20..inode + 0x24].copy_from_slice(&0x0008_0000u32.to_le_bytes());
    let mut tree = Vec::new();
    tree.extend_from_slice(&0xf30au16.to_le_bytes());
    tree.extend_from_slice(&1u16.to_le_bytes());
    tree.extend_from_slice(&4u16.to_le_bytes());
    tree.extend_from_slice(&0u16.to_le_bytes());
    tree.extend_from_slice(&0u32.to_le_bytes());
    tree.extend_from_slice(&0u32.to_le_bytes());
    tree.extend_from_slice(&1u16.to_le_bytes());
    tree.extend_from_slice(&0u16.to_le_bytes());
    tree.extend_from_slice(&11u32.to_le_bytes());
    img[inode + 0x28..inode + 0x28 + tree.len()].copy_from_slice(&tree);
    img
}
