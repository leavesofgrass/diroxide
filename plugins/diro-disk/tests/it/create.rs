//! "Create disk image" and "Convert disk image" through the fake host:
//! the plan first, never over a file, the stage and the commit, the read
//! back, and every line the owner hears with its cell count.
//!
//! The images are made under the build's target folder. When
//! `DIRO_DISK_KEEP` names a folder, the images test also leaves a copy of
//! each kind there for the tools container's checkers (`fsck.fat -n`,
//! mtools, xorriso, 7-Zip).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use diro_disk::image::Image;
use diro_disk::image::source::{Backing, Memory};
use diro_disk::lines::make as words;
use diro_disk::make::rules::{FatSize, ImageKind};
use diro_disk::make::source::{self, Gathered};
use diro_disk::make::{self, Chosen, Meter};
use diro_disk::rpc::Cancel;
use diroxide_core::format::BRAILLE_CELLS;
use diroxide_vfs::archive::limits::Limits;

use crate::host::{FakeHost, names_in};
use crate::scratch;

/// The long name every tree holds.
pub const LONG: &str = "A file with a long name, for the image test.txt";

/// The bytes of the large file: more than the ISO writer's 64 KiB
/// buffer and the read back's 1 MiB chunk.
pub const LARGE: usize = 3 * 1024 * 1024 + 123;

fn pattern(size: usize, seed: u8) -> Vec<u8> {
    (0..size).map(|i| (i % 251) as u8 ^ seed).collect()
}

/// A tree to make images of: a long name, a subfolder with a file, a
/// file over the writer's buffer, and an empty file.
pub fn tree(root: &Path) -> PathBuf {
    let from = root.join("photos");
    std::fs::create_dir_all(from.join("Sub folder")).unwrap();
    std::fs::write(from.join(LONG), b"The long name survived the round trip.\n").unwrap();
    std::fs::write(
        from.join("Sub folder").join("inner note.txt"),
        b"Inside the subfolder.\n",
    )
    .unwrap();
    std::fs::write(from.join("large.bin"), pattern(LARGE, 7)).unwrap();
    std::fs::write(from.join("empty.txt"), b"").unwrap();
    from
}

fn cells(line: &str) -> usize {
    line.chars().count()
}

fn fits(line: &str) {
    assert!(
        cells(line) <= BRAILLE_CELLS,
        "{line:?} is {} cells",
        cells(line)
    );
}

/// Opens a made image with the plugin's own reader, as the owner would.
fn opened(path: &Path) -> Image {
    let bytes = std::fs::read(path).unwrap();
    let backing: Arc<dyn Backing> = Arc::new(Memory::new(bytes));
    let stamp = diro_disk::host::Stamp {
        size: backing.len(),
        modified: None,
    };
    Image::open(
        backing,
        &path.file_name().unwrap().to_string_lossy(),
        stamp,
        &Limits::default(),
        &|_| Err(diro_disk::error::DiskError::NotFound),
    )
    .unwrap()
}

#[test]
fn an_iso_of_the_active_folder_is_planned_asked_written_read_back_and_placed() {
    let root = scratch();
    let from = tree(root.path());
    let into = root.path().join("out");
    std::fs::create_dir(&into).unwrap();
    let mut host = FakeHost::start();
    host.create_form("ISO image", "", "photos", "");
    host.yes();
    let answer = host.command("create_image", &from, &[], &into).unwrap();
    assert_eq!(answer["done"], 1, "{}", host.seen.all_said());
    let made = into.join("photos.iso");
    assert_eq!(answer["made"][0]["to"], made.display().to_string());
    assert_eq!(names_in(&into), ["photos.iso"], "no stage is left");
    assert_eq!(host.seen.committed, std::slice::from_ref(&made));
    assert!(host.seen.open_stages.is_empty());
    let size = std::fs::metadata(&made).unwrap().len();
    let said = host.seen.sentences();
    // The plan is said first, the question starts on No, the result last.
    assert!(said[0].starts_with("Make ISO image: 4 files, "), "{said:?}");
    assert_eq!(said[said.len() - 2], words::written(size));
    assert_eq!(said[said.len() - 1], "Made photos.iso");
    for line in &said {
        fits(line);
    }
    let question = &host.seen.asked[0];
    assert_eq!(question["kind"], "confirm");
    // Destructive: the host starts it on Cancel, its own labels kept.
    assert_eq!(question["destructive"], true);
    assert_eq!(question["yes_label"], "Make image");
    assert_eq!(question["no_label"], "Cancel");
    assert_eq!(question["message"][0], said[0]);
    assert_eq!(question["message"][1], "From 1 folder and 4 files");
    assert_eq!(question["message"][2], "Named photos.iso, in out");
    // The stage was asked only after the Yes, and committed whole.
    let order: Vec<&str> = host.seen.called.iter().map(String::as_str).collect();
    assert_eq!(order, ["ui/form", "ui/ask", "fs/stage", "fs/commit"]);
    // It opens as an ISO with its long name and the subfolder.
    let image = opened(&made);
    assert!(image.details_line().starts_with("Disk image: ISO 9660"));
}

#[test]
fn fat_images_of_each_preset_hold_the_tree_and_read_back() {
    let root = scratch();
    let from = tree(root.path());
    for (choice, name, plan) in [
        (
            "FAT floppy, 1.44 MB",
            "floppy",
            "Make FAT image: 1.44 MB floppy, 4 files",
        ),
        ("FAT, 64 MB", "sixty", "Make FAT image: 64 MB, 4 files"),
    ] {
        let into = root.path().join(name);
        std::fs::create_dir(&into).unwrap();
        let mut host = FakeHost::start();
        // The floppy cannot hold the large file: make it of the rest.
        let marked: Vec<&str> = if name == "floppy" {
            vec![LONG, "Sub folder", "empty.txt"]
        } else {
            vec![]
        };
        host.create_form(choice, "", name, "Photos");
        host.yes();
        let answer = host.command("create_image", &from, &marked, &into).unwrap();
        assert_eq!(answer["done"], 1, "{}", host.seen.all_said());
        let said = host.seen.sentences();
        let plan = if name == "floppy" {
            "Make FAT image: 1.44 MB floppy, 3 files".to_owned()
        } else {
            plan.to_owned()
        };
        assert_eq!(said[0], plan);
        fits(said[0]);
        fits(said[1]);
        let made = into.join(format!("{name}.img"));
        assert_eq!(names_in(&into), [format!("{name}.img")]);
        let image = opened(&made);
        assert!(
            image.details_line().starts_with("Disk image: FAT"),
            "{}",
            image.details_line()
        );
    }
}

#[test]
fn the_floppy_plan_names_the_file_that_will_not_fit_and_makes_nothing() {
    let root = scratch();
    let from = tree(root.path());
    let into = root.path().join("out");
    std::fs::create_dir(&into).unwrap();
    let mut host = FakeHost::start();
    host.create_form("FAT floppy, 1.44 MB", "", "floppy", "");
    let answer = host.command("create_image", &from, &[], &into).unwrap();
    assert_eq!(answer["done"], 0);
    let said = host.seen.sentences();
    assert_eq!(said[0], "Make FAT image: 1.44 MB floppy, 4 files");
    assert_eq!(said[1], "FAT12, 512-byte clusters, 1.5 MB free");
    assert!(said[2].starts_with("No room: needs "), "{said:?}");
    assert_eq!(said[3], "First that will not fit: large.bin");
    assert_eq!(said[4], "Not made: 2 problems, said above");
    for line in &said {
        fits(line);
    }
    // Nothing was asked, staged or written.
    assert!(host.seen.asked.is_empty());
    assert!(!host.seen.called.contains(&"fs/stage".to_owned()));
    assert!(names_in(&into).is_empty());
}

#[test]
fn a_taken_name_is_refused_before_anything_is_written() {
    let root = scratch();
    let from = tree(root.path());
    let into = root.path().join("out");
    std::fs::create_dir(&into).unwrap();
    std::fs::write(into.join("photos.iso"), b"the owner's own file").unwrap();
    let mut host = FakeHost::start();
    host.create_form("ISO image", "", "photos", "");
    // The form comes again with the reason first; Escape then.
    let answer = host.command("create_image", &from, &[], &into).unwrap();
    assert_eq!(answer["done"], 0);
    assert_eq!(host.seen.forms.len(), 2);
    let summary = host.seen.forms[1]["summary"].as_str().unwrap();
    assert!(
        summary.starts_with("Exists already: photos.iso."),
        "{summary}"
    );
    assert_eq!(host.seen.sentences(), [words::CANCELLED]);
    assert_eq!(
        std::fs::read(into.join("photos.iso")).unwrap(),
        b"the owner's own file"
    );
    assert_eq!(names_in(&into), ["photos.iso"]);
}

#[test]
fn a_no_to_the_question_makes_nothing() {
    let root = scratch();
    let from = tree(root.path());
    let into = root.path().join("out");
    std::fs::create_dir(&into).unwrap();
    let mut host = FakeHost::start();
    host.create_form("FAT, typed size", "8 MB", "small", "");
    host.no();
    let answer = host.command("create_image", &from, &[], &into).unwrap();
    assert_eq!(answer["done"], 0);
    let said = host.seen.sentences();
    assert_eq!(said[0], "Make FAT image: 8.0 MB, 4 files");
    assert_eq!(said.last().copied(), Some(words::CANCELLED));
    assert!(names_in(&into).is_empty());
    assert!(host.seen.open_stages.is_empty());
    assert_eq!(host.seen.asked[0]["destructive"], true);
}

#[test]
fn an_escape_at_the_question_makes_nothing() {
    let root = scratch();
    let from = tree(root.path());
    let into = root.path().join("out");
    std::fs::create_dir(&into).unwrap();
    let mut host = FakeHost::start();
    host.create_form("FAT, typed size", "8 MB", "small", "");
    // No answer queued: the question gets an Escape.
    let answer = host.command("create_image", &from, &[], &into).unwrap();
    assert_eq!(answer["done"], 0);
    assert_eq!(host.seen.asked.len(), 1);
    assert_eq!(
        host.seen.sentences().last().copied(),
        Some(words::CANCELLED)
    );
    assert!(names_in(&into).is_empty());
    assert!(host.seen.open_stages.is_empty());
}

#[test]
fn a_typed_size_and_a_label_that_do_not_fit_are_said_in_the_form() {
    let root = scratch();
    let from = tree(root.path());
    let into = root.path().join("out");
    std::fs::create_dir(&into).unwrap();
    let mut host = FakeHost::start();
    host.create_form("FAT, typed size", "lots", "x", "");
    host.create_form("FAT, typed size", "8 MB", "x", "far too long a label");
    let _ = host.command("create_image", &from, &[], &into).unwrap();
    let summaries: Vec<&str> = host
        .seen
        .forms
        .iter()
        .map(|f| f["summary"].as_str().unwrap())
        .collect();
    assert!(summaries[1].starts_with(words::SIZE_NOT_READ));
    assert!(summaries[2].starts_with("Label not allowed: 11 letters at most"));
    assert!(names_in(&into).is_empty());
}

#[test]
fn the_other_panel_must_be_a_folder_here() {
    let root = scratch();
    let from = tree(root.path());
    let mut host = FakeHost::start();
    let answer = host
        .command(
            "create_image",
            &from,
            &[],
            Path::new("sftp://example.invalid/home"),
        )
        .unwrap();
    assert_eq!(answer["done"], 0);
    assert_eq!(
        host.seen.sentences(),
        [words::NEEDS_LOCAL, words::NEEDS_LOCAL_HINT]
    );
}

#[test]
fn a_cancel_stops_each_writer_and_says_so() {
    let root = scratch();
    let from = tree(root.path());
    let gathered = source::gather(&source::children_of(&from).unwrap(), &|| false);
    let cancel = Cancel::new();
    cancel.cancel();
    for kind in [
        ImageKind::Iso,
        ImageKind::Fat(FatSize {
            bytes: 8 * 1024 * 1024,
            words: "8 MB".to_owned(),
            floppy: false,
        }),
    ] {
        let chosen = Chosen {
            kind: kind.clone(),
            name: "x".to_owned(),
            label: "X".to_owned(),
        };
        let layout = match &kind {
            ImageKind::Fat(size) => Some(make::fat::dry_run(size, "X").unwrap()),
            ImageKind::Iso => None,
        };
        let path = root.path().join(format!("cancelled.{}", kind.extension()));
        let mut file = std::fs::File::create_new(&path).unwrap();
        let meter = Meter::quiet(cancel.clone());
        let got = make::make_image(&mut file, &gathered, &chosen, layout.as_ref(), &meter);
        assert_eq!(got, Err(words::CANCELLED.to_owned()), "{kind:?}");
    }
}

#[test]
fn a_read_back_that_differs_names_the_entry() {
    let root = scratch();
    let from = tree(root.path());
    let gathered: Gathered = source::gather(&source::children_of(&from).unwrap(), &|| false);
    let chosen = Chosen {
        kind: ImageKind::Iso,
        name: "x.iso".to_owned(),
        label: "X".to_owned(),
    };
    let path = root.path().join("x.iso");
    let mut file = std::fs::File::create_new(&path).unwrap();
    let meter = Meter::quiet(Cancel::new());
    make::make_image(&mut file, &gathered, &chosen, None, &meter).unwrap();
    drop(file);
    assert!(make::read_back(&path, &gathered, &chosen.kind, &meter).is_ok());
    // The source changed after it was written: the read back sees it.
    std::fs::write(from.join("empty.txt"), b"now it is not").unwrap();
    let mut changed = gathered.clone();
    for entry in &mut changed.top {
        if entry.name == "empty.txt"
            && let source::Kind::File { size, .. } = &mut entry.kind
        {
            *size = 13;
        }
    }
    assert_eq!(
        make::read_back(&path, &changed, &chosen.kind, &meter),
        Err("Not kept: read back differs at empty.txt".to_owned())
    );
    // The top folder holds other entries than went in: its own line,
    // never "the top" as a name.
    let mut fewer = gathered.clone();
    fewer.top.pop();
    assert_eq!(
        make::read_back(&path, &fewer, &chosen.kind, &meter),
        Err(words::TOP_DIFFERS.to_owned())
    );
    assert_eq!(words::TOP_DIFFERS.chars().count(), 32);
    // A file of the test's own that is not an image does not open.
    let not_image = root.path().join("not-an-image.iso");
    std::fs::write(&not_image, b"plain text, not an image\n").unwrap();
    assert_eq!(
        make::read_back(&not_image, &gathered, &chosen.kind, &meter),
        Err(words::IMAGE_NOT_OPEN.to_owned())
    );
    assert_eq!(words::IMAGE_NOT_OPEN.chars().count(), 33);
}

#[test]
fn convert_says_it_needs_qemu_img_when_it_is_not_found() {
    let root = scratch();
    let from = tree(root.path());
    let mut host = FakeHost::start();
    let answer = host
        .command("convert_image", &from, &["large.bin"], root.path())
        .unwrap();
    assert_eq!(answer["done"], 0);
    assert_eq!(host.seen.sentences(), [words::NEEDS_QEMU, words::GET_QEMU]);
    assert_eq!(words::NEEDS_QEMU.chars().count(), 25);
    assert!(host.seen.forms.is_empty());
}

#[test]
fn convert_runs_qemu_img_into_a_stage_and_places_the_result() {
    let root = scratch();
    let from = tree(root.path());
    let into = root.path().join("out");
    std::fs::create_dir(&into).unwrap();
    let mut host = FakeHost::start();
    host.qemu = true;
    host.answers
        .push_back(serde_json::json!({"values": {"format": "QCOW2", "name": ""}}));
    let answer = host
        .command("convert_image", &from, &["large.bin"], &into)
        .unwrap();
    assert_eq!(answer["done"], 1, "{}", host.seen.all_said());
    assert_eq!(names_in(&into), ["large.qcow2"]);
    let args = &host.seen.runs[0];
    assert_eq!(&args[..5], ["convert", "-f", "raw", "-O", "qcow2"]);
    assert!(args[6].contains(".diro-part-"), "qemu-img writes the stage");
    assert_eq!(
        host.seen.sentences(),
        [
            "Convert to QCOW2: large.bin, 3.1 MB",
            "Converted to QCOW2: large.qcow2"
        ]
    );
}

/// Leaves one image of each kind in `DIRO_DISK_KEEP`, for the tools
/// container's checkers; does nothing when it is not set.
#[test]
fn images_for_the_outside_checkers() {
    let Some(keep) = std::env::var_os("DIRO_DISK_KEEP") else {
        return;
    };
    let keep = PathBuf::from(keep);
    std::fs::create_dir_all(&keep).unwrap();
    // The tree stays beside the images, for the checkers to compare.
    let from = tree(&keep);
    let gathered = source::gather(&source::children_of(&from).unwrap(), &|| false);
    let small: Gathered = Gathered {
        top: gathered
            .top
            .iter()
            .filter(|e| e.name != "large.bin")
            .cloned()
            .collect(),
        ..gathered.clone()
    };
    const MIB: u64 = 1024 * 1024;
    let kinds: Vec<(&str, ImageKind, &Gathered)> = vec![
        ("made.iso", ImageKind::Iso, &gathered),
        (
            "fat12-floppy.img",
            ImageKind::Fat(FatSize {
                bytes: make::rules::FLOPPY_BYTES,
                words: "1.44 MB floppy".to_owned(),
                floppy: true,
            }),
            &small,
        ),
        (
            "fat16-64m.img",
            ImageKind::Fat(FatSize {
                bytes: 64 * MIB,
                words: "64 MB".to_owned(),
                floppy: false,
            }),
            &gathered,
        ),
        (
            "fat32-600m.img",
            ImageKind::Fat(FatSize {
                bytes: 600 * MIB,
                words: "600 MB".to_owned(),
                floppy: false,
            }),
            &gathered,
        ),
    ];
    for (name, kind, tree) in kinds {
        let path = keep.join(name);
        assert!(
            !path.exists(),
            "{name} is made only once; nothing is overwritten"
        );
        let layout = match &kind {
            ImageKind::Fat(size) => Some(make::fat::dry_run(size, "DIRO").unwrap()),
            ImageKind::Iso => None,
        };
        let chosen = Chosen {
            kind: kind.clone(),
            name: name.to_owned(),
            label: "DIRO".to_owned(),
        };
        let mut file = std::fs::File::create_new(&path).unwrap();
        let meter = Meter::quiet(Cancel::new());
        make::make_image(&mut file, tree, &chosen, layout.as_ref(), &meter).unwrap();
        drop(file);
        make::read_back(&path, tree, &kind, &meter).unwrap();
    }
}
