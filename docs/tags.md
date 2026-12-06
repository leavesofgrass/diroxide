# Editing music tags

This guide covers Edit tags: changing the title, artist, album and other tags of music files. It says which files it takes, what protects a file while its tags are written, how the form reads, how several files are written at once, where the old file goes, how Undo works, and what a broken write leaves behind.

The short version: a tag write never writes into your file. diroxide makes a copy beside it, writes the tags into the copy, reads the copy back and checks it, and only then puts the copy in the file's place. The old file goes to the trash last. Nothing is written until you answer a question that starts on No, and with several files it is all or nothing.

What this guide says comes from the design and from the tests that check each sentence. Nothing here had been heard on a screen reader or read on a Braille display when it was written. The tests use small music files that they make themselves. No real song from a real encoder, and no Linux or macOS machine, has been tried. If your experience differs, that is a finding.

## What it takes

Edit tags offers four kinds of file, chosen by what is inside the file, not by its name:

- MP3 with an ID3 version 2 tag, or with no tag yet. An ID3 version 1 tag beside it is changed too.
- FLAC with Vorbis comments, or with no tag.
- Ogg Vorbis.
- M4A, and M4B, which are MPEG-4 audio.

Everything else is refused before the form opens, in words that start with the file's name:

- "song.wav: this kind's tags not written."
- "song.ogg is over 256 MB; not written." The cap is 256 MB for Ogg and M4A, and 2 GB for MP3 and FLAC.
- "song.mp3 is read-only; not written."
- "notes.mp3 is not audio read here."
- "song.ogg looks damaged; not written."
- "song.mp3 has an APE tag; not written." An MP3 with an APE tag is refused because writing it could damage the audio.
- "song.flac has ID3 in front; not written."
- "song.mp3: no room here for a copy." The folder must have room for a second copy of the file.
- "song.mp3: other names keep the old tags." The file is known to have two or more names, such as a hard link. A write would change only one of them, so it is refused. The reason falls after the first 40 cells when the file's name is long.

Only the files on this computer can be edited: "Edit tags: files on this computer only". Only text tags are edited. Cover pictures stay as they are, and the sound itself is never changed: the check compares the audio before and after.

## What can change, and what protects it

A tag write replaces your file under its own name with a new, checked copy. That is the only way to be sure a write cut short cannot leave a broken song. So the question before the write matters, and it starts on No.

What protects you, in the order it happens:

1. Nothing is written while you fill in the form. When you choose the write row, every value that will change is listed first, one row for each, before you are asked.
2. The question starts on No. Nothing is copied or written before your Yes.
3. The copy is made beside the file and written into, never the original. It is read back, and its tags, its sound facts and a fingerprint of its audio must match what was asked.
4. The original is renamed aside, the copy is renamed into its place, and only then does the old file go to the trash. At no moment is the only good copy at risk.
5. One Undo puts the old file back.

What is not protected:

- A place with no trash keeps the old file under another name and says so. You remove it yourself.
- If the trash is emptied before you undo, the old file is gone and Undo cannot bring it back.
- If the program ends between the two renames, both files exist. [A leftover from a broken write](#a-leftover-from-a-broken-write) says what to do.

## Edit tags

Edit tags is in the File menu and in the palette. It has no key of its own, and the menu offers it only in a folder you can write to. It acts on the marked files, or on the focused file when nothing is marked. You can give it a key in `keymap.toml` ([Customizing keys](customizing-keys.md)).

1. Choose Edit tags. You hear "Reading tags of song.mp3", or the count of files when several are marked. Cancel in the Jobs list stops the reading.
2. If an earlier write left something beside a file, that is said first, and that file is not offered. See [A leftover from a broken write](#a-leftover-from-a-broken-write).
3. A file that cannot take tags says why, as above. If none can: "No file here takes tags this way."
4. The form opens as a list. Its name says the file, how many of its fields are filled, and the kind of tag: "Tags of song.mp3: 3 filled, ID3 version 2". For several files: "Tags of 2 files: ID3 version 2".
5. Each row is one field, its label first: "Title: Example Song", "Album artist: empty". The fields are Title, Artist, Album, Album artist, Track, Disc, Year, Genre and Comment.
6. Enter on a field opens a text field with the present value. Type the new value and press Enter. Escape leaves the field as it was. An empty value empties the tag. The row then says "Track: 3 of 12, changed".
7. The last row writes. It says "Write: no tag changed yet" until you change something, and then how much: "Write 2 tags to 1 file". Enter on it lists what will be written and asks.
8. Escape on the form says "Nothing written."

### What the fields take

- Title, Artist, Album, Album artist, Genre and Comment take any text without a line break or other control character.
- Track and Disc take a number, or a number and a total: `3`, `3 of 12` or `3/12`. The number cannot be zero, and the total cannot be less than the number. A value that does not fit says only the rule, and the field stays open: "Track takes a number, or 3 of 12", "Disc takes a number, or 1 of 2".
- Year takes four digits: "Year takes four digits, as 2026". A month and day the tag already had stay with the new year.

An ID3 version 1 tag keeps less than the main tag. When a value is longer than it keeps, you hear a note after the row: "Cut to 30 bytes in ID3 version 1". The main tag keeps the whole value.

### Several files at once

Mark the files first. A field on which they differ says "Title: several values". A value you type is written to every file. The write row counts the tags and the files: "Write 3 tags to 2 files".

Only values that change are written. A field you retype with the value every file already holds changes nothing.

## The write

Enter on the write row lists what will be written, one row for each changed field. For one file: "Title: New Title, was Example Song". For several, the file first: "a.mp3, title: Same, was First". Before these rows you may hear a note about a file. "song.mp3 may have other names." is said when diroxide could not read how many names the file has, as for a symbolic link on Windows. "song.mp3: 2 streams are not kept." is said on Windows for a file with alternate streams, and says "1 stream is not kept." for one. Then the question, which starts on No: "Write 2 tags to 1 file? No is the default. y or n". No or Escape says "Nothing written yet."

After Yes:

1. You hear "Writing tags to song.mp3". Every file is copied and written into off to the side, and checked. Cancel in the Jobs list stops this between files, never inside one.
2. When every file is checked, the swaps run as one job: each original renamed aside, each copy renamed into its place, each old file to the trash.
3. The result is said in one piece: "Wrote 3 tags to 2 files." and then where the old files went.

### All or nothing

With several files, the swaps happen only when every file has been written and checked.

- If any file is refused, or you cancel, nothing is swapped. You hear "Tags not written: 1 file refused." and then each refusal, its file first. Or "Tag write cancelled; nothing swapped."
- The copies already made go to the trash: "The staged copy goes to the trash." or "2 staged copies go to the trash." Where there is no trash, each copy stays and is named: "a.mp3.diro-tags.tmp: left by a tag write".
- If the swap job stops partway, you hear which file: "Tag write stopped at b.mp3." and the name of what is left beside that file and each file after it. Files swapped whole before it stay changed.

The copies of a refused or cancelled write go to the trash as a job of their own. Undo does not bring them back. It says "Nothing undone: tag copies stay in trash", and the next Ctrl+Z reaches the job before it. diroxide knows these copies by their names, so this holds after a restart too. A copy you trashed by hand stays in the trash the same way. The trash browser still restores it. This is only for the copies of a write that did not happen. The Undo of a good write is described below and still puts the old file back.

### What a copy keeps

What the copy keeps of the original, by system:

- On Unix, the copy is made with the original's mode from the start, so it is never more open. Then it takes the owner and group, then the full mode. Extended attributes are not copied.
- On Windows, the read-only flag and the creation time are kept. The owner, a hand-set access list, alternate streams (the internet mark among them) and the hidden flag are not kept.
- On every system, the modified time becomes the time of the write.
- On a Mac, the creation time is not set.

If the copy cannot take the original's rights, or its owner and group (the owner only on Unix), nothing is written. You hear "song.mp3: rights not kept; not written." or "song.mp3: owner not kept; not written." With several files, that file is refused and the swaps do not run, as above.

## Where the old file goes

The old file goes to the trash, last. After a write of one file you hear "Old file to the trash: song.mp3". After several: "The old files are in the trash." Restore it from the trash as you would any file: [Volumes and the trash](volumes-trash.md) says how the trash works on each system.

In a place with no trash, the old file is kept beside the new one under a numbered name, and you hear "Old file kept: song.mp3.diro-old-1". diroxide never deletes it for you.

## Undo

Ctrl+Z undoes a tag write as one step, with the last file first. You hear "Undid tag write: 2 items are back". The old file comes back under its name, and the new one goes to the trash.

- Undo works for the session that did the write. After a restart, diroxide's own undo puts the old file back under its name and keeps the newer copy beside it. It says so: "Undid tag write: 2 items are back" and then "Newer copy kept: a.mp3.diro-tags.tmp".
- If the trash was emptied, Undo says "song.mp3: old file gone; nothing undone." and changes nothing.

## A leftover from a broken write

If the program ends in the middle of a swap, a file can be left beside your song. Two names mean a tag write was cut short:

- `song.mp3.diro-old-1`: the old file, renamed aside.
- `song.mp3.diro-tags.tmp`: a copy that was written but not put in place.

diroxide does not look for these when it starts. It looks when you open Edit tags on that file, and says first: "song.mp3.diro-old-1: left by a tag write", then "song.mp3: no write until that is gone." That file is refused until the leftover is gone. Look at both files, keep the one you want under the name you want, and remove the other yourself.

## Limits

- Only MP3, FLAC, Ogg Vorbis and M4A are offered. Other kinds, WAV among them, are refused.
- Cover pictures and other image tags are not edited.
- Only files on this computer.
- Cancel is checked between files, not partway through one file's write.
- An undo of a write that stopped partway undoes only the files that were swapped whole. What was left beside the file that stopped is named in the result, not undone.
- A file with a leftover beside it is refused until the leftover is gone.
- Real music files from real encoders, FLAC, Ogg and M4A files in the app, a real crash between the two renames, the real trash, and Linux and macOS were not tried.
- Nothing about how the form, the write listing or the questions read on a Braille display has been heard yet.

## See also

- [Operations and undo](operations.md)
- [Volumes and the trash](volumes-trash.md)
- [The details view](details.md), which shows a file's tags
- [Customizing keys](customizing-keys.md)
- [Known limits](known-limits.md)
- [The documentation index](README.md)
