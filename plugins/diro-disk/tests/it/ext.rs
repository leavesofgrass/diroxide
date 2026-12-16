//! ext through the real host: a hand-written ext2 volume, on every
//! system; real ext4 images are the container's (docker/disk).

use std::sync::Arc;

use diro_disk::error::DiskError;
use diro_disk::image::Volume;
use diro_disk::image::sniff::Content;
use diro_disk::image::source::Memory;
use diroxide_core::EntryKind;
use diroxide_vfs::archive::limits::Limits;

use crate::fixture::{Fixture, at, words};
use crate::make::{ext_claims, ext2, ext2_with, gpt_with, guid, opened, qcow2_bomb};

#[test]
fn an_ext2_volume_lists_reads_and_shows_a_link_as_text() {
    let f = Fixture::new();
    let root = f.image("home.img", &ext2());
    let mut names = f.names(&root);
    names.sort();
    assert_eq!(names, ["docs", "hello.txt", "link"]);
    assert_eq!(
        f.read(&at(&root, &["hello.txt"])).unwrap(),
        b"Hello, world."
    );
    assert_eq!(
        f.read(&at(&root, &["docs", "inner.txt"])).unwrap(),
        b"inside"
    );
    let link = f.stat(&at(&root, &["link"])).unwrap();
    assert_eq!(link.kind, EntryKind::Link);
    assert_eq!(link.link.map(|l| l.target), Some("hello.txt".to_owned()));
    let inner = f.stat(&at(&root, &["docs", "inner.txt"])).unwrap();
    assert_eq!(
        inner.attributes,
        Some(diroxide_core::Attributes::Unix(0o600))
    );
}

#[test]
fn an_ext2_partition_says_its_label_and_file_system() {
    let f = Fixture::new();
    let disk = gpt_with(4 * 1024 * 1024, &[(guid::LINUX, "", &ext2())]);
    let root = f.image("disk.img", &disk);
    let entries = f.list(&root).unwrap();
    assert_eq!(
        entries[0].extra.get("disk.about").map(String::as_str),
        Some("Partition 1, home, ext2, 1.0 MB")
    );
    let (image, _) = opened(ext2(), "home.img");
    assert_eq!(image.layout_words(), "ext2");
}

#[test]
fn an_ext4_volume_reads_a_file_stored_by_an_extent() {
    let f = Fixture::new();
    let root = f.image("root.img", &crate::make::ext4());
    assert_eq!(
        f.read(&at(&root, &["hello.txt"])).unwrap(),
        b"Hello, world."
    );
    let (image, _) = opened(crate::make::ext4(), "root.img");
    assert_eq!(image.layout_words(), "ext4");
}

// The nightly fuzz run of Sunday, December 6, 2026 (target `image`): a
// superblock that claims more groups or larger blocks than any image
// holds made `ext4-view` reserve tens of GiB before it read a descriptor,
// which ended the plugin's process. The nightly run of Tuesday, December
// 15, 2026 found the same with no block groups and 1 GiB blocks: 9 GiB in
// pieces of 1 GiB. These tests must never run on code without the claims
// check in `src/image/fs/ext.rs`: each would ask for that memory.

/// What each claim of `ext_claims()` is refused with, under the default
/// limits (an index of 256 MiB), the limits `opened()` uses.
fn refusal(name: &str) -> DiskError {
    match name {
        "over a billion groups" => DiskError::Refused(
            "its group descriptor table claims 50.3 GB, over the 268 MB limit".to_owned(),
        ),
        "blocks per group 1" => DiskError::Refused(
            "its group descriptor table claims 137 GB, over the 268 MB limit".to_owned(),
        ),
        "block log 21" | "no groups, block log 20" => {
            DiskError::Damaged("its ext is damaged: its block size is over 64 KiB".to_owned())
        }
        other => panic!("no refusal for {other}"),
    }
}

/// Opens the volume's file system and says how it went.
fn open_result(volume: &Volume) -> Result<(), DiskError> {
    volume.with_tree(|_| Ok(()))
}

#[test]
fn an_ext_volume_that_claims_too_much_is_refused_in_words() {
    // Default limits, through `opened()`.
    for (name, img) in ext_claims() {
        let (image, _) = opened(img, "claims.img");
        let volume = image.volume(None).unwrap();
        assert_eq!(open_result(volume), Err(refusal(name)), "{name}");
        // A second open fails the same way, never asking again.
        assert_eq!(open_result(volume), Err(refusal(name)), "{name}");
    }
}

#[test]
fn an_ext_volume_with_no_groups_and_1_gib_blocks_is_refused_in_words() {
    // The nightly run of Tuesday, December 15, 2026: a blocks count of 1
    // with a first data block of 1 on the tests' 1 KiB `ext2()`, so no
    // block groups, and a block log of 20. Default limits, through
    // `opened()`.
    let (image, _) = opened(ext2_with(&[(0x04, 1), (0x18, 20)]), "nogroups.img");
    let volume = image.volume(None).unwrap();
    assert_eq!(
        open_result(volume),
        Err(DiskError::Damaged(
            "its ext is damaged: its block size is over 64 KiB".to_owned()
        ))
    );
}

#[test]
fn a_claim_in_a_partition_or_a_sparse_container_is_refused_the_same_way() {
    // Default limits, through `opened()`. The GPT partition is the image's
    // own 1 MiB; the QCOW2 claims a disk of 2 TiB, so only the index limit
    // or the block size can catch the claim there.
    for (name, img) in ext_claims() {
        let disk = gpt_with(4 * 1024 * 1024, &[(guid::LINUX, "", &img)]);
        let (image, _) = opened(disk, "disk.img");
        let volume = image.volume(Some(1)).unwrap();
        assert_eq!(open_result(volume), Err(refusal(name)), "GPT, {name}");

        let (image, _) = opened(qcow2_bomb(&img), "bomb.qcow2");
        let volume = image.volume(None).unwrap();
        assert_eq!(open_result(volume), Err(refusal(name)), "QCOW2, {name}");
    }
}

#[test]
fn a_person_hears_the_claim_through_the_host() {
    // The plugin's own process, with the limits the host gives it.
    let f = Fixture::new();
    let (_, img) = ext_claims().swap_remove(0);
    let root = f.image("claims.img", &img);
    let line = words(&f.list(&root).unwrap_err());
    assert!(
        line.contains("its group descriptor table claims 50.3 GB, over the"),
        "{line}"
    );
    let (_, img) = ext_claims().swap_remove(2);
    let root = f.image("blocks.img", &img);
    let line = words(&f.list(&root).unwrap_err());
    assert!(
        line.contains("its ext is damaged: its block size is over 64 KiB"),
        "{line}"
    );
}

#[test]
fn a_descriptor_table_ending_at_the_last_byte_opens_and_one_short_is_damaged() {
    // Default limits. A 32-byte descriptor at 2,048 (1 KiB blocks), and a
    // 64-byte one (64-bit), each the volume's last bytes; the crate reads
    // nothing past the table when it loads.
    let plain = ext2();
    let wide = ext2_with(&[(0x60, 0x2 | 0x80), (0xfe, 64)]);
    for (name, img, end) in [
        ("32 bytes", plain, 2048 + 32),
        ("64 bytes", wide, 2048 + 64),
    ] {
        let whole = Volume::with_content(
            Arc::new(Memory::new(img[..end].to_vec())),
            Content::Ext,
            Limits::default(),
        );
        assert_eq!(open_result(&whole), Ok(()), "{name}");
        let short = Volume::with_content(
            Arc::new(Memory::new(img[..end - 1].to_vec())),
            Content::Ext,
            Limits::default(),
        );
        assert_eq!(
            open_result(&short),
            Err(DiskError::Damaged(
                "its ext is damaged: its group descriptors run past the image".to_owned()
            )),
            "{name}"
        );
    }
}
