# Fuzzing

diroxide's fuzz targets feed random input to the code that reads what other people make: file names, filters and patterns, archives, the highlighter, picture headers and document containers, the metadata readers, the components list, the plugin protocol and manifests, script headers, the SFTP plugin's packets, the disk image plugin's partition tables and file systems, and the git plugin's reading of git's output. A target may refuse its input with an error, but it must never panic, hang, leak, or run out of memory. The targets are built with cargo-fuzz, which links libFuzzer and AddressSanitizer, and need a nightly Rust toolchain.

They live in six Cargo workspaces of their own, `fuzz/`, `plugins/diro-sftp/fuzz/`, `plugins/diro-disk/fuzz/`, `plugins/diro-git/fuzz/`, `plugins/diro-crypt/fuzz/` and `plugins/diro-mtp/fuzz/`, so the main build, `cargo test` and `cargo install diro` never compile them: libFuzzer is C++, and the main workspace keeps to the pure-Rust goal (plan section 4). Most targets are a few lines that call a plain function in the crate's own `fuzzing` module, so the same code also runs on its seeds in the crate's normal tests.

## The targets

In `fuzz/`:

- `names`: name checks, display names and the name rules for Windows and the rest.
- `filter_pattern`: globs, regular expressions with their limits, and the first rung's patterns.
- `filter_parse`: the filter language's parser; a filter that reads must read back the same.
- `archive_names`: member names and places inside archives.
- `archive_sniff`: the archive signature sniffer and its agreement with the name.
- `archive_zip`: zip reading under the strict limits.
- `archive_tar`: plain tar reading under the strict limits.
- `archive_stream`: compressed tar streams under the output cap.
- `archive_xz`: xz decoding under the memory cap, and the provider's checks of an xz file.
- `archive_7z`: 7z reading, with the coders' pre-scan and passwords.
- `archive_roundtrip`: diroxide's archive writers against its readers.
- `archive_slt`: the 7z tool backend's listing parser. The input is a `7z l -slt` listing, as 7-Zip prints it or as a hostile member name might twist it, parsed and indexed under the strict limits. Nothing may panic, every record must point at an item that exists, and no indexed path may climb out. The body is `diroxide_archive::fuzzing::slt`. It has no seeds folder: its samples are `SLT_SAMPLES` in `crates/diroxide-archive/src/fuzzing.rs`, replayed by the crate's tests. Its own comment asks for `-max_len=262144`.
- `highlight_hang`: the highlighter, which must never hang; the first byte picks the language. It keeps the viewer's budget with lines of at most 16 bytes.
- `preview_image_header`: the picture words' header readers, with small limits; a header that reads must give words, and the bytes taken from the file must stay within the limit. The limit counts bytes taken, not the position reached: [What the nightly run found](#what-the-nightly-run-found) says why.
- `preview_container`: the previews' read path for zip-based documents, through its member checks and its nesting cut, with small caps.
- `component_manifest`: the optional components list, `components.toml`.
- `plugin_framing`: the plugin protocol's line reader and message parser. Every message that parses must write back to a line that parses again, with no error, to the same message. The one part not compared exactly is a float (a fraction, an exponent, or a whole number no 64-bit integer holds): it must come back finite and within a few rounding steps, since the JSON reader does not promise to read every float exactly. Whole numbers that fit 64 bits, text and everything else must come back equal.
- `manifest_toml`: the plugin manifest reader, `plugin.toml`, for each system.
- `script_header`: the header of a one-file script command.
- `meta_file_bytes`: every built-in metadata reader, the Exif reader and the internet mark's readers, on any bytes as a file.
- `meta_checksum_list`: the checksum-list parser (`SHA256SUMS`, BSD tagged lists, `.sfv`); a name that climbs out of its folder is never taken, and a list written from what was read reads back the same.
- `meta_strip`: the strip into a copy, on any bytes as a picture; the copy holds nothing the strip takes out.

In `plugins/diro-sftp/fuzz/`:

- `sftp_packet`: the SFTP codec, as a stream of packets in both directions.

In `plugins/diro-disk/fuzz/`, nine targets for the disk image plugin. Each body is a plain function in the plugin's `fuzzing` module:

- `partition_table`: the MBR and GPT readers, every count and size bounded, a chain of logical partitions that points back ended.
- `iso`: the ISO 9660 reader, the record-claim guard, Joliet and Rock Ridge names, relocated folders.
- `fat`: the FAT reader behind its read-only wrapper: boot records, folders and cluster chains.
- `ext`: the ext reader: superblock, group descriptors, inodes, extents and block maps.
- `ntfs`: the NTFS reader: the boot sector, file records, indexes and data runs.
- `squashfs`: the squashfs reader: the superblock checks, then the tables.
- `container_header`: the headers of VHD, VHDX, VDI, VMDK and QCOW2, the claims bounded before any table is read.
- `seven_listing`: the parser of `7z l -slt` output, on any text.
- `image`: the whole open, container, table or file system, the root and one level listed.

In `plugins/diro-git/fuzz/`, four targets for the git plugin, each a plain function in its `fuzzing` module:

- `status_v2`: the porcelain version 2 status reader and the words of what it reads: renames, conflicts, submodules, names that are not UTF-8.
- `log_record`: the log record reader and a commit's name-status reader.
- `config_scan`: the trust scan over a configuration listing with scopes, what a hostile repository's own configuration could hold.
- `other_readers`: blame, the branch and stash lists, and progress lines.

In `plugins/diro-crypt/fuzz/`, three targets for the encryption plugin, each a plain function in its `fuzzing` module (`plugins/diro-crypt/src/fuzzing.rs`). They read what a hostile file or the host could hand the plugin, and none may panic, loop or allocate by a number it read:

- `recipients`: a recipients file or a pasted key, and the words of what it refuses: an SSH key, a plugin key, a hardware key, a line that is no key.
- `form_answer`: a form's answer as the host could send it, the passphrase form's and the recipient form's, with values of the wrong kind or missing.
- `header`: an age file's header, armored or not, how much work its passphrase asks for, and the names made from a file's name.

In `plugins/diro-mtp/fuzz/`, one target for the phone plugin, a plain function in its `fuzzing` module:

- `place`: a phone's place as text, `mtp://device/storage/path`. No text may panic, none may climb out with `.` or `..`, and every place must read back from its own text. It has no seeds folder. The plugin's tests in `tests/it/main.rs` replay a set of texts and bytes that are not text, so `cargo test` in the plugin runs the body with no fuzzer.

The encryption targets have no seeds folder. The plugin's tests in `tests/it/fuzz.rs` make their seeds at test time, replay every cut of each and copies with bytes bent, and add random bytes, so `cargo test` in the plugin runs them with no fuzzer.

## Run a target on your computer

Install the nightly toolchain and cargo-fuzz once. The repository's `rust-toolchain.toml` stays as it is: `+nightly` picks the nightly toolchain for one command.

```bash
rustup toolchain install nightly --profile minimal
cargo install cargo-fuzz --version 0.13.2 --locked
```

Then, from the repository root, run a target for a minute:

```bash
cargo +nightly fuzz run --fuzz-dir fuzz names -- -max_total_time=60
```

It runs until it finds a problem, the time is up, or you press Control C. To start from the target's seeds, give two folders: the first, which collects new finds and which git ignores, and the seeds folder, which is only read:

```bash
cargo +nightly fuzz run --fuzz-dir fuzz archive_zip fuzz/corpus/archive_zip fixtures/archives/seeds/archive_zip -- -max_len=1048576 -max_total_time=60
```

The SFTP target runs the same way from its own folder:

```bash
cargo +nightly fuzz run --fuzz-dir plugins/diro-sftp/fuzz sftp_packet plugins/diro-sftp/fuzz/corpus/sftp_packet fixtures/sftp/seeds/sftp_packet -- -max_total_time=60
```

`cargo +nightly fuzz list --fuzz-dir fuzz` lists the targets. Some take limits, written in the comment at the top of each target and used by the nightly run as well: `archive_zip`, `archive_7z` and `archive_roundtrip` take `-max_len=1048576`; `archive_stream`, `archive_xz` and `archive_slt` take `-max_len=262144`; `preview_image_header` and `preview_container` take `-max_len=1048576`; `highlight_hang` takes `-timeout=2` ([The highlighter's timeouts](#the-highlighters-timeouts) says what a timeout there means).

The disk and git targets run the same way from their plugin's folder, and each plugin's own tests replay them. The git targets' seeds are in `plugins/diro-git/fixtures/seeds/TARGET`:

```bash
cd plugins/diro-git
cargo +nightly fuzz run status_v2 fuzz/corpus/status_v2 fixtures/seeds/status_v2
```

The disk targets' seeds are the gzipped fixture images in `plugins/diro-disk/fixtures`, made by `docker/disk/make-images.sh`. The plugin's tests in `tests/it/fuzz.rs` replay every target on each fixture and on cut and bent copies of it, so `cargo test` in the plugin runs them with no fuzzer. `cargo +nightly fuzz run iso` from `plugins/diro-disk` starts from an empty corpus.

The seeds folders: `fixtures/archives/seeds/TARGET` for the archive targets, `fixtures/plugins/seeds/plugin_framing`, `fixtures/plugins/manifests`, `fixtures/scripts/headers`, `fixtures/components/manifests`, `fixtures/viewer/code` for the highlighter, and `fixtures/sftp/seeds/sftp_packet`.

### On Windows

cargo-fuzz works with the MSVC toolchain, with two differences:

- For the targets in `fuzz/`, add `--no-include-main-msvc` after `run` or `build`. One of the archive readers' dependencies is also built as a DLL, which cannot link with the argument cargo-fuzz otherwise gives every crate; `fuzz/build.rs` gives it to the targets alone. The SFTP target needs no flag.
- Run from a Developer PowerShell for Visual Studio, or put the folder holding `clang_rt.asan_dynamic-x86_64.dll` on PATH (it is in Visual Studio's MSVC tools, under `bin\HostX64\x64`). Without it a target stops at once.

A panic on Windows ends the run without saving its input: Rust's abort is a fast fail there, which libFuzzer cannot catch, and the exit code is 0xC0000409 (Git Bash shows 127). The log still names the panic and its line. Run again with the seed the log printed at the start (`-seed=N`), or reproduce on Linux, where every crash is saved; [the development container](docker.md) is Linux. Leaks are found only on Linux.

## Where a crash input goes

When a target finds a problem, cargo-fuzz saves the input that caused it in `fuzz/artifacts/TARGET/` (or the same folder under `plugins/diro-sftp/fuzz/`, `plugins/diro-disk/fuzz/`, `plugins/diro-git/fuzz/`, `plugins/diro-crypt/fuzz/` or `plugins/diro-mtp/fuzz/`), named for the kind of problem and a hash: `crash-` for a panic or a memory error, `timeout-` for an input that ran too long, `leak-` for memory never freed, and `oom-` for running out of memory. It prints the command that runs that input again. Git ignores both `artifacts` folders, and the `corpus` and `target` folders beside them.

To run one input again:

```bash
cargo +nightly fuzz run --fuzz-dir fuzz archive_xz fuzz/artifacts/archive_xz/crash-1234abcd
```

Then fix the bug, and keep the input as a regular test in the crate it came from, so the bug stays fixed. For the archive targets that is a case in `crates/diroxide-archive/tests/it/`: the seeds under `fixtures/archives/seeds/` are generated and checked against their generators, so a file dropped there is not replayed. For the plugin protocol's framing, a file in `fixtures/plugins/seeds/plugin_framing/` replays in the crate's normal tests.

## The nightly run

`.github/workflows/fuzz.yml` runs every night at 09:17 UTC, and by hand from the Actions tab (Fuzz, then Run workflow), where it asks how many seconds each target runs. It never runs on a push.

- One job builds every target once, on Linux, with the nightly toolchain, AddressSanitizer and debug assertions, so arithmetic overflow is a crash too. It starts from the main workspace's `Cargo.lock` and each plugin's own, so the versions fuzzed are the versions that ship. The targets are read from the six manifests, so a new target is fuzzed the next night with no change to the workflow, and a target name used by two folders fails the run. The nightly run covers all six folders: the 22 targets of `fuzz/`, the SFTP plugin's one, the disk image plugin's nine, the git plugin's four, the encryption plugin's three and the phone plugin's one, 40 in all.
- One job per target runs it for ten minutes, from its corpus of earlier nights and its seeds. The git plugin's seeds are found by the same rule as the main fixtures. The disk and encryption targets have no seeds folder, so they start from the corpus of earlier nights. Each target's corpus is cached under its own name, and saved after a failure too.
- A target that finds a problem fails its job and uploads the artifact `fuzz-crash-TARGET`: the input, the run's log `fuzz.log` with the stack trace near its end, and `README.txt` with the reproduce line in words.
- The last job writes the run's summary: one line per target, failures first, the meaning first, such as "Pass: archive_zip, 10 minutes, 41,200 runs" or "Fail: archive_7z, crash, input uploaded, after 1,234 runs".

To replay a nightly crash, download its artifact from the run's page, or with `gh run download RUN-ID --name fuzz-crash-TARGET`, save the input in the target's `artifacts` folder, and run the command in its `README.txt`.

## What the nightly run found

The first nights failed five targets, from four causes. Each was fixed, and each input from the logs is kept as a replay test in the crate it came from, with neighbors, so the fix stays. The runs' logs were enough: no artifact was downloaded.

- A virtual disk's descriptor claimed extents so long that adding them overflowed a 64-bit number (`container_header` and `image`, in the disk image plugin). The ZERO and FLAT extents' lengths are the descriptor's own claim, saturated at the top of a 64-bit number, so two huge extents summed past it when the parts were joined. The offset is now measured into each part, never summed.
- A picture's header read was bounded by position and not by bytes (`preview_image_header`). The property failed: more than the 1 MiB limit was read from a file smaller than that. Every seek refilled the 16 KiB buffer, so a walk over many small boxes read the same bytes again and again. The source under the buffer now counts every byte it gives and refuses past the limit and four buffers, as a header that is too long. A seek inside the buffer keeps it, the whole-file reads for Exif are skipped once the budget is spent, and the box walk's end check saturates, since a box could claim the end of a 64-bit number. The replay tests are a seek storm, many small boxes and a huge box inside a `meta` box.
- A checksum list's name was checked for a drive too early (`meta_checksum_list`). A name such as `.\q:...` passed the check for a drive, and once its `.` part was dropped it came out as `q:...`, a place on another drive, which then read back as refused. This was a security gap, since a name from a list must never leave its folder. The drive is now checked again on the joined name, and the fuzz body asserts that no name taken starts with a drive.
- A tar whose first member was named like another format's start was taken for that format (`archive_roundtrip`). A plain tar written with a first member named `hsqs/` or `KDMVw/` began with those bytes, so the sniffer took it for a squashfs or a VMDK, and the reader refused what the writer had made. The sniffer now looks first for a tar header whose checksum holds, and only then for the start magics.

One possible overflow was judged unreachable and left alone: the sums of the ISO reader's extents, which are 32-bit numbers.

### The ext reader and the image target

On Sunday, December 6, 2026, the nightly run of `image` in the disk image plugin ended out of memory in ten seconds. A superblock of a few kilobytes claimed about 1.6 billion block groups. The ext reader crate, `ext4-view` 1.0.0, reserves room for every group's descriptor at once, before it reads one: about 24 GiB in a single allocation. In the product that ends the plugin's process, since a failed allocation is not a panic and the plugin's guard does not catch it. The fault was old; the growing corpus found it.

The plugin now reads the superblock the same way the crate does, before the crate loads, and refuses in words what would make the crate reserve memory by a claimed size: a block over 64 KiB, a group descriptor table over the index limit, and a table that runs past the volume. Wherever the crate refuses by its own validation first, the check lets the crate speak. The input from the log and the refusals are replay tests in `plugins/diro-disk/tests/it/ext.rs` and `fuzz.rs`, and the check's edges have unit tests in `src/image/fs/ext.rs`.

On Tuesday, December 15, 2026, the nightly run of `image` ended out of memory again: 9 GiB in pieces of 1 GiB, from the crate's block cache, which it makes from the block size before it reads a descriptor. The check had tested the block size only for a volume with block groups, and a superblock whose blocks count equals its first data block claims none, which the crate does not refuse. The cause was read from the job's log and the crate's source; the crash file was not downloaded and the allocation was not replayed. The block size is now checked first, with groups or without, and a volume with no groups and a block of 64 KiB or less goes to the crate as before. A unit test showed the check letting the superblock through before the fix; the volume is now among the replay tests too.

### The number past 64 bits in plugin framing

From November 29 to December 5, 2026, the nightly run of `plugin_framing` failed. A JSON number too large for 64 bits is read as a float, the float is written back, and a second read can move it by one rounding step. The harness had asked for the same number to come back exactly. The product was right and the harness was wrong. It now compares such a number by nearness, and the rule is told with the target above.

### The highlighter's timeouts

From November 16, 2026, `highlight_hang` timed out on most nights. The failing input was not downloaded; the cause was found by building inputs and measuring them. Two causes, neither a loop that never ends:

- One line's parse grows faster than its length and cannot be stopped partway. syntect compiles and runs a grammar's backreference patterns again at every token of a line, each up to the regex engine's backtracking limit. The target gave the grammar every line whole, with no deadline.
- A grammar's first use compiles its patterns inside one line's parse. A Markdown fence that names a language loads that language's grammar, even one off the nine-language allow-list.

The fix keeps the budget inside the highlighter, whoever calls it. The deadline and the cancel are checked before every line. The grammar is given no line over 500 bytes or 500 characters, whatever the `highlight_max_line_chars` setting says; a longer line stays plain and is still shown and read whole. A fence naming a language off the allow-list reaches the grammar without its name, as a plain code block. The nine grammars are loaded and warmed on the worker before a file's deadline starts. The tests prove the budget by counting the work given to the grammar, never by a clock.

Under the sanitizer and coverage the highlighter runs about 75 times slower than a release build: 100 backticks on one line took 1.3 to 1.5 seconds, and a 64-byte Markdown line of code spans took 48 ms in a release build and 3 seconds there, since each span compiles a backreference pattern afresh. So the target keeps the product's budget on the product's code path with one value changed, lines of at most 16 bytes, and warms the syntax set in libFuzzer's init. A first try at 64 bytes timed out after 715 runs on that line. A timeout there now means growth across lines, contexts and nesting, not the sanitizer's slowdown. The workflow's 2 seconds stay.

What the target covers: the budget itself (the deadline and the cancel before every line, the byte and line caps, lines over the limit left plain), and growth across lines: nesting, fences opened and closed, the fence rule, and the contexts a grammar carries from one line to the next. What it does not cover: one line between 17 and 500 bytes. That is the native test `the_worst_lines_built_stop_at_the_ceiling` in the preview crate, which builds the worst lines found at 500 bytes in every language on the allow-list and checks, by counting the work given to the grammar, that a line at the ceiling is parsed and a longer one is not.

The worst line built at each length, measured on Saturday, November 28, 2026, in a release build on Windows, the second of two runs so the grammar was warm, while other agents' builds ran on the same machine:

| Line length | Worst time | Worst line |
| --- | --- | --- |
| 250 bytes | 0.06 seconds | Markdown, a line of double backticks |
| 400 bytes | 0.11 seconds | Markdown, a line of double backticks |
| 500 bytes | 0.25 seconds | Markdown, a line of double tildes |
| 750 bytes | 0.47 seconds | Markdown, a line of tildes |
| 1,000 bytes | 0.87 seconds | Markdown, a line of tildes |
| 2,000 bytes | 3.3 seconds | Markdown, a line of backticks, an earlier run |

The ceiling is the largest round length whose worst line takes at most a quarter of the default 2-second deadline. 750 bytes passed by 6 percent while repeated runs varied by 30 to 50 percent, so the ceiling is 500. A Markdown file whose fences named twelve languages took 2.4 seconds on first use and 84 ms after, before the fence rule. The probes that made these numbers are ignored tests in `crates/diroxide-preview/src/highlight/tests.rs`, run with `cargo test -p diroxide-preview --release --lib fz6_probe -- --ignored --nocapture`. The seeds `hang-seed-*.txt` in `fixtures/viewer/code` start the fuzzer from these inputs; their first byte picks the language.

## By day

A change that stops a target compiling is caught on its push, not at night: the CI job "Fuzz targets compile" in `ci.yml` checks all six fuzz crates with the pinned toolchain. The same check on your computer:

```bash
cargo check --manifest-path fuzz/Cargo.toml --bins
cargo check --manifest-path plugins/diro-sftp/fuzz/Cargo.toml --bins
cargo check --manifest-path plugins/diro-disk/fuzz/Cargo.toml --bins
cargo check --manifest-path plugins/diro-git/fuzz/Cargo.toml --bins
cargo check --manifest-path plugins/diro-crypt/fuzz/Cargo.toml --bins
cargo check --manifest-path plugins/diro-mtp/fuzz/Cargo.toml --bins
```

## Add a target

1. Write the body as a plain function in the crate's `fuzzing` module, with a test that replays its seeds, so normal CI runs it with no fuzzer.
2. Add a file under `fuzz_targets/` that calls it, and a `[[bin]]` entry in the manifest with `test = false`, `doc = false` and `bench = false`.
3. Put its seeds in `fixtures/AREA/seeds/TARGET/`; the nightly run finds a seeds folder named for the target by itself. Any limits go in the target's comment and in the `case` lines of `fuzz.yml`'s run step.

## See also

- [Building](building.md)
- [Docker](docker.md)
- [Security](../security.md)
- [The plan, section 6](../plan.md)
