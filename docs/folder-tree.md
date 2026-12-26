# Folder tree

This guide covers the folder tree: a list of folders beside the two panels, to move around a drive by its folders and to copy or move files into one. It says where the tree is drawn, how to turn it on, what each row says, the keys, how to copy or move into the focused folder, what a screen reader meets in the window, and where it is not available.

The short version: the tree is folders only. A row says its name first, then its level, then whether it is open. Nothing is read until you open a folder. Copy and Move into the focused folder use the ordinary plan and the ordinary question, which starts on No. The tree is drawn in a terminal and in the window.

What this guide says comes from the design and from the tests that check each sentence, run on a made-up set of folders. Nothing here had been heard on a screen reader or read on a Braille display when it was written. A folder tree over SFTP or a plugin's place was not tried, and nothing was tried natively on Linux or macOS. If your experience differs, that is a finding.

## Where it is drawn

- In a terminal, the tree is drawn as a column on the left of the panels.
- In the window, the tree is drawn as a list box named "Folder tree", in a column at the left of the panels. Each row says what a terminal row says. [In the window](#in-the-window) says what a screen reader meets there. On Windows a setting gives a screen reader the system's tree instead: [The system's tree](#the-systems-tree) says how that differs.

The sections below describe the rows and the keys for both, and say where the two differ.

## Turning it on

The command is Folder tree. It is in the View menu (Alt+V) and the palette (Ctrl+P). In the window its key is Ctrl+Shift+E. It has no key in a terminal. You can give it one: [Customizing keys](customizing-keys.md) says how. It says one line: "Folder tree on, shared by both panels.", or "Folder tree off." when it hides.

- Go to the folder tree is in the palette. It turns the tree on if it was off, and moves the focus into it.
- The setting "Folder tree at start" (`tree.show`) turns the tree on when diroxide starts. It is off by default.
- The setting "Folder tree for" (`tree.mode`) says whether one tree follows the active panel, which is the default, or each panel has its own: "Folder tree on, one for each panel." It is read each time the tree is turned on.
- The setting "Folder tree width" (`tree.width`) is the column's width, 30 by default, 16 to 80. In a terminal it counts cells. In the window it counts cells of the row font.
- The setting "Folder tree read as" (`tree.roles`) is `list` by default, a list whose rows say their level, or `tree`, the system's tree, on Windows only. A change in the Settings list takes effect at once. [The system's tree](#the-systems-tree) has the details.

[Settings reference](settings-reference.md) lists them. The tree is not saved with the session: the next start follows the setting.

## The rows

The tree starts at the top of the volume, level 1, and opens down to the active panel's folder. It follows the panel: when the panel goes to another folder, the tree opens down to it.

Each row says its name, then its level, then its state. The meaning is in the first 40 cells:

- "2026, level 5, collapsed": a closed folder, not read yet or read.
- "work, level 4, expanded, 2 folders": an open folder, with how many folders are inside.
- "drafts, level 7, no folders inside".
- "archive, level 5, cannot be read": it could not be listed. A line says why, and the folder stays closed.
- "photos-link, level 2, link, not followed": a link to a folder. The tree never follows a link. Right, Enter, F5 and F6 on it say "Links are not followed in the tree."

Only folders are in the tree, one level read at a time, sorted by name. Two folders of the same name in different places are two rows. Hidden folders follow what the panel shows: the tree reads them when the panel shows hidden files.

A sighted row is indented two cells for each level, in the terminal and in the window. In the terminal's screen reader mode the rows are not indented at all, and the words start at the line's first cell. In the window the indent is only in the drawing: the words of a row never change.

## The keys

These are the default keys, and the keyboard guide lists them with the others.

- Tab and Shift+Tab go through the left panel, the tree and the right panel. From the left panel, Tab goes into the tree, and from the tree it goes on to the right panel. From the right panel, Tab goes to the left one, as it does without the tree. Shift+Tab goes the other way round. With the quick view on, Tab from the tree goes into the quick view. Going in says the focused row. Going out says the panel's line, which starts "Left panel: work, " and goes on with the count.
- Down and Up move by row. Each row is said once, as in a panel.
- Right opens a folder. On a closed folder it reads it, and says the row when the read is done. On an open one it goes to its first folder. A folder with none says "No folders inside" and its name.
- Left closes an open folder. On a closed one, or one with no folders, it goes to the parent. At the top it says "Top of the tree:" and the name.
- Enter shows the focused folder in the active panel, with the panel's own arrival line. The focus stays in the tree.
- F5 copies and F6 moves into the focused folder. The next part says how.
- Typing narrows the tree to the folders whose name holds what you typed, when the `single_letters` setting is `type_ahead`, which is the default. It says the row and then how many match, as in "1 match". Backspace takes a letter back. When nothing matches it says "No folder name holds" and what you typed.
- Escape does three things in turn. The first clears the narrowing: "All folders shown." The next, while a folder is being read, stops the read: "Stopped reading folders." The last returns to the panel.
- Ctrl+D, Say status, says the row and its place among its folders: "q3, level 6, collapsed, 1 of 1 in 2026".
- The title line names the focused folder while the focus is in the tree: "work, folder tree, in" and the folder it is in, for a folder named work. With one tree for each panel it names the panel too.
- The key bar shows the tree's keys: Open, Close, Show, Copy in and Move in.

A key that belongs to the panel, such as the one that marks a file, does not act on the tree. It says "Leave the folder tree first." and the key that goes back. The keys that work everywhere, such as Ctrl+Z, the palette, the menus and quit, work as they do anywhere.

## Copy and move into a folder

F5 in the tree copies, and F6 moves, the active panel's marked entries into the focused folder. With nothing marked, it is the entry the panel's cursor is on, as F5 is in a panel.

It goes through the ordinary plan and its question, which starts on No. The question names the folder: it starts "Copy 1 item to q3, " and goes on with the size. [Operations and undo](operations.md) says what the plan lists, what is checked again, and how Undo works. Escape copies nothing. A link's row is refused, as above.

## In the window

With `tree.roles` at `list`, the default, the window draws the tree as a list box, so a screen reader reads each row as a list item, with its position, "N of M". The row's name is the same words as in a terminal, "work, level 4, expanded, 2 folders". Nothing is added to it.

- The browse order of a screen reader is the tree, then the left panel, then the right panel. The Tab order is the left panel, the tree, the right panel, as in a terminal.
- Tab into the tree moves the focus to "Folder tree" and then to the row, and the row is said once.
- Down, Up, Right and Left that move are said through the focus alone.
- Right on a closed folder, and Left on an open one, open and close it in place. The row's name changes, and a live region says the new row once: "2026, level 5, expanded, 1 folder". Listen for it twice: a screen reader may also say the focused row's changed name. That is the first thing that has to be heard.
- Typing a letter moves the focus to the match and says only "1 match". When no folder is left, the list shows one line, "No folder name holds z".
- Escape steps as in a terminal: "All folders shown.", then "Stopped reading folders.", the focus kept each time, and then the panel: "Left panel: work, 3 items". Tab out says "Right panel: there, no items", and Shift+Tab out says the left panel's line.
- Before the first read lands it says "Reading folders". In an archive it says "Folder tree: not available in an archive".
- A click, or a screen reader's focus or click, on a panel while the tree has the focus leaves the tree first and then acts on the panel. A click on a row focuses it, and a double click on the focused row shows the folder in the panel.
- A dialog or the viewer over the tree takes every key. When it closes, the focus returns to the tree's row.
- The list's help text and the key bar name the keys: F5 "Copy in..." and F6 "Move in...".
- The column is `tree.width` cells wide, and the window has no minimum of 40 for a screen reader as the terminal has, so the drawing may cut a long row. The row's name for a screen reader is never cut. With the window narrow, or the panels in single layout, the tree takes the active panel's place while it has the focus, and is hidden otherwise.

### The system's tree

With `tree.roles` at `tree`, on Windows, the window gives a screen reader the system's own tree in place of the list. No screen reader has been run on it yet: the tests read the values the window hands to Windows, not what NVDA, JAWS or Narrator say of them, and nothing has been read on a Braille display. The drawing and the keys are the same.

- "Folder tree" is a tree, and each folder is a tree item. Its name is the folder's name alone: "work", not "work, level 4, expanded, 2 folders". The level, whether it is open, and its place among its siblings, "1 of 2", are the item's own values, and the screen reader says them in its own words and order. The top of the volume is level 1.
- What the system has no value for stays in words, after the name: "archive, cannot be read", "photos-link, link, not followed", "2026, reading" while a folder is being read, and "drafts, no folders inside".
- Down, Up, and Right and Left that move are said through the focus alone, as in the list.
- Opening and closing a folder in place changes the item's state, and the live region does not say the row again. After a folder opens it says only how many folders came: "2 folders inside". When a folder has none, or cannot be read, it says that in full.
- Every other line is said as in the list: Say status, "Top of the tree:", "All folders shown." and the rest.
- A screen reader's own expand and collapse commands open and close a folder, and the focus stays where it was. When the focus is inside a folder that closes, it moves to that folder. When a folder opened this way cannot be read, a line says so wherever the focus is.
- While typing narrows the tree, the rows are matches from anywhere in it, so the window gives the list again, whose rows say their level. It says "Narrowed: read as a list.", then how many match. When the narrowing ends it says "Folder tree again."

### On Linux and macOS

On Linux, through AT-SPI, the system's tree gives a screen reader the roles and the counts, "1 of 3", but no level and no open or closed state, and no way to expand. On macOS it was not measured. On both the window keeps the list, with the level in words, whatever `tree.roles` says. With the setting at `tree`, it says so once, the first time the tree is shown: "Folder tree: a list on this system."

Orca was never run on any of this. No screen reader of any system has been run on the window's tree, list or tree: the tests read what the window offers, not what a screen reader says.

## Where it is not available

- An archive's panel: the tree says "Folder tree: not available in an archive", and has no rows.
- A narrow terminal or the single layout. The column shows only when the panels keep at least 40 columns beside it. Otherwise the tree takes the active panel's place while the focus is in it, and the panel comes back when you leave. In screen reader mode the column is at least 40 cells wide, so no row is cut.
- Remote places, SFTP and a plugin's places are read through their own provider, or its error is said. This was not tried against one.
- With the tree on and the focus elsewhere, screen reader mode shows only the title and how to go in: "Tab goes into the folder tree". The rows would change as the panel moves, and a screen reader would read each one.

## Limits

- The window's tree has no door for its page size: Page Up and Page Down move by the app's default.
- A picture opened while the tree has the focus was not tried in the window.
- Commands that belong to a panel do not run while the focus is in the tree. They say how to leave it.
- Nothing about how a tree row or its keys read on a Braille display has been heard yet.
- The tree is not saved with the session.
- [Known limits](known-limits.md) has the program's other limits.

## See also

- [The panels](panels.md)
- [Operations and undo](operations.md)
- [Settings reference](settings-reference.md)
- [Customizing keys](customizing-keys.md)
- [Terminals](terminals.md)
- [Using diroxide with a screen reader](screen-readers.md)
- [Every key](keyboard.md)
- [Known limits](known-limits.md)
- [The documentation index](README.md)
