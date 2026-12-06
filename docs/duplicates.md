# Duplicates

This guide covers Find duplicates: finding files with the same contents, choosing which copies to keep, and then doing one of four things with the others. You can move them to the trash, replace them with hard links, replace them with symbolic links, or delete them for good. The guide says where to look, the options, what you hear while it works, how the groups read, the five rules for keeping a copy, what is checked again before anything changes, what each act refuses, what Undo brings back, and `diro dups` for a shell.

The short version: moving to the trash is the safe act and Undo takes it back. A link replaces a copy with another name for the kept file, and the copy goes to the trash. Delete for good removes the files with no trash and no Undo, so it asks twice, and the second time you type the count. Every group keeps at least one copy, and diroxide never marks a whole group. Nothing is marked until you choose, and nothing changes until you answer a question that starts on No.

What this guide says comes from the design and from the tests that check each sentence. Nothing here had been heard on a screen reader or read on a Braille display when it was written, and the links and the delete for good had not been tried on a real disk, only on a pretend one; if your experience differs, that is a finding.

## How a duplicate is found

Two files are duplicates when their contents are the same. diroxide does not trust names, sizes or times for that. It works in steps, each cheaper than the next:

1. It groups files by size. A file with a size no other file has cannot be a duplicate and is never read.
2. It reads the first and last blocks of the files that are left, and drops the ones that differ.
3. It reads the rest in full and takes a BLAKE3 hash, the same one the Checksum command uses. Files with the same hash are a group.
4. With the byte check on, it compares the bytes of whole files too, so a hash that matched by chance cannot cost you a file.

Left out on purpose, and said: empty files ("1 empty file left out.") and several names of one file, a hard link, which are one file and not a copy. Hidden files follow the Hidden files option, and when they are left out they are left out before anything is hashed or counted, so they cost no reading and are not in the estimate: "3 hidden files left out".

The hash cache only helps the search. It remembers the hash of a file by its place, size, time and identity, so a second search reads less. A file with no identity is never stored, and neither is one that changed within two seconds of being hashed. The act at the end never uses the cache: see "What is compared, and when" below.

## Find duplicates

Find duplicates is in the Tools menu (Alt+T, then U) and in the palette. It has no key of its own. It asks two things first, each a list you walk like any other.

### Where to look

The list is named "Find duplicates where". Its rows:

- "Marked: 3 entries", when entries are marked. Files are read, and folders are searched whole.
- "This folder: PATH", the active panel's folder and every folder below it.
- "Both panels: a and b", both folders as one search, so a copy in one panel is found against a file in the other. It is not there when both panels show the same folder.
- "In a collection". It opens a list named "Find duplicates in which collection". Items of the collection that are gone are not searched, and it says so: "1 item gone, not searched." With no collection saved, it says "No collection to search."
- "Last search: 1 group, 2 marked", when you left a groups list with Escape earlier in this session. It brings the groups back with their marks.

Enter on a row chooses it.

### The options

The next list is named "Find duplicates options". The first row runs the search, and the others change an option each. Enter on an option changes it and says the new row.

- "Find now: PATH" starts the search. For a collection it reads "Find now: collection Trip photos".
- "Least size: any size", or "Least size: 1.0 KB or more", and so on up to 100 MB. Enter steps to the next size.
- "Byte check: off, hashes only" or "Byte check: on, slower".
- "Hidden files: left out" or "Hidden files: read". The setting `duplicates.hidden` decides the start: `panel` (the default) follows what the panel shows, `include` always reads them and `leave_out` never does.
- "Hash cache: on" or "Hash cache: off, reads every file". The setting `duplicates.hash_cache` decides the start, and it is on by default. If the cache cannot be read, the search goes on without it and says "Hash cache could not be read." If it cannot be saved afterward, it says "Hash cache could not be saved." The cache holds paths and lives in the state folder.

Reading many big files takes time, so a search that would read more than `duplicates.ask_above_gb` asks first, 10 GB by default: "Read 400 KB to find duplicates? 2 files. No is the default. y or n". While the question is open, the search shows "Waiting for your answer". With Yes, it runs the listing and the quick check again and then reads. If you answer after the search ended, it says "That search has already ended."

## While it works

The search is a job. The jobs line starts "Finding duplicates in PATH", with no closing period. When the line is said aloud it ends with one, "Finding duplicates in work.", so it is not run into the count line that follows; "Checking 1 copy again." does the same. Progress is said at the progress interval: "Listing, 1,200 files found", then "Hashing 120 of 450 files". The engine's own line for the same stage reads "Duplicates: hashing, 38 percent". Cancel in the Jobs list, or Escape, stops it: "Finding duplicates was cancelled." Pause and Resume in the Jobs list now reach the search and each act as well, and each pause is said once: "Duplicates paused at 0 percent".

## The groups

When it finishes, the groups open as a list, the largest waste first. The count line is said first: "1 group, 2 files, 11 bytes to free". Notes follow it: "1 empty file left out.", "3 hidden files left out".

Each group is a row with its meaning first: "Group 1 of 1, 3 copies, 2.0 KB each, 4.0 KB to free", with "none marked" or "2 marked" after it. The rows at the end of the list are, in order:

- "Choose copies to keep"
- "Move the marked to the trash", with "none marked yet" until you mark, then for example "2 files, 22 bytes"
- "Replace the marked with hard links"
- "Replace the marked with symbolic links"
- "Delete the marked for good"

After a keep rule, the focus stays on the trash row. Enter on a group lists its copies. The list is named "Group 1 of 3, 3 copies". Each row says what will happen to the copy and then where it is:

- "Kept: a.txt, in PATH"
- "Marked: b.txt, in PATH"

Space or Enter on a copy changes its mark and says it once: "Marked b.txt" or "Kept b.txt". A group must keep one copy: when you try to mark the last kept one, "One copy must stay." The last row, "Show these in the results list", opens the group's files in the general list, each with "kept" or "marked" after its name.

Escape goes back a level. The marks are kept for the rest of the session: leave the groups list with Escape, and the next Find duplicates offers "Last search: 1 group, 2 marked" to bring them back. They are dropped by a new search and by any act on duplicates, and a groups list closed another way than Escape loses them. They are never saved to disk.

## Choose copies to keep

"Choose copies to keep" is a list of five rules. Enter applies one to every group at once, and says what it did: "Marked 2 files, 4.0 KB. Kept the oldest in 1 group."

- "Keep the oldest": the default. Where a copy's time is not known, that group is left alone.
- "Keep the newest".
- "Keep the shortest path".
- "Keep the copies in FOLDER": the copies directly in the folder you named stay. A group with none there, or with every copy there, is left alone.
- "Keep the first by name".

A rule never marks a whole group. A group it leaves alone is said, with the reason. A tie is settled the same way each time: the shortest path, then the first found. "No rule chosen; the marks stay." is what Escape says. You can change any mark by hand afterward.

## What is compared, and when

Every act on duplicates reads the files again first. Before it asks, every kept and every marked copy is read again, and the listing begins "Checked again: 1 file can go to the trash". A group whose kept copy changed since the search is refused whole, so a copy cannot go while its last twin has changed: "Group 1 refused: the kept copy, new.txt, changed".

Then, at run time, immediately before a link or a delete for good changes anything, the act compares the bytes of the marked copy and the kept copy, whole file against whole file. It never trusts the hash or the cache for this. A copy that differs now is skipped and said: "Not linked, changed: copies differ now" or "Not deleted, changed: copies differ now". A kept copy that has gone is skipped too: "Not linked, kept copy gone" or "Not deleted, kept copy gone". A delete for good also removes nothing when the kept copy cannot be read whole.

## Move the marked to the trash

"Move the marked to the trash" asks first, with the count and the size, starting on No: "Trash 1 copy, 11 bytes? No is the default. y or n". n or Escape says "Nothing moved to the trash."

When the job ends, the report starts with the bytes freed: "Freed 4.0 KB: moved 2 items to the trash. They can be restored."

The trash is the way out for this act, and Undo brings the files back from the trash: [volumes and the trash](volumes-trash.md) says how the trash works on each system.

## Replace the marked with links

The command "Link duplicates" (in the palette, with no key of its own) asks "Which kind of link" first, with the rows "Hard links" and "Symbolic links". The two link rows of the groups list skip that question. A hard link is a second name for the same file, so the space is freed and every name opens the same contents. A symbolic link is a small file that points at the kept copy. A junction is not offered: "Not linked: junctions are for folders".

The steps are in this order, so nothing is lost if one fails:

1. The listing line says "Checking 2 copies before the link."
2. The link is made under a temporary name beside the marked copy, and the name is written to the job's journal first.
3. The bytes are compared through the link, as the section above says.
4. Only then does the marked copy go to the trash, and the link takes its place.

Any failure before the trash leaves both files whole, nothing in the trash, and no temporary name. A failure after the trash brings the marked copy back and says what could not be put back.

Before it asks, a copy is left out, by group, with a line that starts with the act and then the reason. The reasons are:

- "Not linked, other volume: 2 copies": a link cannot cross to another drive.
- "Not linked, exFAT drive: 2 copies": a drive format with no hard links. The name of the format is the one the system gives.
- "Not linked, no links there: 2 copies": a place that cannot hold links.
- "Not linked, too many links: 2 copies": the kept file would pass the most names its file system allows.
- "Not linked, read-only drive: 2 copies".
- "Not linked, no trash there: 2 copies": the marked copy has to go to the trash, so a place without one is left alone.
- "Not linked, same file: 2 copies": the marked name already is the kept file.
- "Not linked, gone: 2 copies" and "Not linked, kept copy gone: 2 copies".
- A symbolic link on Windows without the right to make one fails when it is tried, and the line says "Not linked: " and the cause.

When nothing is left to link, you hear the lines and then "Nothing linked." Otherwise comes the question, starting on No: "Link 3 copies to the ones kept?" or "Link 1 copy to the one kept?", then "No is the default. y or n". The listing shows each one as "link in place: a.txt, in PATH, to PATH". The plan's note reads "Links in place: 2 copies, one undo". No and Escape say "Nothing linked."

When it ends: "Linked 3 copies, 30 bytes freed". If all failed: "Nothing linked. 3 copies failed." and the cause once. If some failed: "3 copies not linked: " and the cause. If you cancel: "Cancelled: 1 linked, 2 not."

One Undo takes a whole link job back. It says "Undid link in place: 4 items are back". The marked copies come back from the trash and the links go to the trash in their place. This was tried on a pretend disk and not on a real one.

## Delete the marked for good

Delete for good removes the marked copies and nothing else. There is no trash and no Undo. It asks twice.

1. It checks first: "Checking 2 copies to delete for good." Copies it would leave out are listed first, each as "Not deleted, other volume: 2 copies" and the like. Then the listing names every copy and the one that is kept for it: "a.txt, in PATH, kept: PATH". The last line of the listing is "No undo: the files do not go to the trash."
2. The first question, starting on No: "Delete 4 files for good?" or "Delete 1 file for good?", then "No is the default. y or n". No and Escape say "Nothing deleted for good."
3. With Yes, a plain field opens: "Type 4 to delete 4 files for good". You type the number of files. Anything else deletes nothing and says why:
   - "Nothing typed. Nothing was deleted."
   - "Not a number. Nothing was deleted." This covers a plus sign, a minus sign and a decimal point.
   - "Number too long. Nothing was deleted."
   - "Typed 5. Nothing was deleted." when the number is wrong.

If the engine's count differs, it says so: "Typed 2, but 1 copy would go. Nothing deleted for good." If the copies changed between the listing and the plan, "The copies changed. Nothing was deleted." A plan that would remove a kept copy is refused: "Refused: a kept copy would be removed", or "Refused: group 1 would keep no copy".

When it ends: "Deleted 4 files for good. 44.0 KB freed." If all failed: "Nothing deleted for good: 1 failed." If you cancel: "Cancelled: 1 deleted for good, 2 not."

## From a shell

`diro dups PATH...` finds duplicates and prints them in the same words. The count line comes first ("3 groups, 7 files, 44 KB to free"), then the notes on what was left out, then each group's row and its files, name first.

```bash
diro dups photos backup
```

- `--keep RULE` says what would be marked, keeping one copy in each group, one line for each file ("Marked: NAME, in FOLDER"), and the groups it left alone. The rules are `oldest`, `newest`, `shortest`, `name` and `first`.
- `--keep-in FOLDER` keeps the copies in FOLDER and marks the others.
- `--format FORMAT`: `text` (the default), `tsv` (group, size, path) or `json`, one object for each group.
- `-0` or `--null` prints only paths, separated by NUL, every member or with `--keep` the marked ones, for a pipeline.
- `--empty` groups empty files too, and `--bytes` compares bytes after the hash.
- `--yes` or `-y` reads without asking. A search of more than 10 GB asks first, starting on No.

Nothing is removed from a shell in this alpha, and no link is made. The marked files are a list to feed to another tool, or to act on in the app: "Nothing was removed." Ctrl+C stops the search. The exit codes are 0 for done, 1 for could not run, stopped, or a large read not confirmed, 2 for wrong use and 3 for done but with some files that could not be read.

## Limits

- No search inside archives.
- The hash cache is on by default and holds paths. Turn it off with the Hash cache row or `duplicates.hash_cache` if that matters to you.
- The scopes are marked entries, this folder, both panels and one collection.
- "Keep the copies in FOLDER" matches the files directly in that folder, not in its subfolders.
- The marks last for the session only, and a new search drops them.
- Delete for good has no Undo. The links and the delete for good were checked on a pretend disk. Nothing in this release was tried on a real NTFS or ext4 volume.
- Plugins' before hooks do not hear the link and delete jobs of duplicates.
- A symbolic link in place was not tried end to end on a real disk.
- [Known limits](known-limits.md#duplicates) has the list for the whole release.

## See also

- [Checksums and verifying](checksums.md)
- [Synchronize](synchronize.md)
- [Volumes and the trash](volumes-trash.md)
- [Flat view, collections and recent files](collections.md)
- [Settings](settings.md)
- [Every key](keyboard.md)
- [Known limits](known-limits.md)
- [The documentation index](README.md)
