# Labels and bookmarks

This guide covers the ways diroxide remembers things for you: labels on files, including Edit labels as text, bookmarks on folders, the History list of places you visit, and a view saved for one folder. It also says where saved searches fit.

What this guide says comes from the design and from the tests that check each sentence. Nothing in alpha 1 had been heard on a screen reader when this guide was written, because the listening tests come after the build, so the lines below are what diroxide is built to say. [The accessibility statement](accessibility.md) says what has been checked.

## Labels

A label is a name you put on a file or folder, such as Urgent or Review. A label has a name first and a color second. The color is always said as a word after the name, never shown alone, and it is never red or green. The colors are blue, orange, purple, yellow, gray and brown.

A row that has a label says so right after its name: "report.pdf, label: urgent, 2.1 MB". With several, "labels: urgent, review". A label name is at most 30 characters, so a row keeps its meaning in the first 40 cells.

On screen the label's word is drawn in the label's color too, through six theme roles, `label_blue`, `label_orange`, `label_purple`, `label_yellow`, `label_gray` and `label_brown`. Each is a text color checked for contrast, never red against green, and a theme or your `[colors]` table can change them. The color is only a second signal. The word comes first and is always there.

The starter labels are Urgent (orange), Waiting (yellow), Review (purple), Done (blue), Keep (brown) and Skip in searches (gray). Skip in searches is special: a place with that label is left out of every search, and the summary says so.

### Set a label

Alt+L is Set label. It acts on the marked rows, or on the focused row when nothing is marked.

1. Press Alt+L. A field opens with the labels listed under it: "Set label on 3 items, empty". Type to narrow the list, and one line says how many match. Down goes into the list.
2. Press Enter on a label, or type a new name and press Enter. diroxide says "Label urgent added to 3 items". If some already had it: "Label urgent added to 1 item; 1 already had it".
3. A new name makes a new label. It takes a color no label has yet, or the next in turn when all six are used, and says it: "Label taxes added to report.pdf; a new label, blue".

Toggle label adds a label, or takes it off when every item has it: "Label urgent removed from report.pdf". Clear labels takes every label off: "Labels cleared from 2 items". Both are in the palette and in the Edit menu under Labels (Alt+E, then B): s Set, t Toggle, c Clear, l Labels list, n Set note and f Set field. The last two are described under [notes and fields](#notes-and-fields) below.

Ctrl+Z undoes the last label step: "Undid label urgent on 3 items". Label undo lasts for the session. A job's undo survives a restart, but a label's does not.

### The favorite labels

Ctrl+1 to Ctrl+7 toggle the first seven labels of the Labels list, in its order. The Labels list shows each label's key at the end of its row. Many terminals do not send Ctrl with a digit, so the sure way is the Edit menu: Alt+E, then B, then 1 to 7. "No label 4 yet. The Labels list has 3." says there is none to toggle.

### The Labels list

Labels list, in the palette and in the Edit menu, lists the labels: "Labels, 6 labels". A row puts the name first, then the kind, the count and the color: "Urgent, label, 14 items, 2 missing, orange, Ctrl+1". diroxide counts the missing items in the background, so a row first says "checking". When the count is ready the status line says "Checked 14 labeled items: 2 missing". The count is not spoken again by the row, so look at the row after a moment.

- Enter on a label looks up its items and lists them as search results, the same list a search gives: "Looking for 14 items labeled urgent", then "Done: 14 items labeled urgent." Items that were moved or removed are in the list too, and the end line counts them: "Done: 12 items labeled urgent, 2 missing."
- In that list, Enter shows the item in its folder, with the item focused. The trash key (F8 or Delete) takes the label off the marked items, or the focused one when none is marked, with no question: "Label urgent removed from 3 items." and then the row now focused, or "List is empty." The Actions list calls it "Take the label off", and Move to trash in the palette or the File menu does the same here. No file is touched. Back in the panel, one Ctrl+Z puts the label back on all of them. The other keys of [the results list](search.md) work too, but rename and labels do not.
- An item that was moved or removed says "gone since this list was made" in its row. Enter on it says "report.pdf, gone since this list was made. Nothing was done." and the trash key takes its label off. Copy, Move and Delete for good do nothing when one of the items they would act on is gone, and say how many: "1 of 3 is gone. Nothing was done. First: report.pdf." When one changed since it was listed, Move and Delete for good say so and wait for a second press: "Changed since listed: report.pdf. Press again to go on." The trash key never asks for one here.
- A label that no item has says "No item has the label urgent."
- With no labels at all: "No labels. Set label makes one."

### Edit labels as text

Edit labels as text puts the labels of several files in your text editor, one line a file, so you can change them all with the tools you know. It is in the Edit menu under Labels and in the palette. It has no letter in the menu and no key; you can give it one in `keymap.toml`. It acts on the marked entries, or on the focused one when nothing is marked.

The short version: you edit a plain list, then say you are done, and diroxide lists exactly what would change before it asks. The question starts on No. It changes only labels. A note or a field is never touched. One Undo puts every file's labels back.

1. Choose Edit labels as text. diroxide writes a file named `labels-NUMBER.txt` in the state folder and starts your editor on it. It is the same way Batch rename's editor works.
2. Each line is one file: its name, a colon, then its labels, separated by commas. For example, "report.pdf: Work, Urgent". A file with no label has its name and a colon only. Blank lines are ignored.
3. Edit the labels. Take a label off a file by deleting it from the line. Put one on by typing its name. A name that is not a label yet makes a new label, with a color, as Set label does.
4. Save and close the editor. diroxide asks "Done editing? No is the default. y or n". It asks whether or not the editor's program waited, since some do not. Answer Yes when you have saved and closed.
5. On Yes, diroxide reads the lines back and says how many files change: "Labels read. 2 of 3 files will change." or "Labels read. No file will change."
6. A listing shows each file that changes, its name first: "a.txt: adds Work; removes Urgent". Then the question: "Change labels on 2 files? No is the default. y or n".
7. On Yes you hear "Labels changed on 2 items". Ctrl+Z undoes the whole change in one step: "Undid labels as text on 3 items", or with one file "Undid labels as text on a.txt".

No or Escape on the last question says "Nothing changed; your edits are kept." Run Edit labels as text again on the same files and the editor opens the same buffer with your edits in it.

#### What is left out, and why

A comma ends a label in the text, so a file that carries a label with a comma in its name cannot be written there safely. It is left out, and you hear how many: "Left out for a comma in a label: 2 files". A file whose name holds a control character, a line break among them, is left out for the same reason, in a line that starts "Left out for a line break". If nothing is left, you hear "No file to list as text."

Their labels stay as they were. Use Set label or Toggle label for those files.

#### When a line is wrong

diroxide matches each line to a file by the file's name followed by a colon, taking the longest name that fits, so a colon inside a name does not confuse it. Every file must be there exactly once. Otherwise nothing changes, and you hear the line that is wrong, then "Nothing changed; your edits are kept." The lines it says:

- "Line 2: not one of the files"
- "Line 2: a.txt is there twice"
- "c.txt has no line"

A label name that is not allowed, such as one over 30 characters, says its own words after the line number.

#### What it cannot do

- It never changes a note or a field, or the file itself.
- New labels made this way stay in the Labels list after Undo, as with Set label.
- The buffer was tried only with a stand-in for the editor. No real editor, and no screen reader, has been tried with it yet.

### Notes and fields

Two more things are kept with a label's file, in the same `labels.toml`: a note, one line of your own words, and named fields such as `project: Apollo`. Set note and Set field, in the Labels submenu, set them. They show in the details view, in the Yours group, and as the columns `custom.note` and `custom.project`. [Columns, notes and fields](columns.md) has the words, the limits and the columns.

### What a label is tied to

A label belongs to a place, the full path of the file. diroxide keeps the labels, notes and fields in `labels.toml` in the state folder.

- A file that diroxide renames or moves keeps its labels, note and fields: they move with it in the same step, and so do those of everything inside a moved folder. Undoing the rename or move takes them back. A copy does not take them. A file that another program renamed or moved loses them. Label it again. The Labels list counts the old place as missing, and the label's results list it as gone, until you take the label off.
- A label works in a filter: `label urgent`, `label urgent, waiting` for either, or `labeled` for anything with a label. [Search and the filter language](search.md) has the rest. Sort by label is in the Sort list.
- A label never changes the file itself.

There is no command yet to rename a label, change its color, put the labels in another order or delete one. You can do each by editing `labels.toml` by hand. A label is a `[[label]]` table with a `name` and a `color`:

```toml
[[label]]
name = "Taxes"
color = "blue"
```

diroxide reads a color word in lowercase from the six above. A color it does not offer, such as red or green, is reported in words at start: "Label Hot: red is not offered; labels never use red or green." Order matters, because the favorite keys follow it.

## Bookmarks

A bookmark is a folder you want to reach in one step, or a single file or folder you want to open on the spot.

Ctrl+B or Alt+B opens the Bookmarks list. Inside tmux, Ctrl+B is tmux's own prefix key and arrives only when pressed twice; Alt+B and the Go menu (Alt+G, then K) open the same list. The first row is the action for this folder: "Add this folder", or "Remove this folder" when it is already bookmarked. Then come the bookmarks, each with its name first: "Reports, bookmark, in work, used 12 times", or "sample, bookmark, in Drive D:\, not used yet". A bookmark with an alias says it: "Reports, alias r, in work".

- Enter on a bookmark goes there. Enter on the first row adds or removes this folder: "Bookmarked Reports, in work".
- An alias is one letter or digit. Press it in the list and diroxide jumps at once. A letter that is no alias moves by name instead.
- F2 opens the bookmark's settings, one a row: Name, Place, Category, Alias, Sticky and Opens. A sticky bookmark stays at the top. Enter on a row changes it.
- Delete asks first, and the question starts on No: "Remove bookmark Reports? No is the default. y or n". Then "Removed bookmark Reports".
- F5 and F6 in the list copy or move the marked items of the panel, or its focused one, into the focused bookmark's folder, planned and confirmed as any copy. The bookmark's use is counted.
- Typing does not narrow the list. It jumps, as above.
- Messages: "Alias r is taken by Reports." "An alias is one letter or digit." "Already bookmarked: Reports, in work." "That bookmark is gone."

Without opening the list, the Go menu has Bookmark this folder (Alt+G, then M) and Bookmark the focused item (Alt+G, then E). An item bookmark opens its folder and puts the cursor on the item, so it works for a single file. Bookmarks also appear in the Go to a place list (Ctrl+G), with their kind first, "Bookmark, Reports, in work", beside the recent places. Tab in that list completes a bookmark's name or place, and the list under the field still narrows over every place. The `bookmarked` word in a filter reads the same store.

Bookmarks live in `bookmarks.toml` in the state folder. A bookmark holds a name, a place, a category, an alias, whether it is sticky, whether it is an item, how many times it was used, and when it was last used. Nothing is removed on its own.

## The History list

diroxide counts a visit each time you open a folder. Folder history in the Go menu lists the folders of this session for Back and Forward. The History list is longer: every folder you visited in any session, most used first.

- History list is in the Go menu (Alt+G, then R) and the palette. A row says the folder first, then how much it is used: "reports, in work, used 12 times, today". The title says the count: "History, 40 places".
- Enter goes to the folder.
- Delete forgets the place: "Forgot Backup. 2 places left."
- Forget this place, in the Go menu (Alt+G, then G) and the palette, takes the active panel's folder out of the History list and out of path jump. Use it for a folder you visited once and do not want offered again.
- With nothing yet: "No places in the history yet".

## A view saved for one folder

A folder can keep its own look: its sort, its filter, whether hidden files show, and its columns. Save view for this folder, in the View menu (Alt+V, then W) and the palette, saves the panel's look for the folder it shows: "View saved for work: sorted by size, largest first".

From then on, each time you enter the folder, diroxide applies it and says so after the folder's line: "Sorted by size, largest first; saved for this folder." When you leave, the usual view comes back. If the saved view differs from your usual hidden setting, it adds "hidden files shown".

Forget this folder's view, in the View menu (Alt+V, then G) and the palette, stops it: "View forgotten for work. The usual view returns on leaving." In a folder with none: "work has no saved view."

A saved view's filter is read in the filter language. A filter that reads file contents is not applied on entering, because it would have to ask first. The views are in `folder-views.toml` in the state folder. A view keeps the columns that were in use when you saved it, because no command sets one panel's columns yet; the Columns setting changes both panels. Nothing is removed on its own.

## Saved searches

A saved search is a different kind of memory: a filter and a scope, run again when you open it. Save this search and Saved searches are in the Search menu (F9, S, Enter, then S or V in a terminal; F9, then R, then S or V in the window's menu bar). [Search and the filter language](search.md) describes them. A saved search is a file in the `saved` folder of the state folder, in the plain shape that collections will use in a later alpha. It can be run and deleted, not renamed or edited.

## Settings and files

- `labels.toml`, `bookmarks.toml`, `folder-views.toml` and the `saved` folder are in the state folder. [Settings and where the files live](settings.md) says where that is.
- A file diroxide cannot read is kept with `.bad` added to its name, and the program starts without it, saying so in words.
- The history of visited folders is in the `history` folder of the state folder, the same one path jump uses.

## See also

- [Columns, notes and fields](columns.md)
- [Search and the filter language](search.md)
- [The panels](panels.md)
- [Operations and undo](operations.md)
- [Customizing keys](customizing-keys.md)
- [Using diroxide with a screen reader](screen-readers.md)
- [Settings and where the files live](settings.md)
- [Known limits](known-limits.md)
- [Every key](keyboard.md)
- [The documentation index](README.md)
