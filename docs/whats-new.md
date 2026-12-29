# What is new

This page says in plain words what each alpha added. [The changelog](../CHANGELOG.md) has the full list, by area, and [known limits](known-limits.md) says what is still missing.

## Alpha 7

What alpha 7 added, released on Monday, December 28, 2026: search inside archives made whole, files added to a zip, the trash, the volumes and the search results as lists inside a panel, the folder tree as the system's tree on Windows, and repairs. The owner's listening check of alpha 7 has not been done: nothing in this section has been heard on a screen reader or read on a Braille display.

### Search inside archives

- A result inside an archive says so right after its name: "notes.txt, in zip course.zip, week1, in work, 4.0 KB". `diro search` prints the same rows.
- The search says what it could not search, and why: locked archives, archives that need 7-Zip, archives too deep to enter, and files too large to read. A locked archive never interrupts a search.
- Search locked archives, a new command in the Search menu, asks for the password of each locked archive the last search skipped, and adds what it finds to the same results.
- Enter on a result that is a file inside an archive opens it in the viewer. Copy on results inside one archive unpacks them into the other panel's folder.
- The option stays off until you turn it on. [Search](search.md) has the guide.

### Adding files to a zip

- Copy, Move, Copy to, Move to and Paste add files and folders to a zip. Before, each was refused.
- The question always comes, and starts on No. Every name that is taken is asked before anything is written: Skip, Replace, Keep both, or one answer for all.
- The zip is written again beside the old one and tested before it takes the old one's place. The old one goes to the trash, so Undo brings it back. A cancel or a failure leaves the zip as it was.
- A Move removes its sources only after the new zip is tested and in place, to the trash where there is one.
- `diro archive add` does the same from a shell. It says its plan and asks first, with `--yes` for scripts and `--move` to remove the items afterward.
- A 7z, a tar and an archive read through 7-Zip are still never changed. [Archives](archives.md) has the guide.

### Lists inside a panel

- Trash in this panel, Volumes in this panel and Results in this panel show their list inside the active panel, over its folder. The dialogs stay as they were. The commands are in the menus and the palette, and have no keys of their own.
- In the trash list, Enter offers Restore, Delete for good and Empty the trash, with the trash browser's own questions.
- In the volumes list, each row says its state first, and Enter offers the actions of the Volumes list.
- In the results list, rows join as they are found. F2 pauses the search and Escape stops it. F5 copies, F6 moves, and F8 or Delete moves to the trash: the marked results, or the focused one.
- The files are checked before a job on results. One that is gone stops the whole job, and one that changed since it was listed is named first: "Changed since listed: notes.txt. Press again to go on."
- The folder beneath a list is not touched. Undo and the quick view are refused over a list, in words: "Undo is not run over a list. Leave it first." and "No quick view over a list."
- [Panels](panels.md) and [Search](search.md) have the guides.

### The folder tree as the system's tree, on Windows

- With the setting "Folder tree read as" (`tree.roles`) at `tree`, a screen reader on Windows gets the system's tree and tree items, with the level, the place among siblings and whether a folder is open as values. The default stays `list`. No screen reader has been run on the tree yet.
- On Linux and macOS the list stays, and one line says so once: "Folder tree: a list on this system." [The folder tree](folder-tree.md) has the guide.

### Repairs

- A command chosen in the palette or a menu over a results list acts on the results, as its key does. Before, it closed the results and ran on the panel beneath.
- A job into a folder that a plugin's list covers always asks first, and names the folder.
- Delete, Rename and Make folder inside a zip keep each file as it was, locked or plain.
- A rare freeze on Windows, when a panel left a folder at the same instant another part of the program opened one, is repaired.
- With `DIRO_NO_START` set to `1`, diroxide starts no program and opens nothing through the system. Test runs in the repository set it.

## Alpha 6

What alpha 6 added, released on Wednesday, December 16, 2026: saved tasks, scripts saved from a plan, the folder tree in the terminal and in the window, extended attributes, music tags, rename by a file's details, duplicates replaced by links or deleted for good, new disk images, GitHub commands, phones over USB, and the follow-ups to alpha 5. The owner's own check of alpha 6 passed on Friday, December 11, 2026. No real phone, no real GitHub account and no real scheduler took part in the checks.

### Tasks and scripts

- Save as task keeps a plan from Synchronize or from Batch rename under a name. The task is one small TOML file, and saving it never runs it. The Tasks list, in the Tools menu and the palette, holds your tasks with Run, Dry run, Edit, Remove and the runs of each. New task opens a form, so you do not have to write the file by hand. [Saved tasks](tasks.md) is the new guide.
- Run shows the plan first, then asks, and the question starts on No. A task that removes or replaces asks for your approval once, and asks again whenever the task changes. What it removes or replaces goes to the trash where the place has one, and one Ctrl+Z undoes a run.
- A run with nobody there, from a schedule, refuses what is not approved yet. A mirror removes only names you approved under a listing. A task that you approved and that trashes by a filter acts on whatever matches at each run, with no listing read first. Your approval and the trash are what bound it. A task whose filter names a label, or whose rename needs file details, is refused in words.
- diroxide never schedules anything. The schedule line prints a command for you to register yourself.
- Save as script writes a plan or a task as a `diro` command line, a shell script or a PowerShell script. It writes a new text file and never writes over one, and diroxide never runs it. A script lists its steps and does them only when you start it with its run switch. A plan that trashes or replaces is saved as a `diro` command line only. [Scripts](scripts.md) is the new guide.
- `diro task` lists, shows, runs and schedules saved tasks from a shell, with `--dry-run`, `--unattended` and `--report`. `diro sync` and `diro rename` take `--script`, and `diro rename --undo` takes back the newest rename. Jobs from the command line are kept in a journal, so an undo can find them.
- A task's name cannot be one Windows keeps for a device, such as `con` or `nul`, and an edit cannot rename a task: it says "a name cannot change; save it as a new task". Synchronize says in words when a panel shows a plugin's list or a mode would write into an archive.
- Watched folders are tasks too: the task form and the Tasks list make and show them. [Watched folders](watched-folders.md) says how a watched folder and a saved task differ.

### The folder tree

- The folder tree is a list of folders beside the two panels. A row says its name first, then its level, then whether it is open. Nothing is read until you open a folder. In a terminal it is a column at the left of the panels. In the window it is a list box named "Folder tree".
- Copy and Move into the focused folder use the ordinary plan and the ordinary question, which starts on No. The tree has its own keys. In the window its key is Ctrl+Shift+E. `tree.show` turns it on at the start.
- In alpha 6 the window does not offer the system's tree role, and the setting `tree.roles` is not read there. [The folder tree](folder-tree.md) is the new guide.

### Extended attributes, tags and labels

- The extended attribute editor lists a file's attributes, or on Windows its streams, and adds, edits and removes them. Add never replaces. Only plain text is edited, and a system item is read only. Each change is one job with one Undo. [The details view](details.md) has the new part.
- Edit tags writes the tags of MP3, FLAC, Ogg Vorbis and M4A files. The tags go into a checked copy, the copy is swapped in, and the old file goes to the trash last. Several files are all or nothing. The question starts on No. [Editing music tags](tags.md) is the new guide.
- A tag write is refused, in words that start with the file's name, when the file has other names, or when the copy cannot take the original's rights or owner. The form's title says how many fields are filled, and the rows of a write start with the field, as "Title: New Title, was Example Song". The undo of a refused write's cleanup leaves the copies in the trash and says so.
- Edit labels as text opens the labels of several files in your text editor, one line a file. diroxide lists what would change before it asks, and one Undo puts every file's labels back.

### Rename

- Two new rules: "Plain letters for accented ones" and a Unicode form, composed or decomposed. A template can use a file's details, such as the date a picture was taken. Save as task and Save as script are rows at the end of the rules list. [Batch rename](rename.md) says how.
- A row that changes only the Unicode form says "sounds the same" after the old name.
- When a batch rename skips a name that changed while the job waited, the line says so: "2 renamed, 1 not: it changed since the plan: another entry has its name".
- `diro rename` gains `--format`, `--accept-care`, `--skip-problems`, `--sort`, `--undo` and `--script`. Without `--accept-care` a batch with a care row is refused: the line says so.

### Duplicates

- Find duplicates can now replace the marked copies with hard links or with symbolic links, and the copy goes to the trash. Delete for good removes the marked copies with no trash and no Undo, so it asks twice, and the second time you type the count. Every act compares the bytes again right before it changes anything.
- A hash cache makes a second search read less. A collection can be the place to search. Pause reaches every job of the duplicates lane. [Duplicates](duplicates.md) has the changes.

### Disk images

- Create disk image makes a new ISO image or a new FAT image from files, without any outside program. The plan comes first, the image is written to a part file, read back and compared, and only a whole, checked image is put in place. A name that is taken is refused, so an image is never written over a file. The question starts on Cancel. [Disk images](disk-images.md) says the rest.
- A damaged or hostile ext disk image that claims an impossibly large table, or blocks over 64 KiB, is refused with a line that says why. Before, it stopped the disk image plugin, which then started again at its next use.
- A damaged or hostile FAT disk image whose boot sector holds numbers that cannot be right is refused with a line that says why. Before, the reader went on with numbers that had wrapped around and read the wrong places of the image.

### GitHub

- The git plugin posts a gist, lists your gists to show or delete one, makes a new repository from a folder or from marked entries, and reads your repositories as a place that is read only. It needs the `gh` program and its sign-in. The account name and the token are read from `gh` and never kept or shown.
- Nothing is made or sent before a Yes. The question for a new repository is "Make a repository here and on GitHub?", it starts on No, and a No leaves your folder as it was: "Nothing was made and nothing was sent." A repository is private unless you choose public, and a gist is secret unless you choose public. The folder is checked for files that look like secrets first. Deleting a gist is for good. [Git](git.md) has the new part. Nothing here was tried against a real GitHub account.

### Phones

- A new optional plugin reads a phone or a camera over USB, in its file transfer mode, as a place. It lists folders, reads files and writes them. A phone has no trash, so a delete there asks its own question first. No real phone was part of any check. [Phones](phones.md) is the new guide.

### Plugins

- Plugins can be told when a folder you watch changes (`folder_changed`, paced, at most 6 notices a minute for a folder) and when a saved task ends (`after_task`). A plugin can say that its columns are stale. Its own keys appear in the Keys list, where you can change, remove or reset them. A form or a diff that is too big is refused in words, and a script whose file or folder others can change is checked before it runs, on every system. [Hooks](hooks.md) and [Writing a plugin](writing-a-plugin.md) say more.

### Smaller changes

- A lone locked tab says "locked". Free space that answers late is shown late. A terminal editor started from a terminal gets the terminal. The session remembers a minisign key after a good check, and never prints it in a debug line. A hex line of an attribute holds 8 bytes. A task's save tries again for a quarter second when another program holds the file. On a Mac, undoing a copy removes a made folder that holds only Finder's hidden file. The duplicates job says "Deduplicating" while it works.
- A compare shows its progress on the Jobs line: "Comparing: 1,200 entries, in photos".
- Keep folders, when you copy or move out of a flat view, now works for a Copy too, to any depth.
- An undo line counts the items that went to the trash, not the steps the job took.
- `cargo xtask demo-tools` builds the demo set for alpha 6, with its own steps file.
- The syntax highlighter has a ceiling of 500 bytes and 500 characters for a line, so one very long line cannot make it slow. The `zip` and `calamine` libraries were raised to versions that answer security advisories, RUSTSEC-2026-0548 and RUSTSEC-2026-0628. [The changelog](../CHANGELOG.md) says what each fixed.

## Alpha 5

What alpha 5 added, released on Saturday, November 14, 2026: tabs, batch rename, comparing and synchronizing folders, duplicates, the flat view, collections and recent files, four new command line commands, and the follow-ups to alpha 4. Nothing here has been heard on a screen reader or read on a Braille display.

### Batch rename

- Batch rename renames the marked entries by rules, with a preview of every new name before anything changes. The preview is the plan: one row for each entry, problems first, each row starting with its state, "Problem, name taken: c.txt becomes taken.txt". The count line comes first: "2 problems. 46 of 50 files will change."
- The rules replace text or a pattern, insert and remove by position, make a name from a template with a counter and dates, change case and tidy spaces. A pattern refuses look-around and a backreference in words, with the way round them. Passes chain, and presets keep a set of rules by name in `rename-presets.toml`.
- Swaps, rings and a change of case only go through temporary names. A name already taken is a problem row, never an overwrite. The question starts on No, the folders are read again before it runs, and one Ctrl+Z puts every name back.
- Edit names in editor opens the new names in your text editor, one a line, each with its old name in brackets so a moved line still finds its file.
- F2 with several entries marked opens Batch rename. Rename one by one keeps the old stepping. In the preview Space skips a row and F2 edits it. The question names the folder, "Rename 3 files in photos? No is the default. y or n", and a finished batch says "Renamed 3 files." `diro rename` is the same engine for a shell, with `--dry-run`. [Batch rename](rename.md) is the new guide.

### Compare folders and synchronize

- Compare folders says what differs between the panels' folders, by size and time (within two seconds), by size only, or by contents: "17 differences in 1,202 items: 12 only here, 3 only there, 2 different. 1,185 same." Rows say here and there, never left and right, and start with their status: "Only here, inner.txt, in sub".
- Synchronize turns the result into a plan in five modes: update either panel, mirror to either panel, or both ways with the newer file winning. The plan is read before anything happens, Space leaves a row out or takes it back, a row can be turned around, and the question starts on No. When a folder changes after the compare, the result says "Result is old: folders changed" and Synchronize waits for Compare again. The plan's title is short, "Update the other panel: 2 changes", and `diro sync` prints the same short row words. A replaced or removed file goes to the trash first, one Ctrl+Z undoes the run, and a file that changed after the compare is skipped.
- `diro diff` compares two folders too, and `diro sync` synchronizes from a shell, with `--dry-run`. [Synchronize](synchronize.md) is the new guide, and [Compare files](compare.md) says what two folders do.

### Duplicates

- Find duplicates finds files with the same contents in this folder, the marked entries or both panels. It groups by size, then by the first and last blocks, then by a full BLAKE3 hash, and compares bytes on request. The groups read largest waste first: "1 group, 2 files, 11 bytes to free".
- Five rules choose the copy to keep, and none marks a whole group. Space or Enter on a copy changes its mark. Hidden files follow the panel and are left out before anything is hashed. The only way out is the trash, after every kept and every marked copy is read again, and the report starts with the bytes freed: "Freed 4.0 KB: moved 2 items to the trash." `diro dups` prints the same groups and never removes anything. [Duplicates](duplicates.md) is the new guide.

### Lists that are not folders

- The flat view lists every file below a folder in one list. Collections keep named lists of places, and removing an item never touches its file. Saved searches run again when opened. Recent files lists what you opened or edited with Enter and F4, from a list too. Save as collection, Collect and Remove missing items work on the list on the screen, from the palette, the menus and the list's Actions, and the list stays open. Copy or Move out of a flat view asks "Keep folders, or all in one folder?", and Keep folders works for a Move one folder level down. `diro -` makes a list from paths another program prints, and opens it in the app on a terminal. [Flat view, collections and recent files](collections.md) is the new guide.

### Tabs

- Each panel can hold several folders as tabs. Ctrl+T opens a new tab, a copy of the one you are in: "New tab: diroxide-app, tab 2 of 2". Ctrl+W closes it. In the window Ctrl+Tab, Ctrl+Shift+Tab and Alt with a digit move between tabs. In a terminal the View menu's Tabs submenu (Alt+V, then N) holds every tab command.
- A tab is said with its folder first: "Documents, tab 2 of 3". A lock is said after the number only when one holds: "Documents, tab 2 of 3, locked". A panel with one tab says nothing about tabs, and no tab bar is drawn.
- Each tab keeps its own folder, sort, filter, columns, marks, cursor and history. Only the tab you are in is watched.
- Lock tab keeps a tab where it is: closing it asks first, starting on No, and a change of folder opens a new tab instead. Pin tab lets a tab move freely and remembers its base folder for Go to base folder.
- Undo close tab brings back the last 16 tabs you closed, newest first, for this session. The tab list reads every tab of a panel, and Move tab and Copy tab send a tab to the other panel.
- Save tab set keeps both panels' tabs under a name, in `tab-sets.toml`, and Load tab set brings them back in place of the open tabs. The next start restores every tab. The session file is version 2 now: alpha 4 can still open it, and forgets the tabs when it writes. [Tabs](tabs.md) is the new guide.

### Settings, files and privacy

- Remember recent files (`recent_files`, on) keeps up to 50 files you opened or edited from diroxide in `recent.toml` in the state folder, on this computer only. Off: nothing is kept, and the list is emptied. [Privacy](privacy.md) says that `session.toml`, `tab-sets.toml`, the saved searches and `recent.toml` hold paths.

### The window and the build

- In the window, with more than one tab in a panel, the tab follows the place in the title ("work, tab 2 of 2 - diroxide"), the panel's list name and the other panel's header. Each panel's list says its columns after its name: "Columns: Name, Type, Size, Modified". On macOS Next tab and Previous tab stay on Control.
- A change to the column setting reaches every tab, parked and closed ones too.
- `cargo xtask version --check` checks every place that carries the version, before a tag.

### Smaller changes

- F4 no longer starts a second editor on a file that is still starting: "Editor already started on f1.txt". A Windows program with a window of its own is started through the system's shell on its full path, and console programs start as before. When diroxide finds textweaver, it is the default editor, after the `editor` setting and the VISUAL and EDITOR variables.
- Encrypt with gpg, as text and Sign with gpg, as text make ASCII armor, `NAME.asc`. Move into month folders is planned by the engine, so a plugin's before-move hook runs for it. The duration and dimensions columns sort as numbers. Undo for removing a mark says "Undid mark removal: 1 item is back".
- Refusing to write a RAR archive now says "RAR is read only in diroxide", shorter, so it fits a 40-cell Braille line whole.
- A gpg key's passphrase is asked through the same hidden prompt as a locked file's, and still reads "Passphrase for key ending 4E7B (hidden):" in 40 cells.
- Listing a folder and reading one entry's facts do less work, most of all on Windows, where each entry is opened once and not twice. Measured back to back on a busy machine, listing took 80, 18 and 49 percent of its old time in three runs, and a stat 52, 32 and 66 percent. A quiet machine has not measured it yet; [the bench](dev/bench.md) has the record.
- The nightly fuzz run's finds are fixed: a virtual disk that claims huge parts, a picture whose header made the reader go over the same bytes again, a tar that began with the name of another format, and a name in a checksum list that came out as a place on another drive after its `.` part was dropped. [Fuzzing](dev/fuzzing.md) tells each.

## Alpha 4

What alpha 4 added, released on Sunday, November 8, 2026. The sections follow the order you meet things in: the helper programs, what a file is, what is in it, what you can do with it, and then the window, the plugins and the command line.

### Tools and optional components

- diroxide knows 22 helper programs, 23 on macOS: ImageMagick, FFmpeg, pandoc, 7-Zip, Tesseract, git and the rest. It looks for each in `tools.toml`, in the installed components, on PATH and in the folders the program's own installer uses, and says which step found it: "pandoc: 3.9.0.2, on PATH". A feature that needs a program says so, names it and says how to get it. Nothing runs an install command. [Tools and diro doctor](tools.md) is the new guide.
- The Tools list, in Settings, the Tools menu and the palette, shows each program and where it was found, or what it would download. `tools.toml` gives a program a path, turns it off, or marks it needed.
- Helper programs are optional components now. pandoc, 7-Zip, FFmpeg, ImageMagick and GitHub CLI come from their publishers, each pinned by size and checksum, where a file exists for your computer. Where none does, you hear the install command for your system. A few files are held for now, ExifTool for Windows among them. [Optional components](components.md) lists them.
- Four plugins are components too, in the release files: the SFTP places, disk image, git and Encryption plugins.

### File types and groups

- Every row names its file's type. The type comes from the name at once and from the file's first 64 bytes in the background, so a row can say "type pending" for a moment and then change quietly. When the two disagree, the details say so: "Name says PNG; contents say JPEG".
- 178 types come built in, in 8 groups: images, music, video, documents, archives, code, text and screenshots. A screenshot is in two groups. A file you add in `filetypes.toml` can be a type or a group of your own. The Groups list in the Select menu selects a group's files, Select by kind lists your groups, and `group:` in a panel's filter takes them. A search still goes by extension, with seven groups.
- A retro pack of 40 old formats is built in and off (`filetypes.retro`). `check.skip` names slow folders whose files are typed by their names alone.
- A type can name what Enter, View, Preview and Convert do, and ten numbered actions. Actions for this file, in the File menu, lists them. Open with lists the programs each system has for a file, and on Windows hands "Choose another program" to the system's own dialog.
- The viewer and the quick view have an encoding chooser: "Encoding of legacy.txt", the automatic choice first, then 29 encodings grouped by language.
- A theme file can give a group a color with `[group-colors]`, drawn in the window and in the terminal. [File types and groups](file-types.md) is the new guide.

### Previews and the details view

- The quick view reads more: pictures said in words from their headers, SVG drawings read as a screen reader reads them, sound and video through ffprobe, archive listings, PDF, Word, EPUB, OpenDocument, RTF, spreadsheets and delimited text, each with caps that keep a hostile file from stalling it. Nothing is played.
- Preview, in the View menu, runs the helper programs on the focused file at once. The setting `quick_view.auto_preview` decides whether they also run by themselves, and it is off in screen reader mode. Read text in picture has Tesseract read the words in a picture, as a job Cancel stops.
- Alt+Enter lists every fact about the focused entry in ten groups, the most important first. A file always has a Privacy row ("Privacy: nothing private found") and a Checksum row ("Checksum: not computed"). The facts read from inside the file join the list a moment later: "Read 9 more details". An archive says "Entries: 8 files, 2 folders" before its size. Closing the list stops the read, ffprobe included.
- Show all asks ExifTool for every tag. Say details, Copy details and Copy all details take a file's details without opening the list, and Copy details leaves the private rows out.
- F3 reads what the quick view reads. A picture opens the picture view in the window and its words in a terminal, and a PDF, a Word, EPUB or other document, a sound or a video opens the viewer on its words, titled "report.pdf, preview". Hex is one key away, H, and back. A PDF's pages show as pictures through pdftoppm, with Page Down and Page Up, and HEIC, AVIF and Photoshop files through ImageMagick. A missing helper is said in words, with its install line. The viewer's line numbers are L, the Line numbers item and `viewer.line_numbers`. [The viewer](viewer.md#pictures-and-documents) has the words.
- [Previews and the quick view's formats](previews.md) and [the details view](details.md) are the new guides.

### Columns, notes and fields

- A key such as `audio.artist`, `doc.pages` or `image.dimensions` in the `columns` setting adds a column read from inside the files. Each row says its cell after its label, "artist Ada Example", and a cell not read yet says so, "artist reading". Sound tags are read for the whole folder, other facts for the rows around the focus, and a few only when you ask with Fill columns. Nothing is read on a remote place, inside an archive or in a folder named in `check.skip`.
- Sorting by a column reads the files first, and above 200 files it asks, starting on No, with an estimate: "Read 12,000 files to sort by Artist? About 40 seconds."
- `[regex_columns]` makes a column from a pattern over the name. A plugin can fill a column too: the git plugin's Git column.
- Set note and Set field, in the Labels menu, keep your own words about a file in `labels.toml`, never in the file. A label, a note and a field now follow a file that diroxide moves or renames, and an undo of that.
- [Columns, notes and fields](columns.md) is the new guide.

### Checksums and privacy

- Checksum computes a file's SHA-256, with BLAKE3 in the same read, and lists the value to read, copy, compare with a pasted one, or save as `SHA256SUMS`, never over a file. A pasted value of another length computes that algorithm.
- Verify checksum finds the list beside a download, or checks every file a list names, the verdict first. A match tells you the file is not damaged, never that it is safe. When a signature sits beside the list it is checked too, and the verdict says whether the list is signed.
- Check before sharing says what a file carries that could say who made it, where or with what, and what a strip cannot reach. Strip metadata into a copy makes a `NAME-clean` copy of a JPEG, PNG or WebP picture without them, and Undo puts the copy in the trash. Remove the internet mark asks first, and Undo writes the mark back.
- [Checksums and verifying](checksums.md) and [Privacy before sharing](before-sharing.md) are the new guides.

### Conversions

- Convert lists the recipes that take the selected files, plans the conversion into the other panel's folder, and asks first, starting on No. 31 recipes come built in, through ImageMagick, FFmpeg, pandoc and pdftotext, and 11 need nothing installed because carta, a converter written in Rust, runs them. A conversion never replaces a file, its report is kept with the last 20, and Undo puts what it made in the trash.
- A file type can name a recipe for its Convert action, and your own recipes go in `conversions.toml`. [Conversions](conversions.md) is the new guide.

### Watched folders

- A folder can convert, move, copy or note each file that arrives, from a task file in the `tasks` folder. You hear what the task will do in words and say yes first, and again after any change. It never replaces or removes a file, and Ctrl+Z never undoes it.
- The Watched folders list, in the Tools menu, shows each task with what it did today, and turns it on or off, pauses it, previews it, shows its log, puts failed files back, says its rule and opens its file. A task says one polite line at a time, pauses with its reason, retries a file after 10 seconds, then 1 minute, then 10 minutes, and pauses after ten failures in a row for one cause.
- [Watched folders](watched-folders.md) is the new guide.

### Archives and disk images

- RAR, CAB, ARJ, LZH, RPM, cpio, ar, spanned zip sets and disk images no plugin takes are read through 7-Zip, read only. Unpacking to disk needs 7-Zip 25.01 or later, and an older one says so. diroxide never writes RAR. A member with accented or Japanese letters in its name is found under a C language setting too.
- Delete, Rename and Make folder work inside a zip. Each rewrites the zip beside the old one, tests it, and only then sends the old copy to the trash, so Undo restores it. The question says the cost and what a rewrite loses, starting on No. The File menu lists Make folder, Rename, Move to trash and Delete for good inside a zip. [Archives](archives.md) has the words.
- A disk image opens like a folder, read only: ISO, raw disks, VHD, VHDX, VDI, VMDK, QCOW2 and squashfs, with their partitions as folders, through the disk image plugin. A partition's row says its words after its name, "Partition 2, home, ext4". [Disk images](disk-images.md) is the guide.

### Encryption and signatures

- The File menu has an Encryption submenu (Alt+F, then Y). Encrypt with a passphrase, Encrypt for a recipient and Decrypt use age, through the Encryption plugin. Encrypt with gpg, Decrypt with gpg and Sign with gpg use your own GnuPG. A passphrase is typed in a hidden field, kept nowhere and wiped from memory when the job ends. Encryption never writes over a file and never removes an original: it asks about moving the original to the trash, starting on No, and says the trash is not secure. Undo says what it did: "Undid encrypt: 1 item is in the trash".
- Verify signature checks a signature beside a file, with gpg or minisign, the verdict first: "Signature good: key ending 8469", then "Good means the key fits, not who holds it." diroxide never fetches a key.
- Verify checksum checks the signature beside a list and says "List is signed: 12 of 12 files match", "List not signed: 12 of 12 match", or the signature's verdict and "List not verified: 12 of 12 match".
- [Encryption and signatures](encryption.md) is the new guide.

### Access and ownership

- The details view says who can do what with the focused file: "You can: read and write", then the owner, the group and the others, the mode, Linux access lists and flags, and on Windows the entries of the access list with where each comes from. "You can" is advice, and the list's help says so.
- Change time sets the modified, accessed or created time to now, to a date you type, or to the other panel's file's, said with its weekday, after asking, and Undo puts the old times back. Change owner changes the owner and group on Linux and macOS, never as an administrator. On Windows it opens the system's Security dialog for the focused item and does not wait for it.
- [Links, permissions and times](links-permissions.md) has both.

### Photos

- Four photo columns, `photo.taken`, `photo.camera`, `photo.pixels` and `photo.kind`, and Sort by date taken, with the modified time standing in where a picture has no date taken, and saying so.
- Next day and Previous day move through the dates. Select the screenshots, Select the bursts and Select pictures with no date mark them. Review pictures goes through them one key an answer, and Move into month folders files them under `2026-10` style folders, as one job with one Undo.
- [Photos](photos.md) is the new guide.

### The window

- The window has a picture view. Show picture, in the View menu and the palette, opens it, and Enter does the same on a picture in the viewer or the preview. Plus and Minus zoom, 0 fits and 1 shows the actual size. A terminal says "Pictures show in the window: diro --gui".
- Copied text now reaches the clipboard on Wayland. A paste under Wayland with no XWayland still reads nothing.
- The window reads your theme files, and says "Unknown theme NAME. Galaxy is in use." once for a name it does not know. The terminal draws a theme's group colors too, at 256 colors or true color.
- Every list and question of alpha 4 has a name of its own in the window, 112 dialog purposes in all, and the window's scripted walk checks the first words of the new ones within 40 cells. [Using diroxide with a screen reader](screen-readers.md) has the lines.

### The plugins

- A plugin can ask a form of several fields, show two texts in the compare screens, describe a folder for the title line, claim the disk images found inside other places, fill a column, and write an output through the host so Undo can put it in the trash. [Writing a plugin](writing-a-plugin.md) says how.
- The git plugin puts the branch and the number of changes in the title line and a Git column, lists the changed files, stages, commits, stashes, fetches, pulls and pushes, and shows the log, blame and diffs, and its questions start on No. A repository you did not make is asked about before git runs anything from its own configuration. [Git](git.md) is the guide.

### The command line

- `diro doctor` says what this `diro` has and finds, one fact a line, name first. Its exit codes are 0, 1 when a tool you need is missing, and 2 for wrong use.
- `diro sum` computes and checks checksums, with `--algorithm`, `--list` and `--check`, and `diro info` prints a file's details as plain lines.
- `diro convert` converts from a shell, with `--to`, `--recipe`, `--out`, `--conflicts`, `--recursive`, `--dry-run`, `--report`, `--json`, `--print0` and `--list`, and the family's exit codes, 0 to 3.
- `diro watch --task NAME` runs a watched folder's task from a shell, with `--once` for a catch-up scan that a scheduler can run, `--dry-run` and `--list`.

### For people who build diroxide

- `cargo xtask demo-tools PATH` writes the demo set of the alpha 4 check, the same bytes every run, with a steps file. [Building](dev/building.md) says what it makes.
- The nightly fuzz run covers all five fuzz folders, 39 targets, and the bench has a baseline of its own. Six tests that failed now and then under load were made steadier. [Fuzzing](dev/fuzzing.md) and [the bench](dev/bench.md) say more.

## Alpha 3

What alpha 3 added, released on Tuesday, November 3, 2026.

The GUI, a window version of diroxide.

- The window is built, and on a desktop it is what `diro` opens. Typing `diro` opens a window with the two panels, the status bar and the key bar, where the earlier alphas opened the terminal. `diro --tui` opens the terminal, `diro --gui` asks for the window outright, and the setting Opens in (`frontend`) set to `terminal` makes a bare `diro` open the terminal. Over SSH, with no display, with a pipe or a file, and in a build made without the window, `diro` still opens the terminal. [The GUI](gui.md) is the new guide: how the window opens, its parts in reading order, its keys and menus, what it says and when, and what it does not do yet.
- Each panel is one list, and each row is an option that a screen reader reads name first, with "selected" as a state and the position as a property. The focused row is what a screen reader follows. The title line, the two panels' sort buttons, the status bar with its two lines and the key bar are named parts of the window.
- Messages go to a live region by importance. Normal is said politely, high is said at once, and low is only shown. The program's start-up lines are held until a screen reader asks for the window, then said once.
- On Windows the menus are the system's menu bar. It stays hidden until Alt pressed alone, F9, F10 or Alt with a menu's letter shows it. On Linux and macOS the menus are lists in the window.
- New settings: Opens in (`frontend`), GUI graphics (`graphics`) and GUI menus (`menus`). Hide the menu bar (`auto_hide_menu`), which did nothing before, now works on Windows. New options: `diro --graphics NAME`, `diro --background` and `diro --log FILE`. When you ask for the window and there is no display, or when every way of drawing fails, one sentence is said and the terminal opens.
- The key bar and each panel's sort buttons are buttons with names and keyboard shortcuts. A click focuses a row, and a double click opens it.
- The fonts are inside the program: Atkinson Hyperlegible Next and Atkinson Hyperlegible Mono. [Installing diroxide](install.md#what-the-gui-needs) says what the window needs and what it costs to build.
- Reports read the window's accessibility tree through UI Automation on Windows and AT-SPI on Linux, with no screen reader. Nobody has listened to the window yet.
- Not in the window yet: an icon on macOS, your own theme files, and a native menu bar on macOS.

The window's dialogs, viewer and quick view.

- A confirmation is two real buttons, No first, with the focus on No, and a list to read of what it touches: "Listing, 3 lines". A question is named by its first line, and a long message is a list read line by line: "Message, 11 lines". A password has a check box, "Show the password" (Alt+S). A dialog's name is said once. Every dialog the program can open, 77 of them, is drawn and tested. [The GUI](gui.md#the-dialogs) has the shapes.
- Fields with completion are combo boxes, a paste types its first line, and every field except a password field takes an input method's text. Copied text, such as a file's path, goes to the system clipboard.
- The viewer (F3) takes the panels' place as one list of the rows on screen, in text or hex, and a file of 100,000 lines is a screen of nodes. The quick view (Shift+F3) is the other panel's list, "Right panel, Preview, notes.md".
- A running job shows a progress indicator, "Job progress", that moves with the jobs line and is not spoken by the program. Escape stops the job in front. The Jobs list works in the window, with Pause, Held rows, and Retry and Forget on the Interrupted group.
- Change key in the Keys list takes a real key press, such as Ctrl+Shift+K, and saves it to `keymap.toml`.
- Shell here, Run a command and F4 start the system's terminal or the editor in a window of their own, and the window goes on: "Started a shell in work", "Started the editor on notes.txt". There is no "exit the shell" line in the window.
- The toolkit's helper window on Windows is named "diroxide background helper".

Themes, drawing without a graphics card, and focus mode.

- The window draws all 24 themes, your `[colors]`, and Windows' High Contrast, and it can follow the system's light or dark setting. A theme chosen, in Settings or with Next theme, is said once with its contrast verdict: "Theme Galaxy Light, meets AA" or "Theme Nord, below AA: 1 check falls short". Ten themes fall short of AA. The window draws the parts that fall short in the text color and says how many. `diro --theme NAME` works in the window. [Themes and colors](themes.md) is the new guide.
- Your own theme files are found by name. The program reads the theme files in your `themes` folder when it starts: the Settings theme chooser lists them after the built-in themes, Next theme steps through them, and the verdict is said. The terminal draws them, as before. The window does not read them yet, and draws Galaxy for a name it does not know.
- A graphics card is no longer needed. With none, or only a software adapter, the window draws on the processor itself, and `--graphics software` asks for that. The window says once, "Drawing on the processor: no graphics adapter was found." `diro --log FILE` records how the window drew. [The GUI](gui.md#how-the-window-draws) has the order.
- Focus mode and full screen fade the title line, the status bar and the key bar after three seconds of rest. Any key brings them back. The fade says nothing. Both are commands now, in the View menu (Full screen, letter U, on F11; Focus mode, letter M) and the palette, and each says what it did: "Full screen on.", "Full screen off.", "Focus mode on: the bars fade after three seconds." and "Focus mode off." The Settings switch says the same words. In a terminal, Full screen says "Full screen is the window's; the terminal program may have its own." and changes nothing, and Focus mode says "Focus mode on, for the window; the terminal keeps its bars."

The icon.

- diroxide has an icon, its mark. On Windows, Explorer shows it for `diro.exe`, and the taskbar and the title bar show it on the window. On Linux, the AppImage carries it in every size a desktop's icon theme asks for, and in two menu entries: "diroxide", which opens the window, and "diroxide in a terminal", which opens the terminal. macOS shows no icon yet. [The GUI](gui.md#the-look) says more.

A quit keeps a copy's part file.

- A quit now stops a running copy the way a lost connection does. A copy of 4 MiB or more on this computer's disks keeps its part file, and Retry on its Interrupted row at the next start goes on from it: "Resuming big.bin at 2.1 MB of 5.2 MB". Cancel still removes the part file. [The transfer queue](transfer-queue.md#the-queue-at-the-next-start) has the details.
- The program now has a state word for a held job, so a lone held job says what it holds: "Moving to the trash is held in line". The first start in the window says "The key bar names the keys."

Plugin lists inside a panel.

- A list of rows that are not files, such as the changed files of a git folder or the Sites list, opens inside the panel the plugin names, over the panel's folder, instead of over both panels. The focus moves to that panel. You hear the list's name, its count and the panel first, with the plugin's name last: "Changed files, 2 rows, left panel (Changed files)".
- The panel's keys work on the list's rows. A file key such as F5 says "This row is not a file." Left, Backspace and Alt+Up leave the list and say "Plugin list closed (Changed files)", and then the folder again. [The panels](panels.md#plugin-lists) has the rest.

Pause for waiting jobs, and the queue across restarts.

- Pause on a job that waits its turn holds it in its place: "Held: copy 12 items to build". The jobs behind it can start. Resume lets it go: "Back in line: copy 12 items to build". Pause all jobs holds every waiting job, and Resume all jobs lets them go.
- The queue is kept across a restart, in `queue.json` in the state folder. The next start says once, "2 jobs were interrupted by the last quit. The Jobs list has them.", and the Jobs list shows them first, under "Interrupted, 2 jobs". None of them starts on its own. Enter on one offers Retry and Forget. [The transfer queue](transfer-queue.md#the-queue-at-the-next-start) has the details.

The nightly fuzz run.

- Every night the project feeds random input to the code that reads what other people make, for ten minutes on each of 17 targets: names, filters, archives, the highlighter, the components list, plugin messages, script headers and the SFTP plugin's packets. A crash fails the run and saves the input that caused it. This changes nothing in the program you run. It looks for bugs before you meet them. [Fuzzing](dev/fuzzing.md) is in the contributor pages.

## Alpha 2

Plugins, script commands and optional components.

- Script commands. A one-file script in bash, Python, PowerShell or a batch file becomes a command by adding a few comment lines at the top. It gets the selection in a list that holds any name, tells diroxide what to say and what to do next, and ends with an exit code that diroxide says in words. [Script commands](script-commands.md) has the details.
- Plugins. A plugin is a folder with a `plugin.toml` and, if it needs code, a program in any language that talks to diroxide in lines of JSON. It can add commands, lists of rows that are not files, and places. A plugin with no code of its own can run a program such as a diff tool or pandoc. [Plugins](plugins.md) and [writing a plugin](writing-a-plugin.md) explain both sides.
- Nothing runs until you say so. Turning a plugin on shows what it runs, what diroxide checks, and what the plugin only promises, and the answer starts on No. If the plugin's manifest or its program changes, it asks again. `diro --no-plugins` starts with every plugin off.
- A plugin cannot pass for diroxide. Everything it says ends with its name, so the meaning stays in the first 40 characters of a Braille line. [Security](security.md) says plainly what a plugin could still do.
- Optional components. Helper programs, plugins and data packs that diroxide does not ship are fetched only after you say yes, checked by size and SHA-256 before they are used, and removed by a list that shows every file first. [Optional components](components.md) describes it.
- In the program. The Plugins menu (Alt+P) lists Manage plugins and Get example plugins, then the commands of each plugin you turned on. A command runs as a job that Escape cancels. A plugin's questions and lists open as dialogs of diroxide's own, with its name last. The Tools menu has Manage optional components. [Plugins](plugins.md) walks through each screen.
- Ten example plugins, small on purpose: two bash scripts, a Python line counter, a search through the system's own index, a diff-tool opener, a changed-files list, a toy file system in memory, a PDF previewer, a Markdown to Word converter and a folder guard. `diro plugin new` starts your own from the same files.
- The command line. `diro plugin` lists, creates, checks, turns on and off, runs, restarts and tests plugins and scripts. `diro components` lists, downloads, verifies, removes and installs components. `diro run` runs one of diroxide's own commands, or an enabled plugin's, without the panels.
- Privacy. [The privacy page](privacy.md) now says what a plugin can see, and that the one request diroxide makes by itself, the download of a component, asks first and sends only the project's name.

Remote places over SFTP, the transfer queue and hooks.

- Remote places. A folder on another computer opens in a panel like any folder: type `sftp://alice@build.example/srv` in Go to a path, pick a saved site in Go to a place, or open the Sites list. diroxide uses the OpenSSH program on your computer, so your keys, your agent and your known hosts work as they are. [Remote places over SFTP](remote-places.md) is the guide.
- A new server key asks first, with the fingerprint in groups of four digits that a Braille display reads one row at a time. A changed key is refused with no way to accept it, and the command that forgets the old key is shown and never run.
- Saved sites keep a name, a user, a start folder and how the password is kept: never (the default), for this session, or in the system keyring after a question that starts on No. No password is ever in a file. A saved password is never given through a jump host.
- `diro-sftp doctor` is a plain report of which ssh, whether the agent runs and whether the password helper works, with no network.
- The transfer queue. Jobs on a server wait their turn, two at a time for one server. The Jobs list (Alt+T, then J) shows running, waiting and finished jobs, each row with its state first, and lets you move a job, run it now, pause it, cancel it or set a speed limit for it. [The transfer queue](transfer-queue.md) describes it.
- A server that stops answering is one question for all the jobs on it, with Keep waiting first. A copy cut by a lost network goes on from where it stopped when the part file checks out.
- Retries are settings now: three tries, waiting 5, 15 and 45 seconds, and a job can continue and list its errors instead of asking. A Jobs and transfers group in Settings holds seven settings. Quitting asks while a job waits.
- Hooks. A plugin can be asked before a copy, a move, a delete, a rename or a new folder, and stop it with a reason: "Delete stopped: folder is protected. By Folder guard." [Hooks](hooks.md) has the events and the example.
- A plugin's commands take keys from `keymap.toml`, and the Keys list shows them.
- Streamed listings. A big remote folder arrives in batches, says how far it has come, and Escape stops it and keeps what came.

Volumes, the trash and free space.

- The Volumes list (Alt+G, then V). Every drive, mount, connected storage and device is a row that puts its state first: "Mounted: Backup, removable, 412 GB free", "Not mounted: Backup, removable, 931 GB", "Connected: build, sftp, 1.2 TB free". Free space fills in as each volume answers, and a volume that does not answer in 2 seconds says "free space not known", never zero. [Volumes and the trash](volumes-trash.md) is the guide.
- Open, Mount, Unmount, Eject and Hide from a row. The Volume actions plugin, an eleventh example plugin, does the mounting and ejecting with the system's own tool, never with a force option. A busy volume stays where it is: "Could not eject Backup: files are open." Windows has Eject only. Without the plugin the actions are listed as unavailable, with the reason, and the example plugins are offered.
- Hide keeps a volume out of the list, and the Hidden volumes setting says which.
- The trash browser (Alt+G, then C). What is in the trash, newest first, each row its name first: "report.pdf, deleted Tuesday, D:\work". Space marks. Restore never writes over a name that is taken and says so. Delete for good and Empty the trash list every item first, start on No, and ask you to type the count over 1,000. macOS cannot list its trash and says so.
- Free space in the plan. A copy to a server with too little room says "Not enough room on build:" and starts on No. A server that cannot say, or is slow, says "Free space on build is not known." and the copy goes on. Say Status (Ctrl+D) ends with the free space of the place you are in.
- Go to a place has Site, Volume and Trash rows, each with its kind first. Enter on a site connects through the plugin.
- The SFTP places plugin is a component for Windows on x86-64, Linux on x86-64 and macOS, in the release files. A computer with no build hears "No build for this computer." and the `cargo install` line that builds it. [Optional components](components.md) has the details.
- The first-run list. At the first start, a list named "Optional components to get now" opens once with nothing chosen, when there is something besides the example plugins to choose. The setting Ask about components again, and Ask first-run choices again in the Tools menu, bring it back.

## Alpha 1

The first alpha is a terminal file manager for local folders and archives, built to be heard.

- Two panels, in three layouts, with every row putting its meaning in its first 40 characters.
- Copy, move, rename, the trash, Undo and jobs that list a plan before they write anything.
- Archives that open like folders, the viewer, the quick view, split and join, links and permissions.
- One filter language for the panel, select, search and saved searches, labels and bookmarks, and Compare files with the verdict first.
- A Keys list, six key presets, 24 themes, settings with help on every row, and a screen reader guide.
- A command line that prints plain lines.

## See also

- [Known limits](known-limits.md)
- [The GUI](gui.md)
- [Themes and colors](themes.md)
- [Tools and diro doctor](tools.md)
- [File types and groups](file-types.md)
- [The details view](details.md)
- [Previews and the quick view's formats](previews.md)
- [Columns, notes and fields](columns.md)
- [Checksums and verifying](checksums.md)
- [Privacy before sharing](before-sharing.md)
- [Conversions](conversions.md)
- [Watched folders](watched-folders.md)
- [Archives](archives.md)
- [Disk images](disk-images.md)
- [Git](git.md)
- [Quick start](quickstart.md)
- [Plugins](plugins.md)
- [Remote places over SFTP](remote-places.md)
- [The transfer queue](transfer-queue.md)
- [Volumes and the trash](volumes-trash.md)
- [Hooks](hooks.md)
- [Optional components](components.md)
- [Privacy](privacy.md)
- [The documentation index](README.md)
