# Folder tree

This guide covers the folder tree: a list of folders beside the two panels, to move around a drive by its folders and to copy or move files into one. It says where the tree is drawn today, how to turn it on, what each row says, the keys, how to copy or move into the focused folder, and where it is not available.

The short version: the tree is folders only. A row says its name first, then its level, then whether it is open. Nothing is read until you open a folder. Copy and Move into the focused folder use the ordinary plan and the ordinary question, which starts on No. In a terminal the tree is drawn. In the window it is not drawn yet.

What this guide says comes from the design and from the tests that check each sentence, run on a made-up set of folders. Nothing here had been heard on a screen reader or read on a Braille display when it was written. A folder tree over SFTP or a plugin's place was not tried, and nothing was tried natively on Linux or macOS. If your experience differs, that is a finding.

## Where it is drawn

- In a terminal, the tree is drawn as a column on the left of the panels.
- In the window, it is not drawn yet. The commands exist, so turning the tree on there says it is on, and shows nothing. Use a terminal until a later release draws it in the window.

The rest of this guide describes the terminal.

## Turning it on

The command is Folder tree. It is in the View menu (Alt+V) and the palette (Ctrl+P). It has no key in a terminal. You can give it one: [Customizing keys](customizing-keys.md) says how. It says one line: "Folder tree on, shared by both panels", or "Folder tree off." when it hides.

- Go to the folder tree is in the palette. It turns the tree on if it was off, and moves the focus into it.
- The setting "Folder tree at start" (`tree.show`) turns the tree on when diroxide starts. It is off by default.
- The setting "Folder tree for" (`tree.mode`) says whether one tree follows the active panel, which is the default, or each panel has its own: "Folder tree on, one for each panel". It is read each time the tree is turned on.
- The setting "Folder tree width" (`tree.width`) is the column's width in a terminal, 30 by default, 16 to 80.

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

A sighted row is indented two cells for each level. In screen reader mode the rows are not indented at all, and the words start at the line's first cell.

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

## Where it is not available

- The window does not draw it yet. See the first part.
- An archive's panel: the tree says "Folder tree: not available in an archive", and has no rows.
- A narrow terminal or the single layout. The column shows only when the panels keep at least 40 columns beside it. Otherwise the tree takes the active panel's place while the focus is in it, and the panel comes back when you leave. In screen reader mode the column is at least 40 cells wide, so no row is cut.
- Remote places, SFTP and a plugin's places are read through their own provider, or its error is said. This was not tried against one.
- With the tree on and the focus elsewhere, screen reader mode shows only the title and how to go in: "Tab goes into the folder tree". The rows would change as the panel moves, and a screen reader would read each one.

## Limits

- It is not drawn in the window. When it is, this guide changes.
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
