# The details view

This guide covers the details view: Alt+Enter on a file, folder or archive, the facts it lists and the order they come in, the Privacy and Checksum rows, Show all with ExifTool, and the three commands that take a file's details without opening the list: Say details, Copy details and Copy all details. It also covers the extended-attribute editor, which lists the small named items a file system keeps beside a file and adds, changes and removes them.

The short version: Details lists every fact diroxide has about the focused entry, one fact on each row, its label first, in a fixed order. The list opens at once with what the panel already knows. The facts from inside the file arrive a moment later and join the list, and the focus stays on the row you were on.

What this guide says about the spoken lines comes from their design and from the tests that check each sentence at 40 cells. Nothing here had been heard on a screen reader when it was written; if your experience differs, that is a finding.

## Opening it

Alt+Enter opens the details of the focused entry. Windows Terminal keeps Alt+Enter for full screen, so the sure way is the File menu: Details (Alt+F, then D). The palette has it too.

You hear the list's title and its first row together: "Details of photo.png, Type: PNG". The title is "Details of" and the name. Up and Down read a row at a time, and Escape closes the list.

The list already holds what the panel knows, with "Privacy: reading" and "Checksum: not computed" among the rows. When the file's own facts have been read, the status line says how many facts it found: "Read 9 more details". The focus stays on your row; the new rows come in around it, in their places.

## The order of facts

Every row is one fact, "Dimensions: 4032 by 3024", the label first. The list is in a fixed order, in ten groups. The groups are not headings, only the order the rows come in, so the most important facts are at the start.

1. What it is: "Type: PNG", "Name: photo.png", and "File group: Images". For a type that is also in a second group: "File group: Images, Screenshots". A row that a plugin made, such as a partition in a disk image, adds the plugin's own words: "About: Partition 2, home, ext4".
2. What is in it: "Dimensions: 4 by 3" for a picture, the length of a song, the pages of a document, the entries of an archive: "Entries: 8 files, 2 folders".
3. Its size: "Size: 48 KB (49,152 bytes)", the words first and the exact bytes after. A file under 1,000 bytes says "512 bytes" and no more. A folder says "Size: folder size not computed".
4. Its dates: "Modified:", "Created:" and "Accessed:", each with the date and time in words, where the system has them. The weekday comes first, as in "Saturday, October 10, 2026".
5. Flags: "Attributes:", "Hidden: yes", who can do what with it, the privacy row, and the line that says when a file's name and its contents disagree, "Name says PNG; contents say JPEG". The rows for who can do what start with "You can: read and write" and go on with the owner, the group and the others, the mode, an access list and any file flags, or on Windows the entries of its access list. [Links, permissions and times](links-permissions.md#who-may-do-what) lists them for each system.
6. Yours: "Labels:", the labels you put on the file, then your note and your fields, "Note: call about the invoice" and "Project: Apollo". [Columns, notes and fields](columns.md) says how to set them.
7. Place: "Path:", the full path with any hidden character spelled out, and "Link to:" for a link.
8. Technical facts, such as a codec, a bit depth or an encoding.
9. What the system keeps: "Owner:", "Group:" and "Checksum:". On Windows "Owner: BUILTIN\Administrators" is the owner from the access facts, and on Linux a security label is here too: "Label: user_home_t (SELinux)". Where the access rows say the owner and the group in full, the panel's own "Owner:" and "Group:" rows give way, so each is said once.
10. Where it came from, and how it was read: facts about the program or device that made it, and the "Not read" rows.

A fact the file does not have is not listed. The two exceptions are Privacy and Checksum, which are always there for a file or an archive, because "nothing private found" and "not computed" are answers. A folder has neither, and has no Show all.

A name that needs care adds its reason and the name spelled out in the first group.

Rows from inside the file, such as a photo's camera, a song's tags or a document's author, join their groups as they are read. The rows for who can do what are read the same way, for the focused file or folder only, never for every row of a panel, and a folder gets them though it gets no other facts read. F1 on the list says what "You can" means and what an access list's mask does. A sound or video file's details run ffprobe when you open them, if it is installed, because you asked; they never run by themselves while you move through a folder. A reader of the file itself is given two seconds and 64 MiB, and ffprobe, which is a program, is given 12 seconds. A picture's words come from its header alone and run nothing.

When a reader cannot read something, the last group says so, with the reader in words first and then why: "Not read: picture facts, the file ends too soon". The readers are named as "archive facts", "sound tags", "sound properties", "PDF properties", "document properties", "book properties", "photo facts", "text facts", "picture facts" and "sound and video facts".

### A folder

A folder lists its type, name, dates, place and the rest of what the panel knows, and "Size: folder size not computed". It has no Privacy row, no Checksum row and no Show all row.

## The Privacy row

"Privacy:" says whether the file carries something that could say who made it, where or with what.

- "Privacy: nothing private found".
- "Privacy: location, device": the kinds it found, in a fixed order. The kinds are location, device, people, comments, thumbnail, hidden data, origin and other.
- "Privacy: reading", while the file's facts are still being read.

The private rows themselves are listed in their groups, with the other facts. They are shown and never sent anywhere. Copy details leaves them out unless you ask for all.

## The Checksum row

"Checksum: not computed". The details view never computes a checksum itself. The Checksum command does, and then the row holds what it found, for as long as the file stays as it was: "Checksum: SHA-256: ba78 16bf, ending 15ad". The row keeps only this session's values. [Checksums and verifying](checksums.md) describes the command.

## Show all

For a file or an archive, the last row is "Show all: every tag, read by ExifTool". Press Enter on it to ask ExifTool for every tag it reads. It runs once for the file, and the status line says "Show all: reading with ExifTool" while it works.

- The tags come after the row, one a row, in ExifTool's own order, each with its group in parentheses: "Make (EXIF): Example Camera". You hear "2 more tags, from ExifTool", then the first tag.
- The row itself then reads "Show all: 2 tags below, from ExifTool". Enter on it goes back to the first tag, and ExifTool is not run again.
- Without ExifTool: "More details: ExifTool not found". Nothing runs. [Tools and diro doctor](tools.md) says how to get it.
- A file that is not on a local disk: "More details: not on a local disk".
- ExifTool found nothing more: "More details: ExifTool found no more".

## Say details

Say details says one line about the focused file and leaves the focus where it is. No list opens. It is the same sentence the quick view's preview starts with: "PNG, 4 by 3, 8-bit RGBA" and the size. A folder says "folder".

## Copy details and Copy all details

Both put the details on the clipboard, one fact a line, with the title first: "Details of notes.txt". From a panel they read the file first, so the copy holds the same facts the list would.

- Copy details leaves out the private rows: "Copied 14 details, 2 private left out". With none to leave out it says "Copied 14 details".
- Copy all details keeps them: "Copied all 16 details".
- Show all's tags are copied once Show all has read them. The private ones among them follow the same rule.

Say details, Copy details and Copy all details have no key. They are in the File menu and the palette, and you can give any of them a key in `keymap.toml` ([Customizing keys](customizing-keys.md)) or a button in a bank.

## Extended attributes

An extended attribute is a small named item that the file system keeps beside a file: a note, a label from another program, or on Windows a stream such as the mark that says a file was downloaded. Windows calls them streams. The editor lists them for one file, and adds, changes and removes them.

Extended attributes is in the File menu and in the palette, with no key of its own. It acts on the focused entry. With several marked it says "Several marked; showing the focused one." first.

### What can change, and what protects it

An item is a part of the file as the system sees it, so a change here is a change to the file's own data. What protects you:

- A system item is never changed. The system decides which names are its own, and the editor asks the same question. On Linux every name that does not start with `user.` counts. A row for one says "read only".
- Add never replaces an item. A name that is there already is refused.
- Only plain text is edited. Plain text is valid text with no line break, no tab, no other hidden or control character, and no byte order mark at the start. Anything else is shown as bytes, read only, and cannot be edited.
- An item over 1,048,576 bytes is never changed or removed, because Undo could not keep it.
- Remove asks first, and the question starts on No.
- Every change is checked again against a fresh reading just before it runs. If another program changed the item in between, nothing is done.
- Each change is one job with one Undo.

What is not protected: a removed or changed item is not in the trash. Undo is the only way back.

### The list

You hear "Reading attributes of f1.txt" while it is read. Then the list opens, named by what it holds: "Extended attributes of f1.txt: 3". On Windows, where every item is a stream: "Streams of f1.txt: 2, 1 by the system". With none, the name ends in the word none.

Each row puts the name first, then what the item is:

- "user.note, text, 12 bytes": plain text you can edit.
- "user.icon, bytes, 4 bytes, read only": not plain text.
- "security.selinux, system, read only": the system's own.
- "user.big, too large, 5.0 MB, read only": over the size limit.

The last row is "Add attribute". A place that keeps no extended items, such as a remote place or a FAT or exFAT drive, says "Extended items: not available here".

### An item's value

Enter on a row shows the item's value in a list of its own. A text value is one row: "Value: hello there!". An empty one is "Value: empty". A system item says why it is read only first.

Bytes are shown after "Bytes, read only: 4 bytes", in lines of 8 bytes as hexadecimal pairs, at most the first 4,096 bytes, and a last line says how many more there are: "904 more bytes not shown". The Zone.Identifier stream that Windows puts on a downloaded file holds line breaks, so it is shown as bytes and its value cannot be edited.

After the value come the actions that are allowed: "Edit value" for plain text, and "Remove attribute" for anything that is not a system item and not too large. Escape goes back to the list.

### Add, Edit value and Remove

- **Add attribute.** A field asks for the new item's name, and then another for its value. A name is refused before anything is written when it is empty ("No name typed; nothing was added."), longer than 255 bytes ("Name too long: over 255 bytes"), holds a hidden character or a private-use character, a colon ("Name has a colon: user.a:b"), a slash or a backslash, or is a system name ("System name, refused: security.selinux"). A name that is there already says "Already there: user.note. Use Edit value". A value that is not plain text says "Not text; only text values are written." Escape in the name field says "Nothing was added." Escape in the value field says "user.note was not added."
- **Edit value.** The field holds the present value, so you hear what you are replacing before you type. The same value says "Same value; nothing was changed." A system item says "System item, read only: security.selinux", and bytes say "Bytes, read only: user.icon". Escape says "user.note was not changed."
- **Remove attribute.** The question is "Remove user.note from f1.txt?" and starts on No. The listing under it says "The old value is kept for Undo." Escape says the item was not removed, as in "user.icon was not removed."

A change says what is starting, "Changing user.note on f1.txt", and what it did: "Changed user.note on f1.txt.", "Added user.note to f1.txt." or "Removed user.note from f1.txt." If the item changed in between: "Changed since read; not done: user.note". If it is gone: "Gone: user.gone. Nothing was changed." The list reads again, so it shows the new state.

Add attribute, Edit attribute value and Remove attribute are also commands in the palette, which work while the list or a value is open. They have no keys. Without a list open, they say "Open Extended attributes first."

### Undo

Close the list, then press Ctrl+Z in the panel. It puts the old value back, or the removed item, or removes the added one: "Undid attribute edit: 1 item is back".

## From a shell

`diro info` prints a file's details as plain lines, for scripts and for a Braille display. The first line is the name, a colon and the one-line summary that Say details says, such as "PNG, 4 by 3, 8-bit RGBA" with the size after it. Then each detail comes one a line, label first, in the order above.

```bash
diro info notes.txt photo.png
```

Several paths are told apart by a blank line. Private details are included, since you asked for that file. Nothing is written. A file that cannot be read says "NAME: could not be read" with the reason, and the others still go on.

The exit codes are 0 when every file was read, 1 when a file could not be, and 2 for wrong use. `diro info --help` shows the usage. `diro info` knows the built-in file types and the built-in tools list, and does not read your `filetypes.toml` or `tools.toml`.

## Known limits

- Closing the list stops the read of the file's facts: between readers, at the next read, and an ffprobe run that the read started. Show all's ExifTool run is not stopped by closing the list. It finishes within its own time limit.
- Show all needs a file on a local disk.
- Folder sizes are not computed here. Nothing in the details view walks a folder.
- "You can" is advice: it is what the system answers now for this account, and another program using the file can still stop a change.
- On macOS the access list is not read in this alpha: "Access list: not read on this system". macOS, a system with SELinux turned on and a real Windows account that is not the owner were not tried.
- Nothing about the order of rows, "Read 9 more details" or how Show all pans on a Braille display has been heard yet.
- The extended-attribute editor is opened from the File menu or the palette, not from a row of the details list.
- Only plain text is edited, and an item over 1,048,576 bytes is not changed. Several marked entries open the editor for the focused one only.
- A long text value is one long row, the word Value first; nothing cuts it.
- The editor was tried on Windows only, and only through a stand-in for the file system. Linux and macOS attributes, real NTFS streams, a FAT or exFAT drive, a remote place and a screen reader were not tried.

## See also

- [Panels](panels.md), which lists what a row says
- [Columns, notes and fields](columns.md)
- [Checksums and verifying](checksums.md)
- [Privacy before sharing](before-sharing.md)
- [Links, permissions and times](links-permissions.md)
- [File types and groups](file-types.md), for "Type:" and "File group:"
- [Tools and diro doctor](tools.md), for ExifTool and ffprobe
- [The quick view](quick-view.md)
- [Operations and undo](operations.md), for Undo
- [Privacy](privacy.md)
- [Known limits](known-limits.md)
- [The documentation index](README.md)
