# Git

This guide covers the git plugin: what the title line and the Git column say inside a repository, the status list, staging and committing, diffs, the log and who changed a line, branches and stashes, fetch, pull and push, clone and new repositories, the trust rule that keeps a repository you did not make from running programs when you only look at it, and the GitHub commands: gists, new repositories on GitHub with a check for secrets, and a read-only place for your repositories.

Git support is the git plugin (its id is `git`, its name "Git"), an optional component. Get it from Manage optional components. It runs the `git` program on your computer, version 2.30 or newer, always with a list of arguments and never through a shell; diroxide itself knows nothing about git. Without git the title line says "git not found", and the commands are shown with the reason they cannot run.

What this guide says about the spoken lines comes from their design and from the tests that check each sentence at 40 cells. Nothing here had been heard on a screen reader when it was written; if your experience differs, that is a finding.

## The title line

In a folder inside a repository, the title line says the branch and its state after the folder and the panel, then "(Git)":

- "main, 2 ahead, 3 changed here": the branch, where it stands against its upstream, and how many paths changed in this folder and the folders below it.
- "main, no upstream, 1 changed here": a branch that tracks nothing.
- "main, up to date, no changes here".
- "Detached at a1b2c3d, 3 changed": no branch is checked out.
- "Merge in progress, 2 conflicts": a merge, rebase, cherry-pick, revert or bisect is under way.
- "main, no commits yet, 2 changed": a new repository.
- "git refuses it: dubious ownership": git does not trust the folder's owner (another user's folder, or a drive with no owners). If it is yours, run `git config --global --add safe.directory` with its path, in a terminal; the commands say the same.

"Here" means this folder and below, not the whole repository; the status list counts the whole repository. When the words would pass 33 characters, "here" is left off, so the branch and its state stay inside one Braille line.

The words are taken again each time the folder is listed: a reload, a change the folder's watch sees, or the end of a job. A commit made in a terminal shows after the next reload.

## The Git column

When the panel shows the Git column, each row says its state in words, never by a color or a sign alone:

- "Modified", "Staged", "Staged, modified", "Added", "Added, modified".
- "Deleted", "Deleted, staged", "Renamed", "Renamed, modified", "Type changed".
- "Conflict, both modified", and the other conflict words: "both added", "both deleted", "added by us", "deleted by them".
- "Untracked", "Ignored", "Clean".
- "Submodule, new commits", with ", modified" or ", untracked content" when they apply.
- A folder: "3 changed inside", "Untracked", "Ignored" or "Clean".

Outside a repository the column says "Not in a repository".

## The trust rule

A repository you downloaded, copied from a stick or unpacked from an archive brings its own configuration, and plain `git status` runs some programs that configuration names: a file monitor (`core.fsmonitor`) and filter drivers among them. Showing the title line and the column means running git status on every folder you enter, so the plugin reads the repository's own configuration first. Reading it runs nothing.

- If nothing in it runs a program, nothing is asked and status runs.
- If something does, the title line says "Not trusted: its config runs a program" and asks once, starting on No: "Trust this repository?", with what was found ("core.fsmonitor runs ./watch.sh"). The column says "not checked" and never asks.
- Your answer is kept for that repository and that configuration. If the configuration changes, it asks again.
- Even in a trusted repository, the plugin's own status never runs the file monitor, and never takes git's optional locks.
- Commands you start (stage, commit, switch, pull) run as git does in a terminal, the repository's hooks included, but not in a repository you have not trusted.
- To answer again, use Git: trust this repository.

What counts: the file monitor as a program, an editor, pager, askpass or ssh command, a hooks folder outside the repository, an external diff, text converters, filter and merge drivers, an alias that starts with `!`, a credential helper that is a command or a path, a gpg program, remote upload and receive programs, trailer commands, and any include of another file. Only the repository's own configuration counts; your own global and system configuration are yours.

## The commands

The commands are under the Plugins menu and in the palette by name; they have no keys of their own. Bind any of them in `keymap.toml` or the key editor (see [Customizing keys](customizing-keys.md)).

- **Git: status** lists the repository's changed files, each row the state first: "Modified: hello.txt", "Renamed: b.txt, from a.txt". The list's title says the count and the branch: "3 changes, main, 2 ahead". Enter shows a file's changes. Alt+S stages and Alt+U unstages the marked rows.
- **Git: stage** and **Git: unstage** take the marked files, or the rows of the status list. Unstaging keeps the file's changes.
- **Git: stage all changes here** stages every change in this folder and below, new files included.
- **Git: add to .gitignore** adds the marked files to the repository's `.gitignore`, anchored to their place ("/build.log", "/target/"). diroxide writes the file, and asks before it replaces an existing `.gitignore`.
- **Git: discard changes** puts the marked files back as they are staged. It lists them and starts on No: "Discard changes to 3 files?" What was staged stays staged, untracked files are never touched, and the changes go to a stash: "Discarded 3 files, kept in stash 0". Git: pop stash on that stash brings them back.
- **Git: commit** opens a form: the staged files in words first ("2 files staged on main. Modified: hello.txt."), then the message, then Amend the last commit (off) and Sign-off (off). The message goes to git whole, never on a command line. "Committed 2 files on main: a1b2c3d". An empty message commits nothing.

## Diffs, the log and who changed a line

- **Git: show the changes** opens diroxide's compare screens, the verdict first, as for any two files (see [Compare](compare.md)). It compares the staged text with the file when the file has changes not staged, the last commit with the staged text when it has only staged ones, and nothing with the file when it is untracked. In a conflict it compares ours with theirs. The two sides are called "HEAD", "index", "working tree", "ours" and "theirs".
- **Git: compare with the last commit** compares the last commit with the file as it is.
- A binary file is said in words: "Binary file changed: logo.png, 120 KB to 130 KB".
- **Git: log of this folder** and **Git: log of this file** list commits, each row the date and subject first and the commit last: "2026-10-09, Fix the parser, a1b2c3d". Enter on a commit lists its files; Enter on a file compares it with the commit before.
- **Git: who changed a line** asks for the line number, then says "Line 42: Ada Example, Friday, October 9, 2026: Fix the parser, a1b2c3d". The weekday is computed from the commit's own date.

## Branches and stashes

- **Git: branches** lists the local branches: "main, current, 2 ahead", "topic, no upstream". Enter switches. When your changes would be overwritten, git refuses and the plugin says why, then which file: "Cannot switch, local changes: hello.txt". Nothing is ever forced.
- **Git: new branch** asks for a name and switches to the new branch; **Git: rename branch** renames the branch on the row, or the current one.
- **Git: stashes** lists the stashes, the newest first: "Stash 0: half done, on main, 2026-11-06". Enter shows a stash's changes as a document.
- **Git: stash changes** asks for a message and puts your changes away.
- **Git: pop stash** brings back the stash on the row, or the newest.
- **Git: drop stash** removes the stash on the row, after a question that starts on No. If the stashes changed since the list was shown, it says so and does nothing.

## Fetch, pull and push

- **Git: fetch** gets the remote's new commits: "Fetched: main is 3 behind origin/main".
- **Git: pull** is fast-forward only: "Pulled 3 commits into main". When both sides have new commits it stops: "Pull stopped: not a fast-forward", and the next step says to merge or rebase in a terminal.
- **Git: push** asks first: "Push 2 commits to origin/main?" It is never forced. When the remote has new work: "Push refused: remote has new work". A branch with no upstream is pushed to `origin` and set to track it.
- **Git: replace remote history** pushes with a lease (`--force-with-lease --force-if-includes`), after two questions that name the branch and start on No: "Replace history of origin/main?", then "Really replace origin/main?" It is refused if the remote changed since your last fetch.

git never asks for a password here. A remote that needs one says "Sign-in needed: git cannot ask here", with the next step: load your key with `ssh-add`, or sign in with your credential manager. The plugin never asks for, sees or keeps a password.

Progress comes from git's own progress lines, in words, at the progress interval: "Cloning: receiving objects, 45 percent".

## New repositories

- **Git: clone into this panel** asks for the address and, if you like, a folder name (plain letters, digits, `-`, `_` and `.`; empty takes the address's own). The clone is a job with its progress. A clone that stops partway hands its half-made folder to diroxide's delete, which lists it and asks before it goes to the trash.
- **Git: make this folder a repository** asks for the first branch ("main"), a `.gitignore` template (None, Rust, Python, Node, System files) and whether to commit the files here now, with the message. Inside another repository's folder it asks first, starting on No.

## GitHub

The GitHub commands work through `gh`, the GitHub CLI, which is its own program and its own sign-in. diroxide never talks to GitHub itself. The commands are in the Plugins menu and the palette, all named "GitHub: ", with no keys of their own:

- GitHub: check the GitHub CLI
- GitHub: post as a gist
- GitHub: my gists, and, on a gist's row, GitHub: show this gist and GitHub: delete this gist
- GitHub: new repository from this folder
- GitHub: repository from marked entries
- GitHub: my repositories

### What it needs, and what it reads

It needs `gh`, version 2.0 or newer, found on your computer, and signed in. Without it: "GitHub CLI not found", with the next step, or "GitHub CLI is too old: 1.14, needs 2.0". If gh is not signed in: "GitHub CLI is not signed in", and then "Run gh auth login in a terminal, then try again." diroxide never signs in for you.

GitHub: check the GitHub CLI says where gh is signed in: "GitHub CLI is signed in: example.invalid". It never says as whom.

What diroxide reads from gh is whether it is signed in and to which host. It never asks for your token, never sees it, never stores or prints it, and never puts anything secret on a command line. Your account's name is not written to a file or a log. The commands call your account "Your account". With more than one host signed in, gists and new repositories go to gh's default host.

### What changes on GitHub, and what protects it

Three commands change something on GitHub: posting a gist, making a repository, and deleting a gist. Each asks a question first that starts on No, and says what changes and where in its first words. Nothing on GitHub changes without that question.

Read these before you answer:

- A secret gist is not private. Anyone who has its address can read it. Choose it for something you will share by address, never for something that must stay hidden.
- A new repository is private unless you choose Public. A public gist or repository can be read by anyone online.
- Deleting a gist is permanent. It is not in a trash, and Undo cannot bring it back. The page says so again before the step below.
- A new repository sends the commits of your branch to GitHub. A repository that already has history sends all of it.

### Post as a gist

A gist is a small set of text files on GitHub. GitHub: post as a gist posts the marked files. It refuses a binary file, and a folder, before it asks anything: "Binary file refused: logo.png", then "Gists hold text only.", or "A folder cannot go in a gist: src". With nothing marked: "Mark the files to post first".

1. Mark the text files and choose GitHub: post as a gist.
2. A form named "Post as a gist" asks for a description, which may stay empty, and who can see it. Its choices are "Secret: only people with the address", the default, and "Public: anyone online can see it".
3. The question names what will happen: "Post 2 files as a secret gist?" Under it are the choice, each file with its size, and the description. It starts on No.
4. After Yes: "Gist posted: secret, 2 files", and then "Address: " and the address. The address is said, not copied to the clipboard.
5. If gh refuses: "Gist not posted: " and gh's own words.

### My gists, show and delete

GitHub: my gists lists your gists, newest first, in a list named "My gists: 12". A row puts the description first: "notes for the net: secret, 2 files". A gist with no description says "No description: public, 1 file". With none: "No gists yet". The list holds one page of 100. When it is full you hear "Showing the newest 100 gists".

Enter on a row, or GitHub: show this gist, shows the gist in the viewer, each file under its name and size, "File notes.txt, 7 bytes". A file GitHub cut short says so: "GitHub sent only the start of this file."

GitHub: delete this gist removes the gist you are on from GitHub for good. There is no trash and no Undo. The question is "Delete this gist from GitHub?", with the row and "It cannot be undone." under it, and it starts on No. After Yes: "Gist deleted: notes". If gh refuses: "Gist not deleted: " and gh's words.

### A new repository

GitHub: new repository from this folder makes a GitHub repository of the folder in the active panel and sends it. GitHub: repository from marked entries does the same for entries you mark, after copying them.

1. Choose the command. The folder must be a repository's top folder or not in a repository at all: inside one, you hear "Inside a repository: use its top folder". A repository that has a remote called origin says "Remote origin is set already", and "Use Git: push instead." One with no commit says "Nothing committed yet: commit first". An empty folder says "Nothing to send: the folder is empty".
2. A form named "New GitHub repository" asks for the name, which takes plain letters, digits, `-`, `_` and `.`; who can read it, "Private: only you and people you add", the default, or "Public: anyone online can read these"; a description; and the owner, "Your account" or one of your organizations. For a folder that is not yet a repository it also asks for a `.gitignore` template and the first commit's message.
3. For a folder that is not yet a repository, nothing is made yet. The plugin lists what the first commit would hold, in a scratch folder of its own, and your folder stays as it is.
4. The files that would go in are scanned for secrets. See below.
5. The question comes. For a folder that is not yet a repository its title is "Make a repository here and on GitHub?" It starts on No. Under it come what the scan found, then "Here: a new repository and one commit", and then the act on GitHub: "On GitHub: private, 14 files, 2 MB". A template adds "Adds a .gitignore file here". For a folder that is a repository already, the first line is "New repository: private, 14 files, 2 MB", and the branch is named: "Sends the branch main".
6. Say No, or press Escape, and nothing has changed: you hear "Nothing was made and nothing was sent." Your folder is the same, name for name.
7. After Yes the folder is checked again. Then it becomes a repository on your computer, with a first commit of everything a `.gitignore` does not leave out. The commit is compared with the list you were shown, by name and by content. If a file was changed or added while the question was open, it stops before anything is sent: "Stopped: files changed; nothing was sent". After that stop the new local repository stays, and you hear "The local repository stays here." If the folder itself changed while the question was open, it stops before anything is made: "Stopped: folder changed; nothing sent". Then no repository was made, and nothing stays.
8. After that Yes the repository is made on GitHub and the branch is pushed with git's own progress. You hear "New repository pushed: 14 files", and then the address.
9. If the repository is made and the push stops, you hear "Made, but the push stopped: " and git's words. The repository exists on GitHub by then, and the address is said. If gh refuses to make it: "Repository not made: " and gh's words.

The folder from marked entries works in the same order, but the copy comes after the question, not before it. First the marked entries are listed and scanned, and your folders are not touched. Then one question starts on No: "Copy, make a repository and send?" Its lines say "Copies 2 entries into bundle", then "There: a new repository and one commit", then "On GitHub: private, 3 files, 12 bytes". Say No and you hear "Nothing was copied, made or sent." Only after Yes are the entries copied into a new folder in the other panel.

- The new folder is named for the repository, must be new and must be on this computer. The other panel must not be inside a repository.
- The copy is diroxide's own copy job, and the originals never move. If the copy stops, you hear "Copy stopped: nothing was sent", and "The new folder stays, partly copied." If it finishes, the new folder becomes a repository and goes on as above.
- With nothing marked, you hear "Mark the entries to copy first".
- Entries that are, or hold, a link or a repository of their own are refused before the form: "Refused: a link or repository is marked".
- Entries must be directly in the active folder, which must be on this computer. Otherwise you hear "Mark entries of this folder only".

#### The check for secrets

Before the question, and before anything is committed, every file on the list of what the first commit would hold is checked for something that looks like a secret. It looks at names: environment files such as `.env`, private key files, credentials files, key and certificate files, and password databases. It also reads the start of each file, up to 1 MiB, for a private key block, a GitHub token, a cloud access key, a chat service token or a payment service key. Files that only show the shape of one, such as `.env.example`, are passed over.

It says how many it found and what each looks like, never the secret itself: "Found 2 files that look like secrets", and then rows such as ".env: an environment file". The first five are said, and then how many more. The scan runs before the question so you can say No.

It is a help, not a guarantee. It does not find a secret in a file whose name and start it does not recognize, and it reads only the files of the latest commit, not the older commits of a repository that already has history.

### The read-only place

GitHub: my repositories opens GitHub as a place in the active panel, for the first host gh is signed in to. At its top are "your_repositories", which holds the account's own repositories, and one folder for each organization. A repository is a folder, and its row says in words whether it is private or public, then its description. Inside a repository is the default branch's files.

You can look and copy, and nothing can be changed. F3 views a file, and F5 copies files into a local panel, without a clone. The place says once "Read only here: clone to edit", and Git: clone into this panel is the way to edit. A file over 5 MiB cannot be read there: "too large to read here: clone it".

### What was not tried

Nothing in the GitHub half was tried against a real GitHub account or a real gh. The tests use a stand-in for gh with recorded answers, and gh's real output was taken from its documentation. The plugin's tests ran on Windows and in the Linux container. The real gh was never run, and nothing was heard on a screen reader.

By hand, with gh signed in, the first checks worth making are: check the GitHub CLI, then post one small text file as a secret gist, answering No first and then Yes, then open My gists and delete that test gist. For a new repository, try a scratch folder, private, and delete the repository on GitHub yourself afterward. Nothing about how the questions and the secrets lines read on a screen reader or a Braille display has been heard yet.

## Not in this alpha

- Pull requests, issues, runs and releases come in a later alpha. The GitHub commands above are what is built.
- A gist from the text you have selected in the viewer is not built. Mark files instead.
- Open in the browser for a gist is not built.
- Who changed a line asks for the line number; it does not yet read the viewer's cursor line.
- Merging, rebasing and resolving conflicts are left to a terminal; the status list and the title line say when one is under way.
- A repository whose names are not valid text (possible on Linux) is listed with stand-ins, and those files cannot be staged or compared from diroxide.
- The plugin has been checked with git 2.47 and 2.54; git 2.30, the oldest it accepts, was not run.
- Two cases stop a new repository after the Yes even though nothing you changed is wrong: a `.gitattributes` file above the marked folder can make git's content ids differ, and on Windows a link in a plain folder can be stored by git as a regular file. The new local repository stays in the folder, and the line says so: "The local repository stays here."
- A scratch folder left by a plugin that was ended by force is not listed or removed.
- When you cancel a git command and it fails at the same moment, you hear that it was cancelled, for example "Git: push: cancelled.", and not git's reason or its hint. Run the command again to hear the reason.

## See also

- [Compare](compare.md), the screens a diff uses
- [Plugins](plugins.md), to turn a plugin on or off
- [Optional components](components.md), to get the plugin
- [Customizing keys](customizing-keys.md), to give a command a key
- [Privacy](privacy.md)
- [Known limits](known-limits.md)
- [The documentation index](README.md)
