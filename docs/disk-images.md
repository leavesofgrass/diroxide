# Disk images

This guide covers disk images: opening an ISO, a raw disk or a virtual disk like a folder, its partitions, copying files out, what the plugin reads itself and what it hands to 7-Zip, the limits that protect you, making a new ISO or FAT image from files, converting an image with qemu-img, and what it does not do.

Disk images are read by the disk image plugin (its id is `disk`, its name "Disk images"), an optional component. Get it from Manage optional components. Without it, Enter on `fedora.iso` says "Could not open fedora.iso: it needs the disk image plugin or 7-Zip. Get it from Manage optional components, then try again."

What this guide says about the spoken lines comes from their design and from the tests that check each sentence at 40 cells. Nothing here had been heard on a screen reader when it was written; if your experience differs, that is a finding.

## What opens, and how

A disk image opens by its name: `.iso`, `.vhd`, `.vhdx`, `.vdi`, `.vmdk`, `.qcow2`, `.squashfs` and `.sfs` are listed as archives, and Enter or Right opens one in the panel. Raw images are named too loosely to open by name (`.img`, `.raw`, `.bin`, `.dd` are as often pictures or firmware), so they open with Open as archive, which reads the file's first bytes: on `card.img` it opens the disk image.

What the plugin opens is decided by the bytes, never the name:

- **Containers:** VHD (fixed and dynamic), VHDX, VDI (fixed and dynamic), VMDK (a sparse extent, or a descriptor whose flat extents sit beside it) and QCOW2 (version 2 and 3, compressed clusters included). A differencing VHD or VHDX, and a QCOW2 with a backing file, need their parent; see "7-Zip and qemu-img" below.
- **Partition tables:** MBR, with its logical partitions, and GPT.
- **File systems:** ISO 9660 with Joliet and Rock Ridge, FAT12, FAT16 and FAT32 with long names, ext2, ext3 and ext4, NTFS, and squashfs compressed with gzip or LZ4.
- **Through 7-Zip, when it is installed:** UDF, exFAT, HFS+, APFS, squashfs compressed with xz or zstd, and anything a built-in reader refuses. An image on a local drive goes to 7-Zip as it is; a partition, or an image inside a container, an archive or on an SFTP site, is copied into the plugin's folder in the spool first.

A hybrid ISO, one that also carries a partition table so it boots from a stick, opens as the ISO.

## Partitions are folders

A disk with a partition table lists one folder per partition, `partition-1`, `partition-2`, in table order, even when there is only one, so a path never changes its meaning. The plugin describes each partition in words, number first:

- "Partition 2, home, ext4, 40.0 GB": the label first, then the file system and the size.
- "Partition 1, EFI System, FAT32, 537 MB": with no label, the table's type in words.
- "Partition 3, BitLocker, 40.0 GB, locked": a BitLocker or LUKS partition is shown and never opened.

The panel's row says the folder's name and then the plugin's words about it, Say Details says those words first, and the details list has them as a row, "About: Partition 2, home, ext4". The title inside a partition says "partition-2, in disk.img". A file's own note, such as "compressed by NTFS, read it with 7-Zip", and a link's target are said the same way. The volumes list also says each partition's words with its size and free space ("Partition 2, home, ext4", then the space). A disk with no table, such as an ISO or a floppy, is its file system: `fedora.iso!EFI/BOOT` is a folder in it, and the title says "EFI, in fedora.iso".

When an image opens, the status line says what it holds, said on Say Status: "Opened disk.vhdx: 3 partitions, 120 GB".

## What a row says

A file's row is like any other: its name first, then its kind and size. What is unusual comes right after the name:

- A link in an image is a link row with its target as text. It is never followed, and reading it gives the target's text, not the file it names.
- A name with a control character or bytes that are not text is shown with stand-ins and says "name needs care". A name that would leave the image (`..`), or one longer than the limits, is left out, and the status line says how many after the listing: "3 names skipped".
- A file NTFS compressed or encrypted is listed; reading a compressed one says "Could not read report.txt: NTFS compressed it, and only 7-Zip reads that." The plugin does not yet hand such a file to 7-Zip; 7-Zip itself reads it from the image. An NTFS file's other data streams are never rows, because a colon in a name is reserved on Windows.
- A folder that leads back to one it is inside is left out, and the status line says "Skipped a loop in the image". No path goes more than 64 folders deep.

## Copy a file out

Images are read only. Mark files and press F5 with the other panel on a folder; the files are read straight from the image, nothing is unpacked first, and nothing in the image ever changes. F3 views a file in place. Copy into an image, rename, delete and make folder are refused.

An image inside an image opens the same way, `disk.img!partition-1/boot.iso!EFI`, and an image inside a zip or on an SFTP site too: `bundle.zip!disk.iso!EFI` reads the image's bytes through the zip, a block at a time. Images nest at most four levels deep, counted with the archives on the way: "it passes the limit for nesting: 4 archives deep".

## 7-Zip and qemu-img

The plugin uses two programs when they are there and works without them. Settings names them; nothing turns off when they are missing.

- **7-Zip** reads what no built-in reader opens. The status line says "Read with 7-Zip: no built-in reader" once, and the opened line names the format with "read with 7-Zip". Without 7-Zip such an image or partition says "it needs 7-Zip to read squashfs with xz", with Get 7-Zip from Manage optional components as the next step. A file up to about 6 MB comes back through a pipe; a larger one is unpacked into the plugin's folder in the spool, only by 7-Zip 25.01 or later, which fixed two link bugs that could write outside that folder. An older 7-Zip says "7-Zip 24.08 is too old: needs 25.01" for such a file. 7-Zip shows names in an ISO that are not plain ASCII as underscores; the built-in ISO reader reads them right.
- **qemu-img** converts a container nothing else reads, such as a QCOW2 with a backing file, into a raw disk in the spool, and only when the size the container claims fits the spool limit.

An encrypted image through 7-Zip says "it is encrypted, and this plugin asks no password". A password never goes on a command line.

## The limits that protect you

The archive limits of `config.toml` apply to images too, by their defaults:

- A sparse container (dynamic VHD, VHDX, VDI, VMDK, QCOW2) may claim far more than its file holds; that is normal, and the status line names both figures when it opens: "Sparse: claims 2.2 TB, holds 1.1 GB". Nothing is ever made at the claimed size: a listing reads the tables and the blocks it needs. A copy into the spool (for 7-Zip or qemu-img) that would pass 4 GiB is refused: "it is too large to unpack here: claims 2.2 TB, holds 1.1 GB".
- A folder with more than 1,000,000 entries is refused; a name over 4,096 bytes, or a part over 255, is left out and counted.
- A table, folder record, block map or region that claims more than 256 MiB is refused before it is read: "its block map claims 3.0 GB, over the 268 MB limit".
- If the image file changes while it is open (it grows, or its time changes), the plugin says "Image changed since it was opened", and the next listing opens it again.

## Create a disk image

Create disk image makes a new ISO image or a new FAT image from files. It is a command of the disk image plugin, in the Plugins menu and the palette, with no key of its own. It never opens an existing image for writing: the result is always a new file.

The short version: the files you choose are only read. The image goes into the folder in the other panel, under a name that is free, and it is read back and compared before it is put in place. A name that is taken is refused, so an image is never written over a file.

### What can change, and what protects it

The only thing that changes is that one new file appears in the other panel's folder. What protects you:

- The plan comes first. Every name is checked against the kind of image, and for FAT the room is worked out in memory, before a byte is written. A problem is said with the plan and nothing is made.
- A name that is taken is refused in the form: "Exists already: disk.iso". Nothing is replaced.
- The image is written to a part file beside its place, read back with the plugin's own reader, and compared folder by folder, name by name, size by size and byte by byte. Only a whole, checked image is moved to its name.
- Cancel, or a failure, removes only that part file. No half image is left under the image's name.
- Ctrl+Z puts the image in the trash, and says it is there. As with an encryption, that Undo is kept for the session only. [Operations and undo](operations.md) says more.

The question before the write starts on Cancel. Its buttons are Make image and Cancel. Nothing existing can be lost, since the image is new, but the question still waits for a clear Yes. Read the plan lines in the question before you answer.

What is not protected: the free space of the drive that will hold the image is not checked first. A full drive fails the write, and the part file is removed.

### Make one

1. In the other panel, open a folder on this computer. The image goes there. If it is not a folder here, you hear "Needs a folder here in the other panel" and then "Open a folder on this computer there."
2. In the active panel, mark the entries to put in the image. With nothing marked, the folder's own entries go in. Only files on this computer can go in: "Only files on this computer go in".
3. Choose Create disk image.
4. A form opens. Its summary says where the image goes and that nothing is overwritten. The fields are Kind of image, Size for a typed size, Image name and Volume label.
5. Choose Make image.

The kinds are "ISO image", "FAT floppy, 1.44 MB", "FAT, 64 MB", "FAT, 1 GB" and "FAT, typed size". The size field matters only for the typed size: type `200 MB`, `1.5 GB` or `512 KiB`. The least is 65.5 KB and the most 2.0 TB. A size that does not read says "FAT size not read: type 64 MB or 2 GB". One that is too small says "Size too small: 65.5 KB is the least".

The image name gets `.iso` or `.img` when you type no extension. The volume label is made from the name when you leave it empty, in capital letters. A FAT label holds 11 letters at most, an ISO label 32. A label takes letters, digits, spaces, hyphens and underscores: "Label not allowed: 11 letters at most". If an answer does not fit, the form opens again with the problem first, up to three times.

### What the kinds do with names

- An ISO keeps every name whole, up to 255 bytes, through its Rock Ridge names. Windows reads the Joliet names, which hold 64 letters at most and none from outside the basic range. The plan says how many names are shortened for Windows: "3 names shortened for Windows". Nothing is renamed on your disk.
- A FAT image keeps long names of up to 255 characters. It refuses a name with a character FAT cannot hold, or one that ends in a dot or a space, and two names in one folder that differ only by case: "Names differ only by case: a.txt". A file over 4 GiB less one byte does not fit.
- Links are left out of both, and said: "2 links left out". Special files are left out too.
- At most 200,000 entries go in, and folders may nest 64 deep.

### The plan and the question

First you hear the plan: "Make ISO image: 120 files, 1.2 GB" or "Make FAT image: 64 MB, 12 files". For FAT a second line says how it will be laid out: "FAT16, 2 KB clusters, 61.1 MB free".

When something is wrong, the problems are said, up to eight, and nothing is made. "No room: needs 70.0 MB, holds 64.0 MB" comes with "First that will not fit: a.bin". Then "And 12 more problems" if there are more, and the last line, "Not made: 3 problems, said above".

Without problems, the question lists the plan, then "From 3 folders and 120 files" and "Named disk.iso, in backups", and then the notes about what was left out.

### While it writes

For an image of a megabyte or more you hear each tenth: "Writing 40 percent of disk.iso", and then, for the read back, "Checking 40 percent of disk.iso". Cancel in the Jobs list stops it: "Cancelled: no image made".

When it is done you hear "Image written and read back, 1.2 GB" and then "Made disk.iso". If the read back finds a difference, the image is not kept: "Not kept: read back differs at" and the name. If the layout made is not the one planned: "Not kept: FAT32 made, FAT16 planned". If the new image does not open in the plugin's own reader: "Not kept: the image does not open". If its top folder is not the one planned: "Not kept: the top folder differs". Another failure says "Not made:" and the cause.

No outside program is needed to make an ISO or a FAT image. The plugin writes them itself.

## Convert a disk image

Convert disk image changes one image to or from QCOW2, VHDX, VHD, VDI, VMDK or a raw disk. It needs qemu-img, an outside program. Without it you hear "Needs qemu-img, not found" and then "Install QEMU's tools to convert images." Nothing runs.

This is a first cut. Mark one image file, or focus it, with a folder on this computer in the other panel. A form asks "Convert to" and the image name, and Convert goes at once: there is no second question. The new file goes into the other panel's folder, under a name that is free, through the same part file as Create disk image, so it is never written over a file, and a failed or cancelled convert leaves no file. You hear "Convert to QCOW2: disk.img, 1.2 GB" when it starts and "Converted to QCOW2: disk.qcow2" when it is done. An image that is already in the format asked says so, as in "Already VHD: nothing to convert". The result is not read back, and it does not say it was.

## Not in this alpha

- Writing into an existing image, and formatting one, are not built.
- Making an image was checked by its own tests, and in a Linux container with the outside programs fsck.fat, mtools, xorriso and 7-Zip, which read the made images and found them sound. A real qemu-img convert was never run, since a test may not start a program. A FAT image of 1 GB was checked by a dry run only. An ISO with a file over 4 GiB was not tried. The made images were not written to a real stick or disk, and the lines were not heard on a screen reader.
- A FAT image's folder times are the time it was made. File times are kept.
- Rock Ridge could hold a link, but links are left out of a new image.
- The free space of the drive that holds a new image is not checked first.
- Open as raw disk image, which would show a hybrid ISO's partitions, is not built.
- An encrypted image or archive through 7-Zip is not asked a password.
- ext4 images made by `mke2fs` are not among the plugin's test images yet; small ext2 and ext4 volumes written by the tests are.
- An ext volume whose superblock claims more than the plugin will reserve is refused in words, before the volume is read: "its ext is damaged: its block size is over 64 KiB", "its ext is damaged: its group descriptors run past the image", or a table too large, such as "its group descriptor table claims 50.3 GB, over the 268 MB limit". The block size is checked for a volume that claims no block groups too. Crafted files once made the plugin ask for about 24 GiB at once, and 9 GiB in pieces of 1 GiB. A real volume is not refused.
- A FAT volume whose boot sector holds numbers that cannot be right is refused in words, before the volume is read: "its FAT is damaged: its FATs are larger than any volume", "its FAT is damaged: its data starts past any volume's end", "its FAT is damaged: its FAT runs past the image", "its FAT is damaged: its root folder is outside the volume", or "its FAT is damaged: its active FAT is not one of its FATs". A crafted file once made the reader add up numbers that wrapped around. A real volume is not refused.
- A size typed in the Create form is read only for "FAT, typed size". Beside any other kind of image it is passed over, and nothing says so.

## See also

- [Archives](archives.md), which diroxide reads itself
- [Operations and undo](operations.md), for Undo
- [Optional components](components.md), to get the plugin or 7-Zip
- [Plugins](plugins.md), to turn a plugin on or off
- [Remote places](remote-places.md), for an image on an SFTP site
- [Known limits](known-limits.md)
- [The documentation index](README.md)
