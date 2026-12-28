# Changelog

Notable changes to diroxide, newest first. Agents write under a scratch heading with their id; the orchestrator regroups the entries by area before each alpha. Versions follow the alpha series in the plan; nothing is released until the owner says so.

## Unreleased: alpha 7

Alpha 7 follows alpha 6 and is in the making, on the branch `alpha7`. This section was opened on Friday, December 18, 2026 with the work merged since alpha 6's tag, and the lanes still to come add their entries. What else alpha 7 holds is not decided yet. Nothing is released until the owner says so.

### Search inside archives

- A result inside an archive says so right after its name: "notes.txt, in zip course.zip, week1, in work, 4.0 KB". An archive inside an archive names the nearest one first. `diro search` prints the same rows.
- A search inside archives says what it could not search, and why: "2 locked archives skipped.", "1 archive needs 7-Zip, skipped.", "1 archive too deep, not entered.", "3 files in archives too large to read." Before, these were counted as unreadable folders or files, or not said. A locked archive never interrupts a search, and its members that are not locked are still searched.
- Copy on results inside one archive unpacks them into the other panel's folder. Copy from two archives, or of members and other files together, is refused: "Copy members of one archive at a time." Move of a member is refused, and so is Delete across two archives or of members and other files together. Each says why, and nothing is done.
- Enter on a result that is a file inside an archive opens it in the viewer, as F3 does. Before, it was refused, since only files on this computer open in other programs.
- Search locked archives, a new command in the Search menu, asks for the password of each locked archive the last search skipped, and adds what it finds there to the same results: "Opened, 3 more found: course.zip". A wrong password can be tried three times, and Escape skips one archive. For a 7z the question now names the archive, here and everywhere else it is asked: "Wrong password for a.7z, or damaged data. Try again?" The passwords are forgotten when the search is done with each archive. `diro search` still asks for none.
- An archive over 64 MiB inside another archive is searched and opened even when the program's spool folder was never made. Before, it was counted as unreadable.
- The guides give the keys that open the Search menu: F9, S, Enter in a terminal, and F9, then R in the window's menu bar. Before, they gave F9, then R for both, which does not open it in a terminal.
- An archive labeled Skip in searches is not entered.
- `diro search --archives` reads the `[archives]` table of the settings, and unpacks archives inside archives in the program's own spool folder.
- Search inside archives now has tests with real zip, 7z and tar.gz files. The option stays off until you turn it on.

### Tests that start nothing, and a switch in the program

- With `DIRO_NO_START` set to exactly `1`, diroxide opens no file and no address through the system, starts no program from its launcher, from Open with or from the window, and shows no Open with dialog, no Security dialog and no message box. Each try is refused in words, for example "Nothing was started: opening a file is refused while DIRO_NO_START is 1, as it is in test runs." Without the variable, nothing changes.
- Every `cargo test`, `cargo nextest` and `cargo run` in the repository sets the switch, through the `[env]` table of `.cargo/config.toml`. Setting `DIRO_NO_START=0` beforehand opens the doors for one run. [Building](docs/dev/building.md) has the details, and [Troubleshooting](docs/troubleshooting.md) says what to do when the words appear.
- No test starts a program or opens a window. Every runtime a test builds goes through one quiet set-up whose opener and launcher start nothing, and a test that reaches one of them fails in words that say what was tried. Before, a test that pressed Enter on a text file could open the system's editor on the desktop of the person running the tests.
- Two source checks and a tripwire keep it so. One check fails when a test builds a runtime outside the quiet set-up. The other fails when a door to the system does not ask the switch first, or when new code starts a process or shows a system window without being listed. The tripwire fails a test run in which the switch is not set.

### Finding a test that hangs

These are for people who build diroxide; the program itself does not change.

- The terminal's and the window's integration tests name their steps as they go. When a test names no new step for 30 seconds, its output says so in words, with the last step and the two before it, for example "No new step for 30 s. Last: step 12, settle begins." A test that passes, or fails in the ordinary way, shows nothing new.
- A Hang hunt workflow runs chosen tests many times on GitHub's Windows runner, by default the two that once hung for 600 seconds, with a new `hunt` profile for nextest and a script, `scripts/hang-hunt.ps1`, that also reads the stuck test's processor time. [Building](docs/dev/building.md) says how to start one and what its lines mean. When a test program stands still, the hunt also writes the stacks of its threads with the debugger already on the runner, after the number of seconds in its new `stacks_after` input; nothing is downloaded for them.

### A rare freeze on Windows when a folder stops being watched

- On Windows the program could, rarely, stop answering when a panel left a folder at the same instant another part of the program opened or removed one. The file watching library, `notify` 8.2.0 and 8.2.1, closed a watched folder's handle before that watch's last notice had run. Windows could then give the same handle number to the other part, and both waited forever. The lock files of the program and of the five plugins now hold `notify` 8.2.2, where the library's authors fixed this, and the manifest asks for 8.2.2 or newer, so a build made without the lock files cannot pick an older release. It was found as a test that hung three times in six busy hunts of up to 300 rounds each on GitHub's Windows runner; nobody reported it from use.

### Changing a zip that holds both locked and plain files

- Delete, Rename and Make folder inside a zip keep each file as it was, locked or plain. Before, one locked file in the zip meant that every plain file came out locked with its password too. A link that was stored locked keeps its target, which was lost before; it is written unlocked, and the question says so: "Locked links are written unlocked".

### Adding files to a zip

- Copy, Move, Copy to, Move to and Paste now add files and folders to a zip. The zip is written again beside the old one and tested before it takes the old one's place, and the old one goes to the trash. Before, each was refused with "Archives are read only here."
- Every name that is taken is asked before anything is written: Skip, Replace, Keep both, or one answer for all. Cancel says "Nothing was added to course.zip".
- The question always comes, and starts on No. When the change could not be undone, its first row says so: "No Undo: sources removed for good", or "No Undo: old copy is not kept".
- A Move removes its sources only after the new zip is tested and in place, to the trash where there is one. A file that was skipped stays, with the folders above it. Undo brings back the old zip and the sources.
- The Edit menu shows Paste inside a zip, where Ctrl+V already added files.
- Copy on search results adds them to a zip in the other panel. A flat view's files all go into the one folder, and the first row says so.
- A Move out of an archive into a zip is refused: "Move from an archive is refused. Use Copy." A 7z, a tar and an archive read through 7-Zip are still never changed.
- The plan names every file whose name is taken before anything is written, and takes Replace, Skip or Keep both for each, or one answer for the rest. Folders of the same name merge. A file and a folder of the same name never replace each other: the new one is skipped, and the question says so.
- An add rewrites the whole zip beside the old one, tests it, and then takes its place; the old copy goes to the trash, so Undo brings it back. A cancel or a failure leaves the zip as it was.
- When another program holds a file you are adding open, the line names that file: "Could not read notes.txt: another program has it open". Before, it named the zip.
- When the zip holds a locked file, new files are locked with the zip's password, and every old file stays as it was, locked or plain. Locked files copied out of another archive into a zip with no password are written unlocked, and the question says how many.
- `diro archive add ARCHIVE ITEM...` does the same from a shell. It says its plan and asks first; `--yes` skips the question, for scripts. `--into` names a folder in the zip, and `--replace`, `--skip` or `--keep-both` answers every taken name: without one, the names are said and nothing is written. `--move` removes the items after the new zip is tested and in place. It keeps no Undo record, so its lines say where the old zip and the moved items went.

### The trash in a panel

- Trash in this panel, a new command in the Go menu and the palette, shows what is in the trash as a list inside the active panel, over its folder: "Trash, 12 items, left panel". The trash browser, the dialog, stays as it was. The command has no key of its own.
- The panel's keys work on its rows: marks, letters, sort by name, deleted time or original folder, a filter, and Ctrl+R to read the trash again. Enter offers Restore, Delete for good and Empty the trash with the browser's own questions. The delete keys delete for good, and ask first.
- The list follows every restore, delete, move to the trash and Undo without a word, and keeps the place and the marks. The trash browser now follows those jobs too, when both are open.
- A restore into the folder hidden under a list says so in the first row of its question: "Under the list: D:\work".
- A command for files says "This row is in the trash. Restore it first." A command for the folder beneath, and a plugin's command, says "This panel shows a list. Open a folder first." No plugin is told of the list.
- Leaving says "Trash list closed", and the folder is as it was.
- `diro serve` tells the program connected to it no cursor and no marks while the trash covers a panel, in `panel/get` and in `panel/changed`. Before, it told those of the folder hidden beneath, so a program could act on files the owner did not see.

### The volumes in a panel

- Volumes in this panel, a new command in the Go menu and the palette, shows the drives, mounts, connected storages and devices as a list inside the active panel, over its folder: "Volumes, 5 items, left panel". The Volumes list, the dialog, stays as it was. The command has no key of its own.
- Each row says its state first, as in the dialog. The list sorts by name, state or free space, filters by any words, and Ctrl+R reads the volumes again.
- Free space fills in where the row stands. The row under the cursor is said once when it changes, and no row moves until you sort or press Ctrl+R.
- Enter offers the dialog's actions. Open closes the list and goes to the volume; from a locked tab it opens a new tab, and the list stays.
- Volumes are not marked, and nothing there is deleted. A command for files says "This row is a volume. Enter for actions." A command for the folder beneath, and a plugin's command, says "This panel shows a list. Open a folder first." No plugin is told of the list.
- In the window the list does not tell a screen reader that several rows can be selected, since none can be marked.
- After Hide, in the dialog too, the volumes are read again. Before, free space that arrived after a volume was hidden could land on another volume's row.
- The devices are asked for in a folder you can see. Before, the Volume actions plugin could be started in a folder hidden under a list.
- The guides give the keys that open the Tools menu in the Worker preset: F9, T, Enter in a terminal, and F9, then T in the window's menu bar.

### Search results in a panel

- Results in this panel, a new command in the results' Actions list, the Search menu and the palette, shows the search results as a list inside the active panel, over its folder: "Results, 4 found, left panel, name matches *.txt". Marks and focus come along. The results dialog stays as it was. The command has no key of its own.
- Rows join the list as they are found, without a word. F2 pauses the search, Escape stops it, and leaving the list stops it too: "Stopped at 12 found." The folder beneath is as it was.
- F2 and Escape now reach every list that is looked up: Largest items below here and Newest files, in the dialog and in a panel, and a label's items and a script's list. These have no count while they run: "Paused.", "Searching again." and "Stopped. Nothing was listed." Before, they ran to their end, and filled the list even after Escape. Another list that takes their place stops them.
- F2 on a collection whose items are still being checked now holds the check. Before, it said "Paused" and the check went on. A paused search is ended when a list such as Recent files takes its place; before, it waited in the background until the next search or until diroxide closed.
- Say status says how the search stands, then the marks and the row: "Searching, 4 found so far. 2 selected, on notes.txt, 1 of 4".
- Enter opens the focused result, and F3 views it. Closing the viewer comes back to the list and says its row. The folder beneath keeps its cursor, even when it holds a file of the same name.
- Shift+F10 lists the actions that work in the list: View, Show in its folder, Copy to other panel, Move to other panel, Move to the trash, Refine, Clear refine, Remove from results, Pause or Go on, and Search results. Show in its folder closes the list first.
- Refining says the count and then the row: "Refined: 2 of 4 shown." Clear filter takes it off: "Refine off. 4 shown."
- A row whose file is found changed or gone while you rest on it says so in the row at once, "notes.txt, changed, in work", in the panel and in the dialog. Before, only the line said it, and the row had the word when the list was next drawn.
- The file under the cursor is checked after a rest, however the cursor came there. Leaving the list while View checks its file says "Check stopped. Nothing was done."
- Remove from results, in the list and in the dialog, takes the marked rows, or the focused one, and then says the row you are on. Before, the dialog took only the focused row and did not say the next one.
- F5 copies, F6 moves, and F8 or Delete moves to the trash from the list: the marked results, or the focused one. The files are checked first, as in the dialog: one that is gone stops the whole job, and a changed one is named before a Move or a Move to the trash. Nothing in the folder beneath is touched, and its cursor and marks stay.
- What was moved or trashed leaves the list, and the end line names the row you are then on: "Moved 2 items to the trash. They can be restored. notes.txt, in work, 14 bytes, 1 of 2".
- When the list changes while a job waits for its check or its question, nothing is done: "The list changed. Nothing was done."
- Undo is refused over the results, the trash, the volumes and a plugin's list until you leave the list: "Undo is not run over a list. Leave it first." Before, over the last three it changed files in the folder hidden beneath. Edit and Delete for good are refused over the results too, and the dialog has them.
- Hex mode and Show picture are refused over every list in a panel. Before, over the trash, the volumes and a plugin's list they showed the file under the cursor of the hidden folder.
- The quick view shows no file while a list lies over the active panel, whatever list it is: "No quick view over a list." Tab into it and its own commands say the same line, and Shift+F3 turns it off. Leaving the list brings the folder's file back with no extra line. Before, it showed, and could say, the file under the cursor of the hidden folder.
- The next search closes the list. Recent files, flat views, collections, labels, duplicates and compared folders stay in the dialog: "Not for this list yet."

### The folder tree as the system's tree, on Windows

- The window now reads the setting "Folder tree read as" (`tree.roles`). With `tree`, on Windows, a screen reader gets the system's tree and tree items: the item's name is the folder's name, and its level, its place among its siblings and whether it is open are values the screen reader says in its own way. The default stays `list`, and the list is as it was. A change in the Settings list takes effect at once. No screen reader has been run on the tree yet.
- What the system has no value for stays in words after the name: "work, cannot be read", "work, link, not followed", "work, reading", "work, no folders inside".
- A row that opens or closes is not said again by the live region. After a folder opens it says how many are inside: "2 folders inside".
- A screen reader's expand and collapse commands open and close a folder and leave the focus where it is. One that fails is said wherever the focus is.
- While typing narrows the tree it is a list again: "Narrowed: read as a list.", and then "Folder tree again."
- On Linux and macOS the list stays, and one line says so once: "Folder tree: a list on this system."
- The line that turns the tree on ends with a period, "Folder tree on, shared by both panels.", so speech pauses before a line that follows it.

### A folder hidden under a plugin's list

- A job into a folder that a plugin's list covers always asks first, even with its confirmation turned off, and names the folder: "Copy 3 items to backup, under the list, 312 bytes?", with the whole path in the first row, "Under the list: D:\backup". This holds for Copy, Move, Pack, Unpack, Make link, Split, Join and Convert. Before, a copy with the confirmation off went there with no word.
- Copy and Move with the same folder here and under the list say so: "Copy needs another folder: backup is under the list. Duplicate makes copies here."
- Commands that use the other panel's folder with no such question are refused while a list covers it: "Other panel shows a list. Open a folder there first." These are Compare files, Compare properties, Select the differences, New task, Run and Dry run of a task over the panels, and a tool action with `{other}` or `{dest}`.
- Shell here, This in other panel, New task, Save as script, and Run and Dry run of a task over the panels are refused while a list covers this panel's folder: "This panel shows a list. Open a folder first."

### Commands over the search results

- A command chosen in the palette or a menu over a results list acts on the results, as its key does. Before, it closed the results and ran on the panel beneath, so Move to trash could act on a file you had not heard. A command that is not for the results is refused, and the list stays: "Not over the results. Escape closes them."
- In a collection's list and a label's list, the Actions list's trash row does what the trash key does, and says so: "Remove from collection" and "Take the label off". Before, it moved the real file to the trash.
- In those two lists the trash key acts on the marked items, or on the focused one when none is marked. Before, it ignored the marks. The row now focused is said after the count, or "List is empty." One Undo puts a label back on every item it was taken off.
- Copy, Move, Move to the trash and Delete for good on search results check every file first. When one is gone, nothing is done to any of them: "3 of 5 are gone. Nothing was done. First: notes.txt." For the only one: "Gone: notes.txt. Nothing was done." Before, a gone file you had not rested on was found only by the job, and one you had rested on was left out with no word. The same holds for a collection's list and a label's list, where the trash key still takes gone items out.
- The rows of gone files say "gone" right after the name, and your marks and the focus stay.
- Move, Move to the trash and Delete for good on search results name a file that changed since it was listed, and do nothing at the first press: "Changed since listed: notes.txt. Press again to go on." For several: "2 of 5 changed since listed. Press again to go on. First: notes.txt." The next press of the same key goes on to the usual question. If another file changed in between, you hear the line again. Copy, View and Edit go on at once, as before.
- The same holds for a file that could not be checked: "Could not check: notes.txt. Press again to go on."
- The second press on a changed file counts from a second and a half after the line. Before, a key held down or pressed twice could go on before the line was heard.
- The rows of those files say "changed" or "not checked" right after the name.
- A folder in the results no longer says it changed when something inside it did, or when Windows listed an old time for it.
- Move on results when the other panel shows an archive is refused before the files are checked.
- View and Edit on a result check its file first too.
- A check that takes about a second says "Checking 500 files. Escape stops." Escape then stops the check and not the list: "Check stopped. Nothing was done."

## 0.1.0-alpha.6

Alpha 6 follows alpha 5 and was released on Wednesday, December 16, 2026: saved tasks, scripts saved from a plan, the folder tree, extended attributes, music tags, rename by a file's details, duplicates replaced by links or deleted for good, new disk images, GitHub commands in the git plugin, phones over USB, and the follow-ups to alpha 5. No real phone, no real GitHub account and no real scheduler took part in the checks.

### Saved tasks and scripts

- Save as task keeps a plan from Synchronize or from Batch rename as a task file in `tasks` of the config folder. The kinds are synchronize, rename and trash, beside the watched folders of alpha 4. Saving a task never runs it.
- A task saved from a batch rename renames every file in that folder that its rules match when it runs, not only the files that were marked when it was saved.
- The Tasks list (Tools menu and palette) has Run, Dry run, Edit, Edit file, Save as script, Runs, Schedule line and Remove for a task. New task opens a form.
- Run and Dry run show the same listing: a task that removes says how many items and names each one before the question, and the question starts on No. A run is one job with one Undo. What a task removes or replaces goes to the trash, and a place with no trash is refused.
- Approval: a task that removes or replaces needs your approval once. It needs it again whenever the task changes.
- A mirror removes only names you approved under a listing. An unattended run refuses what is not approved, in words, and says the refusal once at the next start.
- A task whose filter names a label is refused. So is a rename that needs file details. A task never renames or trashes a folder.
- The task writer refuses a name Windows keeps for a device, such as `con`, `nul`, `aux`, `prn`, `com1` to `com9` and `lpt1` to `lpt9`: "Task con not saved: Windows keeps that name for a device." A name that only starts like one, such as `console`, is saved.
- An edit never renames a task. An edit that changes the name is refused, and nothing is written: "Task photos-to-nas not saved: a name cannot change; save it as a new task." This used to say "changed on disk".
- Synchronize says no in words on places it never ran on. A panel that shows a plugin's list says "Cannot compare: a panel shows a list". A mode that would write into an archive is refused when you choose it, before a plan opens: "No writing into an archive: backup.zip". A compare, and a mode that only reads the archive, work.
- A task's runs are kept, `tasks.keep_runs` of them. The schedule line is printed, never registered. The lines are a Task Scheduler command, a cron line and a systemd pair; the one for your system comes first.
- Save as script writes a plan or a task as a `diro` command line, a shell script or a PowerShell script, into a new file, never over one. A script lists its steps and acts only with its run switch. A plan that trashes or replaces, and a deduplicate plan, has no shell form.
- The command `diro task` takes list, show, run or schedule. Its switches are `--dry-run`, `--unattended`, `--yes` and `--report FILE`. The exit codes are 0, 1, 2 and 3.
- `--script FORM` works on `diro sync` and `diro rename`. `diro rename` also takes `--undo`, `--format` with text, tsv or json, `--accept-care`, `--skip-problems` and `--sort`.
- A rename with a care row is refused without `--accept-care`. This changes alpha 5, which asked a question. Jobs from the command line are written to the journal, with the origin command line.
- New guides: [Saved tasks](docs/tasks.md) and [Save as script](docs/scripts.md). [Watched folders](docs/watched-folders.md) and [Synchronize](docs/synchronize.md) point to them.

### The folder tree

- The folder tree lists folders beside the panels. A row says its name, its level and whether it is open; nothing is read until a folder is opened. It has its own key layer, and Copy and Move into the focused folder use the ordinary plan and question. `tree.show`, `tree.mode`, `tree.width` and `tree.roles` are its settings.
- In a terminal it is a column at the left of the panels. In the window it is a list box named "Folder tree", before the left panel; Ctrl+Shift+E turns it on. The window does not read `tree.roles` and does not offer the system's tree role yet. The tree starts on at the start when `tree.show` is on, and the quick view's width leaves room for it.
- New guide: [The folder tree](docs/folder-tree.md).

### Extended attributes, tags and labels

- The extended attribute editor lists a file's attributes, or its streams on Windows, with Add attribute, Edit value and Remove attribute. Add never replaces, a system item is read only, only plain text is edited, and a size cap applies. Each change is one job with one Undo. [The details view](docs/details.md) has the new part.
- Edit tags writes the tags of MP3, FLAC, Ogg Vorbis and M4A files. The tags go into a copy beside the file, the copy is read back and checked, and the old file goes to the trash last. Several files are one job, all or nothing, one Undo. A leftover from a broken write refuses the next write. New guide: [Editing music tags](docs/tags.md).
- A tag write is refused, in words that start with the file's name, when the file has other names ("other names keep the old tags") or when the copy cannot take the original's rights or owner. A listing says "may have other names" when the count could not be read, and, on Windows, how many streams are not kept. The copy is made with the original's mode from the start on Unix, and keeps the read-only flag and the creation time on Windows.
- The form's title says how many fields are filled: "Tags of song.mp3: 3 filled, ID3 version 2". A write row starts with the field: "Title: New Title, was Example Song".
- The Undo of a refused or cancelled write's cleanup says "Nothing undone: tag copies stay in trash" and leaves the staged copies in the trash. The Undo of a good write is unchanged.
- Escape in the attribute editor names the item: "user.note was not added.", "user.note was not changed." and "user.icon was not removed."
- Edit labels as text opens the labels of several files in the text editor and lists the change before the question. One Undo.

### Rename

- A rename row that changes only the Unicode form says "Care, form only, to NFC: cafe.txt, sounds the same". A date format with no date letters says "no date letters in format yyyy", and then how to fix it.
- A batch rename never says more names were renamed than were. When a name changed while the job waited in the queue and was skipped, the line gives the counts and then the reason once: "2 renamed, 1 not: it changed since the plan: another entry has its name". With nothing skipped it stays "Renamed 3 files."
- New rules: "Plain letters for accented ones" and a Unicode form, composed or decomposed. A template can read a file's details, such as `{meta:image.taken_second}`. Save as task and Save as script are rows at the end of the rules list. [Batch rename](docs/rename.md) has the changes.

### Duplicates

- Find duplicates replaces the marked copies with hard links or symbolic links, after a byte compare at run time, and the replaced copy goes to the trash. Delete for good removes them with no trash and no Undo, behind two questions, the second with the count typed. Also new: a hash cache, a collection as the place to search, and a Pause that reaches every job of the lane. The job says "Deduplicating". [Duplicates](docs/duplicates.md) has the changes.

### Disk images

- Create disk image makes a new ISO or FAT image from files, in pure Rust, with a plan first, a part file, a read back and a compare, and a name that must be free. The question starts on Cancel. Two lines are new: "Not kept: the image does not open" and "Not kept: the top folder differs". The size line now reads "FAT size not read: type 64 MB or 2 GB". It was checked in a Linux container with fsck.fat, mtools, xorriso and 7-Zip.
- An ext disk image whose first block claims an impossibly large group table, or blocks over 64 KiB, is now refused with a line that says why, such as "its ext is damaged: its block size is over 64 KiB" or "its ext is damaged: its group descriptors run past the image". The block size is checked for an image that claims no block groups too. Before, such an image ended the disk image plugin's process, and the line was "Disk images stopped unexpectedly. It starts again when you use it." The nightly fuzz run found both.
- A FAT disk image whose boot sector holds numbers that cannot be right is now refused with a line that says why, such as "its FAT is damaged: its FATs are larger than any volume" or "its FAT is damaged: its FAT runs past the image". Before, the reader went on with numbers that had wrapped around and read the wrong places of the image. The nightly fuzz run found it.

### GitHub, in the git plugin

- The new commands are GitHub: post as a gist, GitHub: my gists (show and delete, with no Undo), new repository from this folder or from marked entries, and my repositories as a read-only place. It needs the `gh` program; the account name and token are read from it and never kept.
- Nothing is made or sent before the Yes. The question, "Make a repository here and on GitHub?", starts on No, and a No leaves the folder as it was.
- The folder is listed in a scratch folder of the plugin's own, and scanned for files that look like secrets, before anything is committed.
- After the Yes the folder is checked again and the commit is compared with the list that was shown, by name and by content; a difference stops it before anything is sent.
- A gist and a repository are private unless you choose public. Nothing was tried against a real account.

### Phones

- The new optional plugin `diro-mtp` reads and writes a phone's files over USB as a place such as `mtp://pixel-7/internal-shared-storage/DCIM`. A phone has no trash, so a delete there asks its own question. No real phone was part of any check. New guide: [Phones](docs/phones.md).

### The plugin host

- `folder_changed` and `after_task` are sent to plugins that hook them. `folder_changed` is paced. It is sent after the folder has been still for 2 seconds, and at the latest 10 seconds after the first change not yet told. It is sent at most 6 times a minute for one folder.
- `column/changed` is served, so a plugin can tell the panels its cells are stale. A plugin's keys appear in the Keys list and can be changed, removed and reset.
- A plugin's form is refused, in words, beyond 50 fields, 200 choices in one field, a title or label of 40 cells or a default of 64 KiB. A diff is refused beyond 8 MiB a side.
- A script whose file or folder others can change is checked before it runs on every system. On Windows a file only signed-in accounts can change is allowed, and the question says so.

### Follow-ups, the window, the build and fixes

- A lone locked tab says "locked". Free space that answers late is shown late. A terminal editor started from a terminal gets the terminal. The session remembers a minisign key after a good check, and the key is never printed in a debug line.
- A compare shows its progress on the Jobs line: "Comparing: 1,200 entries, in photos". The Jobs list's row for a compare or a synchronize still names both folders: "Compare started: photos to backup".
- The outline of a Markdown, HTML or CSS file in the preview stays fast on a hostile line. Three scans behind it grew with the square of a line's length, and a long run of spaces or a tag start with no end could make the preview slow. Each now carries its count forward or stops.
- A hex line in the attribute editor holds 8 bytes, as "00 01 02 03 04 05 06 07", so it fits a 40-cell line.
- A task's save tries again for up to a quarter second when another program holds the task file.
- On a Mac, an undo of a copy removes a folder the copy made when it holds only Finder's .DS_Store file. It has not been tried on a real Mac.
- Copy and Move out of a flat view keep the folders, now for a Copy too and to any depth.
- An undo line counts the items that went to the trash and not the steps the job took: "Undid copy: 3 copies are in the trash" for 3 copies and 3 folders, where it said 6 before.
- All 179 dialog purposes of the window open in a test scenario, with the folder tree as a list box.
- The highlighter has a ceiling of 500 bytes and 500 characters for a line, which fixes the nightly fuzz hang in `highlight_hang`.
- The fuzz harness for plugin framing compares numbers by nearness: a number too large for 64 bits was read as an inexact float and a second read moved it by a rounding step, which failed the nightly run in `plugin_framing` from November 29 to December 5, 2026. The harness was wrong, not the product.
- `zip` 9.0.5 answers RUSTSEC-2026-0548, found after alpha 5.
- `zip` 9.1.0 and `calamine` 0.39.0 answer RUSTSEC-2026-0628.
- `serde_json` 1.0.157 answers RUSTSEC-2026-0649, RUSTSEC-2026-0650 and RUSTSEC-2026-0659, in the program and in all five plugins. The second one matters most here: deeply nested JSON from a file or a plugin could have ended the program.
- The spreadsheet preview runs `calamine` in the program's own process, on a guard thread under `catch_unwind`. It has a 2-second limit and takes files of at most 50 MB. A crafted file made a failed preview, and an unbounded allocation could have ended the program.
- `cargo xtask demo-tools` writes the alpha 6 demo set, with `check-steps.txt` for alpha 6 and `check-steps-alpha5.txt` for alpha 5.

### For contributors

- CI runs every test to the end. The test steps use `--no-fail-fast`, so one run shows every failure on every leg; on macOS one failure had hidden about 3,900 of about 4,000 tests. A failing plugin no longer hides the plugins after it: the plugin loop goes on and fails at its end, and the OpenSSH step on the Linux leg runs even when the workspace tests failed. A local `cargo nextest run` and `scripts/dev-check.sh` still stop at the first failure. [Building](docs/dev/building.md) tells it.
- The two `task_files` tests that save many tasks run alone, and are tried again up to 2 times after 2 seconds, because Windows can hold a task file longer than the save's 250 ms wait under load. A pass on a later try shows as "flaky". The setting is in `.config/nextest.toml`.
- The phone plugin has a fuzz crate of its own, `plugins/diro-mtp/fuzz`, with one target, `place`: a place as text never panics, never climbs out with `.` or `..`, and reads back from its own text. The nightly run covers six folders and 40 targets. [Fuzzing](docs/dev/fuzzing.md) tells it.
- The disk plugin's nightly crash on an ext volume, about 24 GiB asked for at once from a crafted superblock, has replay tests of its own, and unit tests of the claims check at its edges. The nightly run of Tuesday, December 15, 2026 found a second one: a superblock that claims no block groups and 1 GiB blocks, for which `ext4-view` asked for 9 GiB in pieces of 1 GiB, read from the fuzz job's log and the crate's source, not replayed. A unit test showed the check letting it through before the fix; it now has unit tests at the block size's edges and a replay through the plugin's route and every fuzz target. The fix is in the disk images part above.
- The disk plugin's nightly fuzz stop on a FAT volume, a multiplication that overflowed inside `fatfs` 0.3.6, has tests of its own that first show the crate's panic line, and unit tests of the numbers check at its edges. In a build with overflow checks only, a FAT of 512 MiB or more that fits the image is refused too, since the crate would panic on it; a release build reads it as before. The fix is in the disk images part above.
- The git plugin's conformance test failed once on CI's Linux runner in its Cancel group. The most likely cause, read from the code and not seen in a log: the cancel came while the plugin waited for the host's answer, the host answered with an error, and the plugin passed that error on instead of -32800. The plugin now answers "the request was cancelled" for a cancelled request that ends in an error, and a success stays a success. A unit test sets up that order of events, so its outcome is certain. The other four plugins have the same lines in their own copies and were not changed.
- Four dependencies were pinned for the new features. `deunicode` 1.6.2 and `unicode-normalization` 0.1.26 serve the rename rules, and each is in the allowed licenses of `deny.toml`. `hadris-iso` is pinned at `=2.5.0` and moves from the test dependencies to the dependencies, with its streaming feature, so a new ISO streams each file. crossterm gets its `use-dev-tty` feature, so on macOS `diro -` keeps its keys while standard input is a pipe.

## 0.1.0-alpha.5

Alpha 5 is the planned alpha.8, released on Saturday, November 14, 2026: tabs, batch rename, compare and synchronize for folders, duplicates, lists that are not folders, four new commands for the shell, and the follow-ups to alpha 4.

### Batch rename

- Batch rename renames the marked entries by rules. Rules are data: find and replace as text or as a pattern with groups, insert and remove by position counted in perceived characters, counters with a start, step and width, case forms, tidy rules, and templates with `{stem}`, `{ext}`, `{name}`, `{old-*}`, `{parent}`, `{counter}`, dates and sizes. Passes run one after another; presets are `rename-presets.toml` in the config folder, and the last rules are `rename-last.toml` in the state folder.
- A pattern is limited and says so in words: at most 1,000 characters, no look-around and no backreference, each refused with the way round it.
- The preview is the plan: one row for each entry in words, state first, problems first by default (`rename.preview_order`), with a count line first, "2 problems. 46 of 50 files will change." Rows can be skipped, edited by hand, numbered apart (Make names unique) or left out together (Skip problems).
- Swaps, rings and case-only changes go through temporary names; a name that is taken, two rows with one new name, a reserved character, a name too long, a counter below zero and an entry inside an archive are problem rows. Rename now refuses with a problem left, and asks otherwise, on No. The folders are read again before the run, a change is refused in words, and one job has one undo record.
- Edit names in editor writes keyed lines to `rename-NUMBER.txt` in the state folder (`rename.editor_lines`: keyed or plain), then asks "Done editing?" and reads the names back, refusing a changed count in words.
- F2 with several entries marked opens Batch rename; Rename one by one keeps the old stepping. Space skips a row in the preview and F2 edits it. A finished batch says "Renamed 3 files." The question names the folder, "Rename 3 files in photos? No is the default. y or n", and the care line is "3 need care. 47 of 50 will change."
- `diro rename`: paths, `--in FOLDER` with `--filter`, `--stdin` and `--from-pairs`; `--find`, `--regex`, `--template`, `--case`, `--apply-to`, `--preset`, `--recipe`, `--dry-run` and `--yes`. Exit codes 0, 1, 2 and 3.
- Details placeholders (`{meta:FIELD}`) were cut from this alpha: they are no longer offered in the template's placeholder list, and no values are fed to them.
- New guide: [Batch rename](docs/rename.md).

### Compare folders and synchronize

- Compare folders compares this panel's folder with the other's by size and time (`compare.folder_tolerance_seconds`, 2 and no less; `compare.folder_hour_shift`), by size only or by contents, as a cancellable job. Statuses are words: only here, only there, different with its reason, type differs, unreadable, skipped. The count line adds up: "17 differences in 1,202 items: 12 only here, 3 only there, 2 different. 1,185 same."
- Synchronize makes a plan in five modes (update the other panel, update this panel, both ways with the newer winning, mirror to either panel), one row for each change, problems first, removals listed. Space leaves a row out or takes it back, and a row can be turned around; the two "copy toward" commands have no default keys. The plan's title is short, "Update the other panel: 2 changes". When the panels' folder watchers report a change under a compared folder, the result says "Result is old: folders changed" and Synchronize refuses until Compare again. Hidden items start from the panel's setting, and Enter on a Different row compares the two files. The question starts on No. A replace or a removal sends the old file to the trash first and says "for good" where the place has none. The run is one job with one undo record, reads every place again first, and skips a step whose file changed.
- `before_copy` and `before_delete` hooks are asked about a synchronize's copies and removals, and the after events are split the same way.
- `diro diff` takes two folders (`--brief`, `--names`), and `diro sync HERE THERE` has `--mode`, `--by`, `--tolerance`, `--dry-run` and `--yes`, and prints the same short row words as the window ("Replace there: notes.txt, newer here"; its `--json` fields are unchanged); nothing is replaced or removed for good from a shell.
- New guide: [Synchronize](docs/synchronize.md); [Compare](docs/compare.md) gained the folder compare.

### Duplicates

- Find duplicates groups by size, then the first and last blocks, then a BLAKE3 hash, then bytes on request. Empty files and hard links to one file are said and left out. A search that would read more than `duplicates.ask_above_gb` (10) asks first, on No; `duplicates.hidden` follows the panel by default.
- The groups open largest waste first with a count line, "1 group, 2 files, 11 bytes to free". Five rules choose the copy to keep and never a whole group. The only way out is the trash, after every kept and marked copy is read again; a group whose kept copy changed is refused whole. Space or Enter on a copy changes its mark. Hidden files follow the panel and are left out before hashing and before the estimate (`DupOptions::include_hidden`). The report starts with the bytes freed, "Freed 4.0 KB: moved 2 items to the trash."
- `diro dups` prints the same, with `--keep`, `--keep-in`, `--format tsv` and `json`, `-0` and `--bytes`, and removes nothing.
- New guide: [Duplicates](docs/duplicates.md).

### Lists that are not folders

- The flat view lists every file below a folder, streamed so the first rows show at once, with depth, files only and hidden files as settings of the form.
- Collections are named lists of places, one file each in the `saved` folder of the state folder. Save as collection, Collect (to "Collected"), rename, remove (to the trash, on No) and Remove missing items; taking an item out never touches its file. A saved search is the live kind and runs on open.
- Save as collection, Collect and Remove missing items work on the list on the screen from the palette, the menus and the list's Actions, and the list stays open (`App::list_places`).
- Copy or Move out of a flat view asks "Keep folders, or all in one folder?", starting on Keep folders; it works for a Move one folder level down, and Copy and deeper folders say "for now". All in one folder never overwrites in silence. The refining filter matches the folder words.
- Recent files keeps what you opened with Enter or edited with F4, from a list too, never F3, in `recent.toml`; `recent_files` turns it off.
- `diro -` reads paths from standard input, NUL-separated or one a line (`--lines`), at most 16,384 paths or 64 MiB (`lists.stdin_paths`, `lists.stdin_mib`); `diro ls -` reads the same way. On a terminal it opens the list in the app ("3 paths from standard input, 1 missing"), and with output redirected it prints lines; `--cwd-file` is not handled.
- New guide: [Flat view, collections and recent files](docs/collections.md).

### The window, the build and the quick wins

- In the window, with more than one tab the tab follows the place in the title, the panel's list name and the other panel's header; each panel's list says its columns after its name. Thirty-six new dialogs open with a name and a named focus (152 purposes, from 116), with goldens for the rename preview, the synchronize plan and the duplicate groups. On macOS Next tab and Previous tab stay on Control.
- Said job lines end with a period ("Finding duplicates in work."), and the jobs line keeps none.
- A change to the column setting reaches every parked and closed tab. A plugin enabled while tabs are parked still updates only the shown tabs' plugin columns.
- `cargo xtask version --check` compares the version in `[workspace.package]` with every place that carries it, and is run before a tag.
- `column/format` is served and the protocol reference says so. Bursts already read the date to the second.

### Notepad fixes and the app follow-ups to alpha 4

- F4 does not start a second editor on a file still starting ("Editor already started on f1.txt"); a Windows program with a window of its own starts through the system's shell on its full path; textweaver is the default editor when it is found, after the `editor` setting and VISUAL or EDITOR.
- Encrypt with gpg, as text and Sign with gpg, as text make `NAME.asc`. Move into month folders is planned by the engine, with the hooks. Plugins' converters join the recipe book. `media.duration` and `media.dimensions` sort as numbers, and `image.taken_second` is left out of the details list. Undoing a mark removal says "Undid mark removal: 1 item is back".

### Tabs

- A panel holds a list of tabs, one shown. Each tab is a whole folder view with its own place, sort, filter, columns, selection, cursor and history. Only the shown tab is watched and takes replies; a parked tab lists its folder again when it is shown, and a job that ends after a switch only speaks.
- 26 commands: New tab, New tab for the focused folder, Close tab, Close other tabs, Undo close tab, Next tab, Previous tab, Go to tab 1 to 9, Move tab left and right, Move and Copy tab to the other panel, Lock tab, Pin tab, Go to base folder, Tab list, Save tab set and Load tab set. The catalog goes from 277 to 303 commands.
- Keys: Ctrl+T and Ctrl+W, kept in the terminal too, and in the window Ctrl+Tab, Ctrl+Shift+Tab and Alt+1 to Alt+9. The View menu has the Tab list and a Tabs submenu (Alt+V, then N).
- A tab is said folder first, "Documents, tab 2 of 3", with its lock after the number only when one holds. Nothing about tabs is said with one tab. No tab bar is drawn.
- A locked tab asks before it closes (the question starts on No) and opens a change of folder in a new tab. A pinned tab changes folder freely and remembers its base folder.
- Undo close tab keeps the last 16 closed tabs, for the session. Saved tab sets are in `tab-sets.toml` in the state folder, by name, up to 24 characters.
- The session file is version 2: each panel's tabs beside the two panels. A version 1 file opens as one tab a panel. Alpha 4 opens a version 2 file with the current folders and drops the tabs when it writes.
- The window has four new dialogs: the tab list, the question before a locked tab closes, Save tab set's name and the saved sets (116 purposes, from 112).
- New guide: [Tabs](docs/tabs.md).

### Settings, state files and privacy

- Setting `recent_files` (Remember recent files, on, in the Safety group): the files opened or edited from diroxide, newest first, at most 50, in `recent.toml` in the state folder, written atomically. Off: nothing is kept and a list left from before is emptied. A file that cannot be read is kept as `recent.toml.bad`. The setting reference is regenerated.
- The settings, privacy and panels guides name the new state files, which hold paths: `tab-sets.toml`, `recent.toml`, and the tabs in `session.toml`.

### Archives, encryption and the library follow-ups of alpha 4

- The refusal to write a RAR is "RAR is read only in diroxide", 28 cells where it was 42.
- A gpg key's passphrase is a file-passphrase question whose subject is the key, so "Passphrase for key ending 87A4 (hidden):" stays whole in 40 cells.
- The Encryption plugin declares `fs = "write"` and writes through the host's stage and commit (`fs/stage` and `fs/commit`).
- The date a picture was taken is read to the second (`image.taken_second`), and a field can give a sort value. An undo record can hold extended facts and still reads an alpha 4 record. Moves into several folders go through one planner with the hooks run. Hot folders read a tool's version through the tool runner.

### Speed

- A stat on Windows opens each entry once instead of twice, and a listing builds an entry's full path only for a link. Name checks allocate nothing for an ASCII name. Back to back with the old code under load, listing took 80, 18 and 49 percent of the old time in three runs, and a stat 52, 32 and 66 percent. Quiet numbers wait for the next baseline.

### For contributors

- Four fixes from the nightly fuzz run, each with its logged inputs as replay tests: a VMDK descriptor's extents no longer sum past a 64-bit number; a picture's header read is bounded by the bytes taken and not only the position; a checksum list's name is checked for a drive again after its dot parts go (a name such as `.\q:...` could come out as a place on another drive); a tar whose first member is named like another format's start is still a tar.
- [Fuzzing](docs/dev/fuzzing.md) tells the four causes.

## 0.1.0-alpha.4

Alpha 4 teaches diroxide what a file is, what is in it and what can be done with it: a tools registry with `diro doctor` and helper programs as optional components, a file type model with groups, a details view with who can do what, richer previews, custom columns, notes and fields, checksums with signature checks, privacy checks, conversions, watched folders, archive formats read through 7-Zip and edited inside a zip, disk images and git as plugins, encryption and signatures, Change time and Change owner, the photo helpers, the window's picture view, and new commands in `diro`. It is the planned alpha.7, released on Sunday, November 8, 2026.

### Tools and optional components

- 22 helper programs are known, 23 on macOS, found through `tools.toml`, the installed components, PATH and each program's installer folders, and said with the step that found them: "pandoc: 3.9.0.2, on PATH". A feature that needs one names it and says how to get it. Nothing runs an install command.
- The Tools list, in Settings, the Tools menu and the palette, shows each program, where it was found or what it would download. `tools.toml` sets a path, turns a program off or marks it needed.
- pandoc, 7-Zip, FFmpeg, ImageMagick and GitHub CLI are optional components, pinned by size and checksum where a publisher makes a file for the computer. ExifTool for Windows, 7-Zip for Windows and FFmpeg for Linux are held for now. Where no file exists the install command for the system is said. The pins come from a CI job that runs by hand and monthly, `cargo xtask components --pin`.
- The release files carry four plugin components: SFTP places, disk images, git and Encryption.
- `diro doctor` lists what this program has and finds, one fact a line, name first, and says what a missing tool would download. Exit codes 0, 1 for a needed tool missing, 2 for wrong use.

### File types and groups

- Every row names its file's type, from the name at once and from the first 64 bytes in the background ("type pending"), and says when they disagree: "Name says PNG; contents say JPEG". 178 types come built in, in 8 groups, plus a retro pack of 40 off by default (`filetypes.retro`) and `check.skip` for slow folders.
- `filetypes.toml` adds types and groups. A type can name what Enter, View, Preview and Convert do and ten numbered actions, through a command, a tool, a plugin's command or a conversion recipe. Actions for this file lists them.
- The Groups list, Select by kind and `group:` in the filter take the groups, yours included.
- Open with lists the programs each system has for a file, and on Windows hands "Choose another program" to the system's own dialog.
- The viewer and the quick view have an encoding chooser with 29 encodings.
- A theme file's `[group-colors]` color a group's rows, in the window and in the terminal at 256 colors or true color, never in High Contrast.

### Previews and the details view

- The quick view reads pictures in words from their headers behind a pixel guard, SVG as a screen reader exposes it, sound and video through ffprobe, archive listings, PDF, Word, EPUB, OpenDocument, RTF, spreadsheets and delimited text, each with caps against hostile files. Nothing is played.
- Preview runs the helper programs at once, `quick_view.auto_preview` decides whether they run by themselves (off in screen reader mode), and Read text in picture runs Tesseract as a job Cancel stops.
- F3 opens a picture, a PDF, a document, a sound or a video on the preview's words, with hex one key away. In the window F3 on a picture opens the picture view, a PDF's pages show through pdftoppm and other picture formats through ImageMagick, and a terminal says "Pictures show in the window: diro --gui". The viewer's line numbers are named in its guide: L, the Line numbers item, `viewer.line_numbers`.
- Alt+Enter lists every fact in ten groups, most important first, with Privacy and Checksum rows for a file and the facts read from inside joining a moment later. Show all asks ExifTool. Say details, Copy details and Copy all details work without the list. Closing the list now stops the read, ffprobe included.
- The details say who can do what: "You can: read and write", the owner, group and others, the mode, Linux access lists, flags and SELinux labels, and on Windows the access list entries in the order Windows checks them. "You can" is advice.

### Columns, notes and fields

- Keys such as `audio.artist`, `doc.pages` and `image.dimensions` in `columns` add columns read from inside files, each cell said after its label and "reading" until read, in three loading modes, with Fill columns. `[regex_columns]` makes a column from a pattern over the name, and a plugin can fill one.
- Sorting by a column reads first, and above 200 files asks, starting on No, with an estimate.
- Set note and Set field keep your words in `labels.toml`. Labels, notes and fields follow a file diroxide moves or renames, and an undo of that.

### Checksums and privacy

- Checksum computes SHA-256 with BLAKE3 in the same read, to read, copy, compare with a pasted value or save as `SHA256SUMS`, never over a file.
- Verify checksum checks the list beside a download or a list itself, the verdict first, and never says "safe". A signature beside the list is checked, with the verdict "List is signed", "List not signed" or "List not verified".
- Check before sharing reports what a file carries about who, where and with what. Strip metadata makes a `NAME-clean` copy of a JPEG, PNG or WebP. Remove the internet mark asks first. Undo works for the last two.

### Conversions

- Convert lists recipes, plans into the other panel's folder, asks first starting on No, never replaces a file, keeps the last 20 reports and Undo trashes what it made. 31 recipes are built in, 11 of them through carta, a converter in Rust that needs nothing installed.
- A file type can name a recipe, and `conversions.toml` holds yours.

### Watched folders

- A task file in the `tasks` folder converts, moves, copies or notes each file that arrives in a folder. The task is read to you in words and approved first, and again after any change. It never replaces or removes a file and Ctrl+Z never undoes it.
- The Watched folders list turns a task on or off, pauses it, previews it, shows its log, puts failed files back and says its rule. A task retries after 10 seconds, 1 minute and 10 minutes, and pauses after ten failures in a row for one cause.

### Archives and disk images

- RAR, CAB, ARJ, LZH, RPM, cpio, ar, spanned zip sets and unclaimed disk images are read through 7-Zip, read only, needing 7-Zip 25.01 to unpack. diroxide never writes RAR. 7-Zip runs set `LANG=C.UTF-8` so member names with accents or Japanese letters are found.
- Delete, Rename and Make folder work inside a zip by rewriting it beside the old one, testing it, and sending the old copy to the trash. The question starts on No and says the cost. The File menu shows the four commands inside a zip through the new menu conditions `edits` and `removes`.
- The disk image plugin opens ISO, raw disks, VHD, VHDX, VDI, VMDK, QCOW2 and squashfs read only, with partitions as folders. A plugin's words about an entry now reach its row, Say Details and the details list ("About: Partition 2, home, ext4").

### Encryption and signatures

- The File menu's Encryption submenu (Alt+F, then Y) holds Encrypt with a passphrase, Encrypt for a recipient and Decrypt through the Encryption plugin (age), and Encrypt, Decrypt and Sign with gpg through your own GnuPG. Secrets are typed in hidden fields, kept nowhere and wiped when the job ends, and `ToolInput::Secret` carries them to 7-Zip and gpg. Nothing is written over a file or removes an original. Undo says "Undid encrypt: 1 item is in the trash".
- Verify signature checks a gpg or minisign signature, verdict first. diroxide never fetches a key.

### Access and ownership

- Change time sets the modified, accessed or created time to now, a typed date or the other panel's file's, with the weekday said, and Undo puts the old times back.
- Change owner changes owner and group on Linux and macOS, never as an administrator, refusing the system's folders. On Windows it opens the system's Security dialog for the focused item and does not wait for it.

### Photos

- Columns `photo.taken`, `photo.camera`, `photo.pixels` and `photo.kind`, Sort by date taken, Next day and Previous day, selecting screenshots, bursts and pictures with no date (`photos.burst_gap_seconds`), Review pictures one key an answer, and Move into month folders as one job with one Undo.

### The window

- A picture view: Show picture, Enter in the viewer or the preview, Plus and Minus, 0 and 1. Copied text reaches the clipboard on Wayland.
- The window reads your theme files and says "Unknown theme NAME. Galaxy is in use." once. Every new list and question has a name of its own, 112 dialog purposes in all, and the scripted walk checks the first 40 cells of the new ones.

### The plugins

- Protocol: `ui/form`, `ui/show_diff`, `place/describe`, `column/format`, `fs/stage` and `fs/commit` are served, and a `[[provider]]` table takes `extensions` and `wants`. A plugin's output committed through the host joins Undo.
- The git plugin shows the branch and changes in the title line and a Git column, and stages, commits, stashes, fetches, pulls, pushes and shows the log, blame and diffs, with questions that start on No and a trust question before git runs anything from a repository's own configuration.

### The command line

- `diro doctor`, `diro info`, `diro sum` (`--algorithm`, `--list`, `--check`), `diro convert` (`--to`, `--recipe`, `--out`, `--conflicts`, `--recursive`, `--dry-run`, `--report`, `--json`, `--print0`, `--list`) and `diro watch --task NAME` (`--once`, `--dry-run`, `--list`), with the family's exit codes.

### For contributors

- `cargo xtask demo-tools PATH` writes the alpha 4 demo set and its steps file. The nightly fuzz run covers 39 targets in five folders. The bench has a new baseline and found that listing and details reads cost more than in the build of October 16, 2026. Six load flakes were made steadier.

## 0.1.0-alpha.3

Alpha 3 adds the GUI: the same `diro` opens a window on a desktop, with each panel one list a screen reader reads name first, the dialogs as real controls, the twenty-four themes with their contrast verdicts said, native menus on Windows, focus mode and full screen, drawing on the processor where there is no graphics driver, and the icons from the mark; beside it, plugin lists inside a panel, Pause for waiting jobs and the queue kept across restarts, the nightly fuzz workflow and the two archive bugs it found, the Markdown reader's link loop fixed, and the bench baseline. It is the planned alpha.6. This entry was written on Tuesday, November 3, 2026.

The example plugins pack is published as `diro-examples-0.1.1`: its plugins ask for host 0.1.0-alpha.3, so the pack's bytes changed, and a file published under a component's tag is never replaced. The release workflow's components and publish jobs now take the components' definitions from the commit the run is on, so a dispatched run can republish a tag's program with a component's new version.

### The orchestrator: the Markdown reader's link loop

Written on Tuesday, November 3, 2026.

- A Markdown document with a link right after a heading inside a list item (`- #` on one line, `[x](y)` indented on the next) no longer ends the program. The document builder looped without end when a link began while no row was open, so the quick view's read of such a file ran until its thread's stack overflowed, which aborts the whole program. CI met it three times as a random text in the Markdown property test since October 23, 2026, and memory pressure was blamed; a probe over 200,000 generated texts found one in about 42,000, and 11 bytes of it were enough. The link now waits for its row, and a test reads five such texts.

### Lane A6: the app's third set of contract items

Written on Tuesday, November 3, 2026.

- Full screen is a command now, `view.full-screen`, in the View menu and the palette, with F11 in the GUI's keys. With the GUI's keys it says "Full screen on." and "Full screen off."; in a terminal it changes nothing and says "Full screen is the window's; the terminal program may have its own." F11 has left the keyboard page's list of keys kept for later alphas. Until the GUI's next pass wires the command, the window still turns full screen on and off with F11 itself, saying nothing.
- Focus mode is a command now, `view.focus-mode`, in the View menu and the palette. It turns the `focus_mode` setting on and off and writes it, and says "Focus mode on: the bars fade after three seconds." or "Focus mode off."; from a terminal, "Focus mode on, for the window; the terminal keeps its bars." The Settings list's switch says the same words.
- A theme set through the Settings list is said with its contrast verdict, the same line Next theme says, in place of "Theme: nord": "Theme Nord, below AA: 1 check falls short". Back to default says the default theme's line.
- The owner's theme files in the config folder's `themes` folder are found by name beside the built-in themes: the theme chooser lists them after the built-in ones, Next theme goes through them, and the verdict, in the Settings list's row and when one is set, is the file's own: "Theme Harbor, meets AA". The terminal already drew them. For the GUI, the app now hands over the themes it read and their folder, for its next pass to draw from.

### Lane A5: the app's second set of contract items

Written on Tuesday, November 3, 2026.

- A program that runs in a window of its own, as every program the GUI starts does, is now said in the app's own words once it has started: "Started a shell in work", "Started the command in work", "Started the editor on notes.txt", "Started textweaver". One that could not start says why and what to do: "Could not start a shell in work: no terminal program was found. Set the TERMINAL variable to a terminal program, such as xterm." With the GUI's keys, Shell here no longer says "exit the shell to come back" first, since nothing is handed over. The terminal's handover is unchanged: "Shell here: exit the shell to come back.", then "Back in diroxide, work".
- Job history still opens the Jobs list at its Finished group, and Show what failed on a finished job lists its items. The separate Job history list from alpha 1, which nothing could open since the Jobs list took its place, is gone.
- For the GUI, the app now gives what its next lane will wire: a dialog's row focused by its place and a preview's row by its id, for a click; the job in front's last progress report, for the progress indicator; a launcher that says it does not wait, for the handover above; and the open dialog's purpose by name, for the tests. The dependency check lets the GUI's tests, and only its tests, use the file system crate for a test trash and a provider double.

### Lane A4: the app's contract items from the merged lanes

Written on Tuesday, November 3, 2026.

- A copy cut by a quit now goes on where it stopped. Quit stops a running job the way a lost connection does, so a copy of 4 MiB or more on a place that keeps part files leaves its part file and its line in `partials.json`. At the next start, Retry on its Interrupted row resumes it when the source has not changed and the part file's first 64 KiB and last 1 MiB still match: "Resuming report.iso at 2.1 MB of 5.2 MB". Cancel still removes the part file. The quit's question keeps its words.
- A held job's state is the engine's own, "held in line"; the words are unchanged: "Held 2 of 5: copy 3 items to build", "Held: copy 3 items to build", "Back in line: copy 3 items to build", and a lone held job's "Copying is held in line".
- In the GUI, the first start says "The key bar names the keys.", since its key bar is a toolbar; the terminal still says "The key bar on the last line names the keys."
- For the GUI, the app now gives what its dialogs lane will wire: a way to move a plugin list's focus to the row a click or a screen reader's Focus names, while a plugin's or the server's `panel/set` still moves the folder's cursor beneath the list; a menu's rows with the enabled plugins' commands, as the list menus show them; the bank the key bar shows, chosen in one place; and the frontend, graphics and menus settings.

### Lane X: the archive readers' fuzz findings

Written on Tuesday, November 3, 2026.

- A 7z whose header gives its coders stream counts that add up past 64 bits is refused as damaged: "it is damaged: its header's stream counts are too large". A debug build stopped there with a panic, and a release build counted wrong. The 7z reader's other sums from the file stop at the largest number instead of wrapping.
- Every xz decoder, for a tar.xz or a plain .xz, first checks the list of blocks at the end of each stream, each time a read starts: a count of blocks the list has no bytes for is "it is damaged: its index is damaged", and one whose memory passes the decoder's limit is refused with that limit. Before, 25 bytes could make the decoder ask for 506 GB. An xz of more than 100,000 streams is refused: "it uses more than 100,000 xz streams, which is not supported".
- The check at open counts an xz's blocks against `archives.max_entries` before it keeps them, and keeps one number for a 7z header's sizes instead of a list.
- The two inputs the fuzz run found are tests, and the xz one is also a seed. The `archive_xz` and `archive_stream` targets decode an xz only after the checks the program makes, as the program does.


### Lane F: the nightly fuzz workflow

Written on Tuesday, November 3, 2026.

- Every fuzz target builds again, and all seventeen run ten minutes each every night with AddressSanitizer (`.github/workflows/fuzz.yml`); on Windows the targets in `fuzz/` build with `--no-include-main-msvc`. `docs/dev/fuzzing.md` says how to run one and where a crash input goes.

### Lane Q2: Pause for waiting jobs, and the queue across restarts

Written on Monday, November 2, 2026.

- Pause on a job that waits its turn, from its row in the Jobs list, holds it in its place in line: "Held: copy 12 items to build". The queue passes over it, so the jobs behind it can start, and it holds back none of them. Its row says "Held 3 of 5: copy 12 items to build", it is counted among the waiting, and a lone held job's line is "Copying is held in line". Resume, first in a held job's actions, lets it go in the place it kept: "Back in line: copy 12 items to build". It can still be moved, run now, cancelled, or given another error policy or speed limit.
- Pause all jobs holds every waiting job as well as pausing the queue and the running jobs; Resume all jobs lets every one of them go.
- The queue is kept across a restart. After every change the waiting, held and running jobs are written to `queue.json` in the state folder, beside `partials.json`, by a helper in the background, whole or not at all, and the file is removed when no job is left. A quit writes the queue as it stood before it stops the jobs; the quit's question keeps its words.
- The next start lists those jobs first in the Jobs list, under "Interrupted, 2 jobs", each row "Interrupted: copy 12 items to build", and starts none of them. It says once, at normal importance, "2 jobs were interrupted by the last quit. The Jobs list has them.", or "... when the last session ended." after a crash.
- An interrupted job offers Retry and Forget. Retry plans its request again as a new job, with the usual question; one that had started skips what is already there. The row leaves when the new job is confirmed. Forget, or Delete on the row, says "Forgotten: copy 12 items to build". Interrupted jobs stay listed until one of those, across restarts.
- A `queue.json` that does not read is said in words and renamed aside as `queue.json.bad` (then `.bad2` and on), never deleted. A write that fails is said once. A second window on the same state folder leaves the first one's queue alone.

### Lane L: plugin lists inside a panel

Written on Monday, November 2, 2026.

- A list of rows that are not files, which a plugin opens with `lister/open`, now opens inside the panel the plugin names, over the panel's folder, instead of over both panels. The focus moves to that panel, and the list is said meaning first with the plugin's name last: "Changed files, 2 rows, left panel (Changed files)". The folder beneath keeps its rows, marks, history and watch, its own listings stay quiet while the list is up, and the list is never saved.
- In a plugin list the panel's keys act on its rows: moving (more rows are asked for at the end), Space ("Marked", "Unmarked"), select all, none and invert, a letter to jump, Enter for the plugin's own command as a job, the plugin's action keys, the Sort commands over the list's columns, the filter field over every column, Ctrl+R, Ctrl+D, Say Other Panel and F1. The title line and the window title name the list.
- Every file command refuses with "This row is not a file." before a file is looked for, and so does a command that works on the folder beneath, such as Make folder, a label or Select by kind.
- Left, Backspace and Alt+Up leave the list; Escape leaves it when no job or list filter is there to cancel; Back and Forward only leave it, and act on the history at the next press. Leaving says "Plugin list closed (Changed files)", then the folder's own landing line, and tells the plugin with `lister/closed`.
- A place opened in the panel closes the list: a plugin's `panel/set` quietly, so the Sites list's Connect still lands in the start folder; Go to a path, Home or a place list with the closing line.
- `panel/get` and a command's context keep the folder beneath as the place, cursor and selection, and gain `list`: null, or the plugin list's plugin, id, title and count of rows (`active.list` and `other.list` in the context). `diro serve`'s `panel/changed` names a list that opens or closes. No method was added; the protocol reference is regenerated.

## 0.1.0-alpha.2

Alpha 2 adds plugins in any language, script commands, optional components, SFTP places over the machine's OpenSSH client, a transfer queue with retries, resume and a speed limit, hooks, the Volumes list and the trash browser. It is the planned alpha.4 and alpha.5 as one. This entry was written on Friday, October 23, 2026.

- The planned graphical interface is the GUI in every guide, message and keymap table, no longer the window. The keymap file's `[window.*]` tables are `[gui.*]`; the Keys list says "in the GUI".

### Plugins, script commands and optional components

- Script commands: a one-file script in bash, Python, PowerShell or a batch file becomes a command through a header of `diro:` comment lines. It gets the selection in a NUL-separated list that holds any name, the context as JSON and as `DIRO_` variables, a cancel file, a private scratch folder, and a directives file to tell diroxide what to say and do. Eight output modes, exit codes said in words, `exit_words`, placeholders for commands with no script, `--explain`, and the choice of program per system: Git's bash on Windows (WSL's launcher refused), `py -3` for Python (the Store stub refused), PowerShell 7 or Windows PowerShell 5.1 with a per-process policy override that the consent text says.
- Plugins: a folder with a `plugin.toml` and a program in any language that talks JSON lines on standard input and output. Commands, lists of rows that are not files, places served by a plugin, previewers and converters. The host has timeouts, an idle stop, a crash policy that turns a plugin off after three crashes in a minute, and a flood policy.
- Consent: nothing is on by default. The turn-on question lists what the plugin runs, what diroxide checks and what the plugin only promises, and starts on No. The record hashes the manifest and the program file, so a change asks again.
- Every line a plugin causes carries the plugin's name last, so the meaning stays in the first 40 cells and a plugin cannot pass for diroxide. A plugin's text is cleaned and rate-limited.
- File operations from a plugin run as jobs with the plan, the confirmation, the trash and Undo. The names a plugin can create follow the portable-name rules. Spool paths are confined to a folder diroxide makes. Interpreters and shells cannot be named as tools unless the plugin declares "any program".
- Ten example plugins under `examples/plugins`, all passing `diro plugin check` and the conformance checks: two bash scripts, a Python line counter, a search through the system's own index, a diff-tool opener, a changed-files list, a toy file system in memory, a PDF previewer, a Markdown to Word converter and a folder guard that stops deletes in folders you protect.
- `diro plugin`: list, new, enable, disable, run, restart, log, check, install, preview, convert and conformance. `diro plugin new` writes a skeleton copied from the examples, so they cannot drift. `diro run` runs one of diroxide's own commands, or an enabled plugin's, without the panels.
- Optional components: helper programs, plugins and data packs fetched only after a yes that starts on No, checked by size and SHA-256 before use, with the list built into each build. A built-in client, then `curl`, then `wget`, with one neutral User-Agent. Resume after Escape. Install from a zip file or a folder with no network. Unpacking with plain names, no links and a size ceiling, and a receipt so Remove takes away exactly what was written. `diro components` (list, download, verify, remove and install) and the `components_source` setting.
- The first component is the Example plugins pack, `diro-examples`.
- In the program: the Plugins menu (Alt+P) with Manage plugins and Get example plugins, then each enabled plugin's commands; Manage plugins with each plugin's question, commands and keys, settings and log (the last error first); a plugin's questions, text and lists of rows that are not files as dialogs with the plugin's name last, waiting behind a confirmation; a plugin's command as a job that Escape cancels; the Settings list's Plugin settings row; Manage optional components and Ask first-run choices again in the Tools menu. `diro serve` follows the plugins' session and sends `panel/changed` events.
- `diro --no-plugins` starts with every plugin off.

### Remote places over SFTP

- The SFTP places plugin (`plugins/diro-sftp`): folders on other computers open in a panel through the OpenSSH program on the computer. `sftp://user@host:port/path` in Go to a path, a Sites group in Go to a place, and a Sites list in the Plugins menu. The plugin makes no network call of its own; the only traffic is ssh's.
- ssh is found by full path only, never a bare name or the current folder, and the highest version wins, the Windows build on a tie. Below OpenSSH 8.4 the plugin works with keys and the agent only and says so. The `ssh_program` setting chooses another.
- Passwords, passphrases and the server's questions come through a helper that is the plugin's own program in a second mode. It proves itself to the plugin with a keyed hash over a per-connection token; the endpoint is a socket only the account can reach, or on Windows a named pipe only the account can open.
- A new server key asks first, starting on No, with the fingerprint in hexadecimal groups of four, four to a row, and the text as ssh printed it. A changed key is refused, with the `ssh-keygen -R` line shown and never run. The plugin never writes the known hosts file.
- Sites in `sites.toml` with a name, group, host or ssh alias, user, port, key file, start folders and a password mode: never (the default), this session, or the system keyring after a question that starts on No. A file that holds a password is refused whole. A saved password goes to ssh once per connection and only for ssh's own password question for that account; through a jump host or a proxy command nothing is filled in or remembered. Forget password asks first.
- Our own SFTP codec and request multiplexer, with names as bytes, the OpenSSH extensions where the server offers them (atomic rename, free space, server-side copy), up to 64 requests of 32 KiB in flight, and a fuzz target. Up to two ssh sessions for one server, so a listing never waits behind a long copy.
- Streamed listings: a big remote folder arrives in batches, the count is said at the progress interval, and Escape stops it and keeps what came.
- Delete over SFTP is permanent, with the full listing and a question that starts on No. A move to or from a server reads the copy back before the original goes. A server that cannot rename over a file, make links or report free space says so in words, with the cause first.
- `diro-sftp doctor` and the SFTP doctor command: one plain report, each fact first, with no network.
- Tested against a fake server and against OpenSSH's own server in a container.

### The transfer queue

- The Jobs list (Alt+T, then J): running, waiting and finished jobs under headings that give their counts, each row with its state first. Move to the front, Move up, Move down, Move to the end, Run now, Pause, Resume, Set a speed limit, an error policy for a waiting job, Cancel, Show what failed, and Retry the failed items. The queue as a whole can be paused.
- Remote jobs wait their turn: two at once for one server and four in all, by setting. Local jobs start at once. The jobs line puts the count first for several jobs: "3 jobs, 1 waiting: Copying 40 percent".
- One gate for each server. A server that stops answering is one fact: every job on it says once that it waits, the gate tries after 5, 15 and 45 seconds, and when the waits run out one question opens with Keep waiting first. The question waits behind any open dialog.
- Retries are settings: the number of tries (3) and the first wait (5 seconds, then three times longer each time, at most ten minutes), counted and reported at the end. An error policy per job: ask (the default), continue and list errors, or stop at the first.
- Resume. A copy of 4 MiB or more cut by a lost connection keeps its part file, recorded in `partials.json` in the state folder, and goes on from where it stopped when the source is unchanged and the first 64 KiB and last 1 MiB of the part file match. Otherwise it says why and starts again. Cancel removes the part file. A move re-reads the resumed prefix before anything is removed.
- A speed limit for one job or for every remote job, in plain units such as `500 KB`, honored between chunks so Escape is never held up.
- Quitting with unfinished jobs asks first: "2 jobs are not finished." and "Quit and stop them? No is the default. y or n".
- A Jobs and transfers group in Settings with seven settings: `jobs.per_host`, `jobs.remote`, `jobs.speed_limit_kb`, `jobs.speed_limit_scope`, `jobs.network_retries`, `jobs.network_retry_seconds` and `jobs.on_errors`. The retry count and the first wait were built-in values before.

### Hooks

- A plugin can be asked before a copy, a move, a delete, a rename or a new folder (`before_copy`, `before_move`, `before_delete`, `before_rename`, `before_mkdir`) and stop it with a reason, after the plan and before the question. It is told afterward (`after_*`) with the result of each item, and told when you enter a folder (`enter_folder`) or change the selection (`select`), debounced.
- A stop reads the reason first and the plugin's name last: "Delete stopped: folder is protected. By Folder guard." A hook that does not answer is never a quiet veto: the manifest's `on_timeout` decides, and diroxide says which, "Delete goes on: no answer. By Folder guard." or "Delete stopped: no answer. By Folder guard."
- A before hook runs on a thread of its own, with a time limit of 2 seconds unless the plugin sets another. A queued job runs its before hooks when it is made.
- The `folder-guard` example plugin, in Python with the standard library only, shows both kinds of hook.
- A plugin's commands take their keys from `keymap.toml` by the command's id, and the Keys list has a row for each.

### Volumes, the trash and free space

- The Volumes list (Go menu, then V; the palette; no default key; command `go.volumes`): one list over the local drives and mounts, each plugin's storages (`provider/volumes`) and the devices the Volume actions plugin reports. Every row puts its state first ("Mounted: Backup, removable, 412 GB free", "Not mounted: Backup, removable, 931 GB", "Connected: build, sftp, 1.2 TB free"). Free space is asked on worker threads with a limit of 2 seconds, and a volume that does not answer says "free space not known", never zero. Only the label, the size and the free space are asked, so a drive's media is never read. Ctrl+R reads the volumes again.
- Enter on a row offers Open, Mount, Unmount, Eject and Hide. Windows has Eject only. An action that needs the Volume actions plugin, when it is not turned on, is listed as unavailable with its reason ("Eject needs the Volume actions plugin."), and Enter on it offers the example plugins, asked first. Hide keeps the volume's device or place in the new setting Hidden volumes (`hidden_volumes`).
- The `volume-actions` example plugin (`examples/plugins/volume-actions`, the eleventh): Python with the standard library only. It runs `udisksctl` and `lsblk` on Linux, `diskutil` on macOS and the shell's Eject verb through PowerShell, with no console window, on Windows. Every tool runs by an argument list, never a shell and never with a force option, and a busy volume says "Could not eject Backup: files are open." and stays mounted. Its commands declare `dry_run`.
- The trash browser (Go menu, then C; the palette; the Trash row of Go to a place; commands `go.trash` and `trash.empty`): what the system trash holds, newest first, each row its name first ("report.pdf, deleted Tuesday, D:\work"). Space marks; Enter offers Restore, Delete for good and Empty the trash, each question starting on No. The local provider lists, restores and deletes from the trash on Windows and the freedesktop systems, on worker threads with a time limit; macOS says "The trash cannot be listed on this system." Two new job kinds, Restore and Purge. A restore never writes over a taken name: the plan leaves it out and says so, and the result counts it ("Restored 2 items. 1 name was taken."). Delete for good and Empty the trash list every item first and ask for the typed count over 1,000.
- Free space. A copy or a move to a server with too little room says "Not enough room on build:" and "Needs 4.0 GB, 1.2 GB free." and starts on No. A server that cannot say, or is slower than 2 seconds, gets "Free space on build is not known." and the copy goes on. Say Status ends with the free space of the place you are in ("412 GB free of 931 GB"), once the place has answered.
- Go to a place gains Site, Volume and Trash rows, each saying its kind first. Enter on a site connects through the plugin's own Connect and lands in the folder. Alt+N works in an empty Sites list, and the list refreshes after its commands and after a lost connection.
- Optional components: the release workflow builds `diro-sftp` for each target, and `cargo xtask components --assets FOLDER` adds the programs with their sizes and SHA-256 hashes to the list that is built into diro. Components are published under their own tags (`diro-examples-0.1.0`, `diro-sftp-0.1.0-alpha.1`). A computer with no build hears "No build for this computer." and the `cargo install` line that builds the plugin there. The program finds plugin components in their own folder under `components`.
- The first-run list of optional components is shown: at the first start, once, with nothing chosen, when the list holds something besides the example plugins. The new setting Ask about components again (`components_ask_again`) opens it at the next start; Ask first-run choices again in the Tools menu opens it now.

### The documentation

- New guide: [volumes and the trash](docs/volumes-trash.md). The [optional components](docs/components.md), [panels](docs/panels.md), [remote places](docs/remote-places.md), [settings](docs/settings.md), [known limits](docs/known-limits.md), [index](docs/README.md), [what is new](docs/whats-new.md) and [quick start](docs/quickstart.md) pages say what the Volumes list, the trash browser and the first-run list change. The generated [keyboard](docs/keyboard.md) and [settings reference](docs/settings-reference.md) pages were regenerated.
- New guides: [plugins](docs/plugins.md), [writing a plugin](docs/writing-a-plugin.md), [script commands](docs/script-commands.md) and [optional components](docs/components.md). New pages: [security](docs/security.md) and [what is new](docs/whats-new.md). The [privacy](docs/privacy.md), [known limits](docs/known-limits.md), [settings](docs/settings.md) and [index](docs/README.md) pages say what plugins and components change.
- New guides: [remote places over SFTP](docs/remote-places.md), [the transfer queue](docs/transfer-queue.md) and [hooks](docs/hooks.md). The [plugins](docs/plugins.md), [operations](docs/operations.md), [customizing keys](docs/customizing-keys.md), [security](docs/security.md), [privacy](docs/privacy.md), [known limits](docs/known-limits.md) and [settings](docs/settings.md) pages say what they change. Retries are settings now, and `operations.md` no longer calls them built in.

## 0.1.0-alpha.1

Alpha 1 is a terminal file manager for local folders and archives. This entry was written on Saturday, October 17, 2026. [The accessibility statement](docs/accessibility.md) says what has been checked by ear, and [known limits](docs/known-limits.md) lists what alpha 1 does not do.

### Two panels and the job engine

- Two panels in the terminal, in three layouts: side by side, stacked and single. Every row puts its meaning in its first 40 characters. The hardware cursor stays on the focused row's first cell in every state, so a screen reader and a Braille display follow it.
- Moving and finding your way: the arrow keys, type-ahead, path jump, go to a path or a place, folder history, and sorting with the Norton keys and a Sort list. Marking by space, by pattern, by range and by inverting, with the count said in words.
- Copy, move, rename, make folder, duplicate, the trash, a separate permanent delete, a file clipboard and Undo. Every delete lists what it will remove and starts on No.
- Jobs with a plan before anything is written, progress in words that changes slowly in screen-reader mode, and a conflict list for each name that is taken, with "apply to the rest".
- A job engine that creates, verifies and only then destroys. A replaced file goes to the trash first. The undo journal is written to disk before the first step, so Undo works after a restart. A lost network is retried, and a stalled copy is named as stalled.
- The trash is used only where it can be trusted. Where it cannot, the delete is listed and asks, starting on No. Long paths work at any depth.
- Settings, themes and menus: a config folder and a state folder (or `--portable`), a Settings list with help on every row, 24 themes that each report their contrast in words, menus and banks you can change, a command palette that finds any command by name, and a key bar on the last line. A settings reference is generated from the program's own list.
- A keyboard sheet for every key, generated from the keymap, with the keys terminals keep and the keys screen readers keep marked.

### Archives, the viewer, the quick view, split and join, links and permissions

- Archives open like folders: zip, 7z, tar, tar.gz, tar.xz and xz, and a split archive as one. Copy out, Unpack, Pack and Test archive are jobs with a plan, a question and Undo. Passwords go through a masked prompt that says what it is for. Limits protect you from an archive made to fill a drive, and a name that would leave the folder is skipped and said.
- The viewer on F3: lines, wrap, line numbers, jump, search, hex mode, following a growing log, large files, and code colored for nine languages, with commands that say each word's kind by ear.
- The quick view on Shift+F3: a live preview of the focused file in the other panel. Tab goes into it to move by line, heading, paragraph, table cell and link, and to search it. It reads Markdown, plain text, code and the formats of carta (Org, reStructuredText, MediaWiki, DokuWiki and Jira). Open in textweaver hands the file on.
- Split and join: seven built-in sizes (email, GitHub, CD, FAT32, DVD, Blu-ray and floppy), equal parts, custom sizes and your own presets; a checksum file written last; a join that names a gap and checks the result.
- Links, permissions and times: symbolic links, junctions and hard links; change a link's target in one step; permissions said in words before the octal number, with a recursive option and Windows attributes; copies, moves and unpacks keep modified times; a details list for any entry.

### Finding, remembering, comparing and keys

- One filter language for the panel filter, select by pattern, Search and saved searches: names, kinds, sizes, dates, labels and file contents. A filter that cannot be read is explained in two spoken parts, and Say filter reads one back in a sentence.
- Search: Find files with a results list of real files, content search, skips said as sentences, saved searches, the Space list (by kind, by age, largest items), folder sizes and the newest files.
- Labels in six colors that never use red or green, with favorite-label keys; bookmarks with alias letters; a History list of places; and a view saved for one folder.
- Compare files: the verdict first in 40 cells, then the counts, the direction and one row for each change. Nine cases that sound the same are named; binary and large files are handled; compare properties and select the differences.
- A Keys list that shows every command's key, Change key that listens for a key and checks it, a key test and a key probe, and six key presets: diroxide defaults, Total Commander, Midnight Commander, Explorer and Finder, Worker and vim-style, each with a generated sheet. Your changes go to `keymap.toml` without losing your comments.
- Watch this folder: one polite "Arrived" line when a new file has finished arriving.

### The command line

- `diro`, `diro PATH` and `diro LEFT RIGHT` open the terminal screen; `--inline` draws below the prompt, `--theme` picks a theme for a session, `--portable` keeps settings beside the program, and `--cwd-file` with `diro init` leaves your shell in the folder you quit in.
- Subcommands that print plain lines, name first: `diro ls`, `diro search`, `diro diff`, `diro watch`, `diro archive` (list, pack, unpack and test), `diro split`, `diro join`, `diro keys` (check, print, preset, test and probe), `diro completions` and `diro serve --stdio`.
- Exit codes are the same everywhere: 0 done, 1 failed or nothing found, 2 wrong use and 3 partly done.

### The documentation

- A guide for every area above, a quick start, an installing guide, terminals and troubleshooting, the known limits, privacy, the accessibility statement and the screen reader guide with a check you can run. A documentation check keeps every link alive and every guide ending with a See also list.
