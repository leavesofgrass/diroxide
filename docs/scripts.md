# Save as script

This guide covers Save as script, which is not the same as [script commands](script-commands.md), the scripts you write to add commands to diroxide. Save as script writes a plan, or a saved task, as a file you can read, keep and start yourself. This guide says what it can save, the three forms, what each form does and does not do, the switch that keeps a script from doing anything until you ask, what is refused and why, and where the file goes.

The short version: Save as script writes a new text file and nothing more. diroxide never runs it, and never writes over a file that is there. A shell script or a PowerShell script lists its steps when you start it, and does them only when you start it with its run switch. A plan that trashes, or that replaces a file, is saved as a diro command line only, never as a shell's own remove or copy over. Every script stops, in words, where a name is taken.

What this guide says comes from the design and from the tests that check the text of each script. Nothing here had been heard on a screen reader or read on a Braille display when it was written. No script written here was run by hand on real folders, in any shell, and nothing was tried on Linux or macOS. If your experience differs, that is a finding.

## What it saves

Save as script takes one of three things:

- A saved task, from the Tasks list: Enter on the task, then Save as script. [Tasks](tasks.md) says what a task is.
- The open synchronize plan. [Synchronize](synchronize.md) says how its plan is made.
- The open batch rename. [Batch rename](rename.md) says how its preview is made.

With a plan open, it is a row of the plan itself: "Save as script" comes right after "Save as task" in the synchronize plan, and it is the last row of the batch rename's rules list. Enter on it. From the Tasks list the actions list reaches it. The command is also in the Tools menu (Alt+T) and the palette, with no key of its own, but with a plan open the menus and the palette do not open: they say "Close this dialog first." With nothing to save, the command says "Save as script: open a plan first".

A script made from a synchronize plan whose result is old is refused: "Result is old: folders changed. Compare again first." Compare again, then save. A script chosen just before that notice arrives holds the rows as you saw them.

The script goes into the folder the active panel shows, and that folder must be on this computer. A panel that shows another place, such as an archive, a remote place or a phone, says "No script: not a folder of this computer", and nothing is written.

## The three forms

The steps are a list titled "Save as script: choose a form". The `scripts.form` setting decides which is first, and it is the diro command line by default. [Settings reference](settings-reference.md) lists it.

1. "A diro command line".
2. "A shell script, for sh and bash".
3. "A PowerShell script".

Enter on a form, then a field asks the file name. It says the folder: "Script name, saved in photos". The name starts as `diro-commands.txt`, `script.sh` or `script.ps1`. Type another plain name, or press Enter. On success it says "Script saved: photos.txt, 1 step", and then a second line that says which folder it is in. Escape at either step says "No script was saved."

### A diro command line

This form is a text file of `diro` command lines, not a program with a switch. Above the commands, the same command is written again as a comment, with `--dry-run` added, so you can read the plan first. The lines that change something carry no `--yes`, so each one asks first, and the question starts on No. The first lines of the file say so: "Each command asks before it changes anything."

- A synchronize becomes one `diro sync` line with its mode and its two folders. The script compares again when it runs, so it acts on what is there then, and not on the plan that was on your screen. A row you left out, or turned around, is not kept. The header says so: "It compares again when it runs." and, when you changed rows, "Rows you changed by hand are not kept."
- A batch rename becomes one `diro rename` line for each name, with the old and the new name written out, so each gives exactly the name the preview showed.
- A saved task becomes `diro task run` and its name.

Where a plan has changes that cannot be undone, because the place has no trash, there is no diro form: "No diro form: no trash there". `diro sync` never deletes for good. Choose a shell script or a PowerShell script instead.

Each line is quoted for the shell that fits the paths: PowerShell for Windows paths, `sh` for the rest.

### A shell script, and a PowerShell script

These are scripts that do the steps themselves, with `cp`, `mv` and the like in the shell form, and .NET's own file calls in the PowerShell form. They do the steps of the plan as it was on your screen, so a row you left out stays out. They do not compare again. Both change nothing unless you start them with the run switch. Their first lines say what the script does with its counts, the plan it came from, the day it was written and the diroxide version, and how to start it.

- Started with no argument, the script lists its steps and ends "Dry run: 2 steps, nothing changed."
- Started with `--run` for a shell script, or `-Run` for a PowerShell script, it does them. It ends "Done: 2 steps."
- Started with anything else, it stops: "Nothing changed: use --run, or nothing." for a shell, and "Nothing changed: use -Run, or nothing." for PowerShell.

A script never writes over a name. When a step's new name is taken as the script runs, the script stops there, with its step counted: "Stopped at step 2 of 2: name taken". The next line says "Taken:" and the path. Steps done before it stay done.

A script that deletes for good says so on its first comment line: "# Deletes for good." That is only a plan whose removals have no trash to go to. The script prints "Deleting for good:" and the path before each removal. It removes the one entry by its own path, a folder only when it is empty, never everything inside it. Before it does, it checks the folder. A shell script stops if the folder is not where it was when the script was written: "Stopped at step 1 of 2: folder moved". A PowerShell script stops if a folder on the way has become a link: "Stopped at step 1 of 1: folder is a link".

To start a PowerShell script where scripts are not allowed to run, its header says to add `-ExecutionPolicy Bypass` after `-NoProfile`. That changes no setting.

## What cannot be a script

A script is refused whole, in words, and nothing is written. The first line says why and fits a Braille display. More lines name the names, spelled out, or what to do instead. A refused form never falls back to another form.

A shell script and a PowerShell script cannot trash, and cannot write over a file. So:

- A synchronize whose removals go to the trash is the diro form's only: "Diro form only: removals go to the trash".
- A synchronize that replaces a file is the diro form's only, since the old file goes to the trash first: "Diro form only: 1 file is replaced".
- A saved task is the diro form's only: "Diro form only: a task runs in diro".
- A plan that trashes has no script of its own: "No script: no diro command trashes yet", and then "A trash plan is never saved as a delete." A script never turns a trash into a delete.
- A plan that replaces copies, which is what a deduplicate does, has no script in any form: "No script: the plan replaces copies".
- A plan that makes links, sets attributes, edits metadata, splits or joins files, or restores or purges the trash cannot be done by a script. The refusal says what the plan does, as in "No shell script: it restores items".

Also refused:

- A batch rename with a problem: "No script: the rename has 1 problem". A rename where nothing changes: "No script: no name would change".
- A rename whose names swap or form a ring: "No script: names swap or form a ring". diroxide takes a temporary name to do it safely, and a script cannot choose one. Rename them in diroxide instead.
- A plan with no steps: "No script: the plan has no steps".
- A plan inside an archive, or in a remote folder: "No script: the plan is inside an archive" and "No script: the plan has a remote folder".
- Names a shell cannot hold safely: "No script: 1 name has a hidden character", "No script: 1 name is empty or a dot", and, for a name Windows keeps for a device, a line that says so. The name is spelled out under the first line.
- Paths of two styles in one plan: "No script: Windows and other paths mixed". A shell script for Windows paths, or a PowerShell script for other paths: "No shell script: these are Windows paths" and "No PowerShell script: not Windows paths".
- A PowerShell diro form where a name ends in a backslash or holds a double quote, which PowerShell would not pass whole. A drive root such as `D:\` ends in a backslash, so a plan that names one cannot be written in PowerShell.

## Where it is saved

The file goes into the folder the active panel shows, as a new file. A name that is taken is refused, and the file that is there is not changed: "Script not saved: photos.txt exists". Any other trouble says "Script not saved." and the cause. The name must be plain: letters, digits, `-`, `_` and `.`.

diroxide writes the file and stops. It never starts it, and nothing in the app starts it later. You read it, you keep it or move it, and you run it. The first lines are for reading by ear: what it does comes first.

## From a shell

`diro sync --script FORM` and `diro rename --script FORM` print the same script to standard output, where FORM is `diro`, `sh` or `powershell`. Redirect the output to a file you name. They run and rename nothing, ask nothing and never write a file themselves. They refuse the same plans as the command does, with the same line, before any script is written: for a synchronize that cannot be undone, "Refused: some changes cannot be undone." [Synchronize](synchronize.md#from-a-shell) and [Batch rename](rename.md#from-a-shell) list the options.

## Limits

- A batch rename that reads file details can be saved as a script and not as a task.
- Only a folder of this computer. Another place is refused.
- The diro form of a synchronize compares again, so it acts on what is there when it runs.
- No script was run by hand. The tests check each script's text, the quoting of every path, and that a plan that trashes is refused.
- The PowerShell script reads its run switch from its arguments. That it arrives that way when the script is started with `-File` in Windows PowerShell 5.1 is the author's reading, and was not tried on a real one.
- Nothing about how these lines read on a Braille display has been heard yet.
- [Known limits](known-limits.md) has the program's other limits.

## See also

- [Script commands](script-commands.md)
- [Tasks](tasks.md)
- [Synchronize](synchronize.md)
- [Batch rename](rename.md)
- [Volumes and the trash](volumes-trash.md)
- [Customizing keys](customizing-keys.md)
- [Settings reference](settings-reference.md)
- [Every key](keyboard.md)
- [Known limits](known-limits.md)
- [The documentation index](README.md)
