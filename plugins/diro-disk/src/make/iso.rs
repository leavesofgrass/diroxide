//! ISO 9660 images with Joliet and Rock Ridge, through `hadris-iso`'s
//! writer (alpha 6, lane DI, commit 14).
//!
//! - **Names:** plain ISO names for old readers, Joliet for Windows, and
//!   Rock Ridge, which keeps every name whole with its time; the writer
//!   makes the plain and Joliet names unique itself.
//! - **Each file streams** from its place through a counting reader that
//!   stops when the command is cancelled, so no file is held in memory
//!   and the progress is the bytes written.
//! - **The size first:** the writer's own estimate, which never
//!   underestimates, gives the plan its size.

use std::io::{self, Read};
use std::sync::Arc;

use hadris_iso::joliet::JolietLevel;
use hadris_iso::read::PathSeparator;
use hadris_iso::rrip::RripOptions;
use hadris_iso::write::estimator::estimate_tree;
use hadris_iso::write::options::{BaseIsoLevel, CreationFeatures, IsoFormatOptions};
use hadris_iso::write::{
    FileSource, InputEntry, InputEntryKind, InputMetadata, InputTree, IsoImageWriter,
};

use crate::make::Meter;
use crate::make::source::{Entry, Kind};

/// The writer's options: plain names with Rock Ridge, Joliet level 3,
/// 2,048-byte sectors, and the volume name.
pub fn options(volume: &str) -> IsoFormatOptions {
    IsoFormatOptions {
        volume_name: volume.to_owned(),
        system_id: None,
        volume_set_id: None,
        publisher_id: None,
        preparer_id: None,
        application_id: Some("DIROXIDE".to_owned()),
        sector_size: 2048,
        path_separator: PathSeparator::ForwardSlash,
        strict_charset: false,
        features: CreationFeatures {
            filenames: BaseIsoLevel::Level1 {
                supports_lowercase: false,
                supports_rrip: true,
            },
            joliet: Some(JolietLevel::Level3),
            rock_ridge: Some(RripOptions::default()),
            ..CreationFeatures::default()
        },
    }
}

fn metadata(entry: &Entry, folder: bool) -> InputMetadata {
    InputMetadata {
        mode: Some(if folder { 0o755 } else { 0o644 }),
        modified: entry.modified.map(|t| t.unix_seconds()),
        ..InputMetadata::default()
    }
}

/// The writer's tree: each file a source opened when the writer reaches
/// it, read through `meter` when one is given.
pub fn input_tree(top: &[Entry], meter: Option<&Arc<Meter>>) -> InputTree {
    fn convert(entries: &[Entry], meter: Option<&Arc<Meter>>) -> Vec<InputEntry> {
        entries
            .iter()
            .map(|entry| match &entry.kind {
                Kind::Folder(children) => {
                    InputEntry::directory(entry.name.clone(), convert(children, meter))
                        .with_metadata(metadata(entry, true))
                }
                Kind::File { from, size } => {
                    let from = from.clone();
                    let meter = meter.cloned();
                    let source = FileSource::new(*size, move || {
                        let file = std::fs::File::open(&from)?;
                        Ok(match &meter {
                            Some(meter) => {
                                Box::new(meter.reader(Box::new(file))) as Box<dyn Read + Send>
                            }
                            None => Box::new(file),
                        })
                    });
                    InputEntry {
                        name: Arc::new(entry.name.clone()),
                        kind: InputEntryKind::Source(source),
                        metadata: metadata(entry, false),
                    }
                }
            })
            .collect()
    }
    InputTree::new(PathSeparator::ForwardSlash, convert(top, meter))
}

/// The image's size by the writer's own estimate, in bytes.
pub fn estimate(top: &[Entry], volume: &str) -> u64 {
    estimate_tree(&input_tree(top, None), &options(volume)).minimum_bytes()
}

/// Writes the ISO of `top` into `out`, a new empty file.
pub fn write(
    out: std::fs::File,
    top: &[Entry],
    volume: &str,
    meter: &Arc<Meter>,
) -> io::Result<()> {
    let tree = input_tree(top, Some(meter));
    // The writer's error keeps its words, not the source's own error, so
    // the caller asks the meter whether a cancel stopped it.
    let written = IsoImageWriter::create(out, tree, options(volume))
        .map_err(|e| io::Error::other(e.to_string()))?;
    written.sync_all()
}
