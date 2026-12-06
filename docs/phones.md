# Phones and cameras

This guide covers phones and cameras that plug in with a cable and offer their files over MTP, the "file transfer" mode. It says what you need, how a phone appears and is named, how to list it, how to copy to it and from it, what a replace or a delete means on a place with no trash, the time limits, what is kept on this computer meanwhile, and what is not built or not tried. The feature is the Phones plugin, component `diro-mtp`.

The short version: a phone is a place like any other, with an address such as `mtp://pixel-7/internal-shared-storage/DCIM`. Reading it changes nothing. A phone has no trash, so a delete there, and a file replaced there, cannot be brought back by the trash. diroxide asks its own question for that, starting on No.

**Read this first: no real phone has been part of any check of this release.** The tests ran against a pretend device that the phone library provides, and against a stand-in phone the tests built that can stall a call on purpose. The route a phone takes on Windows (Windows Portable Devices) has no pretend version at all and was never run. The plugin was built and its tests passed on Windows and in a Linux container, with the pretend device. It was built for macOS and not tried there, and on Linux it has met no device either. Every word of this guide comes from the code and those tests. Nothing here has been heard on a screen reader or read on a Braille display, and none of it has been tried by hand on a real phone. If your phone behaves differently, that is a finding.

## What you need

- The Phones plugin. It is an optional component, so diroxide does not carry it inside itself. Get it as [optional components](components.md) says: `diro components download diro-mtp`, or Manage optional components. Then turn the plugin on, as [plugins](plugins.md) says. It is in the release files' list, and a build made from source does not have it, because there is no program to pin.
- It needs no other program. It uses no network and reads and writes no files of this computer other than its one spool file, described below. Its consent question says so.
- A cable, and the phone unlocked, with its USB mode set to file transfer. On the phone you may be asked to allow access to its data.
- Only one program at a time can hold a phone. If another program has it, you hear "Another program holds the phone". On macOS that program is usually the system's camera helper.

### On Linux

A phone may need a rule before an account that is not root can open it. diroxide never writes such a rule for you, and this guide quotes none. Many distributions already ship rules for phones. If you hear "Not allowed to open the phone; see guide", look in your distribution's own documentation for its MTP rules, and set one up yourself with your system's tools.

## How a phone appears and how it is named

Open Go to a place (Ctrl+G). A phone that is plugged in is a row of the Sites group, in the same order of words as any site: "Site, Pixel 7", then its state, then "by Phones". The states are "plugged in", "connected", "busy", and "cannot be told apart". Listing the phones opens none of them.

Its address uses a plain word made from its model: "Pixel 7" is `pixel-7`.

- One phone of a model: that word alone. A word with a tag works too.
- Two or more phones of one model: each gets a tag, a dash and four letters or digits made from its serial number. The tag is "Pixel 7, tag a1b2" in the list. The serial number itself is never kept or shown.
- Two phones of one model that cannot be told apart, or one with no serial number beside another: the plain word is refused with "Two phones of this model; use its tag", and a tag that two phones match with "Two phones here cannot be told apart".
- A phone's storages are named by their own names made plain: `internal-shared-storage`. Two storages with one name get a tag. The Volumes list says "Pixel 7 storage" for a phone with one storage, and "Pixel 7, Internal shared storage" with several.

On Windows with two phones of one model, the phone library notes that it may open the other one. That was not tried.

## Listing

Open the phone's folder and you hear the folder, with the entries as in any other. A folder's rows come only when the whole listing is complete. While the phone answers, the count so far is said, for example "Listing DCIM: 1,200 entries so far". A large camera folder can take a while.

If the phone is locked, you hear "Unlock the phone and allow file transfer". Unlock it, and the listing goes on by itself: diroxide asks the phone again every 2 seconds for up to 270 seconds. If no phone is found: "No phone found".

Two files of one name in one folder are possible on a phone. They are listed as "photo copy 1.jpg" and "photo copy 2.jpg", each with the note "Two files share this name on the phone". They can be read and copied. They cannot be changed from diroxide: no rename, no delete, no replace.

Names are compared without regard to letter case, because a phone's shared storage and a camera's card ignore it. A name over 254 characters (counted as the phone counts them) is refused: "Name too long for a phone: 254 at most". A name the phone will not take: "The phone does not take this name". Dates that a phone gives without a time zone are read as UTC, so a time may be off by your zone.

## Copying from a phone

Copy a file to the other panel as you would anywhere. The progress says "Fetching NAME: 3.2 MB of 9.0 MB". A phone that can read part of a file lets diroxide read it as asked. A phone that cannot is read through the spool: the file is first copied whole into a file of this computer, then read from there. See "What is kept on this computer".

## Copying to a phone

Copy a file into the phone's folder. The progress says "Sending NAME: 3.2 MB of 10.0 MB". The file is first gathered whole in the spool, and sent to the phone only when it is complete. The size on the phone is checked after the send, and a wrong size is removed: "Phone kept the wrong size; removed".

If you cancel while it is sending: "Upload cancelled; partial file removed", or "Upload stopped; partial file removed". If the partial file cannot be removed, the line names it: "Partial file left on phone: NAME". If the phone does not confirm the result: "Upload not confirmed; part may be in: NAME". Check the folder on the phone.

## A phone has no trash

A phone keeps no trash that diroxide can use, so two things follow.

- A delete on a phone is for good. diroxide asks its own question for a place with no trash, and it starts on No. Delete only what you are sure about, and try it first on a file you just copied there. Undo cannot bring such a file back.
- A replace on a phone cannot use the trash for the old file either. So it works in an order that keeps the old file until the new one is safely in place:
  1. The new file is sent under a temporary name, the file's name and then `.diro-new`.
  2. Its size is checked.
  3. The old file is renamed aside, to its name and then `.diro-old`.
  4. The new file is renamed into the old one's name.
  5. Only then is the old file removed.

If a replace stops partway, the line says what is left. As built, these are the lines:

- "Replace stopped; old file untouched": nothing changed.
- "Replace stopped; old kept; left: NAME": the old file is as it was, and the new one is left under the name shown.
- "Replace stopped; both kept: NAMES": both files are on the phone, under the names shown.
- "Replace not confirmed; both names kept: NAMES": the phone did not answer, so look at the folder.
- "Replaced; old copy left as: NAME": the replace worked and the old file could not be removed, so it is still there under that name.
- "Replaced; old copy may stay as: NAME": the same, and the phone did not confirm.
- "Phone lost mid-replace; kept: NAMES": the phone went away between the steps.
- "A replace leftover is in the folder": said when a folder holds a name left by an earlier replace.

At no step is the old file gone while the new one is not under its name. A phone that cannot rename files cannot replace either: "This phone cannot rename files", or "Phone cannot rename, so cannot replace".

## The time limits, and a phone that stops answering

A phone, and the Windows driver especially, can stall a call for minutes. diroxide does not wait in silence.

- While a call is moving, it is reported about every 10 seconds.
- A call that has moved nothing for 20 seconds is given up, in words. There is no limit on a call's total time while it keeps moving.
- The words say which call: "Phone did not answer; listing stopped", "Phone did not answer; reading stopped", "Phone did not answer; delete may finish", "Phone did not answer; rename may finish", "Phone did not answer; folder may appear", and "Phone did not answer; try it again". The ones that say "may finish" or "may appear" mean the phone may still do it. Look before you try again.
- After a call is given up, the phone is busy until the stuck call ends. Another call meanwhile gets "Phone busy: an earlier call still runs" at once, or "Waiting for the phone's earlier call" as progress while it waits its turn. The stuck call's late answer is dropped.
- If the phone is unplugged: "Phone disconnected". If it stops the connection: "Phone stopped the connection; open again". A phone that is lost stays lost for the session; open it again from Go to a place.
- Other words you may hear: "Not found on the phone", "The phone refused; it may be read only", "The phone cannot do this", "Phone storage full", "Phone did not answer in time", "Could not reach the phone", "A file of this name is there", and "Phone still locked; unlock and retry".

The limits were tested with a stand-in phone that stalls on purpose, never with a real one.

## What is kept on this computer

The plugin keeps one file at a time in a spool folder that diroxide gives it. It holds the copy of a phone's file for a phone that reads no part of a file, or an upload's bytes until they are sent.

- One file at a time. If the plugin holds a file that is in use, a second need is refused in words: "Plugin holds one file now; try again". A copy nobody is reading is replaced.
- Room: at least 2 GiB must stay free on the volume that holds the spool, after the file is copied. So a file needs its own size plus 2 GiB. If it would leave less: "Too little disk space: 2 GiB must stay". If the free space cannot be read: "Free disk space not known; not copied". With no spool folder: "No spool folder; cannot copy this file".
- Removed when done: an upload's file after it is sent, a copy of a phone's file after 30 seconds unread, when the phone is lost, and when the plugin ends. At its next start the plugin removes its own leftovers, files in the spool folder named `diro-mtp-` and a number with the end `.spool`, and nothing else.
- On Linux that start-up cleanup could remove a spool file that another running plugin process still holds open. That process keeps its handle, so its transfer goes on. On Windows such a file cannot be removed.

## Limits and gaps

- No real phone was part of any check; see the top of this guide. macOS and Linux were built and not tried with a device. The Windows route was not run.
- The folder's rows come only when its listing is complete. There are no partial batches.
- The plugin remembers the places it has found for the session. The Refresh of the panel does not tell it to forget, so a folder the phone has changed meanwhile may be walked again once.
- A time without a zone is read as UTC.
- No trash, no links, no attributes and no times set: a phone does neither. A change of a file's times is not offered there.
- Two files of one name cannot be changed.
- A phone is not watched: a change on the phone does not appear until you read the folder again.
- [Known limits](known-limits.md) has the list for the whole release.

## See also

- [Optional components](components.md)
- [Plugins](plugins.md)
- [Volumes and the trash](volumes-trash.md)
- [The transfer queue](transfer-queue.md)
- [Every key](keyboard.md)
- [Known limits](known-limits.md)
- [The documentation index](README.md)
