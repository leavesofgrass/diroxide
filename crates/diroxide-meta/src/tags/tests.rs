//! The tag write's tests, over files made from fixed bytes in each test's
//! own temporary folder (spike S4's fixtures): never a file of the
//! owner's, nothing decoded, nothing played.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use diroxide_core::{ConflictAnswer, ErrorAction, JobId, Place};
use diroxide_ops::{Conflict, Engine, FakeProvider, ItemError, JobControl, JobProgress, JobSink};
use diroxide_vfs::Registry;

use super::*;

fn cells(line: &str) -> usize {
    line.chars().count()
}

// ---------------------------------------------------------------------
// Fixtures from fixed bytes.

const FRAME_BYTES: usize = 417;
const SONG_FRAMES: usize = 462;
const RATE: u32 = 44_100;
const SECONDS: u64 = 12;

/// An ID3 version 2.3 tag of text frames.
fn id3v23(text: &[(&str, &str)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (id, value) in text {
        body.extend_from_slice(id.as_bytes());
        body.extend_from_slice(&u32::try_from(value.len() + 1).unwrap().to_be_bytes());
        body.extend_from_slice(&[0, 0, 0]);
        body.extend_from_slice(value.as_bytes());
    }
    let size = u32::try_from(body.len()).unwrap();
    let mut out = b"ID3\x03\x00\x00".to_vec();
    out.extend_from_slice(&[
        ((size >> 21) & 0x7F) as u8,
        ((size >> 14) & 0x7F) as u8,
        ((size >> 7) & 0x7F) as u8,
        (size & 0x7F) as u8,
    ]);
    out.extend_from_slice(&body);
    out
}

/// Silent MPEG-1 Layer III frames at 128 kbps and 44.1 kHz, as the demo
/// set makes them.
fn frames(count: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(count * FRAME_BYTES);
    for _ in 0..count {
        out.extend_from_slice(&[0xFF, 0xFB, 0x90, 0x00]);
        out.extend(std::iter::repeat_n(0u8, FRAME_BYTES - 4));
    }
    out
}

/// The same bytes as the demo set's `music/song.mp3`, a placeholder name
/// for its artist.
fn song_mp3() -> Vec<u8> {
    let mut out = id3v23(&[
        ("TIT2", "Example Song"),
        ("TPE1", "Ada Example"),
        ("TALB", "Example Album"),
    ]);
    out.extend(frames(SONG_FRAMES));
    out
}

/// An ID3 version 1 tag.
fn id3v1(title: &str) -> Vec<u8> {
    let field = |s: &str, n: usize| {
        let mut v = s.as_bytes().to_vec();
        v.resize(n, 0);
        v
    };
    let mut out = b"TAG".to_vec();
    out.extend(field(title, 30));
    out.extend(field("Ada Example", 30));
    out.extend(field("Example Album", 30));
    out.extend(field("2026", 4));
    out.extend(field("", 30));
    out.push(255);
    out
}

/// An APE version 2 tag, footer only.
fn ape(items: &[(&str, &str)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (key, value) in items {
        body.extend_from_slice(&u32::try_from(value.len()).unwrap().to_le_bytes());
        body.extend_from_slice(&0u32.to_le_bytes());
        body.extend_from_slice(key.as_bytes());
        body.push(0);
        body.extend_from_slice(value.as_bytes());
    }
    let mut out = body.clone();
    out.extend_from_slice(b"APETAGEX");
    out.extend_from_slice(&2000u32.to_le_bytes());
    out.extend_from_slice(&u32::try_from(body.len() + 32).unwrap().to_le_bytes());
    out.extend_from_slice(&u32::try_from(items.len()).unwrap().to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&[0; 8]);
    out
}

/// A fixed pattern standing in for coded audio; never decoded.
fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(31).wrapping_add(seed) ^ ((i >> 8) as u8))
        .collect()
}

fn flac_block(kind: u8, last: bool, content: &[u8]) -> Vec<u8> {
    let len = u32::try_from(content.len()).unwrap();
    let mut out = vec![kind | if last { 0x80 } else { 0 }];
    out.extend_from_slice(&len.to_be_bytes()[1..]);
    out.extend_from_slice(content);
    out
}

fn vorbis_comment_body(items: &[(&str, &str)]) -> Vec<u8> {
    let vendor = "fixture";
    let mut out = Vec::new();
    out.extend_from_slice(&u32::try_from(vendor.len()).unwrap().to_le_bytes());
    out.extend_from_slice(vendor.as_bytes());
    out.extend_from_slice(&u32::try_from(items.len()).unwrap().to_le_bytes());
    for (key, value) in items {
        let item = format!("{key}={value}");
        out.extend_from_slice(&u32::try_from(item.len()).unwrap().to_le_bytes());
        out.extend_from_slice(item.as_bytes());
    }
    out
}

/// A FLAC of twelve seconds: STREAMINFO, Vorbis comments when given, then
/// a pattern for frames.
fn flac(tags: Option<&[(&str, &str)]>) -> Vec<u8> {
    let mut info = Vec::new();
    info.extend_from_slice(&4096u16.to_be_bytes());
    info.extend_from_slice(&4096u16.to_be_bytes());
    info.extend_from_slice(&[0; 6]);
    let packed: u64 =
        (u64::from(RATE) << 44) | (1 << 41) | (15 << 36) | (u64::from(RATE) * SECONDS);
    info.extend_from_slice(&packed.to_be_bytes());
    info.extend_from_slice(&[0; 16]);
    let mut out = b"fLaC".to_vec();
    match tags {
        Some(items) => {
            out.extend(flac_block(0, false, &info));
            out.extend(flac_block(4, true, &vorbis_comment_body(items)));
        }
        None => out.extend(flac_block(0, true, &info)),
    }
    out.extend(pattern(96_000, 3));
    out
}

fn ogg_page(kind: u8, granule: u64, seq: u32, packets: &[&[u8]]) -> Vec<u8> {
    let mut lacing = Vec::new();
    let mut body = Vec::new();
    for packet in packets {
        let mut left = packet.len();
        while left >= 255 {
            lacing.push(255u8);
            left -= 255;
        }
        lacing.push(u8::try_from(left).unwrap());
        body.extend_from_slice(packet);
    }
    let mut page = b"OggS".to_vec();
    page.push(0);
    page.push(kind);
    page.extend_from_slice(&granule.to_le_bytes());
    page.extend_from_slice(&0x5349_4B45u32.to_le_bytes());
    page.extend_from_slice(&seq.to_le_bytes());
    page.extend_from_slice(&[0; 4]);
    page.push(u8::try_from(lacing.len()).unwrap());
    page.extend_from_slice(&lacing);
    page.extend_from_slice(&body);
    let crc = kind::ogg_crc(&page);
    page[22..26].copy_from_slice(&crc.to_le_bytes());
    page
}

/// An Ogg Vorbis stream of twelve seconds: the three header packets, then
/// four audio pages.
fn ogg(tags: &[(&str, &str)]) -> Vec<u8> {
    let mut ident = vec![1u8];
    ident.extend_from_slice(b"vorbis");
    ident.extend_from_slice(&0u32.to_le_bytes());
    ident.push(2);
    ident.extend_from_slice(&RATE.to_le_bytes());
    ident.extend_from_slice(&0i32.to_le_bytes());
    ident.extend_from_slice(&128_000i32.to_le_bytes());
    ident.extend_from_slice(&0i32.to_le_bytes());
    ident.push(0xB8);
    ident.push(1);
    let mut comment = vec![3u8];
    comment.extend_from_slice(b"vorbis");
    comment.extend(vorbis_comment_body(tags));
    comment.push(1);
    let mut setup = vec![5u8];
    setup.extend_from_slice(b"vorbis");
    setup.extend(pattern(40, 7));
    let mut out = ogg_page(2, 0, 0, &[&ident]);
    out.extend(ogg_page(0, 0, 1, &[&comment, &setup]));
    let total = u64::from(RATE) * SECONDS;
    let pages = 4;
    for i in 0..pages {
        let granule = total * (i as u64 + 1) / pages as u64;
        let kind = if i + 1 == pages { 4 } else { 0 };
        let mut body = pattern(4000, i as u8);
        body[0] &= 0xFE;
        out.extend(ogg_page(
            kind,
            granule,
            u32::try_from(i + 2).unwrap(),
            &[&body],
        ));
    }
    out
}

fn atom(name: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = u32::try_from(payload.len() + 8)
        .unwrap()
        .to_be_bytes()
        .to_vec();
    out.extend_from_slice(name);
    out.extend_from_slice(payload);
    out
}

fn be(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

fn moov(chunk_offset: u32, samples: u32) -> Vec<u8> {
    let mut mvhd = be(&[0, 0, 0, 1000, 12_000, 0x0001_0000]);
    mvhd.extend_from_slice(&[0x01, 0x00]);
    mvhd.extend_from_slice(&[0; 10]);
    let unity = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];
    mvhd.extend(be(&unity));
    mvhd.extend_from_slice(&[0; 24]);
    mvhd.extend(be(&[2]));
    let mut mdhd = be(&[0, 0, 0, RATE, RATE * 12]);
    mdhd.extend_from_slice(&[0x55, 0xC4, 0, 0]);
    let mut hdlr = be(&[0, 0]);
    hdlr.extend_from_slice(b"soun");
    hdlr.extend_from_slice(&[0; 13]);
    let mut mp4a = vec![0u8; 6];
    mp4a.extend_from_slice(&[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 16, 0, 0, 0, 0]);
    mp4a.extend(be(&[RATE << 16]));
    let mut stsd = be(&[0, 1]);
    stsd.extend(atom(b"mp4a", &mp4a));
    let stbl = [
        atom(b"stsd", &stsd),
        atom(b"stts", &be(&[0, 1, samples, 1024])),
        atom(b"stsc", &be(&[0, 1, 1, samples, 1])),
        atom(b"stco", &be(&[0, 1, chunk_offset])),
    ]
    .concat();
    let minf = atom(b"stbl", &stbl);
    let mdia = [
        atom(b"mdhd", &mdhd),
        atom(b"hdlr", &hdlr),
        atom(b"minf", &minf),
    ]
    .concat();
    let trak = atom(b"mdia", &mdia);
    let inner = [atom(b"mvhd", &mvhd), atom(b"trak", &trak)].concat();
    atom(b"moov", &inner)
}

/// An M4A of twelve seconds with no tag: `ftyp`, `moov` before `mdat`,
/// so a tag added must move the audio and its chunk offset.
fn m4a() -> Vec<u8> {
    let mut ftyp = b"M4A ".to_vec();
    ftyp.extend(be(&[0]));
    ftyp.extend_from_slice(b"M4A isom");
    let ftyp = atom(b"ftyp", &ftyp);
    let samples = u32::try_from(u64::from(RATE) * SECONDS / 1024).unwrap();
    let head = ftyp.len() + moov(0, samples).len() + 8;
    let mut out = ftyp;
    out.extend(moov(u32::try_from(head).unwrap(), samples));
    out.extend(atom(b"mdat", &pattern(96_000, 5)));
    out
}

/// A WAV header and a little silence: a kind not offered.
fn wav() -> Vec<u8> {
    let data = vec![0u8; 4410 * 4];
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&u32::try_from(36 + data.len()).unwrap().to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 4).to_le_bytes());
    out.extend_from_slice(&4u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&u32::try_from(data.len()).unwrap().to_le_bytes());
    out.extend(data);
    out
}

fn put(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, bytes).unwrap();
    path
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn change(field: TagField, value: &str) -> (TagField, Option<String>) {
    (field, Some(value.to_owned()))
}

// ---------------------------------------------------------------------
// The four kinds.

#[test]
fn each_offered_kind_is_written_into_a_checked_copy_and_the_original_never_changes() {
    let dir = tempfile::tempdir().unwrap();
    let cases: Vec<(&str, Vec<u8>, &str, &str)> = vec![
        ("song.mp3", song_mp3(), "ID3 version 2", "MPEG audio"),
        (
            "song.flac",
            flac(Some(&[("TITLE", "Untitled"), ("ARTIST", "Nobody")])),
            "Vorbis comments",
            "FLAC",
        ),
        (
            "song.ogg",
            ogg(&[("TITLE", "Untitled")]),
            "Vorbis comments",
            "Ogg Vorbis",
        ),
        ("song.m4a", m4a(), "MP4", "MPEG-4 audio"),
    ];
    for (name, bytes, kind, audio) in cases {
        let path = put(dir.path(), name, &bytes);
        let tags = read_tags(&path).unwrap();
        assert_eq!(tags.kind, kind, "{name}");
        assert_eq!(tags.audio, audio, "{name}");
        assert_eq!(tags.fields.len(), 9);
        for row in tags.tag_rows() {
            assert!(cells(&row) <= 40, "{row}");
        }
        let staged = write_tags(
            &path,
            &[
                change(TagField::Title, "Quiet Hours"),
                change(TagField::Artist, "Ada Example"),
                change(TagField::Track, "3/12"),
                change(TagField::Year, "2026"),
            ],
        )
        .unwrap();
        // The original is byte for byte what it was.
        assert_eq!(fs::read(&path).unwrap(), bytes, "{name}");
        assert_eq!(
            staged.staged,
            dir.path().join(format!("{name}.diro-tags.tmp"))
        );
        assert!(staged.changed.contains(&TagField::Title));
        let line = staged.line();
        assert_eq!(line, format!("{name}: tags written and checked."));
        assert!(cells(&line) <= 40, "{line}");
        // The copy reads back as asked, through the form's own reader.
        let back = fs::read(&staged.staged).unwrap();
        let check = put(dir.path(), &format!("check-{name}"), &back);
        let read = read_tags(&check).unwrap();
        assert_eq!(read.kind, kind);
        let rows = read.tag_rows();
        assert_eq!(rows[0], "Title: Quiet Hours", "{name}");
        assert_eq!(rows[1], "Artist: Ada Example", "{name}");
        assert_eq!(rows[4], "Track: 3 of 12", "{name}");
        assert_eq!(rows[6], "Year: 2026", "{name}");
        assert_eq!(read.fields, staged.fields);
        // The audio part is the same, as the kind lets us find it.
        let offered = match name {
            "song.mp3" => OfferedKind::Mp3,
            "song.flac" => OfferedKind::Flac,
            "song.ogg" => OfferedKind::OggVorbis,
            _ => OfferedKind::M4a,
        };
        assert_eq!(
            audio_print(offered, &check, true),
            audio_print(offered, &path, false),
            "{name}"
        );
    }
}

#[test]
fn the_rows_and_the_reader_say_the_same_words() {
    let dir = tempfile::tempdir().unwrap();
    let path = put(dir.path(), "song.mp3", &song_mp3());
    let tags = read_tags(&path).unwrap();
    assert_eq!(
        tags.tag_rows(),
        [
            "Title: Example Song",
            "Artist: Ada Example",
            "Album: Example Album",
            "Album artist: empty",
            "Track: empty",
            "Disc: empty",
            "Year: empty",
            "Genre: empty",
            "Comment: empty",
        ]
    );
    assert_eq!(cells("Title: Example Song"), 19);
    assert_eq!(cells("Album artist: empty"), 19);
    assert_eq!(tags.filled(), 3);
    assert!(tags.has_tag);
    // The reader's own tag kind and audio words.
    let place = Place::parse(&path.display().to_string()).unwrap();
    let entry = diroxide_core::Entry::new("song.mp3", diroxide_core::EntryKind::File);
    let request = crate::ReadRequest::new(&place, &entry);
    let outcomes = crate::Pipeline::builtin().read(
        &LocalProvider::new(),
        &request,
        crate::Cost::Fast,
        &crate::ReadLimits::default(),
        &OpContext::new(),
    );
    let fields = crate::Pipeline::fields(&outcomes);
    let said = fields.iter().find(|f| f.key == "audio.tags").unwrap();
    assert_eq!(said.value, tags.kind);
}

#[test]
fn a_file_with_no_tag_receives_its_kinds_main_tag() {
    let dir = tempfile::tempdir().unwrap();
    for (name, bytes, kind) in [
        ("bare.mp3", frames(SONG_FRAMES), "ID3 version 2"),
        ("bare.flac", flac(None), "Vorbis comments"),
        ("bare.m4a", m4a(), "MP4"),
    ] {
        let path = put(dir.path(), name, &bytes);
        let tags = read_tags(&path).unwrap();
        assert!(!tags.has_tag, "{name}");
        assert_eq!(tags.kind, kind);
        assert_eq!(tags.filled(), 0);
        let staged = write_tags(&path, &[change(TagField::Title, "Quiet Hours")]).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
        let read = read_tags(&staged.staged);
        // The staged name is not an audio name for M4A; read it under one.
        let read = match read {
            Ok(read) => read,
            Err(_) => {
                let back = fs::read(&staged.staged).unwrap();
                read_tags(&put(dir.path(), &format!("check-{name}"), &back)).unwrap()
            }
        };
        assert!(read.has_tag);
        assert_eq!(read.fields[0].1.as_deref(), Some("Quiet Hours"));
    }
}

#[test]
fn id3_version_1_beside_2_gets_the_same_fields_and_the_version_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = song_mp3();
    bytes.extend(id3v1("Example Song"));
    let path = put(dir.path(), "song.mp3", &bytes);
    let tags = read_tags(&path).unwrap();
    assert_eq!(tags.others, ["ID3 version 1"]);
    let long = "A title of more than thirty bytes";
    let note = tags.tag_cut_note(TagField::Title, long).unwrap();
    assert_eq!(note, "Cut to 30 bytes in ID3 version 1");
    assert_eq!(cells(&note), 32);
    assert_eq!(tags.tag_cut_note(TagField::Title, "Short"), None);
    assert_eq!(tags.tag_cut_note(TagField::Track, long), None);
    let staged = write_tags(&path, &[change(TagField::Title, long)]).unwrap();
    let back = fs::read(&staged.staged).unwrap();
    // Version 2.3 kept, not raised to 2.4.
    assert_eq!(&back[..4], b"ID3\x03");
    // Version 1 holds the cut title.
    let tail = &back[back.len() - 128..];
    assert_eq!(&tail[..3], b"TAG");
    assert_eq!(&tail[3..33], &long.as_bytes()[..30]);
}

// ---------------------------------------------------------------------
// Refusals, before the form opens and at the write.

fn refused(path: &Path) -> String {
    read_tags(path).unwrap_err().line()
}

#[test]
fn refusals_start_with_the_files_name_in_the_spikes_words() {
    let dir = tempfile::tempdir().unwrap();
    let d = dir.path();

    let line = refused(&put(d, "song.wav", &wav()));
    assert_eq!(line, "song.wav: this kind's tags not written.");
    assert_eq!(cells(&line), 39);

    let line = refused(&put(d, "notes.mp3", b"just some text, not a song"));
    assert_eq!(line, "notes.mp3 is not audio read here.");
    assert_eq!(cells(&line), 33);

    let mut with_ape = song_mp3();
    with_ape.extend(ape(&[("Title", "Ape title")]));
    let line = refused(&put(d, "ape.mp3", &with_ape));
    assert_eq!(line, "ape.mp3 has an APE tag; not written.");
    assert_eq!(cells("song.mp3 has an APE tag; not written."), 37);

    let mut id3_flac = id3v23(&[("TIT2", "In front")]);
    id3_flac.extend(flac(Some(&[("TITLE", "Untitled")])));
    let line = refused(&put(d, "song.flac", &id3_flac));
    assert_eq!(line, "song.flac has ID3 in front; not written.");
    assert_eq!(cells(&line), 40);

    // Cut in its head: no kind reads it whole.
    let mut cut = ogg(&[("TITLE", "Untitled")]);
    cut.truncate(40);
    let line = refused(&put(d, "song.ogg", &cut));
    assert!(
        line == "song.ogg looks damaged; not written."
            || line == "song.ogg is not audio read here.",
        "{line}"
    );
    assert_eq!(cells("song.ogg looks damaged; not written."), 36);

    let read_only = put(d, "song.mp3", &song_mp3());
    let mut permissions = fs::metadata(&read_only).unwrap().permissions();
    permissions.set_readonly(true);
    fs::set_permissions(&read_only, permissions.clone()).unwrap();
    let line = refused(&read_only);
    assert_eq!(line, "song.mp3 is read-only; not written.");
    assert_eq!(cells(&line), 35);
    // Writable again, so the test's folder can be cleared.
    #[allow(clippy::permissions_set_readonly_false)]
    permissions.set_readonly(false);
    fs::set_permissions(&read_only, permissions).unwrap();

    // The words that need a big file, a full disk or a failed check.
    let name = |why| {
        TagRefused {
            name: "song.mp3".into(),
            why,
        }
        .line()
    };
    let over = TagRefused {
        name: "song.ogg".into(),
        why: TagRefusal::OverCap(OfferedKind::OggVorbis),
    }
    .line();
    assert_eq!(over, "song.ogg is over 256 MB; not written.");
    assert_eq!(cells(&over), 37);
    let over = name(TagRefusal::OverCap(OfferedKind::Mp3));
    assert_eq!(over, "song.mp3 is over 2 GB; not written.");
    assert_eq!(cells(&over), 35);
    let room = name(TagRefusal::NoRoom);
    assert_eq!(room, "song.mp3: no room here for a copy.");
    assert_eq!(cells(&room), 34);
    let failed = name(TagRefusal::FailedCheck);
    assert_eq!(failed, "song.mp3 failed its check; unchanged.");
    assert_eq!(cells(&failed), 37);
    let bad = name(TagRefusal::BadValue(TagField::Track));
    assert_eq!(bad, "song.mp3: Track takes a number, or 3 of 12.");
    assert_eq!(cells(TagField::Track.tag_value_rule()), 32);
    assert_eq!(cells(TagField::Disc.tag_value_rule()), 30);
    assert_eq!(cells(TagField::Year.tag_value_rule()), 31);
    let nothing = name(TagRefusal::NothingChanged);
    assert_eq!(nothing, "song.mp3: no tag changed.");
    assert_eq!(cells(&nothing), 25);
}

#[test]
fn an_ogg_that_reads_as_no_length_is_refused_as_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let mut half = ogg(&[("TITLE", "Untitled")]);
    half.truncate(half.len() / 2);
    let path = put(dir.path(), "half.ogg", &half);
    let line = read_tags(&path).unwrap_err().line();
    assert_eq!(line, "half.ogg looks damaged; not written.");
}

#[test]
fn a_bad_value_or_no_change_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = song_mp3();
    let path = put(dir.path(), "song.mp3", &bytes);
    let bad = write_tags(&path, &[change(TagField::Track, "three")]).unwrap_err();
    assert_eq!(bad.why, TagRefusal::BadValue(TagField::Track));
    let same = write_tags(&path, &[change(TagField::Title, "Example Song")]).unwrap_err();
    assert_eq!(same.why, TagRefusal::NothingChanged);
    assert_eq!(names_in(dir.path()), ["song.mp3"]);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(
        TagField::Track.check_tag_value(Some("3/12")),
        Ok(Some("3 of 12".to_owned()))
    );
    assert_eq!(
        TagField::Year.check_tag_value(Some("26")),
        Err("Year takes four digits, as 2026")
    );
}

#[test]
fn a_copy_that_fails_its_check_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = put(
        dir.path(),
        "song.flac",
        &flac(Some(&[("TITLE", "Untitled")])),
    );
    let file = read_file(&path).unwrap();
    let sound = Sound::of(&file);
    let print = audio_print(OfferedKind::Flac, &path, false).unwrap();
    let fields_now = fields::all(file.primary_tag());
    assert_eq!(
        verify(&path, OfferedKind::Flac, &fields_now, sound, print),
        Ok(fields_now.clone())
    );
    let mut other = fields_now.clone();
    other[0].1 = Some("Not what was asked".into());
    assert_eq!(
        verify(&path, OfferedKind::Flac, &other, sound, print),
        Err(TagRefusal::FailedCheck)
    );
    assert_eq!(
        verify(&path, OfferedKind::Flac, &fields_now, sound, [0; 32]),
        Err(TagRefusal::FailedCheck)
    );
    let mut longer = sound;
    longer.millis += 1;
    assert_eq!(
        verify(&path, OfferedKind::Flac, &fields_now, longer, print),
        Err(TagRefusal::FailedCheck)
    );
}

#[test]
fn a_taken_staged_name_is_never_written_over() {
    let dir = tempfile::tempdir().unwrap();
    let path = put(dir.path(), "song.mp3", &song_mp3());
    put(dir.path(), "song.mp3.diro-tags.tmp", b"someone else's");
    let staged = write_tags(&path, &[change(TagField::Genre, "Ambient")]).unwrap();
    assert_eq!(staged.staged, dir.path().join("song.mp3.diro-tags-2.tmp"));
    assert_eq!(
        fs::read(dir.path().join("song.mp3.diro-tags.tmp")).unwrap(),
        b"someone else's"
    );
}

// ---------------------------------------------------------------------
// What the copy keeps (lane LF2, item 2a).

#[test]
fn a_file_with_other_names_is_refused_before_the_form_and_at_the_write() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = song_mp3();
    let path = put(dir.path(), "song.mp3", &bytes);
    let other = dir.path().join("second.mp3");
    fs::hard_link(&path, &other).unwrap();
    assert_eq!(tag_link_count(&path), Some(2));

    let line = refused(&path);
    assert_eq!(line, "song.mp3: other names keep the old tags.");
    assert_eq!(cells(&line), 40);
    let at_write = write_tags(&path, &[change(TagField::Title, "Crow song")]).unwrap_err();
    assert_eq!(at_write.why, TagRefusal::OtherNames);
    assert_eq!(at_write.line(), line);
    // No staged copy, and both names read as before.
    assert_eq!(names_in(dir.path()), ["second.mp3", "song.mp3"]);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(fs::read(&other).unwrap(), bytes);
    // A longer name pushes the reason past the display's line.
    let long = TagRefused {
        name: "a-much-longer-song-name-here.mp3".into(),
        why: TagRefusal::OtherNames,
    }
    .line();
    assert_eq!(cells(&long), 64);
    // A file with one name is written.
    let lone = put(dir.path(), "lone.mp3", &bytes);
    assert_eq!(tag_link_count(&lone), Some(1));
    assert!(write_tags(&lone, &[change(TagField::Title, "Crow song")]).is_ok());
}

#[test]
fn the_rights_refusals_are_said_in_words() {
    let name = |why| {
        TagRefused {
            name: "song.mp3".into(),
            why,
        }
        .line()
    };
    let rights = name(TagRefusal::RightsNotKept);
    assert_eq!(rights, "song.mp3: rights not kept; not written.");
    assert_eq!(cells(&rights), 39);
    let owner = name(TagRefusal::OwnerNotKept);
    assert_eq!(owner, "song.mp3: owner not kept; not written.");
    assert_eq!(cells(&owner), 38);
}

#[cfg(unix)]
#[test]
fn the_copy_is_never_more_open_than_the_original_and_keeps_its_mode() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = put(dir.path(), "song.mp3", &song_mp3());
    fs::set_permissions(&path, fs::Permissions::from_mode(0o640)).unwrap();
    let original = fs::metadata(&path).unwrap();
    // Right after it is made, before any byte is written.
    let (staged, copy) = make_staged(&path, &original).unwrap();
    drop(copy);
    let made = fs::metadata(&staged).unwrap().permissions().mode() & 0o777;
    assert_eq!(made & !0o640, 0, "made with {made:o}");
    fs::remove_file(&staged).unwrap();
    // The checked copy has the original's mode, owner and group.
    let copy = write_tags(&path, &[change(TagField::Title, "Crow song")]).unwrap();
    let kept = fs::metadata(&copy.staged).unwrap();
    assert_eq!(kept.permissions().mode() & 0o7777, 0o640);
    use std::os::unix::fs::MetadataExt;
    assert_eq!(kept.uid(), original.uid());
    assert_eq!(kept.gid(), original.gid());
}

#[cfg(windows)]
#[test]
fn the_copy_keeps_the_originals_creation_time() {
    let dir = tempfile::tempdir().unwrap();
    let path = put(dir.path(), "song.mp3", &song_mp3());
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_600_000_000);
    {
        use std::os::windows::fs::FileTimesExt;
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        file.set_times(fs::FileTimes::new().set_created(old))
            .unwrap();
    }
    let created = fs::metadata(&path).unwrap().created().unwrap();
    assert_eq!(created, old);
    let copy = write_tags(&path, &[change(TagField::Title, "Crow song")]).unwrap();
    let kept = fs::metadata(&copy.staged).unwrap();
    assert_eq!(kept.created().unwrap(), created);
    assert!(!kept.permissions().readonly());
}

// ---------------------------------------------------------------------
// The swap, through the engine over the fake provider.

struct Quiet;

impl JobSink for Quiet {
    fn progress(&self, _progress: &JobProgress) {}
    fn conflict(&self, _conflict: &Conflict) -> ConflictAnswer {
        ConflictAnswer::skip()
    }
    fn error(&self, _error: &ItemError) -> ErrorAction {
        ErrorAction::Skip
    }
}

fn fake_engine(fake: &FakeProvider) -> Engine {
    let mut registry = Registry::new();
    registry.set_local(Arc::new(fake.clone()));
    Engine::new(Arc::new(registry))
}

/// A path in the test's own empty folder, which the fake provider serves
/// too: the plan's free-name check reads only that folder.
fn local(dir: &Path, text: &str) -> PathBuf {
    dir.join(text)
}

fn staged_at(original: &Path, staged: &Path) -> StagedTags {
    StagedTags {
        original: original.to_owned(),
        staged: staged.to_owned(),
        fields: Vec::new(),
        changed: vec![TagField::Title],
    }
}

#[test]
fn the_swap_renames_aside_then_into_place_and_trashes_last_with_one_undo() {
    let dir = tempfile::tempdir().unwrap();
    let original = local(dir.path(), "song.mp3");
    let staged = local(dir.path(), "song.mp3.diro-tags.tmp");
    let swap = tag_swap_plan(JobId::new(7), &staged_at(&original, &staged), true).unwrap();
    let place = |p: &Path| Place::parse(&p.display().to_string()).unwrap();
    let aside = place(&local(dir.path(), "song.mp3.diro-old-1"));
    assert_eq!(swap.aside, aside);
    assert_eq!(
        swap.plan.steps,
        [
            Step::Rename {
                from: place(&original),
                to: aside.clone()
            },
            Step::Rename {
                from: place(&staged),
                to: place(&original)
            },
            Step::Trash {
                place: aside.clone()
            },
        ]
    );
    assert_eq!(swap.plan.kind, JobKind::EditTags);
    assert_eq!(swap.plan.conflicts, ConflictPolicy::Skip);
    let line = swap.tag_swap_line();
    assert_eq!(line, "Old file to the trash: song.mp3");
    assert_eq!(cells(&line), 31);

    let fake = FakeProvider::new();
    fake.add_file(&place(&original), b"old tags");
    fake.add_file(&place(&staged), b"new tags");
    let engine = fake_engine(&fake);
    let report = engine.run(&swap.plan, &JobControl::new(), &Quiet);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(fake.contents(&place(&original)).unwrap(), b"new tags");
    assert!(!fake.exists(&place(&staged)));
    assert!(!fake.exists(&aside));
    assert_eq!(fake.trashed(), 1);

    // One undo puts the old file back under its name, and the written
    // file in the trash.
    let undo = tag_swap_undo_plan(JobId::new(8), &swap);
    assert_eq!(undo.kind, JobKind::Undo);
    let back = engine.run(&undo, &JobControl::new(), &Quiet);
    assert!(back.failed.is_empty(), "{:?}", back.failed);
    assert_eq!(fake.contents(&place(&original)).unwrap(), b"old tags");
    assert!(!fake.exists(&aside));
    assert!(!fake.exists(&place(&staged)));
    assert!(fake.in_trash(&place(&staged)));

    // The engine's own undo of the record does it too, since undo.rs
    // restores a place a move filled before it reverses the moves (lane
    // P6B, merged after lane RT wrote this test to fail on that day).
    // The app uses it when the session no longer holds the swap; where
    // it leaves the written copy is lane GA's test (ruling R33).
    let fake = FakeProvider::new();
    fake.add_file(&place(&original), b"old tags");
    fake.add_file(&place(&staged), b"new tags");
    let engine = fake_engine(&fake);
    let report = engine.run(&swap.plan, &JobControl::new(), &Quiet);
    let generic = engine.plan_undo(&report.undo, JobId::new(9)).unwrap();
    engine.run(&generic, &JobControl::new(), &Quiet);
    // The old tags are back under the name.
    let generic_restores = fake.contents(&place(&original)).as_deref() == Some(&b"old tags"[..]);
    assert!(generic_restores, "the engine's undo restores a tag write");
}

#[test]
fn an_undo_after_the_trash_was_emptied_says_so_and_changes_nothing() {
    use diroxide_vfs::TrashBin;
    let dir = tempfile::tempdir().unwrap();
    let original = local(dir.path(), "song.mp3");
    let staged = local(dir.path(), "song.mp3.diro-tags.tmp");
    let swap = tag_swap_plan(JobId::new(5), &staged_at(&original, &staged), true).unwrap();
    let place = |p: &Path| Place::parse(&p.display().to_string()).unwrap();
    let fake = FakeProvider::new();
    fake.add_file(&place(&original), b"old tags");
    fake.add_file(&place(&staged), b"new tags");
    let engine = fake_engine(&fake);
    let report = engine.run(&swap.plan, &JobControl::new(), &Quiet);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(swap.tag_undo_refused(&report), None);
    // The owner empties the fake trash.
    let bin = fake.trash_list();
    let ctx = OpContext::new();
    let mut items = Vec::new();
    bin.list(&ctx, &mut |batch| {
        items.extend(batch);
        std::ops::ControlFlow::Continue(())
    })
    .unwrap();
    assert_eq!(items.len(), 1);
    for item in &items {
        bin.purge(item, &ctx).unwrap();
    }
    assert_eq!(fake.trashed(), 0);
    let undo = tag_swap_undo_plan(JobId::new(6), &swap);
    let back = engine.run(&undo, &JobControl::new(), &Quiet);
    assert!(back.stopped);
    let line = swap.tag_undo_refused(&back).unwrap();
    assert_eq!(line, "song.mp3: old file gone; nothing undone.");
    assert_eq!(cells(&line), 40);
    // Nothing changed: the written file keeps the name.
    assert_eq!(fake.contents(&place(&original)).unwrap(), b"new tags");
    assert!(!fake.exists(&place(&staged)));
}

#[test]
fn without_a_trash_the_undo_renames_back_and_keeps_both() {
    let dir = tempfile::tempdir().unwrap();
    let original = local(dir.path(), "song.mp3");
    let staged = local(dir.path(), "song.mp3.diro-tags.tmp");
    let swap = tag_swap_plan(JobId::new(3), &staged_at(&original, &staged), false).unwrap();
    let place = |p: &Path| Place::parse(&p.display().to_string()).unwrap();
    let fake = FakeProvider::new();
    fake.add_file(&place(&original), b"old tags");
    fake.add_file(&place(&staged), b"new tags");
    let engine = fake_engine(&fake);
    let report = engine.run(&swap.plan, &JobControl::new(), &Quiet);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(fake.contents(&swap.aside).unwrap(), b"old tags");
    assert_eq!(fake.trashed(), 0);
    let undo = tag_swap_undo_plan(JobId::new(4), &swap);
    assert_eq!(undo.steps.len(), 2);
    let back = engine.run(&undo, &JobControl::new(), &Quiet);
    assert!(back.failed.is_empty(), "{:?}", back.failed);
    assert_eq!(fake.contents(&place(&original)).unwrap(), b"old tags");
    assert_eq!(fake.contents(&place(&staged)).unwrap(), b"new tags");
}

#[test]
fn where_there_is_no_trash_the_old_file_is_kept_and_the_plan_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let original = put(dir.path(), "song.mp3", b"old");
    put(dir.path(), "song.mp3.diro-old-1", b"an earlier one");
    let staged = put(dir.path(), "song.mp3.diro-tags.tmp", b"new");
    let swap = tag_swap_plan(JobId::new(1), &staged_at(&original, &staged), false).unwrap();
    assert_eq!(swap.plan.steps.len(), 2);
    assert!(!swap.trashed);
    let line = swap.tag_swap_line();
    assert_eq!(line, "Old file kept: song.mp3.diro-old-2");
    assert_eq!(cells(&line), 34);
}

#[test]
fn leftovers_of_a_tag_write_are_known_by_name() {
    assert_eq!(
        tag_leftover("song.mp3.diro-old-1"),
        Some(TagLeftover::Old {
            of: "song.mp3".into()
        })
    );
    assert_eq!(
        tag_leftover("song.mp3.diro-tags.tmp"),
        Some(TagLeftover::Copy {
            of: "song.mp3".into()
        })
    );
    assert_eq!(
        tag_leftover("song.mp3.diro-tags-12.tmp"),
        Some(TagLeftover::Copy {
            of: "song.mp3".into()
        })
    );
    assert_eq!(tag_leftover("song.mp3"), None);
    assert_eq!(tag_leftover("song.mp3.diro-old-x"), None);
    assert_eq!(tag_leftover(".diro-old-1"), None);
    let leftover = tag_leftover("song.mp3.diro-old-1").unwrap();
    let line = leftover.tag_leftover_line("song.mp3.diro-old-1");
    assert_eq!(line, "song.mp3.diro-old-1: left by a tag write");
    assert_eq!(cells(&line), 40);
    assert_eq!(staged_tag_name("a.mp3", 1), "a.mp3.diro-tags.tmp");
    assert_eq!(staged_tag_name("a.mp3", 2), "a.mp3.diro-tags-2.tmp");
    assert_eq!(old_tag_name("a.mp3", 3), "a.mp3.diro-old-3");
}
