# Tasks

This guide covers saved tasks: a plan kept under a name, to run again when you choose. It says what a task is, what it can change and what protects you, how to save one from a synchronize plan or a batch rename, the Tasks list and the task form, Dry run and Run, the approval, the list of runs, the schedule line, what a run does when nobody is there, `diro task` for a shell, and the task file you can edit by hand.

The short version: a task is one small TOML file. Saving it never runs it. Run shows the plan first, then asks, and the question starts on No. A task that removes or replaces asks for your approval once, and asks again whenever the task changes. What a task removes or replaces goes to the trash where the place has one. diroxide never schedules anything: it prints a line for you to register yourself.

What this guide says comes from the design and from the tests that check each sentence. Nothing here had been heard on a screen reader or read on a Braille display when it was written. The tests use made-up folders. No task was run by hand on real folders, no schedule line was tried in cron, systemd or the Task Scheduler, and nothing was tried on Linux or macOS. If your experience differs, that is a finding.

## What a task is

A task is a plan of one kind, kept in a file. There are three kinds.

- Synchronize: two folders and a mode. The modes are the ones in [Synchronize](synchronize.md#the-modes), and the plan is made again each time the task runs.
- Rename: one folder and rules, or the name of a saved preset. It renames the files of that folder that pass the task's filter, and every file when there is no filter.
- Trash: one folder and a filter. It sends the files of that folder that pass the filter to the trash. A trash task always has a filter, so it can never mean "everything".

A task never renames or trashes a folder, only files.

A watched folder is also a task file, and it is in the same list. The difference: a watched folder acts on each file as it arrives, by itself, once you turn it on. A saved task does one plan when you, or a scheduler, start it. [Watched folders](watched-folders.md) has the watched kind. A watched folder's row in the Tasks list has only Edit, Edit file and Remove; you turn it on and off in Watched folders.

## What a task can change, and what protects you

Read this part before the steps.

- A synchronize task copies files. In every mode it can replace an older file with a newer one, and in the two mirror modes it also removes what is only on the other side. The old file, and what is removed, goes to the trash first where the place has a trash.
- A trash task moves the files it matches to the trash.
- A rename task renames files. It removes nothing.

What protects you:

- Dry run lists everything the task would do and changes nothing.
- Run shows the same listing, then asks a question that starts on No. When the plan removes, the listing says how many items first, and every removed name is in the listing before the question.
- A task that removes or replaces needs your approval before it runs, and again after any change to it.
- A mirror removes only names you approved. When the plan holds a removal you have not approved, or the source folder lists nothing, the task asks again. Run by a scheduler, it refuses instead.
- Everything removed or replaced goes to the trash, and Ctrl+Z undoes a run you started in the app, as for any job. [Volumes and the trash](volumes-trash.md) says how the trash works on each system.

What does not protect you, said plainly:

- An approved task that trashes by a filter, or an update that replaces older files, acts on whatever matches at each run. Nobody reads a listing before a run that a scheduler starts. What bounds it is the approval of the task as written, and the trash. Only a mirror has an approved listing.
- There is no limit on how many items an unattended task may trash or replace in one run. The owner decided that: it does not stop at a number. Three things bound it, and only these: your approval of the task as written, which is asked again when the task changes; the trash, where one Undo brings everything back; and a place with no trash, which refuses.
- A place with no trash refuses an unattended run, in words. It does not delete for good. A trash task in such a place is refused when you run it too, and from a shell a synchronize that would delete for good is refused. In the app, a synchronize you run yourself in such a place lists its "for good" rows in the listing, for example "Replace for good there: notes.txt, newer here, no trash there", as [Synchronize](synchronize.md#the-plan) says, and a Yes to the question then does those for good. Read those rows.
- The compare a synchronize task makes looks at hidden files and every folder below, by size and time, whatever the panels showed when you saved it.
- A task saved from a batch rename renames every file in that folder that its rules match, not only the files you marked when you saved it. Names you edited by hand in the preview are not kept either.

## Save as task

Save as task makes a task from the open plan. It works from two plans: an open synchronize plan, and an open batch rename. It is a row inside each: "Save as task" is the row right after "Compare again" in the synchronize plan, and the second to last row of the batch rename's rules list. The command is also in the Tools menu (Alt+T) and the palette, without a key of its own. With no plan open, it says "Save as task: open a plan first".

While a plan or the rules list is open, the menus and the palette do not open: they say "Close this dialog first." So the row is how you reach it.

1. Open the plan: [Synchronize](synchronize.md) up to its plan list, or [Batch rename](rename.md) with its rules.
2. Enter on the row "Save as task".
3. A field asks "Task name for this plan, empty". Type a plain name: letters, digits, `-` and `_`. A space is offered back as a hyphen: "Spaces become hyphens: photos-to-nas". Press Enter again to take it.
4. A list titled "Places for" and the task's name asks where the task works. "These folders" keeps the folders written down, and its details spell them out. "Whatever the panels show" takes this panel and the other panel's folders at the moment the task runs. A rename's "These folders" says "every file in it".
5. Enter on one of them saves the task: "Saved task Photos to nas." Nothing runs.

Escape at any step saves nothing: "No task was saved."

What is kept: for a synchronize, its mode and its two folders; for a rename, its rules and its folder. What is not kept: rows you left out or turned around in a plan, and a batch rename's marked names. The task compares or lists again each time it runs.

A name that is taken is refused, and the file that is there is never written over: "Task photos-to-nas exists already; nothing was saved." A name that Windows keeps for a device, such as `con`, is refused too.

## The Tasks list

Tasks is in the Tools menu (Alt+T) and the palette. Its title is a count line: "Tasks: 3 saved, newest Photos to nas". The newest is the task whose file changed last. With none: "No tasks. Each is a file in" and the folder.

Each row says the task first and then what it does:

- "Photos to nas, synchronize, mirror there"
- "Tidy names, rename, 2 rules"
- A watched folder says its name and then "watched folder, on", or off

A task whose newest run did not run says so first, so the fault is in the first 40 cells: "Photos to nas refused: 3 new removals" and then the reason, "approve again", or "Photos to nas stopped: needs an answer". A task file with a problem comes after the tasks as a row that cannot be chosen, and that task never runs.

Enter on a task opens a list titled with the task's name and "actions":

- Run: shows the plan, then asks.
- Dry run: changes nothing.
- Edit: opens the task form.
- Edit file: opens the task file in your editor and says "Editing" and the task's name. When it cannot, it says where the file is.
- Save as script: [Save as script](scripts.md) says what it writes.
- Runs: the list of runs, newest first.
- Schedule line: a line to register yourself. Nothing is registered.
- Remove: sends the task's file to the trash through the ordinary plan and question, so Undo brings it back. The task's record of runs stays.

New task is in the palette. It opens the task form.

## The task form

The form is a list of rows. Each row says its field and then its value: "Kind: synchronize", "Places: these folders", "Mode: update there", "Filter: none". The title is "New task", or "Edit task Photos to nas". A new task starts as a synchronize of the two panels' folders.

- Enter on a row changes it. Kind, Mode and Places open a list of words. The others ask for text.
- Escape on a list of words or on a text field keeps the row as it was. Escape on the form saves nothing: "No task was saved."
- "Save task" writes the file and runs nothing. A task is checked first, and a problem is said instead of saved.
- The Name row of an edit cannot change: "an edit never renames a task". To rename a task, make a new task under the new name and remove the old one.
- A rename's own rules are edited in its file. The Preset row says "none" and how many rules are in the file.
- An edit writes only the values you changed, so your comments and blank lines stay. When the file changed on disk meanwhile, nothing is saved: "Task photos-to-nas changed on disk; nothing was saved."

The Kind list also offers the watched-folder kinds, and the form edits those too.

## Dry run and Run

Both plan the task the same way and show the same listing, so what Dry run shows is what Run asks about. Planning is on the Jobs line, "Planning task Photos to nas", and Cancel in the Jobs list, or Escape, stops it: "Planning cancelled; nothing was changed."

The listing is, in order:

1. A heading: "Task Photos to nas: dry run, 2 changes". On a real run the heading reads the same. It is the plan, and the question under it is what makes it a run.
2. When the plan removes, how many: "Removes 3 items".
3. The plan's rows, problems first. Every removed name is among them.

Dry run is a read-only list. It ends "Nothing was changed."

Run asks under the listing, and the question starts on No:

- The first time for a task that removes: "Removes files. Approve Photos to nas? No is the default. y or n". For one that only replaces, "Replaces files. Approve Photos to nas?".
- After a change to the task: "Changed. Approve Photos to nas again?"
- Every other time, and for a rename: "Run task Photos to nas?" and, as with every question here, "No is the default. y or n".

No, or Escape, says "Nothing was changed." Yes runs exactly the plan you read, never a new plan. The start says the task's name and "started", and the end says "Task Photos to nas finished: 12 done". Failures come first when there are any, as in "Task Photos to nas finished: 2 failed", with the done count after it. A task with nothing to do says "Task Photos to nas: nothing to do".

The run is one job in the Jobs list, with one undo record. Cancel stops it, and the rest is left as it was. Before it writes, the job reads again every place it will write over or remove, as [Synchronize](synchronize.md#the-run) says.

## The approval

A task that removes or replaces runs only after you said yes to its approval question once, with the listing in front of you. That means every synchronize task and every trash task. A rename task needs no approval.

There is no way to approve a task without running it: a Yes to the approval question also runs the plan you read. Dry run never approves. To schedule a task, run it once by hand first, and read the listing.

The yes covers the task as written. It is asked again when what the task does changes: its kind, folders, mode, filter, rules, or a saved preset it uses. A comment, a blank line or the About line changes nothing.

A mirror keeps more. Your yes approves the removals the listing named, by name. Later runs of that mirror may remove those names and no others:

- When the plan holds removals you have not approved, Run asks again, under the listing: "3 new removals. Approve Photos to nas?" (and "1 new removal" for one).
- When the source folder lists nothing while the other side has files, Run asks again: "Source empty. Approve Photos to nas?" A folder that is empty or missing by mistake would otherwise empty the other side.
- If the question were skipped, the engine still refuses a removal that is not approved: "Refused: 3 new removals; approve again".

## Runs

Runs lists a task's runs, newest first. The title is "Photos to nas runs: 3, newest first", and a task never run says "Photos to nas has no runs yet". Each line puts the day and time first and then the counts: "Today, 10:02 AM, 1 done" and "0 failed" after it, or with failures first, "Today, 10:00 AM, 1 failed, 5 done". A refused or stopped run says its reason first and the time after it, as in "Refused: source empty, 812 removals". The setting `tasks.keep_runs` says how many runs each task keeps, 100 by default; [Settings reference](settings-reference.md) lists it.

Every run is noted, a refused one too, whether you started it in the app or a scheduler started it.

## The schedule line

Schedule line prints lines that would run the task every day at 3:00 AM. The window is titled "Schedule: a Task Scheduler command" on Windows and "Schedule: a cron line" elsewhere. Your system's line comes first, then the others, then "Nothing is scheduled by diroxide."

diroxide registers nothing, anywhere. You copy a line into your scheduler and change the time yourself. The lines run `diro task run NAME --unattended`, so what a scheduled run does is the next section. A program path that holds a character the line cannot write without an escape gets no line, and the character is named.

## When nobody is there

A scheduled run, or `diro task run` with `--unattended`, has nobody to ask. It never asks, never approves and never writes over a file. A name that is taken is left alone and counted as skipped. An item that fails is skipped and listed. A lost connection stops the run.

It refuses, and changes nothing, in these cases. Each refusal is in the run's record:

- "Refused: not approved yet": the task removes or replaces and you never approved it.
- "Refused: task changed; approve again".
- "Refused: source missing": a mirror's source folder is not found.
- "Refused: source empty, 812 removals": a mirror's source lists nothing while the other side has files.
- "Refused: 3 new removals; approve again": the plan holds a removal you did not approve.
- "Refused: no trash there, 2 removals" and "Refused: no trash there, 1 to replace": the place has no trash, so the run would delete or overwrite for good.
- "Stopped: Photos to nas needs an answer": a row needs your decision, such as a problem row in a plan.
- "Task busy: Photos to nas": another run of the same task is going.
- "Refused: this task uses the panels": a task whose places are "Whatever the panels show" has no panels in a shell.

A refusal is said once, the next time diroxide starts: "Photos to nas refused: source empty, 812 removals". With more than three, it says three and then "2 more in Tasks". The Tasks list shows the same on the task's row, and opening the list counts as saying it.

What a scheduled run does not refuse is what you approved. An approved trash task trashes whatever matches that day. An approved update replaces whatever is older that day. Both go to the trash, and you can bring them back from the trash. Before you register a task, run it by hand and read the listing.

## From a shell

`diro task` runs the same engine.

```bash
diro task list
diro task show photos-to-nas
diro task run photos-to-nas
diro task schedule photos-to-nas
```

- `list` says one row a task, the name first, as the Tasks list does. `-0`, `--null` or `--print0` prints the names alone, separated by NUL.
- `show NAME` says what the task does: "About:", "Here:" and "There:" or "Places: the panels; run it in the app", "Removes: files, to the trash" or "Removes: nothing", "Replaces: older files, to the trash" or "Replaces: nothing", "Approval: approved", "Approval: not yet", "Approval: changed; approve again" or "Approval: not needed", and the newest run.
- `run NAME` plans the task, prints the listing, asks, and runs exactly the plan it showed. The question has " y or n" after it, as every `diro` question does. `--dry-run` or `-n` prints the listing and "Nothing was changed.".
- `--unattended` never asks. A run is also unattended when standard input is not a terminal, so a scheduler's run is unattended without the option. What would need a yes is refused in the words above.
- `--yes` or `-y` skips only the plain run question. It never approves: "Refused: --yes never approves a task". To approve, run the task without `--yes` in a terminal, or in the app.
- `--report FILE` also writes the run's lines to a new file. A file that is there is never written over: "Not run: the report file exists".
- `schedule NAME` prints the lines of the schedule line above: Task Scheduler on Windows, cron and a systemd pair on Linux, cron on macOS. It registers nothing.
- `--portable` reads the tasks beside the program.

A task that uses the panels is refused in a shell. A task whose filter names a label, or a rename task that reads file details, is refused too, and runs in the app only where the app can read them.

From a shell, a task that would remove or replace for good is refused before the question: "Refused: some changes cannot be undone."

The exit codes are 0 for done, nothing to do, a dry run, `list`, `show` and `schedule`; 1 for refused, stopped, cancelled, a No, an unknown task or a task with a problem; 2 for wrong use; and 3 for finished but with some items failed or skipped.

A real run takes a journal number before it plans. A No leaves one empty journal file, which is pruned after a day.

## The task file

Each task is one file in the `tasks` folder of the config folder: `tasks/NAME.toml`, the same folder as watched folders. The name is plain, with letters, digits, `-` and `_`, and it matches the file's name. Whether a task is approved, its runs and its log are kept apart in the state folder, so editing the file never loses them.

A synchronize task as Save as task writes it:

```toml
name = "photos-to-nas"
kind = "synchronize"
here = 'D:\photos'
there = 'E:\nas\photos'
mode = "update-there"
on-question = "stop"

[trigger]
kind = "manual"
```

A rename task, with its rules in the shape of the rename presets file:

```toml
name = "tidy-names"
kind = "rename"
here = 'D:\photos'

[trigger]
kind = "manual"

[[rename.pass]]
[[rename.pass.rule]]
kind = "replace"
find = " "
with = "-"

[[rename.pass.rule]]
kind = "case"
form = "lower"
```

A trash task needs a filter. The filter language is [Search and the filter language](search.md):

```toml
name = "clean-temp"
kind = "trash"
here = 'D:\downloads'
filter = "ext tmp"

[trigger]
kind = "manual"
```

The keys:

- `name`, `about` and `kind`: `synchronize`, `rename` or `trash`.
- `here`, and `there` for a synchronize. A folder is written in full, as the system writes it, in single quotes so a backslash stays as typed: no wildcard, no variable, no `~`, no `.` or `..`, no bare drive letter. [Watched folders](watched-folders.md#the-folders) has the whole list, and the folders a task refuses, such as a drive root or your home folder itself.
- `places = "panels"` instead of `here` and `there`: whatever the two panels show when the task runs.
- `mode`: `update-there`, `update-here`, `both-ways`, `mirror-there` or `mirror-here`.
- `preset`: the name of a saved rename preset. `[rename]`: rules of the task's own, run after the preset's.
- `filter`: for rename and trash.
- `on-question = "stop"`: the only word. A task never asks.
- `[trigger] kind = "manual"`.

A key that does not belong to the kind is refused, not ignored, and every problem is said with the task first. A task with any problem never runs.

## Limits

- A rename that reads file details is refused as a task, and can be saved as a script.
- A task's filter knows file types and groups, and not labels. A filter that names a label is refused before anything is listed: "Refused: the filter names a label". Otherwise `not label keep` would have matched every file.
- A rename that reads file details, such as `{meta:exif.date}`, is refused: "Refused: this rename needs file details".
- A task never renames or trashes a folder.
- A saved task's compare is by size and time and includes hidden files and subfolders. It has no compare options of its own.
- There is no limit on how many items an approved task may trash when nobody is there.
- A run's listing heading says "dry run" on a real run too.
- diroxide never registers a schedule. The schedule line has not been tried in cron, systemd or the Task Scheduler. The Task Scheduler line that `diro task schedule` prints leaves out `--portable`, so a scheduled run of a portable copy would not find its tasks.
- A task's save waits up to a quarter second when another program holds the task file, and then fails in words. On Windows the line is "Task NAME not saved: Access is denied. (os error 5)." Save the task again.
- Two saves of one new task name at the same moment can still share one temporary `.new` file. One running program makes that unlikely.
- A watched folder's task that runs a plugin's command is paused for now: "plugin commands are not available here". [Watched folders](watched-folders.md) has it.
- An unattended run was tested through its refusals and its sink. It was not tried end to end on real folders.
- A real cancel in the middle of a long compare was not tried.
- Nothing about how the Tasks list, the form or their questions read on a Braille display has been heard yet.
- [Known limits](known-limits.md) has the program's other limits.

## See also

- [Watched folders](watched-folders.md)
- [Synchronize](synchronize.md)
- [Batch rename](rename.md)
- [Save as script](scripts.md)
- [Search and the filter language](search.md)
- [Volumes and the trash](volumes-trash.md)
- [Operations and undo](operations.md)
- [Customizing keys](customizing-keys.md)
- [Settings reference](settings-reference.md)
- [Every key](keyboard.md)
- [Known limits](known-limits.md)
- [The documentation index](README.md)
