# Archives

This guide covers archives: opening one like a folder, copying files out of it, unpacking, packing a selection into a new archive, testing, passwords, split archives, the RAR and other formats that 7-Zip reads, deleting, renaming and making folders inside a zip, adding files to a zip, the limits that protect you, and the `diro archive` command.

What this guide says about the dialogs and the spoken lines comes from their design and from the tests that check each sentence. Nothing in alpha 1 had been heard on a screen reader when this guide was written, because the listening tests come after the build, so every "you should hear" line is what diroxide is built to say. If your experience differs, that is a finding.

## What diroxide reads and writes

- Read and write: zip, 7z, tar, tar.gz (also `.tgz`), tar.xz (also `.txz`) and xz, which holds one file.
- Read only: a single file compressed with gzip, such as `notes.txt.gz`, opens as an archive of one member. diroxide does not pack to `.gz`.
- Zip: zip64 archives are read. Passwords are AES-256 when diroxide writes one. Archives that use the old ZipCrypto password are read, with a warning.
- 7z: solid archives, and archives with encrypted names, are read. diroxide writes 7z with AES-256 and encrypted names.
- A split archive, such as `backup.7z.001` with its parts beside it, opens as one archive. See [split and join](split-join.md).
- Disk images: an ISO image and the virtual disk formats (VHD, VHDX, VDI, VMDK and QCOW2) open like archives, through the disk image plugin, an optional component. [Disk images](disk-images.md) says what opens and how. Without the plugin, an image opens through 7-Zip when it is installed, and otherwise Enter says "ISO needs the disk plugin or 7-Zip".
- Read only, through 7-Zip: RAR, CAB, ARJ, LZH, RPM, cpio and ar, a spanned zip set (`.z01`, `.z02`) and a disk image no plugin takes. diroxide reads these and never writes them. [Formats read through 7-Zip](#formats-read-through-7-zip) below says how.
- Not read: bzip2 or Zstandard compression on its own, and lzip. diroxide says why in words, for example "it uses Zstandard compression, which is not supported". [Known limits](known-limits.md) lists them.

The format comes from the file's first bytes, not only its name. A zip named `data.dat` opens as a zip. When the bytes and the name disagree, the title says which format it found: "a.zip, 7z archive, in D:\docs". Open as archive opens a file by its bytes even when its name says nothing. It is in the File menu under Archive (Alt+F, then A, then O) and in the palette, and it has no key of its own.

## Opening and leaving an archive

Enter or Right on an archive opens it in the panel. Nothing is extracted to browse: diroxide reads the list of members and opens each file only when you ask.

- The title puts the kind first: "course.zip, archive, in D:\docs". Inside a folder of the archive it is "week1, in course.zip, left panel", the folder, where it is, then which panel. The window title says "week1, in course.zip - diroxide". For an archive inside an archive: "inner.zip, archive, in course.zip". For a split set: "backup.7z.001, archive of 12 parts".
- The status line says what opened, with the archive's size: "Opened course.zip: 10 items, 1.8 KB." Entering a folder inside says "week1, 3 items, in course.zip".
- Left, Backspace and Alt+Up go up one folder. At the top of the archive they go back to the folder that holds it, with the cursor on the archive, so Right enters it again.
- The path of a member is written with an exclamation mark: `course.zip!week1/a.txt`. `diro ls`, `diro archive list` and the other subcommands take it.

A tar.gz, a tar.xz and a solid 7z can only be read from the start, so listing a big one takes time, and diroxide keeps the list for the session. It does not yet say how far it has read. Opening one member of such an archive on its own may mean reading a lot first, so diroxide asks: "Read 3.2 GB first to open note.txt? No is the default. y or n". The size that triggers it is the `archives.ask_read_ahead_mib` setting.

## What a row says

A member's row says its name first, then what it is, then its size, and its position last, like any row: "notes.txt, text file, 3 KB, 5 of 10". A folder says "week1, folder, 3 items, 1 of 10". Anything unusual comes right after the name, so a long name cannot push it past the 40th character:

- "secret.docx, locked, Word, 40 KB": the member needs a password.
- "report.txt, name needs care, text, 1 KB": the name has a control character, ends in a space, is a Windows device name such as `CON`, or holds `.zip!`. The details line says which.
- "latest, link to v2, not followed": a link inside the archive. diroxide lists it and never follows it.
- "README, case clash with readme, text": two names that differ only by case. On a drive that ignores case they would collide.
- "a.txt, appears twice, last copy shown": the archive holds two members with one name. The last one wins, as it does for most programs.

Junk that archive tools add, such as `__MACOSX` folders and `._` files, is marked hidden. A name that would leave the archive, such as `../x`, is never listed as a member. When you unpack, it is named and skipped: "Skipped ../x: name leaves the archive."

## Changing an archive

A zip can be changed in two ways. Delete, Rename and Make folder work inside it: see [Editing inside a zip](#editing-inside-a-zip). Copy, Move and Paste add files to it: see [Adding files to a zip](#adding-files-to-a-zip). Every other change is refused: any change to a 7z, a tar or an archive that 7-Zip reads, and Cut and Duplicate inside any archive. The answer is "Archives are read only here. Use Pack to make a new one."

To change a 7z or a tar, pack a new one.

## Copy a file out

Mark members and press F5 with the other panel on a folder. diroxide unpacks them, reading the archive once, so copying five thousand files out of a tar.gz is one pass. The question is the unpack question: "Unpack 4 members into out? No is the default. y or n". The job says "Unpack finished: 4 done." F5 out of an archive always uses the default unpack settings, which are the ones the Unpack dialog starts with below. There is no "copy with options" yet. To choose the settings, use Unpack.

Ctrl+Z undoes it: the files diroxide made go to the trash.

To view a member without copying it, press F3 on it. The title names both: "notes.txt, in course.zip". [The viewer](viewer.md) has the rest.

## Unpack

Unpack writes the members of the focused archive to the other panel's folder. It is Alt+F9 in the graphical interface (GUI). In a terminal it is File, Archive, Unpack (F9 or Alt+F, then A, then U), or the palette. On an archive that is not open it unpacks all of it. Inside an open archive, mark members first and it unpacks those.

The dialog is a list. Its first row says what will happen and runs it on Enter: "Unpack hostile.zip into out". Every other row is "label: value", and Enter changes the row:

- "Where:" the other panel's folder.
- "Folder:" whether diroxide makes a folder named after the archive: "made when several items are at the top", "always made" or "never made". The default keeps anything from scattering into the folder you chose, and does not make `name/name/` when there is one top folder.
- "Paths:" "kept", or "names only, folders left out". Names only makes clashes likely, so it asks before it replaces anything.
- "When a name is taken:" ask, skip it, replace it (the old one to the trash), keep both, rename the new one, or replace it if newer. Undo can bring a replaced file back.
- "Links:" "left out, each one said" or "safe ones restored".

Enter on the first row makes the plan ("Planning the unpack"). The plan lists its rows under the question, which starts on No: "Unpack 4 members into out? No is the default. y or n". The rows say the room: "Writes 118 files, 40 MB. 12 GB free on D:." If the job needs more room than there is, the row becomes a refusal, "Needs 40 GB, only 12 GB free on D:.", and nothing is written. When members are locked: "Password: asked for 3 locked members".

An unpack is one pass over the archive, in the archive's own order, so a solid 7z is read block by block and a tar.xz of five thousand files is read once. The result puts problems first: "Unpack finished: 2 done, 1 skipped." Each skipped member has a line, the name first. Ctrl+Z undoes an unpack: the files it made go to the trash.

- "Skipped ../escape.txt: name leaves the archive."
- "Skipped latest: link not followed." A link in an archive is not made unless "Links: safe ones restored" is chosen. Then it is made only if it stays inside the folder you unpack to and the drive can hold links; otherwise the line says "link leaves the archive" or "this drive holds no links".
- "Skipped, link not followed: a-very-long-name.txt." A long name moves to the end so the reason stays in the first 40 characters.
- "Renamed 3 names: unsafe characters." The drive could not hold the name, so diroxide changed it.
- A device or other special entry is not unpacked: "device or special entry, not unpacked".
- "file and folder share the name, folder kept", when two members need one name.

diroxide never writes outside the destination. An archive that holds a link and then a file written through that link cannot send the file anywhere else, because links are made last and only when they stay inside. A member's modified time is kept, and a folder's is set after its contents. Permissions are made safe: no set-id or sticky bit, no write for the group or others, and run only where the owner has it. Owners recorded in the archive are never applied.

Not an archive: on a file that is not one, Unpack says "Not an archive. Unpack needs an archive file."

## Pack

Pack makes a new archive from the marked rows, or the focused row, in the other panel's folder. It is Alt+F5 in the GUI. In a terminal it is File, Archive, Pack (F9 or Alt+F, then A, then P), or the palette. It never changes an existing archive: it writes under a temporary name, tests the result, and only then gives it its name. A cancel, or a failed test, leaves any older file of that name untouched.

The dialog is a list. The first row says what will happen and runs it on Enter: "Pack 2 items into demo.zip". The other rows, in order:

- "Name: demo.zip". Enter opens a field. The name starts as the folder's name, or the single item's. Changing the extension changes the format.
- "Format: zip". Enter opens the choices: zip (the default, because everyone can open it), 7z, tar, tar.gz, tar.xz and xz, which takes one file only.
- "Level: normal (6 of 9)". The levels are fastest, fast, normal, maximum and ultra, each said with its number. A tar has none.
- "Where: the other panel, D:\backup".
- "Password: none (zip names stay visible)". Enter asks for one. A zip password is always AES-256 ("Password: AES-256 (zip names visible)"). For a 7z it says "Password: AES-256". For a tar or an xz: "Password: not for tar; use 7z".
- "Hide names: not for zip". For a 7z with a password, "Hide names: on" is the default, so the member names are encrypted too. Without a password: "Hide names: needs a password".
- "Solid: not for zip". For a 7z, "Solid: on" is how it gets small, at the price of reading a block to open one file. "Solid: off" reads each file alone.
- "Test after packing: on". The new archive is read back and every checksum is checked.

A row that does not apply stays in the list and says why, so you never have to guess what is missing.

The password is asked in a masked prompt, twice: "New password for demo.7z (hidden):", then "Same password again for demo.7z". Two that differ get "The two passwords differ. Nothing was changed. Try again." and an empty one "A password cannot be empty." When they match: "Password set. It is kept only for this pack." Escape in the prompt says "No password set." There is no way to recover a forgotten password.

Enter on the first row makes the plan ("Planning the pack") and asks the question, starting on No: "Pack 2 items into demo.zip? No is the default. y or n". The plan lists its rows under it: the format and level ("Format: zip, level normal (6 of 9)"), where it goes, the password, the solid choice, "Reads 300 files, 48 MB. 12 GB free on D:." (the room is shown and does not stop you), "Paths: relative to their folder", "Owner names: left out" for a tar (a tar usually records who owns each file, and diroxide leaves that out), and "Test after packing: on". Packing one file to an xz under a name that is not the file's name plus `.xz` adds "Unpacks as one: xz keeps no name", because an xz holds no file name and takes it from the archive.

The job says "Pack started: 2 items into demo.zip". The progress line is the job engine's: "Packing: counting, 120 so far" first, then "Packing 30 percent, 2 minutes left". Say Status (Ctrl+D) adds the detail: "12 of 300 items, 1.2 of 4.0 GB, 48 MB a second". The end puts the result and the check in one line: "Pack finished: 2 done. Checked 2 of 2 entries, all good." Ctrl+Z puts the new archive in the trash.

Packing to an existing name asks the usual question about a taken name. The old archive goes to the trash if you choose to replace it.

## Test an archive

Test archive reads every member and checks every checksum, and writes nothing. It is Alt+Shift+F9 in the GUI; in a terminal File, Archive, Test archive (Alt+F, then A, then T), or the palette. It has no dialog. On a file that is not an archive it says "Not an archive. Test archive needs an archive file."

- "Test started: demo.zip", then "Archive is sound: 2 members."
- "2 members damaged: first is week1/a.txt". The result list names every damaged member.
- A locked archive asks for its password. With none, the test says what it could not check: "Not checked: 3 of 4 members."
- A 7z cannot tell a wrong password from damaged data, so it says both.

Pack runs the same test on its own result, which is where "Checked 2 of 2 entries, all good." comes from.

## Passwords

- When the prompt comes depends on the archive. A zip lists without asking, because zip does not hide names. The prompt comes when you press F3 or F5 on a locked member. A 7z with encrypted names cannot be listed at all without the password, so it asks when you open it: "Could not open a.7z: a password is needed. Enter the password and try again."
- The prompt names its purpose and hides what you type: "Password for course.zip (hidden):". It never reads your typing back. By default it shows an asterisk for each key, which proves a key registered; the `secret_echo` setting can make it silent, and `secret_show_toggle` starts the field with the text shown, which anyone near can read.
- A wrong password gets up to three tries. Each retry is a question starting on No: "Wrong password for course.zip. Try again? No is the default. y or n". For a 7z: "Wrong password for a.7z, or damaged data. Try again? No is the default. y or n". Escape or no skips the locked members and says so: "No password given. Skipped 10 members of course.zip." After three wrong tries: "Gave up on course.zip after 3 wrong passwords. Skipped."
- An archive with ZipCrypto, the old zip password, is read, with a warning: "Weak encryption in a.zip (ZipCrypto)." diroxide never writes it.
- One password serves a whole job, and diroxide forgets it when the job ends. Leaving a locked 7z makes diroxide forget its password, and entering it again asks again. A password is never written to the log, the jobs list, a script or the undo record, and it is never taken on a command line. [Privacy](privacy.md) has more.

## Formats read through 7-Zip

RAR, CAB, ARJ, LZH, RPM, cpio and ar archives, a spanned zip set, and a disk image that no disk plugin takes are read by the 7-Zip program. diroxide starts it for each job with a list of arguments, never through a shell. These archives open like any other, read only.

- The title says so: "Backup.rar, read with 7-Zip, in D:\docs". The format still comes from the file's first bytes, not only its name.
- diroxide never writes them. Delete, rename and make folder inside one say "RAR is read only in diroxide", and Pack never offers RAR.
- Any 7-Zip lists an archive and reads one member at a time. Unpacking to disk needs 7-Zip 25.01 or later, which fixed two bugs in how older versions make links. With an older one, the archive still opens, a line after the opening says "7-Zip 24.08 is too old: needs 25.01", and an unpack says "Could not unpack Backup.rar: 7-Zip 24.08 is too old: needs 25.01."
- Without 7-Zip, opening says "Could not open Backup.rar: it needs 7-Zip. Get it from Manage optional components, then try again." An unpack or an edit says the format first: "RAR needs 7-Zip: not installed", then the same way to get it. The components list asks before it fetches anything, and for RAR it adds that diroxide never writes the format. [Optional components](components.md) says how to get 7-Zip on each system.
- These archives are read one member at a time, and a solid one can only be read from its start, so the question "Read 3.2 GB first to open note.txt? No is the default. y or n" applies.
- A password goes to 7-Zip on its standard input, from the masked prompt, and never on a command line or in a log. That road was tested with 7-Zip's own formats. A locked RAR 5 was not tried.
- Every limit of [the section below](#limits-and-the-questions-they-ask) applies. A member's link is never followed, and an unpack's staging folder is checked: "it was refused: 7-Zip made a link in the staging folder".

What goes wrong is said after "Could not open Backup.rar:":

- "it needs a 7-Zip that reads RAR": the 7-Zip found is a reduced one, such as 7za, which reads no RAR.
- "it is damaged: 7-Zip found damaged data".
- "7-Zip stopped with exit code 2", or "7-Zip stopped unexpectedly".
- "it needs 7-Zip 25.01; 24.08 is too old", when unpacking needs the newer program.

A 7-Zip that hangs is stopped by a time limit, and the words say so: "7-Zip took longer than 300 seconds and was stopped".

## Editing inside a zip

Delete, Rename and Make folder work inside an open zip. A zip cannot be changed in place, so each one rewrites the whole archive: it writes a new zip beside the old one, tests it, and only then sends the old one to the trash and gives the new one the old name. If anything fails or you cancel, the old archive is untouched.

Open the zip, focus a member, and use the usual keys: Delete for Delete, F2 for Rename, F7 for Make folder. The File menu lists them too, inside a zip: Make folder (M), Rename (R), Move to trash (T) and Delete for good (G), each with its key beside it. The Edit menu shows Paste (P), which adds files to the zip. Duplicate stays hidden there, and so do Cut and Move in the Edit menu. A zip opened by its bytes with Open as archive, such as a `.docx`, is not a zip by its name, so its menus stay hidden there while the keys still work. A 7z, a tar and an archive read through 7-Zip hide every change and keep the read-only sentence. [Settings](settings.md#menus-and-banks) says how the menus decide what to show.

### The question and its rows

Each one asks first, and the question starts on No: "Remove notes.txt from course.zip? No is the default. y or n". The others are "Rename a.txt in course.zip?", "Make folder drafts in course.zip?", and for a mix or a bigger change "Remove 2 members from course.zip?" or "Change 3 members of course.zip?". The rows under the question say the change again, then what it costs and what it loses:

- The cost: "Rewrites all of course.zip: 1.2 GB". Every byte of the zip is written again, so a big zip takes time. A 1.2 GB zip of made content took about 52 seconds to rewrite, and a zip of 1,000 small members under a second.
- "Removes 52 members in all", when removing a folder takes its members with it.
- "Zip comments and extra fields are lost".
- "Compression redone: stored stays stored". A member kept stored stays stored and in its place, so an EPUB's or an OpenDocument file's first member, which a reader needs, stays valid. The order of members is kept, and a link stays a link.
- "Password: asked once, kept for the job", for a locked zip. "ZipCrypto members become AES-256" says the old weak encryption is not written again.
- What is dropped because it could not be kept safe: "Older copies of 1 name are dropped", "1 file under a folder's name dropped", "2 special entries dropped", "3 unsafe names dropped".
- Where the old copy goes: "Old copy: to the trash, Undo restores", or "Old copy: not kept, no trash here".

A locked zip asks for its password once, in the masked prompt: "Password for locked.zip (hidden):". The password reads the locked members, and it is forgotten when the job ends. Each file stays as it was: a locked one is locked again with the same password, and a plain one stays plain. A link that was locked is written unlocked, and a row says so: "Locked links are written unlocked".

### What you hear after

- "Removed notes.txt from course.zip", "Renamed a.txt in course.zip" or "Made folder drafts in course.zip".
- The check of the new zip: "Checked 998 of 998 entries, all good."
- "Old copy of course.zip is in the trash", or "Old copy of course.zip was not kept" where there is no trash.

Ctrl+Z undoes it: "Undid zip change: the old copy is back". The new archive is moved aside first, the old copy comes back under its name, and the new one goes to the trash, so nothing is lost either way.

### What is refused

Each refusal is said whole, before anything is written:

- "Zip only: 7z and tar are not rewritten".
- "Nested archives are not rewritten": a zip inside another archive.
- "Split archives are not rewritten".
- "Nothing to change in course.zip".
- "nope.txt is not in course.zip".
- "WEEK1 is in course.zip already": a name that differs only by case counts as taken.
- "../x is not a safe name in course.zip".
- "x.bin cannot be read, so course.zip stays as it is".
- "Needs 1.2 GB, only 300 MB free on D:."

If the rewrite fails while it runs, the old zip stays as it was, and the line says why: "Could not replace course.zip: another program has it open", "Could not change course.zip: it changed since it was listed", "course.zip is unchanged", or after Escape, "Cancelled: course.zip is unchanged".

## Adding files to a zip

Copy, Move and Paste add files and folders to a zip that is already there. The zip is written again in full, tested, and only then put in place of the old one, as for [editing inside a zip](#editing-inside-a-zip).

1. Open the zip in one panel, and go to the folder in it where the files should go.
2. In the other panel, mark the files, or put the cursor on one.
3. Press F5 to copy or F6 to move. Copy to and Move to work as well, with a place inside a zip typed as the destination. So does Paste, Ctrl+V, in the panel that shows the zip, after Copy or Cut in another folder.
4. Answer the questions about names that are taken, if there are any.
5. Read the rows, then answer the last question.

Files from another archive can be copied into a zip, but not moved. From search results only Copy works. The files of a flat view all go into the one folder, and the first row says so: "All into one folder: folders not kept".

### When a name is taken

Each taken name is asked before anything is written. The choices are Skip this one, Skip all that exist, Replace this one, Replace all that exist, Keep both, Keep both for all, and Cancel the job. Keep both shows the numbered name it will use, such as "Keep both: notes (2).txt". Escape skips the one asked. Cancel the job stops everything: "Nothing was added to course.zip".

### The question before it starts

It is always asked, whatever your settings say about confirming a copy, and it starts on No: "Copy new.txt into course.zip? No is the default. y or n". The rows under it say:

- The cost: "Rewrites all of course.zip: 1.2 GB".
- What goes in, and where: "Adds 3 files, 24 KB", "Into folder week1", "Replaces 1 file in the zip", "Skips 2 files: name taken".
- For a Move: "Sources removed after the zip is tested".
- Where the old zip goes: "Old copy: to the trash, Undo restores", or that it is not kept.

When the change could not be undone, the first row says so. "No Undo: sources removed for good" means that a file you are moving is in a place with no trash, such as a network folder. A second row then says "Sources: removed for good, no trash". "No Undo: old copy is not kept" means that the old zip will not be in the trash, because its place has none or because your settings keep no replaced files.

When the zip holds a locked file, its password is asked once and the new files are locked with it. A row says so: "New files locked with the zip's password".

### What a Move removes, and when

Nothing is removed until the new zip is written, tested and in place. Then the files that went in go to the trash, or for good where there is no trash. A folder goes only when it is empty by then. So these stay where they are:

- a file you skipped, with every folder above it;
- anything the rows said would be left out;
- a file whose size changed while the job ran;
- a file that appeared in the folder after the job began.

A link is removed, and what it points to is never touched. A file that could not be removed is named: "Not removed: notes.txt". After twenty names, the rest are counted: "Not removed too: 5 more".

### What you hear after

- "Copied new.txt into course.zip", or "Moved 3 items into course.zip".
- The check of the new zip, and "Old copy of course.zip is in the trash".
- The cursor in the zip's panel goes to the first new name.
- When a file you are adding is held open by another program, nothing is added: "Could not read notes.txt: another program has it open", then "course.zip is unchanged". When it is the zip that is held open, the line names the zip: "Could not replace course.zip: another program has it open".

Ctrl+Z undoes it: "Undid zip change: the old copy is back". After a Move, the files and folders come back from the trash too. When the first row said "No Undo", this change is not in the Undo list, so Ctrl+Z would undo the change before it.

### What stays refused

- A Move from inside an archive into a zip: "Move from an archive is refused. Use Copy." Neither archive changes.
- A Move from inside an archive to an ordinary folder, Cut and Duplicate inside an archive, and every change to a 7z, a tar or an archive read through 7-Zip: "Archives are read only here. Use Pack to make a new one."
- A Move of a folder that leads to the zip itself by another path, such as a link or a mapped drive: "Source reaches course.zip: not moved".
- A Move of a whole drive, or of a protected folder such as your home folder: "Not moved, protected: " and the name.
- A zip inside another archive, and a split archive.

## Archives inside archives

A zip inside a zip opens like a folder, to four levels. A fifth level is refused in words. diroxide keeps an inner archive in memory up to 64 MiB, and past that in a `spool` folder in the state folder, never in the system's temporary folder. The most one operation may write there is 4 GiB, after a free-space check. The settings are `archives.max_nesting`, `archives.spool_memory_mib`, `archives.spool_disk_gib` and `archives.spool_folder`.

## Limits, and the questions they ask

A hostile or broken archive can claim to be small and expand to fill a drive, or ask a decoder for more memory than the computer has. diroxide checks each of these against a limit, and a limit reached is one of two things. A note on sizes: the settings count in GiB and MiB, which are powers of 1024, and the messages say sizes in KB, MB and GB, powers of 1000. So the default of 32 GiB is said as 34.4 GB.

A question: something large but possibly real. The question puts the fact first, ends in "y or n", and starts on No:

- "Expands to 40 GB from 40 KB. Read huge.bin? No is the default. y or n". One member grows far more than any normal file would (the ratio and the amount are `archives.max_ratio` and `archives.ratio_floor_mib`).
- "Expands to more than 34.4 GB. Go on? No is the default. y or n". The whole job passes the total it asks at (`archives.ask_total_gib`).
- "big.bin is 9.1 GB. Read it? No is the default. y or n". A single member is larger than `archives.max_member_gib`.
- "Needs 400 MB of memory for a.7z. Go on? No is the default. y or n". A 7z or xz asks for a large dictionary (`archives.ask_dictionary_mib`).
- "Read 3.2 GB first to open note.txt? No is the default. y or n", described above.

A refusal: something past any real use. It says what, in the usual shape: "Could not open bomb.zip: it passes the limit for bytes unpacked: 1 TB." The hard limits are the total (`archives.max_total_gib`), the dictionary (`archives.max_dictionary_mib`), the header and the list of members (`archives.max_header_mib`, `archives.max_index_mib`), the number of members (`archives.max_entries`, a million), the length of a name (`archives.max_name_bytes` and `archives.max_component_bytes`) and the memory of a decoder (`archives.max_memory_mib`). The memory of a decoder also covers the list of blocks an xz keeps at the end of each of its streams: a list that would take more is refused before it is read. One limit has no setting: an xz of more than 100,000 streams, which is 100,000 compressed files joined end to end, is refused: "it uses more than 100,000 xz streams, which is not supported".

A folder in an archive lists at most 500,000 entries, and says "Over 500,000 entries: listing the first 500,000".

An archive that is damaged says where: "it is damaged: its data ends early". So does one whose header gives numbers no archive could hold, such as an xz whose list of blocks claims more blocks than it has bytes for: "it is damaged: its index is damaged", or a 7z whose header's counts add up past the largest number the reader can hold: "it is damaged: its header's stream counts are too large". The decoder never sees those numbers. A member that lies about its size stops at the size it claimed. Every limit has a setting; [the settings reference](settings-reference.md) lists them under Archives and split, each with its default and range. Raising a limit is your choice. The defaults are set high enough that ordinary archives rarely meet them.

## From a shell

These subcommands do the same jobs without the panels, and each prints one plain line a member, the path first. They read passwords only in a terminal, never from the command line. They use the built-in default limits. Only the program in the terminal or the GUI reads the `[archives]` table of your settings.

```bash
diro archive list course.zip
```

`diro archive list PLACE` lists every member. PLACE may be inside an archive, as `course.zip!week1`, or the first part of a split one. `--long` adds exact sizes, the packed size, the checksum and permissions in words. `--json` writes one JSON object a line with the real names kept, `--hidden` includes junk such as `__MACOSX`, and `--null` or `-0` writes only the paths, each ended by a NUL character, which is safe for any name. A list ends with a summary line: "10 items in course.zip, 934 bytes."

```bash
diro archive pack notes.7z notes.txt todo.txt --level maximum --password
```

`diro archive pack ARCHIVE ITEM...` packs the items, and the archive's name gives the format. `ARCHIVE -` reads NUL-separated paths from standard input, or one a line with `--lines`. The options are `--level` (fastest, fast, normal, maximum or ultra), `--password` (asked twice), `--hide-names` for a 7z, `--not-solid` for a 7z, and `--replace`, which sends an old archive of that name to the trash. Without `--replace`, a taken name is kept and the new archive is numbered.

```bash
diro archive add course.zip notes.txt week2
diro archive add course.zip report.txt --into week1 --keep-both --move --yes
```

`diro archive add ARCHIVE ITEM...` adds files and folders to a zip that is already there. It says what it will do and asks, starting on No. `--yes` skips the question, for scripts. With no terminal to ask in and no `--yes`, the answer is No and nothing is written. `ARCHIVE -` reads the items from standard input, as `pack` does.

- `--into FOLDER` adds into a folder that is in the zip, with `/` between names. Without it, the items go to the top.
- `--replace`, `--skip` or `--keep-both` says what to do with every file whose name is in the zip already. Without one of them, each such name is said, "Name taken: notes.txt", and nothing is written, even with `--yes`.
- `--move` removes the items, but only after the new zip is tested and in place. A skipped file stays, and a folder goes only when it is empty. An item inside another archive cannot be moved.

The whole zip is written again beside the old one, tested, and then put in its place. The old zip goes to the trash, and so do moved items: "Sources: 4 in the trash" counts the files and folders. The command keeps no Undo record, so to go back, restore them from the trash. Where a place has no trash, a line says so before the question: "No trash: old copy is not kept" or "No trash: sources removed for good". A zip with a password asks for it in the terminal, and new files are locked with it. Only a zip can be added to.

```bash
diro archive unpack course.zip --into out
```

`diro archive unpack ARCHIVE` unpacks into the current folder, or into `--into FOLDER`. ARCHIVE may name a member or a folder inside, as `course.zip!week2/d.txt`. `--replace` replaces files of the same name and sends the old ones to the trash.

```bash
diro archive test course.zip
```

`diro archive test ARCHIVE` reads every member and checks it: "Archive is sound: 10 members."

The exit codes are the family's: 0 when done, 1 when nothing was done because the archive could not be read or written, 2 for wrong use and 3 when some members were skipped or failed, with the output saying which. A script can tell "nothing happened" from "some of it did". `diro archive --help` shows the usage.

## Settings

The Archives and split group of [the settings reference](settings-reference.md) holds nineteen settings: the seventeen limits above plus `archives.ask_read_ahead_mib` and `archives.spool_folder`. The `split_presets` setting is in the same group and is described in [split and join](split-join.md). An unpack keeps each member's modified time, as every copy and move keeps dates; there is no setting to turn that off.

## Known gaps

[Known limits](known-limits.md) lists everything diroxide does not do yet with archives. The ones you are most likely to meet: no editing of a 7z, a tar or a RAR and no adding files to one, a zip rewrite that loses zip comments and extra fields, no progress line while a big tar.xz is listed, zip times read as UTC, and the names of older zips in Shift-JIS and other legacy encodings are not chosen yet.

## See also

- [Disk images](disk-images.md)
- [Split and join](split-join.md)
- [The viewer](viewer.md)
- [Operations and undo](operations.md)
- [Using diroxide with a screen reader](screen-readers.md)
- [Troubleshooting](troubleshooting.md)
- [Known limits](known-limits.md)
- [Settings reference](settings-reference.md)
- [The documentation index](README.md)
