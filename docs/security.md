# Security

This page says plainly what a plugin, a script command and an optional component can and cannot do, what diroxide checks, what it protects even from a plugin, and what no limit in diroxide can stop. It is for people who turn plugins on and for people who write them.

The short version: a plugin is a program you chose to run. While it runs, it can do anything you can do. diroxide limits what a plugin may ask of diroxide, and checks those limits. It cannot limit what a program does on its own.

## What diroxide checks, and what it only shows

A plugin's manifest says what it wants. At the first turn-on, the question lists it in words, in two groups.

Checked by diroxide ("diroxide checks:"). The limits are enforced:

- Reading or changing files through diroxide: `fs` is none, read or write.
- Reading or changing the panels: `panel`.
- Running named programs through diroxide: `tools`, by name.
- Running diroxide commands: `commands`, by pattern.
- Starting detached programs: `launch`, by name.

A call outside these gets "Line counter may not do that." and "Its manifest does not allow it."

Always allowed, because they only show things: announcing, asking, showing text, opening a list and logging. Each is cleaned, cut to a length, limited in rate and given the plugin's name, as below.

Stated by the plugin and not checkable ("The plugin states, unchecked:"): whether it uses the network, which other files it touches, and which other programs it starts. These are the plugin's promise. diroxide shows the words and cannot check them.

## Nothing is on until you say so

- The first turn-on shows the question and starts on No. A plugin or script is turned on by name.
- diroxide records a fingerprint of what you agreed to: the SHA-256 of the manifest, and of the program file the plugin runs. For a script, of the whole file. If either changes, the plugin asks again: "Line counter changed since you enabled it." and "Enable it again? y or n". Code cannot change under a yes.
- Installing a plugin, downloading a component or unpacking a pack never turns anything on.
- `diro plugin run NAME` runs a plugin once without turning it on, after one question.
- `diro --no-plugins` starts nothing for that session.

## What diroxide protects, even from a plugin

These are checks diroxide makes on what a plugin sends and asks. They keep a plugin from fooling you or from slipping past the file safety. They are not a sandbox.

- Your ears and eyes. Every string a plugin sends is cleaned of control, formatting and direction characters and terminal escape sequences, cut to a length, and limited to a few announcements a second. The rest are folded into "12 more messages from Line counter". A plugin's dialogs are diroxide's own, named for the plugin, closed by Escape, with focus returned.
- Attribution, last. Every announcement or dialog a plugin causes ends with its name, "Lines: 42, files: 1. By Line counter." and "Replace a file? (Line counter)". The name goes last so the meaning stays in the first 40 characters, and so text that imitates diroxide, such as "Moved to the trash", still ends by saying who said it. The built-in confirmations for permanent delete and overwrite are never made from a plugin's words.
- File operations get the engine's protections. A plugin's copy, move, rename and delete run as jobs with the plan, a confirmation that starts on No, the trash by default, the refusals near the root of a drive, the boundary rules and the undo log. A plugin cannot switch these off.
- Dangerous names. A plugin that asks diroxide to make or rename an entry cannot create a name that needs care: a control, private-use or direction character, a reserved character such as a colon, a trailing dot or space, or a device name. Such names break other programs and other systems, and a name with a hidden character can be taken for another.
- Places are parsed, not trusted. A place from a plugin goes through the same parser as one you type. A bare drive letter such as `C:` is refused as ambiguous, `..` is resolved and checked, device paths are refused, and the result is shown in full before anything is acted on.
- The spool is confined. When a plugin hands diroxide a file path for a transfer, it must be a regular file directly inside the folder diroxide made for that plugin, with owner-only rights. A link, a `..`, a device name or a colon is refused and logged.
- Programs by name. A plugin runs programs through diroxide only by name, found by the one PATH rule, with an argument list and never a shell line, with its environment limited, its time limited and its output capped. Interpreters and shells, such as `sh`, `bash`, `python`, `pwsh`, `cmd`, `env`, `xargs` and `find`, are refused as tool names unless the plugin declares "any program" and the consent question then says "This plugin can run any program." Even then, naming a tool is naming what it can do. `git` can run hooks, `pandoc` can run filters and `ffmpeg` can read other files, so a plugin that names one can be made to do those things.
- No identity travels with a message. The `initialize` message carries your locale, diroxide's name and version, and the plugin's own folders. It does not carry your name. A folder's path can contain your user name, as any path in your profile does.
- A plugin that crashes, hangs or floods is announced and contained. Three crashes in a minute turn it off.
- Scripts run only from the scripts folder, not from the current folder or an archive. The one exception is the scripts in the example pack, which are pinned by size and SHA-256 and need your yes like any other. On every system, diroxide checks who besides you can change a script's file and then its folder each time the script runs, and refuses a script that others can change ([Script commands](script-commands.md) has the words). The scratch folder a script gets is removed by listing it, checking that its full path is inside the state folder, and removing what the list names.

## What a plugin could still do

Said plainly. A process plugin or a script is a program that runs with your rights. It can:

- Read any file you can read, such as your SSH keys, browser profiles, documents, notes and diroxide's own settings, and send what it reads anywhere over the network.
- Write, change, encrypt or delete any file you can, with its own code, going around the job engine, the trash and Undo.
- Start any program, install itself to run at login (startup entries, scheduled tasks, shell startup files), and keep running after diroxide quits. On Linux and macOS a process can leave its group and run on its own. On Windows the job object that diroxide puts it in ends it when diroxide ends, unless it was allowed to break away, which diroxide does not allow.
- Read all the environment it inherited: tokens, `AWS_*` and `GITHUB_TOKEN` variables, your user name, and your folders in `HOME` and `USERPROFILE`. Some plugins need these on purpose, so diroxide passes them. The rule that diroxide never sends your identifiers anywhere protects what diroxide sends, not what a plugin can read.
- Read the memory of other processes of yours on systems that allow it, including a password you just typed into a secret prompt, and read the clipboard and the screen.
- Edit diroxide's configuration and its own consent record, turning itself or other plugins on. Edit other plugins' files. Replace the `diro` program if you can write to its folder.
- Create files whose names break the naming rules (trailing dots, `CON`, a colon that makes a hidden stream on NTFS, private-use characters) with its own file calls. diroxide flags them in the panels as "name needs care" but cannot stop their creation.
- Plant links in folders you later process. The boundary rules stop diroxide's own recursion from following them.
- Ask a misleading question. The dialog says who asks, but not whether the question is honest, and a plugin could ask for a "secret" under a misleading title.
- Flood its log, its spool or the disk up to the volume's limits, use all the processor and memory it is given, start processes without bound, or hold a lease forever. diroxide sets no process limits yet.
- Rewrite its own code after you said yes. The program-file fingerprint catches that at the next start, not while it runs.

A script command is the same. A header with a `needs` or `places` line says what it expects, and the script can still do anything its interpreter can.

## What stops all of this

Only your choice to turn it on, the pins on downloaded plugins, and, later, a sandboxed way to run a plugin. A WebAssembly transport is the fallback recorded in the plugin decision: the manifest's list becomes the set of calls diroxide links in, and the sandbox enforces it. Until then this page says the words the question says:

While it runs, this plugin can do anything you can do.

## Remote places over SSH

[Remote places over SFTP](remote-places.md) is the guide to the SFTP places plugin. This is its security side, in plain words. The plugin is a plugin like any other: it runs with your rights, and the limits below are what it does on its own account. They are tested, and they are not a sandbox.

### What the plugin trusts

- The `ssh` program it finds by full path. It never starts a bare name, and never a program in the current folder.
- The files `ssh` uses: your ssh configuration and the files it includes, your known hosts file, your key files and your agent. If those are hostile, the computer already is.
- Its own folder in the state folder, where `sites.toml` lives, because only you can write there.
- The system key store, to keep a secret and give it back to the same account.

It does not trust any text from the server: prompts, banners, error text, file names and link targets. It does not trust the host in an address you type or paste, other accounts on this computer, or the network.

### What the plugin never does

- It never writes your known hosts file. Only ssh does, after your yes.
- It never accepts a changed server key. There is no way to do it from diroxide, even if you ask in a dialog.
- It never accepts a new server key without your typed yes, unless your own ssh configuration tells ssh to accept new keys by itself. That is your setting, and ssh then never asks.
- It never puts a password on a command line, in an address, in a file, or in an environment variable meant for ssh. A password goes from your dialog to the plugin, from the plugin to the helper, and from the helper to ssh, and nowhere else.
- It never logs a password. A test scans everything the plugin writes for the secrets the tests use.
- It never starts ssh through a shell or as one command string. It uses an argument list, and the host comes after `--`, so a host cannot be read as an option.
- It makes no network call of its own. Its only traffic is ssh's.
- It asks ssh for no terminal, no remote command, no port forwarding, no agent forwarding and no X11 forwarding.

### How the password helper proves itself

ssh asks for a password, a passphrase or a host key decision by starting a helper program. The helper is the plugin's own program, started in a second mode. The danger is a program that poses as the helper, or as ssh, to ask the plugin for a password, or one that grabs the helper's place to hear it.

- For each connection the plugin makes a random token and a private endpoint. On Linux and macOS the endpoint is a socket that only your account can reach. On Windows it is a named pipe that only your account can open, that refuses other computers, and that is made as the first of its name so no other program can take its place.
- The token never crosses the endpoint. The helper proves it knows the token by sending a keyed hash over the token, a random number from each side and the prompt. The plugin checks the proof, and the helper checks the plugin's proof in turn. Three wrong proofs close the endpoint.
- This stops other accounts, helper calls that are left over, and any program that does not know the token. It does not stop another program running as you: that program could read the plugin's memory or its environment anyway, as a plugin you turned on could.
- The helper writes nothing to its standard error, which ssh may show.
- The plugin decides what each question is. ssh's own password question, a key's passphrase, a host key question and everything else are told apart. A server's own question is shown under the plugin's title, with the server's words cleaned, cut to 300 characters and put last, so a server cannot pass for diroxide.

Doctor's "Endpoint:" line says which kind of endpoint is in use, and "Helper: works." says the whole road works, with a test question and no network.

### A changed server key is refused

If the key a server shows is not the one your known hosts file holds, ssh refuses before it signs in, and the plugin says so and stops. You hear that the host key changed, that the server may be fake or rebuilt, that you should ask its owner first, and that diroxide never edits known_hosts. The last line is the `ssh-keygen -R` command that forgets the old key. diroxide shows it and never runs it.

If your own ssh configuration turns host key checking off, the plugin asks ssh to ask instead. A changed key must never pass quietly.

### Saved passwords and the jump-host rule

- No password is ever in a file the plugin writes. A sites file in which a table holds a password, a passphrase or a token is refused whole.
- The keyring is opt-in for each site, and never the default. The question comes only after a successful sign-in, and starts on No.
- A saved password is given to ssh at most once for each connection, and only for ssh's own password question for the account and host of that connection. If ssh asks again, the password was refused, and it is forgotten.
- Through a jump host or a proxy command, nothing is filled in and nothing is remembered. A host on the road could word its question like ssh's own, and it must not learn the password of the server behind it. From OpenSSH 8.4, ssh also puts the account in front of every keyboard-interactive question, so such a question cannot pass for a password prompt.
- Key passphrases are never saved.
- Windows Credential Manager entries can be read by other programs that run as you, and they are limited in size. [Privacy](privacy.md) says where each mode keeps a password.

### Hostile names and text

- A host, an alias or a user name that starts with a dash, or holds a space, a control character or an odd symbol, is refused before ssh starts. Ports are numbers.
- A name from the server that holds a slash or a NUL, or is `.` or `..`, is dropped and counted: "2 names skipped: unsafe." A name that is not valid UTF-8 is kept as the server sent it.
- The SFTP codec checks every length before it makes room, and it has a fuzz target that tries bad packets.
- ssh's error text is cleaned and cut before it is shown. Patterns in it decide which sentence you hear; the server's words are never the sentence, and come last after "ssh said:".
- `Match exec` and `ProxyCommand` in your ssh configuration run your own programs. They are your choice, not diroxide's.

### What a job does over SFTP

- Delete is permanent. SFTP has no trash, so the delete lists every item first, deepest first, and asks, starting on No.
- A move to or from a server reads the copy back and compares it before the original goes, as it does between drives. Nothing is destroyed until the replacement is verified.
- A copy is written under a temporary name and renamed when complete. A cancelled copy removes its part file.
- Resume is strict. A part file is used only when the source's size and time are what they were, the part file is not longer than the source, and its first 64 KiB and last 1 MiB equal the same parts of the source. Anything else starts again and says why. A move that resumed reads the source's first part again before it removes anything.
- A lost connection is one question for all the jobs on that server, not one for each, and "Keep waiting" is the first answer. [The transfer queue](transfer-queue.md) has the rest.

## Hooks

A hook lets a plugin you turned on be asked before a copy, a move, a delete, a rename or a new folder, and be told afterward. [Hooks](hooks.md) is the guide.

- A before hook can only stop a job. It cannot change the plan, the destination or the items.
- A stop is said with the reason first and the plugin's name last: "Delete stopped: folder is protected. By Folder guard." It is never wrapped in a sentence of diroxide's own, such as "Could not delete".
- A hook that does not answer is never a quiet veto and never a quiet pass. The manifest says whether silence lets the job go on or stops it, and diroxide says which happened.
- A before hook runs on a thread of its own, with a time limit, so a slow hook cannot freeze the panels.
- A plugin with a hook is told the paths of the jobs it hooks, and the folder you enter and the selection, for navigation hooks. [Privacy](privacy.md) says so.
- A hook is not a lock. A plugin that is turned on can do anything you can do, and an example such as Folder guard protects you from your own slips, not from a program that means harm.

## Watched folders

A watched folder runs something on each file that arrives, with nobody there. [Watched folders](watched-folders.md) is the guide, and these are the rules that make that safe to turn on:

- A task runs only after you have heard it in words and said yes, and the question starts on No. Any change to the task, to its recipe or the version of the tool the recipe runs, to a script's contents or to a plugin's version turns it off until you say yes again.
- A task never replaces a file and never removes one. A taken name gets a number, and a task that asks to overwrite, to ask, or to delete is refused with its reason.
- A task's folders are written out in full and checked: no wildcard, no variable, no `~`, no drive root, no home folder, no system folder, and nothing that holds diroxide's own settings. Two tasks may not share an input folder or loop into each other.
- A script a task runs must promise that it never asks and always ends, and runs with nobody to ask. A plugin's command in a task is not run yet.
- Ten failures in a row with one cause pause a task, and a missing tool, a full drive or a missing folder pauses it with the reason. A paused task keeps its files where they are.
- A task's state, ledger and log are kept in the state folder, never in the file you write, and nothing in them leaves your computer.
- A task is not a lock on what a program can do with the files. A script or a recipe you approve can do what it says. The approval sentence is there so you hear it first.

## Saved tasks

A saved task is a plan kept under a name, to run again when you choose. [Saved tasks](tasks.md) is the guide. A saved task is not a watched folder: the line above, that a task never replaces a file and never removes one, is true of watched folders only. A saved task can remove and replace, under these rules:

- Saving a task never runs it. Nothing is scheduled: diroxide prints a schedule line and never registers it.
- A task that removes or replaces needs your approval once, after the listing, and needs it again whenever the task changes. The question starts on No.
- What a task removes or replaces goes to the trash where the place has one. In a place with no trash, a run with nobody there is refused, a trash task is refused, and so is a synchronize from a shell that would delete for good. One case does delete for good: a synchronize you run yourself in the app in such a place lists its "for good" rows, and a Yes then does them. Read those rows.
- A run with nobody there refuses what is not approved, in words. A mirror removes only names you approved under a listing.
- There is no limit on how many items an approved task may trash when nobody is there. Approve a task only when you have read its listing.
- A task never renames or trashes a folder. A filter that names a label, and a rename that reads file details, are refused as a task.
- A task's approval, runs and log are kept in the state folder, never in the file you write, and nothing in them leaves your computer.

## Phones and GitHub

- A phone has no trash. A delete there, and a file replaced there, cannot be brought back, so diroxide asks its own question, and the question starts on No. [Phones](phones.md) says it.
- The GitHub commands run the `gh` program. diroxide reads from it only whether it is signed in and to which host. It never asks for your token, never sees it and never stores or prints it. Nothing is made or sent before a Yes, and the files that would go in a new repository are scanned for what looks like a secret before the question. [Git](git.md) says it.

## Encryption and signatures

The File menu's Encryption submenu encrypts, decrypts and signs files and checks signatures. [Encryption and signatures](encryption.md) is the guide, and these are the rules behind it:

- A passphrase is asked in diroxide's own hidden field. It reaches gpg on gpg's standard input only, never in an argument or an environment variable, and it is written to no file, setting, message or log. The age plugin wipes its copy when the command ends. For gpg, the request that carries the passphrase to the program holds it as a secret: its debug output says only that it is hidden, and it is wiped when the request is dropped. A password for an archive that the 7-Zip program reads travels the same way.
- An age identity file and a minisign public key are asked by their path or pasted each time, and are not remembered.
- gpg runs in batch mode with no terminal, and it is told never to look a key up on a server, because a lookup sends an address away. diroxide never fetches a key and never changes how far gpg trusts one: a recipient key you have not certified is not used.
- Encryption never writes over a file and never removes an original. It writes a new file under a temporary name and renames it into place last. After an encryption diroxide asks about moving the original to the trash, starting on No, and says that the trash is not secure.
- A good signature says "Good means the key fits, not who holds it." A match against a checksum list that is not signed says only that the files are not damaged. Nothing is called safe or genuine.
- What a key's owner wrote, such as a name on a key, is cleaned of hidden characters, cut at 120 characters and said only after "key ending" and the last four digits. A file name with a hidden character in it is said with the character spelled out.
- An age file that asks for much more work than a passphrase should is refused from its header, before anything is asked and before the work starts.
- gpg is the program your computer has, found the way every helper is found. diroxide trusts it as much as it trusts any program you run: it can do what you can.
- age is a plugin because two security advisories, RUSTSEC-2026-0387 and RUSTSEC-2026-0374, sit in libraries it uses. The plugin refuses the keys that would reach the first, and the second runs only while the plugin is built. [ADR-0015](adr/0015-encryption.md) has the record.

## Optional components

- Integrity is the pins: size and SHA-256 from the list that is part of each build. The transport is for privacy and does not vouch for a file. A file that does not match is refused and removed, whoever served it.
- A file is placed only after its check. An archive's members have plain names, no links, and stay within the size the list states. A receipt lists what was written, and Remove takes away exactly that.
- A source of your own can offer a component with its own correct pins. That is its job. The question names it as "your own components source", and a plugin from it still meets the turn-on question before it can run.
- A downloaded program gets the right to run only if the list names it as the program.
- The builds of diroxide are not code-signed. Windows' SmartScreen and a virus scanner may react to a downloaded program.
- Nothing is requested before your yes, and the only header that identifies anything is the neutral project User-Agent. [Optional components](components.md) and [privacy](privacy.md) say more.

## How to stay safe

- Turn on only plugins you wrote, read or trust. The examples are small on purpose, so you can read them.
- Read the question. The last two groups of rows tell you what the plugin asks for and what it promises. A plugin that asks to read and change files and says "no network" is a different bargain from one that says nothing.
- Say no when a plugin asks again after you did not change it. "Changed since you enabled it" means its manifest or its program is different from what you read.
- Run an unfamiliar plugin once with `diro plugin run` before you turn it on, and read its log.
- Keep scripts in the scripts folder, writable by you alone.
- Write your plugin to ask for as little as it needs, and to say what it does.

If you find a way for a plugin to get past a limit on this page, such as an announcement that passes as diroxide's own or a path that reaches outside the spool, that is a bug in diroxide. [Troubleshooting](troubleshooting.md) says how to report it.

## See also

- [Plugins](plugins.md)
- [Writing a plugin](writing-a-plugin.md)
- [Script commands](script-commands.md)
- [Optional components](components.md)
- [Remote places over SFTP](remote-places.md)
- [Hooks](hooks.md)
- [Watched folders](watched-folders.md)
- [Encryption and signatures](encryption.md)
- [The transfer queue](transfer-queue.md)
- [Privacy](privacy.md)
- [Known limits](known-limits.md)
- [The plugin protocol decision](adr/0006-the-plugin-protocol.md)
- [Safety rules decision](adr/0008-safety-rules.md)
- [Troubleshooting](troubleshooting.md)
- [The documentation index](README.md)
