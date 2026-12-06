//! The alpha 6 fixtures (R36's section 7.2): what the owner's check of
//! the folder tree, saved tasks, extended attributes and a rename by a
//! details field reads, with plain names, fixed bytes and fixed modified
//! times, nothing downloaded and no hostile or accented name on the disk.
//! Alpha 5's and alpha 4's fixtures stay as they are and are reused.
//!
//! - `tree/work`: `readme.txt`; `2026/q3/notes.txt`;
//!   `2026/q3/drafts/a.txt`; `archive/old.txt`: four files, three levels
//!   of folders below `work`;
//! - `hot/tidy-names.toml`, beside alpha 4's `scans.toml`: a rename task
//!   with one rule over the set's `rename` folder, started by hand;
//! - `xattr/f1.txt`, with one item of twelve bytes written through the
//!   product's own provider: the stream `note` on Windows, `user.note`
//!   elsewhere. Where the drive holds none, the file is made without it
//!   and the printed line says step 7 is skipped;
//! - `dated`: four small JPEGs, each with its own date taken, and
//!   `no-date.png`, a picture with none, for step 9.

use std::path::{MAIN_SEPARATOR, Path};

use anyhow::Result;
use diroxide_core::Place;
use diroxide_vfs::{OpContext, Registry};

use super::{Value, ifd, jpeg_of, len32, make_folder, set_time, utc, with_exif, write_file};
use crate::sample::png;

/// The files of `tree/work`, by their parts below `work`.
pub const TREE: [&[&str]; 4] = [
    &["readme.txt"],
    &["2026", "q3", "notes.txt"],
    &["2026", "q3", "drafts", "a.txt"],
    &["archive", "old.txt"],
];

/// The rename task's file name, beside `scans.toml` in `hot`.
pub const TIDY_FILE: &str = "tidy-names.toml";

/// The text of `xattr/f1.txt` itself.
pub const F1_TEXT: &[u8] = b"A file with one extended item, for step 7.\n";

/// The extended item's value: twelve bytes of text.
pub const NOTE_VALUE: &[u8; 12] = b"Crow on wire";

/// The extended item's name: a stream on Windows, an attribute in the
/// `user` space elsewhere.
pub fn note_name() -> &'static str {
    if cfg!(windows) { "note" } else { "user.note" }
}

/// The pictures of `dated`, each with its date taken as Exif writes it.
pub const DATED: [(&str, &str, [u8; 3]); 4] = [
    ("picture-1.jpg", "2026:05:01 10:15:00", [40, 60, 90]),
    ("picture-2.jpg", "2026:06:14 16:40:00", [90, 40, 30]),
    ("picture-3.jpg", "2026:07:04 21:05:00", [30, 90, 50]),
    ("picture-4.jpg", "2026:08:22 07:30:00", [70, 70, 20]),
];

/// The picture of `dated` with no date taken.
pub const NO_DATE: &str = "no-date.png";

/// What the alpha 6 part of the set made that its lines must say.
pub struct Made6 {
    /// Whether `xattr/f1.txt` carries its item.
    pub note: Note,
}

/// The outcome of the extended item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Note {
    /// Written through the provider.
    Written,
    /// Not written, and why, in the provider's words.
    LeftOut(String),
}

// ---------------------------------------------------------------------
// tree

/// Writes `tree/work`.
fn tree(folder: &Path) -> Result<()> {
    let work = folder.join("work");
    let start = utc(11, 2, 9, 0);
    for (n, parts) in TREE.iter().enumerate() {
        let file = parts
            .iter()
            .fold(work.clone(), |path, part| path.join(part));
        if let Some(parent) = file.parent() {
            make_folder(parent)?;
        }
        let name = parts.last().copied().unwrap_or_default();
        let minutes = u64::try_from(n).unwrap_or(0) * 60;
        write_file(
            &file,
            format!("{name}, in the folder tree's demo.\n").as_bytes(),
            start + std::time::Duration::from_secs(minutes),
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------
// the rename task

/// The rename task's file, its folder given: one pass with one rule that
/// makes the names lower case, started by hand.
pub fn tidy_names_task(here: &Path) -> String {
    format!(
        "# The demo's rename task (cargo xtask demo-tools): the names in\n\
         # rename made lower case. Copy this file into the tasks folder\n\
         # of diro's config folder. It runs only when started.\n\
         name = \"tidy-names\"\n\
         about = \"Names in rename made lower case.\"\n\
         kind = \"rename\"\n\
         here = '{}'\n\
         \n\
         [trigger]\n\
         kind = \"manual\"\n\
         \n\
         [[rename.pass]]\n\
         [[rename.pass.rule]]\n\
         kind = \"case\"\n\
         form = \"lower\"\n",
        here.display()
    )
}

// ---------------------------------------------------------------------
// xattr

/// The place of a local path.
fn place_of(path: &Path) -> Result<Place, String> {
    let text = path.display().to_string();
    Place::parse(&text).map_err(|e| format!("{text} could not be read as a place: {e}"))
}

/// Writes the item through the product's own provider, after asking
/// whether the place can hold one.
fn write_note(file: &Path) -> Result<(), String> {
    let place = place_of(file)?;
    let registry = Registry::with_local();
    let provider = registry.resolve(&place).map_err(|e| e.to_string())?;
    if !provider.capabilities(&place).extended_attributes {
        return Err("this drive holds none".to_owned());
    }
    let extended = provider
        .as_extended()
        .ok_or_else(|| "this drive holds none".to_owned())?;
    extended
        .write_extended(&place, note_name(), NOTE_VALUE, &OpContext::new())
        .map_err(|e| e.to_string())
}

/// The item's bytes as the product's provider reads them back; the
/// tests' proof that the write took.
#[cfg(test)]
pub fn read_note(file: &Path) -> Result<Vec<u8>, String> {
    let place = place_of(file)?;
    let registry = Registry::with_local();
    let provider = registry.resolve(&place).map_err(|e| e.to_string())?;
    let extended = provider
        .as_extended()
        .ok_or_else(|| "this drive holds none".to_owned())?;
    extended
        .read_extended(&place, note_name(), 1024, &OpContext::new())
        .map_err(|e| e.to_string())
}

/// Writes `xattr/f1.txt` and its item; the file's time is set last, so
/// the item's write does not change it.
pub fn xattr(folder: &Path) -> Result<Note> {
    make_folder(folder)?;
    let file = folder.join("f1.txt");
    let time = utc(11, 2, 10, 0);
    write_file(&file, F1_TEXT, time)?;
    let note = match write_note(&file) {
        Ok(()) => Note::Written,
        Err(why) => Note::LeftOut(why),
    };
    set_time(&file, time)?;
    Ok(note)
}

// ---------------------------------------------------------------------
// dated

/// A picture's Exif block, a big-endian TIFF holding its date taken and
/// nothing else.
pub fn dated_exif(taken: &'static str) -> Vec<u8> {
    let first = |exif_at: u32| vec![(0x8769, Value::Long(exif_at))];
    let exif = vec![(0x9003, Value::Ascii(taken))];
    let exif_at = 8 + len32(ifd(8, &first(0)).len());
    let mut tiff = b"MM\x00\x2a\x00\x00\x00\x08".to_vec();
    tiff.extend_from_slice(&ifd(8, &first(exif_at)));
    tiff.extend_from_slice(&ifd(exif_at, &exif));
    tiff
}

/// A small picture of one color with a darker band across it.
fn small_picture(color: [u8; 3]) -> image::RgbImage {
    image::RgbImage::from_fn(64, 48, |_, y| {
        if (20..28).contains(&y) {
            image::Rgb(color.map(|c| c / 2))
        } else {
            image::Rgb(color)
        }
    })
}

/// Writes the four dated JPEGs and the PNG with no date.
fn dated(folder: &Path) -> Result<()> {
    make_folder(folder)?;
    for (n, (name, taken, color)) in DATED.iter().enumerate() {
        let jpeg = jpeg_of(&small_picture(*color))?;
        let day = 3 + u8::try_from(n).unwrap_or(0);
        write_file(
            &folder.join(name),
            &with_exif(&jpeg, &dated_exif(taken)),
            utc(11, day, 12, 0),
        )?;
    }
    write_file(
        &folder.join(NO_DATE),
        &png(48, 48, [60, 60, 60]),
        utc(11, 7, 12, 0),
    )
}

// ---------------------------------------------------------------------
// the whole alpha 6 part

/// Writes every alpha 6 fixture into the demo folder; `hot` must exist.
pub fn build(demo: &Path) -> Result<Made6> {
    tree(&demo.join("tree"))?;
    write_file(
        &demo.join("hot").join(TIDY_FILE),
        tidy_names_task(&demo.join("rename")).as_bytes(),
        utc(11, 2, 9, 30),
    )?;
    let note = xattr(&demo.join("xattr"))?;
    dated(&demo.join("dated"))?;
    Ok(Made6 { note })
}

/// The folder the two task files are copied into, beside diro, in the
/// system's form: `config\tasks` on Windows.
pub fn tasks_folder() -> String {
    format!("config{MAIN_SEPARATOR}tasks")
}

// ---------------------------------------------------------------------
// the lines and the steps

/// Step 0's line: the terminal, on the tree's folder and the other side
/// of `sync`.
pub fn tui_line(folder: &Path) -> String {
    format!(
        "diro --tui --portable {} {}",
        folder.join("tree").join("work").display(),
        folder.join("sync").join("there").display()
    )
}

/// Step 1's line: the window, on the same two folders.
pub fn gui_line(folder: &Path) -> String {
    format!(
        "diro --portable {} {}",
        folder.join("tree").join("work").display(),
        folder.join("sync").join("there").display()
    )
}

/// Step 6's three shell lines: the list, the dry run, the schedule.
pub const SHELL_LINES: [&str; 3] = [
    "diro task list --portable",
    "diro task run photos-to-nas --dry-run --portable",
    "diro task schedule photos-to-nas --portable",
];

/// The level the tree says for `work`: the drive's top is level 1, and
/// each folder below it one more.
pub fn work_level(folder: &Path) -> usize {
    let below = folder
        .components()
        .filter(|part| matches!(part, std::path::Component::Normal(_)))
        .count();
    below + 3
}

/// The owner's steps for the alpha 6 check (R36 section 7.1, steps 0 to
/// 11), one plain line each: `{PATH}` the demo folder, `{TUI}` and
/// `{GUI}` the lines of [`tui_line`] and [`gui_line`], `{LIST}`, `{DRY}`
/// and `{SCHEDULE}` the [`SHELL_LINES`], `{TASKS}` the tasks folder, and
/// `{L4}` to `{L7}` the tree's levels from `work` down. The words are the
/// lanes' as built (their records in the wave's folder, read against the
/// code); where a count depends on the set, the words around it are
/// quoted and the number is said in plain text.
const STEPS: &[&str] = &[
    "The alpha 6 check, about 40 minutes, steps 0 to 11, in two sittings.",
    "First sitting: steps 0 to 6. Second sitting: steps 7 to 11.",
    "NVDA for every step; JAWS for 0, 1, 4, 7 and 10; Narrator for step 1 only.",
    "The Mantis for steps 0, 4, 7, 8 and 10.",
    "Each line in quotes is what to hear; a different line is a finding.",
    "",
    "Nothing here starts anything risky:",
    "Every question starts on No.",
    "A task shows its plan before it runs, and its run undoes in one Ctrl+Z.",
    "A saved script changes nothing unless it is started with its run switch.",
    "A tag write keeps the old file in the trash.",
    "\"Delete for good\" is heard and then left with Escape.",
    "Nothing is posted, and no phone is touched, unless you choose step 11.",
    "",
    "First copy {PATH}\\hot\\scans.toml and {PATH}\\hot\\tidy-names.toml",
    "into the {TASKS} folder beside diro. Step 4's \"3 saved\" needs both.",
    "",
    "Step 0, the folder tree, in a terminal. Start: {TUI}",
    "The View menu, Folder tree: \"Folder tree on, shared by both panels\".",
    "Tab to it: \"work, level {L4}, expanded, 2 folders\".",
    "Down: \"2026, level {L5}, collapsed\".",
    "Right: \"2026, level {L5}, expanded, 1 folder\", said once.",
    "Right again moves to its child: \"q3, level {L6}, collapsed\".",
    "Right: \"q3, level {L6}, expanded, 1 folder\". Right: \"drafts, level {L7}, collapsed\".",
    "Right on drafts: \"drafts, level {L7}, no folders inside\".",
    "Enter: the panel goes to drafts with its usual line; the focus stays in the tree.",
    "Left: the parent, \"q3, level {L6}, expanded, 1 folder\". Left: \"q3, level {L6}, collapsed\".",
    "The View menu, Folder tree again: \"Folder tree off.\"",
    "Listen for: the level always after the name; a changed row said once.",
    "",
    "Step 1, the folder tree, in the window. Start: {GUI}",
    "Ctrl+Shift+E: \"Folder tree on, shared by both panels\", then the rows of step 0.",
    "Tab goes left panel, tree, right panel; Shift+Tab goes back.",
    "Walk it with NVDA, JAWS and Narrator, by ear and on the Mantis.",
    "Not built yet: the window gives the tree as a list whose rows say their level.",
    "Settings, Folder tree read as, changes nothing in the window yet.",
    "So question 148, list or the system's tree, waits for a later check.",
    "",
    "Step 2, copy into a tree folder. In work, mark readme.txt.",
    "Tab to the tree, Down, Right, Right to q3, then F5.",
    "The question starts \"Copy 1 item to q3,\" on No.",
    "Escape: nothing is copied, and the focus is back on q3 in the tree.",
    "",
    "Step 3, save a synchronize as a task. Go to {PATH}\\sync\\here in the left panel.",
    "The palette, Compare folders, Enter on \"By size and time, within 2 seconds\".",
    "In the result, Synchronize, then choose \"Update the other panel\".",
    "In the plan, Save as task: \"Task name for this plan, empty\".",
    "Type photos-to-nas, Enter, then choose \"These folders\".",
    "Hear: \"Saved task Photos to nas.\" Escape closes the plan; nothing ran.",
    "",
    "Step 4, the Tasks list. Tools menu, Tasks: \"Tasks: 3 saved, newest Photos to nas\".",
    "Rows, in name order: \"Photos to nas, synchronize, update there\",",
    "\"Scans, watched folder, off\", \"Tidy names, rename, 1 rule\".",
    "Enter on Photos to nas, Dry run: \"Task Photos to nas: dry run, 2 changes\",",
    "the two rows, then \"Nothing was changed.\"",
    "Enter on it again, Run: \"Replaces files. Approve Photos to nas?\", on No. y.",
    "Hear: \"Task Photos to nas finished: 2 done\". Ctrl+Z puts both sides back.",
    "Runs: a row like \"Today, 10:02 AM, 2 done, 0 failed\", with your run's time.",
    "",
    "Step 5, save as script. In Tasks, Enter on Photos to nas, Save as script.",
    "Choose \"A PowerShell script\". Type photos-to-nas.ps1 as its name.",
    "Hear: \"Script saved: photos-to-nas.ps1, 2 steps\", then its folder.",
    "In PowerShell, in that folder: powershell -NoProfile -File photos-to-nas.ps1",
    "It lists two steps and ends \"Dry run: 2 steps, nothing changed.\"",
    "The same line with -Run at its end: \"Done: 2 steps.\"",
    "Listen for: every path read as a whole, no step that removes anything.",
    "",
    "Step 6, tasks from a shell, in the folder of diro. The three lines:",
    "{LIST}: the three rows of step 4; Scans says \"Scans, watched folder\".",
    "{DRY}: the plan, ending \"Nothing was changed.\"",
    "{SCHEDULE}: a Task Scheduler command, then \"Nothing is scheduled by diroxide.\"",
    "",
    "Step 7, extended attributes. In {PATH}\\xattr, on f1.txt, File menu, Extended attributes.",
    "Hear: \"Streams of f1.txt: 1\", and the row \"note, text, 12 bytes\".",
    "Enter on the row, Edit value, type a few words, Enter: \"Changed note on f1.txt.\"",
    "Ctrl+Z: \"Undid attribute edit: 1 item is back\".",
    "Add attribute: type second, Enter, a value, Enter: \"Added second to f1.txt.\"",
    "On second, Remove attribute: \"Remove second from f1.txt?\", on No.",
    "Escape: \"second was not removed.\" From the brief, not yet built.",
    "On a downloaded file of your own, Zone.Identifier is a stream row; Escape leaves it.",
    "",
    "Step 8, tags. In {PATH}\\music, on song.mp3, File menu, Edit tags.",
    "Hear a line that starts \"Tags of song.mp3:\".",
    "Change the title to Crow song. The plan's row: \"Title: Crow song, was Example Song\".",
    "That row is from the brief, not yet built; today it reads \"Tag title: Crow song, was Example Song\".",
    "\"Write 1 tag to 1 file?\", on No. y.",
    "Hear: \"Wrote 1 tag to 1 file.\", then \"Old file to the trash: song.mp3\".",
    "Ctrl+Z puts the old file back.",
    "",
    "Step 9, rename by a details field. In {PATH}\\dated, mark all 5, F2.",
    "Hear: \"Batch rename, 5 files\". Add a rule, Template.",
    "From the placeholder list choose {meta:image.taken_second}, the date and time taken.",
    "Hear \"Reading details\" with its count, then the count line once.",
    "Rows show the dates. no-date.png is a problem row: \"Problem, no value for\".",
    "Skip problems, read the count line, then Escape: \"Nothing renamed.\"",
    "",
    "Step 10, duplicates by a link. In {PATH}\\dups, the palette, Find duplicates, Find now.",
    "Choose copies to keep, Keep the oldest, then the actions.",
    "\"Replace the marked with hard links\": \"Link 4 copies to the ones kept?\", on No. y.",
    "Hear: \"Linked 4 copies, 44 KB freed\". Ctrl+Z brings the four copies back.",
    "Find duplicates again, Keep the oldest again, then the actions.",
    "\"Delete the marked for good\": \"Delete 4 files for good?\", on No. y.",
    "The field: \"Type 4 to delete 4 files for good\". Escape: \"Nothing deleted for good.\"",
    "",
    "Step 11, the plugins, each only if you wish.",
    "An ISO of {PATH}\\flat\\work into the other panel: a plan that starts \"Make ISO image:\".",
    "Its last line starts \"Image written and read back\". Enter on the new file browses it.",
    "A gist of one small file: \"Gist posted: secret, 1 file\".",
    "A phone, if one is at hand: Ctrl+G, the row \"Site, Pixel 7, plugged in\", your model's name.",
    "Locked: \"Unlock the phone and allow file transfer\" until it is unlocked.",
    "",
    "Listening notes:",
    "A row that changes on a key is said once.",
    "The set has no accented name: try \"Plain letters for accented ones\" on a file of yours.",
    "The questions' shared tail, \"No is the default. y or n\", runs past 40 cells: question 163.",
];

/// The alpha 6 steps' text for the demo folder.
pub fn steps_text(folder: &Path) -> String {
    let level = work_level(folder);
    let mut text = String::new();
    for line in STEPS {
        let line = line
            .replace("{TUI}", &tui_line(folder))
            .replace("{GUI}", &gui_line(folder))
            .replace("{LIST}", SHELL_LINES[0])
            .replace("{DRY}", SHELL_LINES[1])
            .replace("{SCHEDULE}", SHELL_LINES[2])
            .replace("{TASKS}", &tasks_folder())
            .replace("{L4}", &level.to_string())
            .replace("{L5}", &(level + 1).to_string())
            .replace("{L6}", &(level + 2).to_string())
            .replace("{L7}", &(level + 3).to_string())
            .replace("{PATH}", &folder.display().to_string());
        text.push_str(&line);
        text.push('\n');
    }
    text
}

/// A fixture's whole line when it replaces the size line: the item that
/// could not be written.
pub fn line(name: &str, made: &Made6) -> Option<String> {
    match (name, &made.note) {
        ("xattr", Note::LeftOut(why)) => {
            Some(format!("xattr, not written: {why}; step 7 is skipped"))
        }
        _ => None,
    }
}

/// What a fixture's line adds after its size, if anything.
pub fn note(name: &str, made: &Made6) -> Option<String> {
    match name {
        "xattr" if made.note == Note::Written => Some(format!(
            "f1.txt holds {}, 12 bytes, for step 7",
            note_name()
        )),
        "dated" => Some("4 pictures with a date taken, 1 with none".to_owned()),
        "hot" => Some(format!(
            "copy scans.toml and {TIDY_FILE} into {} beside diro",
            tasks_folder()
        )),
        _ => None,
    }
}
