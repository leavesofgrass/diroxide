//! The kinds the tag form offers (spike S4), the checks a file passes
//! before the form opens, the sound's facts, and a fingerprint of the
//! audio part of each kind, so a write that moved or lost a byte of the
//! sound is caught before the copy is used.

use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use lofty::config::ParseOptions;
use lofty::file::{AudioFile, FileType, TaggedFile, TaggedFileExt};
use lofty::probe::Probe;
use lofty::tag::TagType;

use super::TagRefusal;

/// The largest Ogg or M4A file written: a write holds the whole file in
/// memory twice (spike S4: 134 MB for a 64 MB file).
pub const MAX_WHOLE_FILE_BYTES: u64 = 256 * 1024 * 1024;

/// The largest MP3 or FLAC file written: the write holds about 72 KB at
/// any size, so the cap bounds only the staged copy's disk and time.
pub const MAX_STREAMED_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// The room a copy needs beside the file, beyond its size: 1 MB.
pub const COPY_MARGIN_BYTES: u64 = 1024 * 1024;

/// A kind the form offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum OfferedKind {
    /// MP3, with an ID3 version 2 tag (an ID3 version 1 tag beside it is
    /// written too), or with no tag.
    Mp3,
    /// FLAC with Vorbis comments, or with no tag.
    Flac,
    /// Ogg Vorbis.
    OggVorbis,
    /// M4A, MPEG-4 audio with its `ilst` tag.
    M4a,
}

impl OfferedKind {
    /// The kind in the reader's words: "MPEG audio".
    pub const fn words(self) -> &'static str {
        match self {
            OfferedKind::Mp3 => "MPEG audio",
            OfferedKind::Flac => "FLAC",
            OfferedKind::OggVorbis => "Ogg Vorbis",
            OfferedKind::M4a => "MPEG-4 audio",
        }
    }

    /// The size cap for the kind.
    pub const fn cap(self) -> u64 {
        match self {
            OfferedKind::Mp3 | OfferedKind::Flac => MAX_STREAMED_BYTES,
            OfferedKind::OggVorbis | OfferedKind::M4a => MAX_WHOLE_FILE_BYTES,
        }
    }

    /// The size cap in words: "256 MB".
    pub const fn cap_words(self) -> &'static str {
        match self {
            OfferedKind::Mp3 | OfferedKind::Flac => "2 GB",
            OfferedKind::OggVorbis | OfferedKind::M4a => "256 MB",
        }
    }
}

/// A tag kind in the reader's words (`readers/audio.rs`): "ID3 version 2".
pub(super) fn tag_kind_words(kind: TagType) -> &'static str {
    match kind {
        TagType::Id3v1 => "ID3 version 1",
        TagType::Id3v2 => "ID3 version 2",
        TagType::Ape => "APE",
        TagType::Mp4Ilst => "MP4",
        TagType::VorbisComments => "Vorbis comments",
        TagType::RiffInfo => "RIFF INFO",
        TagType::AiffText => "AIFF text",
        _ => "other",
    }
}

/// The kind a file's first bytes say, if it is one the form offers. An
/// MPEG-4 file is offered only under an audio name (`.m4a`, `.m4b`): a
/// video's tags were not tried.
pub(super) fn offered(file_type: FileType, name: &str) -> Option<OfferedKind> {
    let lower = name.to_lowercase();
    match file_type {
        FileType::Mpeg => Some(OfferedKind::Mp3),
        FileType::Flac => Some(OfferedKind::Flac),
        FileType::Vorbis => Some(OfferedKind::OggVorbis),
        FileType::Mp4 if lower.ends_with(".m4a") || lower.ends_with(".m4b") => {
            Some(OfferedKind::M4a)
        }
        _ => None,
    }
}

/// The file's kind from its first bytes, or `None` when it is not audio.
pub(super) fn probe_kind(path: &Path) -> Result<Option<FileType>, io::Error> {
    let probe = Probe::new(BufReader::new(File::open(path)?)).guess_file_type()?;
    Ok(probe.file_type())
}

/// Reads a file whole through `lofty`, its properties included, cover art
/// skipped.
pub(super) fn read_file(path: &Path) -> Result<TaggedFile, TagRefusal> {
    let file = File::open(path).map_err(|e| TagRefusal::from_io(&e))?;
    let probe = Probe::new(BufReader::new(file))
        .options(ParseOptions::new().read_cover_art(false))
        .guess_file_type()
        .map_err(|e| TagRefusal::from_io(&e))?;
    if probe.file_type().is_none() {
        return Err(TagRefusal::NotAudio);
    }
    probe.read().map_err(|_| TagRefusal::Damaged)
}

/// What a write must never change: the sound's length, sample rate,
/// channels and audio bit rate (the overall bit rate moves with the file's
/// size, so it is not one).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sound {
    pub millis: u128,
    pub rate: Option<u32>,
    pub channels: Option<u8>,
    pub kbps: Option<u32>,
}

impl Sound {
    pub(super) fn of(file: &TaggedFile) -> Self {
        let p = file.properties();
        Self {
            millis: p.duration().as_millis(),
            rate: p.sample_rate(),
            channels: p.channels(),
            kbps: p.audio_bitrate(),
        }
    }
}

/// The checks a read file passes for its kind: no APE tag in an MP3, no
/// ID3 tag in front of a FLAC, an Ogg whose length reads more than zero.
pub(super) fn kind_checks(
    kind: OfferedKind,
    file: &TaggedFile,
    path: &Path,
) -> Result<(), TagRefusal> {
    match kind {
        OfferedKind::Mp3 if file.tags().iter().any(|t| t.tag_type() == TagType::Ape) => {
            Err(TagRefusal::ApeTag)
        }
        OfferedKind::Flac => {
            let mut head = [0u8; 3];
            let mut f = File::open(path).map_err(|e| TagRefusal::from_io(&e))?;
            f.read_exact(&mut head)
                .map_err(|e| TagRefusal::from_io(&e))?;
            if &head == b"ID3" {
                Err(TagRefusal::Id3InFront)
            } else {
                Ok(())
            }
        }
        OfferedKind::OggVorbis if file.properties().duration().is_zero() => {
            Err(TagRefusal::Damaged)
        }
        _ => Ok(()),
    }
}

/// The ID3 version 2 minor version a file starts with (3 for 2.3, 4 for
/// 2.4), so the write keeps it.
pub(super) fn id3v2_minor(path: &Path) -> Option<u8> {
    let mut head = [0u8; 4];
    File::open(path).ok()?.read_exact(&mut head).ok()?;
    (&head[..3] == b"ID3").then_some(head[3])
}

/// A fingerprint of the audio part of a file, as far as its kind lets us
/// find it: the MP3 frames (after the ID3 version 2 tag, before an ID3
/// version 1 tag), the FLAC frames (after the last metadata block), the
/// Ogg audio pages (their granules and bodies, after the three header
/// packets), the M4A `mdat` payloads with every chunk offset counted from
/// the first of them. `None` when the audio part cannot be found: the
/// file is then damaged. For Ogg, every page's checksum must be right
/// when `crcs` is asked.
pub(super) fn audio_print(kind: OfferedKind, path: &Path, crcs: bool) -> Option<[u8; 32]> {
    match kind {
        OfferedKind::Mp3 => mp3_print(path).ok().flatten(),
        OfferedKind::Flac => flac_print(path).ok().flatten(),
        OfferedKind::OggVorbis => {
            let bytes = read_capped(path, MAX_WHOLE_FILE_BYTES)?;
            ogg_print(&bytes, crcs)
        }
        OfferedKind::M4a => {
            let bytes = read_capped(path, MAX_WHOLE_FILE_BYTES)?;
            m4a_print(&bytes)
        }
    }
}

fn read_capped(path: &Path, cap: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(cap + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= cap).then_some(bytes)
}

/// Hashes `length` bytes of a file from `start`.
fn hash_range(file: &mut File, start: u64, length: u64) -> io::Result<[u8; 32]> {
    file.seek(SeekFrom::Start(start))?;
    let mut hasher = blake3::Hasher::new();
    let copied = io::copy(&mut file.take(length), &mut hasher)?;
    if copied != length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(*hasher.finalize().as_bytes())
}

fn mp3_print(path: &Path) -> io::Result<Option<[u8; 32]>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let mut head = [0u8; 10];
    let start = if len >= 10 && file.read_exact(&mut head).is_ok() && &head[..3] == b"ID3" {
        let size = (u64::from(head[6] & 0x7F) << 21)
            | (u64::from(head[7] & 0x7F) << 14)
            | (u64::from(head[8] & 0x7F) << 7)
            | u64::from(head[9] & 0x7F);
        10 + size + if head[5] & 0x10 != 0 { 10 } else { 0 }
    } else {
        0
    };
    let mut end = len;
    if len >= 128 + start {
        let mut tail = [0u8; 3];
        file.seek(SeekFrom::Start(len - 128))?;
        file.read_exact(&mut tail)?;
        if &tail == b"TAG" {
            end = len - 128;
        }
    }
    if end <= start {
        return Ok(None);
    }
    hash_range(&mut file, start, end - start).map(Some)
}

fn flac_print(path: &Path) -> io::Result<Option<[u8; 32]>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic)?;
    if &magic != b"fLaC" {
        return Ok(None);
    }
    let mut pos = 4u64;
    loop {
        let mut header = [0u8; 4];
        file.seek(SeekFrom::Start(pos))?;
        file.read_exact(&mut header)?;
        let size =
            (u64::from(header[1]) << 16) | (u64::from(header[2]) << 8) | u64::from(header[3]);
        pos += 4 + size;
        if pos > len {
            return Ok(None);
        }
        if header[0] & 0x80 != 0 {
            break;
        }
    }
    if pos >= len {
        return Ok(None);
    }
    hash_range(&mut file, pos, len - pos).map(Some)
}

/// One Ogg page: its granule, its lacing values, its body, and whether
/// its checksum is right.
struct OggPage<'a> {
    granule: u64,
    lacing: &'a [u8],
    body: &'a [u8],
    crc_right: bool,
}

/// The Ogg page checksum: CRC-32 with the polynomial 0x04C11DB7, no
/// reflection, over the page with its checksum field zeroed.
pub(super) fn ogg_crc(page: &[u8]) -> u32 {
    let mut crc = 0u32;
    for (i, &b) in page.iter().enumerate() {
        let b = if (22..26).contains(&i) { 0 } else { b };
        crc ^= u32::from(b) << 24;
        for _ in 0..8 {
            crc = if crc & 0x8000_0000 != 0 {
                (crc << 1) ^ 0x04C1_1DB7
            } else {
                crc << 1
            };
        }
    }
    crc
}

/// Every page of an Ogg stream, or `None` when a byte does not belong to
/// a whole page.
fn ogg_pages(bytes: &[u8]) -> Option<Vec<OggPage<'_>>> {
    let mut pages = Vec::new();
    let mut pos = 0;
    while pos < bytes.len() {
        let head = bytes.get(pos..pos + 27)?;
        if &head[..4] != b"OggS" {
            return None;
        }
        let granule = u64::from_le_bytes(head[6..14].try_into().ok()?);
        let stored = u32::from_le_bytes(head[22..26].try_into().ok()?);
        let segments = usize::from(head[26]);
        let lacing = bytes.get(pos + 27..pos + 27 + segments)?;
        let len: usize = lacing.iter().map(|&b| usize::from(b)).sum();
        let end = pos + 27 + segments + len;
        let page = bytes.get(pos..end)?;
        pages.push(OggPage {
            granule,
            lacing,
            body: &page[27 + segments..],
            crc_right: ogg_crc(page) == stored,
        });
        pos = end;
    }
    Some(pages)
}

fn ogg_print(bytes: &[u8], crcs: bool) -> Option<[u8; 32]> {
    let pages = ogg_pages(bytes)?;
    if crcs && !pages.iter().all(|page| page.crc_right) {
        return None;
    }
    // The audio starts on a fresh page after the three header packets
    // (the Vorbis I specification): count packets by their lacing.
    let mut packets = 0;
    let mut hasher = blake3::Hasher::new();
    let mut audio_pages = 0;
    for page in &pages {
        if packets >= 3 {
            hasher.update(&page.granule.to_le_bytes());
            hasher.update(page.body);
            audio_pages += 1;
        } else {
            packets += page.lacing.iter().filter(|&&b| b < 255).count();
        }
    }
    (audio_pages > 0).then(|| *hasher.finalize().as_bytes())
}

/// The atoms of one level: (type, payload start, payload end).
fn atoms(bytes: &[u8], from: usize, to: usize) -> Option<Vec<([u8; 4], usize, usize)>> {
    let mut out = Vec::new();
    let mut pos = from;
    while pos + 8 <= to {
        let size = u32::from_be_bytes(bytes[pos..pos + 4].try_into().ok()?) as usize;
        let name: [u8; 4] = bytes[pos + 4..pos + 8].try_into().ok()?;
        let (header, size) = match size {
            0 => (8, to - pos),
            1 => {
                let large = u64::from_be_bytes(bytes.get(pos + 8..pos + 16)?.try_into().ok()?);
                (16, usize::try_from(large).ok()?)
            }
            n => (8, n),
        };
        if size < header || pos + size > to {
            return None;
        }
        out.push((name, pos + header, pos + size));
        pos += size;
    }
    (pos == to).then_some(out)
}

/// Every chunk offset under `moov`, through its tracks' sample tables.
fn chunk_offsets(bytes: &[u8], from: usize, to: usize, out: &mut Vec<u64>) -> Option<()> {
    for (name, start, end) in atoms(bytes, from, to)? {
        match &name {
            b"trak" | b"mdia" | b"minf" | b"stbl" => chunk_offsets(bytes, start, end, out)?,
            b"stco" | b"co64" => {
                let count = u32::from_be_bytes(bytes.get(start + 4..start + 8)?.try_into().ok()?);
                let wide = &name == b"co64";
                let step = if wide { 8 } else { 4 };
                for i in 0..count as usize {
                    let at = start + 8 + i * step;
                    let value = if wide {
                        u64::from_be_bytes(bytes.get(at..at + 8)?.try_into().ok()?)
                    } else {
                        u64::from(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
                    };
                    out.push(value);
                }
            }
            _ => {}
        }
    }
    Some(())
}

fn m4a_print(bytes: &[u8]) -> Option<[u8; 32]> {
    let top = atoms(bytes, 0, bytes.len())?;
    let mut hasher = blake3::Hasher::new();
    let mut first_mdat = None;
    let mut offsets = Vec::new();
    for (name, start, end) in &top {
        match name {
            b"mdat" => {
                first_mdat.get_or_insert(*start);
                hasher.update(&bytes[*start..*end]);
            }
            b"moov" => chunk_offsets(bytes, *start, *end, &mut offsets)?,
            _ => {}
        }
    }
    let first = first_mdat? as u64;
    for offset in offsets {
        // An offset before the audio is a broken table.
        hasher.update(&offset.checked_sub(first)?.to_le_bytes());
    }
    Some(*hasher.finalize().as_bytes())
}
