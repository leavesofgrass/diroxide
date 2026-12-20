# Building

diroxide builds with Cargo alone. The toolchain is pinned in `rust-toolchain.toml` (Rust 1.96, with rustfmt and clippy), so rustup installs and uses the right one.

## On the owner's Windows machine

The project settings put everything on drive D:

- `CARGO_HOME` is `D:\rust\cargo` and `RUSTUP_HOME` is `D:\rust\rustup`.
- `RUSTC_WRAPPER` is sccache, with its cache in `D:\sccache`.
- `CARGO_INCREMENTAL` is 0, and the dev and test profiles use line-tables-only debug info.

Each building agent sets its own target folder, so builders never share a build lock:

```bash
export CARGO_TARGET_DIR=D:/diroxide/target/<agent-id>
```

If a build fails because of the sccache wrapper, run it once with the wrapper empty and say so in the report:

```bash
RUSTC_WRAPPER= cargo build --workspace
```

## The checks

These are the checks every agent runs before reporting, on the crates it changed. The orchestrator runs them on the whole workspace once per merge batch.

```bash
cargo fmt --all --check
```

```bash
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

```bash
cargo nextest run --workspace --all-features
```

```bash
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps
```

```bash
cargo xtask deps --check
```

```bash
cargo xtask keyboard --check
```

`scripts/dev-check.sh` and `scripts/dev-check.ps1` run all of them in order and stop at the first failure. They run the slow tests too (see the next section).

CI runs every test to the end: its test steps use `--no-fail-fast`, so one run shows every failure on every leg, and a plugin that fails no longer hides the plugins after it. The plugin steps run even when the workspace tests failed. A local `cargo nextest run` and `scripts/dev-check.sh` still stop at the first failure.

## Slow tests

A few tests take ten seconds or more in the full run, natively or in the container. They run only when `DIRO_SLOW` is `1`. CI's jobs, `scripts/dev-check.sh`, `scripts/dev-check.ps1` and `docker/sftp/run-tests.sh` set it, so CI and the full check run every test. A builder's quick run leaves it unset and skips only these: on the owner's machine that halves the workspace's test run, from 78 seconds to 40.

A skipped slow test passes at once, and nextest shows its one line as the test ends:

```text
skipped: slow, set DIRO_SLOW=1
```

nextest counts such a test as passed, not as skipped, since a Rust test cannot skip itself as it runs; the line is what says it. To count them in a run's output, search it for "skipped: slow".

To run the slow tests in a quick run:

```bash
DIRO_SLOW=1 cargo nextest run --workspace --all-features
```

To run the full check without them:

```bash
DIRO_SLOW=0 scripts/dev-check.sh
```

The slow tests, with their times in two full runs on the owner's Windows machine on Tuesday, November 3, 2026, and in the container on Friday, October 23, 2026:

- xtask's demo set test, which builds `diro` and writes the whole demo set: 35 and 103 seconds; 28 to 96 seconds in the container.
- xtask's quick run of every bench scenario: 10 and 29 seconds.
- The archive crate's listing spike, the provider listing the root and a deep folder: 17 and 19 seconds; 26 seconds in the container.
- The plugin crate's Python examples passing their own tests: 16 and 17 seconds.
- The plugin crate's total-size script reporting progress on a long list: 13 and 14 seconds.
- The plugin crate's Python skeletons passing their own tests and the conformance suite: 11 and 12 seconds.
- The preview crate's five-megabyte Org read for the record: 3 seconds natively, 30 seconds to 4 minutes in the container.
- The SFTP plugin's 13 server tests against the container's OpenSSH, which `docker/sftp/run-tests.sh` runs.

Two tests came close and run always: the GUI's check that every dialog purpose opens with a name and a focus (10.3 and 9.5 seconds) and the job engine's ten thousand parts (9.6 seconds in both). The preview crate's other five-megabyte test, the Org file cut off after two seconds, is bounded by that deadline and runs always.

Two tests of the config crate's `task_files` module are not slow but are set apart in `.config/nextest.toml`: `many_saves_each_followed_by_an_edit_pass` and `the_writer_keeps_comments_and_never_overwrites_another_task`. A task save waits up to 250 ms when Windows holds a task file, and under a full run's load a hold by the system can outlast that wait. So each of the two runs with no other test beside it, and is tried again up to 2 times after 2 seconds. A pass on a later try shows as "flaky" in the summary.

A new slow test starts with its crate's gate, and is named in the slow override of `.config/nextest.toml` so its line shows:

```rust
if crate::slow_test_skipped() {
    return;
}
```

xtask's `slow` tests fail when a gated test is not named in the override, when a name there calls no gate, or when a crate's copy of the gate reads the variable another way or says another line.

cargo-nextest is pre-approved; install it into the D: cargo home when it is missing:

```bash
CARGO_HOME=D:/rust/cargo cargo install cargo-nextest --locked
```

## The doors in test runs

With `DIRO_NO_START` set to exactly `1`, `diro` opens no file or address through the system, starts no program through its launchers, and shows no system dialog or message box. Each try is refused in words and starts nothing, the same words on every system:

```text
Nothing was started: opening a file is refused while DIRO_NO_START is 1, as it is in test runs.
```

Only the part after "Nothing was started:" changes with what was tried. Where the window would show its start-error message box, the box's title and sentence go to the error stream instead. Any other value, empty or unset, leaves the doors open.

The `[env]` table of the repository's `.cargo/config.toml` sets the variable, so every `cargo test`, `cargo nextest` and `cargo run` in the repository has it. That is a second layer under the quiet test set-up (`diroxide_app::test_doors`): the guard closes the doors named above, even for a test that missed the set-up. It does not cover script commands, the tools crate's console tools, the converter's children, or the program's own window. A release build, and a person's run of the built `diro`, do not have it and behave as before. `cargo xtask` runs through `cargo run`, so it has the variable too; none of its commands needs a door.

So in a `cargo run` session, F4, Enter on a file, Open with, Shell here, Run a command and the Security dialog are refused. To open the doors for one run, set the variable to `0` beforehand; the table does not force its value:

```bash
DIRO_NO_START=0 cargo run -p diro
```

Setting `0` for a test run makes every test that builds a runtime fail at once, in words that begin "Fail: DIRO_NO_START is not 1 in this test run." Every quiet set-up checks the variable first, so a run that goes round cargo's settings stops before it reaches any door.

xtask's `start_doors` check reads the source: every door calls the guard, `diroxide_core::no_start::refusal`, as its first statement; a file outside the doors that names a way to open a window fails; every start of a process in program code is a door or listed with its reason; and no test writes, removes or clears the variable.

## When a test hangs

The terminal's and the window's integration tests name their steps as they go: the shared set-up (`tests/it/support.rs` in `diroxide-tui`, `tests/it/rig.rs` in `diroxide-gui`) and the two tests that once hung for 600 seconds call `step("settle begins")` and the like. Naming a step prints nothing. One file holds the helper, `crates/diroxide-tui/tests/it/steps.rs`, and the window's test program takes the same file by a `#[path]` module.

A watcher thread looks every 5 seconds. When a thread has named no new step for 30 seconds, it writes a report of three short lines to standard error, and again every 30 seconds while the thread stays still:

```text
No new step for 30 s. Last: step 12, settle begins.
Test: group_colors::without_color_and_in_high_contrast_the_rows_stay_plain.
Before it: step 10, press down; step 11, settle done.
```

The first line says how long the test has stood still and the last step it named; the second names the test, from its thread's name; the third gives the two steps before. The report goes straight to standard error, past libtest's capture, so it shows while the test is still stuck. nextest shows a test's standard error when the test fails or is ended for taking too long, and hides it when the test passes. So a step that really takes over 30 seconds is reported too, also in a test that then passes; nobody sees that report under nextest, and a plain `cargo test` prints it.

The `hunt` profile in `.config/nextest.toml` is for hunting a hang: a test is ended after four reports of 30 seconds, the run stops at the first failure, and no test is tried again. `scripts/hang-hunt.ps1` runs chosen tests with it many times on GitHub's Windows runner, by default the two tests that hung, and beside them a sampler that reads each test program's age, processor seconds and thread count every 10 seconds. A stuck test whose processor seconds climb is spinning; one whose processor seconds stand still is waiting. The script is for the runner only, never for a person's own computer.

The Hang hunt workflow (`.github/workflows/hang.yml`) runs the script. It runs by itself, for 3 rounds, on a push to `alpha7` that changes the workflow, the script or the nextest settings. Once GitHub knows the workflow, a longer hunt can be started by hand:

```bash
gh workflow run hang.yml --ref alpha7 -f count=300
```

GitHub may refuse that start while the workflow's file is not on the default branch. The `filter` input widens the hunt, for example to `package(diroxide-tui) | package(diroxide-gui)`, and the `threads` input sets nextest's test threads. If a round hangs, the job's log ends with the round's output, the "No new step" lines among it, and the sampler's lines; the samples are also uploaded as the run's `hang-hunt` artifact.

The sampler also takes the stacks of a stuck test program: of one at least 45 seconds old whose processor seconds stood still since its last look, or of any at least twice that old, at most 3 in a hunt. The `stacks_after` input changes the 45, from 20 to 600 seconds. It uses the `cdb.exe` debugger already on GitHub's runner, attached without taking the program over, and reads symbols only from the test program's own folder, so nothing is downloaded for them; on any other computer it takes none. The stacks of every thread come after the sampler's lines in the job's log, up to 1,500 lines a program, on a pass and on a stop alike, and each whole file is in the `hang-hunt` artifact.

A hunt that finds nothing does not prove there is no hang. Both hangs came in full runs on a busy machine, and a hunt of two tests is a quiet one; a wider filter and more threads make a hunt busier.

## The profiles

- `dev` and `test`: line-tables-only debug info, no incremental compilation; dependencies at `opt-level = 1` with no debug info.
- `release`: optimized, without LTO, for contributors.
- `dist`: fat LTO, one codegen unit, stripped, for packages. Build it with `cargo build --profile dist -p diro`.

## A slim `diro`

`diro` has four default features (`default = ["fetch", "syntax-set", "gui", "tui"]` in `crates/diro/Cargo.toml`). Three can be left out, and the fourth is a name:

- `syntax-set`: the viewer's syntax set, syntect with bat's grammars, about 3 MB of the binary. Without it the viewer says "Highlighting off: not in this build", and the commands that need no grammar keep working.
- `fetch`: the optional-components downloader's HTTP client, whose `ring` compiles C. Without it the downloader uses `curl` or `wget` from PATH. (carta's stack growth still compiles a little C and assembly, so a C compiler is needed either way; see the inventory in `xtask/src/native.rs`.)
- `gui`: the window, built on the vendored Masonry, Vello, wgpu and AccessKit stack (`docs/dev/vendoring.md`). Without it `diro --gui` says "This diro was built without the GUI; the terminal opens instead." The stack compiles no C. Drawing on the processor, for a machine with no graphics card, is part of it.
- `tui`: a marker for the terminal frontend, which is always built. It leaves nothing out; it lets a command line name what a build holds, as in `--no-default-features --features tui`.

The syntax set reaches the preview crate through each layer's own `syntax-set` feature: `diro` turns on the CLI's, the CLI the app's, the app the preview crate's. The root manifest declares `diroxide-preview` with `default-features = false`, and the app and the CLI leave the feature off by default, so only `diro`'s default turns it on. The app's and the terminal's tests turn it on through their dev-dependencies, since they read highlighted code.

A build with none of the three, the smallest:

```bash
cargo build --profile dist -p diro --no-default-features
```

A build without the syntax set and the window that keeps the downloader's client:

```bash
cargo build --profile dist -p diro --no-default-features --features fetch
```

A build without the syntax set that keeps the window and the client:

```bash
cargo build --profile dist -p diro --no-default-features --features gui,fetch
```

The check every agent runs after touching these features:

```bash
cargo check -p diro --no-default-features
```

The GUI crate builds its model without the `gui` feature too, and `.github/workflows/gui.yml` runs its tests with and without the feature.

## The tasks

`cargo xtask` runs the workspace's own tasks (the alias is in `.cargo/config.toml`, so run it from the repository folder):

- `cargo xtask deps --check`: every dependency is inherited from the workspace and points the allowed way (see the architecture page).
- `cargo xtask keyboard`: writes `docs/keyboard.md` from the keymap's defaults; `--check` fails when the page is out of date.
- `cargo xtask regen`: writes every generated page and the icon files; `--check` fails when one is out of date.
- `cargo xtask version --check`: every place that carries the program's version says the version in `[workspace.package]`: the workspace and plugin manifests and locks, each `plugin.toml`, the components lists, the README's status line, the install and plugin guides' sample lines and the changelog's newest released section. It prints one line, meaning first, "version: Pass. ..." or "version: Fail. ..." with one line for each place that disagrees. A few places keep their own version on purpose and are named in the code. Run it before a tag; it is not in `scripts/dev-check.sh`.
- `cargo xtask icons`: draws the icon files from the mark (see "The icon" below); `--check` compares them byte for byte.
- `cargo xtask bench --gui`: the bench with the GUI's budgets (see "The GUI's budgets" below); `--only gui` measures them alone. [The bench](bench.md) has the other flags and the numbers.
- `cargo xtask components [--check] [--assets FOLDER] [--pin ID] [--addresses]`: writes and checks the optional components' list. `--pin` and `--addresses` belong to the pin job, and [Components](components.md) says what they do.
- `cargo xtask demo-tools PATH`: the demo set for the owner's check, below.

### The demo set for the owner's check

`cargo xtask demo-tools PATH` writes the demo set into a new or empty folder on drive D:, such as `D:\dirocheck6`. It holds the fixtures of alpha 6's check and, beside them, those of alpha 5's and alpha 4's. It writes two steps files: `check-steps.txt`, the steps of alpha 6's check, and `check-steps-alpha5.txt`, alpha 5's, kept for a check that may not have happened yet. Alpha 6 adds a folder tree to walk, a rename task, one extended attribute, and four pictures that each carry their own date taken. What follows is the alpha 4 set, which is still in it. Every fixture has the same bytes and the same modified time on every run, nothing is downloaded, and no hostile name is put on the disk. The set is pictures and a broken one, a JPEG named `liar.png`, Polish text in Windows-1250, a song of silence, a PDF, a download with its checksum list, two git repositories when git is there, an ISO image and a disk image of two FAT partitions, a watched folder with its task, and `check-steps.txt`, the steps of the owner's check in plain lines.

The fold lane's own words for each fixture are the top of `xtask/src/demo_tools.rs`, and the steps are the `STEPS` in the same file and in `xtask/src/demo_tools/alpha6.rs`. [Using diroxide with a screen reader](../screen-readers.md#a-check-with-the-demo-set) says how the check is run. The command added `image` and `sha2` to the `xtask` crate, both already in the lock. The ISO, the FAT disks and the partition table are written by hand in the command, because the crates that write them would have needed the root manifest.

## The icon

`cargo xtask icons` draws every icon file from the approved mark, `assets/logo/diroxide-mark.svg`, with resvg and no font, the same bytes on every run: the mark's PNGs in `assets/logo/png/` at 16 to 512 pixels, and in `assets/logo/icons/` the Windows `.ico` (16, 20, 24, 32, 40, 48, 64 and 256 pixels), the macOS `.icns`, the compiled Windows resource `diroxide.res`, and the 64-pixel mark as plain RGBA for the window. `cargo xtask regen --check` compares them on x86_64; another processor may round a few pixels differently, so the check there may report the PNGs.

- **Windows, the Microsoft toolchain:** `crates/diro/build.rs` gives the linker `diroxide.res` with `cargo:rustc-link-arg-bins`, so `diro.exe` carries the icon for Explorer, shortcuts and the taskbar, with no resource compiler and no C. The window loads the same icon group by its id, 1. A test in `crates/diro/tests/it/icon.rs` reads the group back from `diro.exe` by its id.
- **Windows, the GNU toolchain, and Linux:** the program has no icon of its own; the window uses the 64-pixel mark compiled in.
- **Linux desktops:** the AppImage installs the mark at every hicolor size and as the scalable `diroxide.svg`; Wayland takes the icon from the desktop file.
- **macOS:** a bare program has no icon, and winit sets no window icon there; the `.icns` waits for an app bundle.

After a change to the mark, run `cargo xtask icons` and commit what it writes.

## The AppImage

`packaging/appimage/build.sh BINARY TAG OUTDIR TOOLS` lays out the AppDir and packs it with the tools `packaging/appimage/fetch-tools.sh` downloads; with `none` for TOOLS it lays out the AppDir only. `AppRun` is a link to the program, so the program keeps the environment it was started with: the D-Bus session, the AT-SPI bus and the speech socket stay reachable. `diro.desktop` opens the GUI (`diro --gui`) and `diro-terminal.desktop` the terminal (`diro --tui`, in a terminal).

`packaging/appimage/check.sh IMAGE` checks an AppImage or an AppDir in the GUI container: the layout, the GUI drawn under Xvfb, and the AT-SPI check against the program inside the image. With no tools at hand, on the owner's machine:

```bash
MSYS_NO_PATHCONV=1 DIRO_AGENT=g4 docker compose run --rm gui bash -c 'cargo build -p diro && sh packaging/appimage/build.sh /target/debug/diro check /target/appimage none && bash packaging/appimage/check.sh /target/appimage/diro.AppDir'
```

The GUI workflow (`.github/workflows/gui.yml`) packs a real AppImage and runs the same check on it.

## The GUI's budgets

`cargo run --release -p xtask -- bench --gui` records, beside the bench's scenarios and never gated: the size of the `diro` it built, the time from the start of `diro --gui --background` to the window's first frame (the `--log` line "graphics: drawing with"), and the peak working set a second after it; `--cold-build` adds a cold release build of `diro` into `target/bench/cold-build`, a folder that must not exist yet and is left for `.claude/tools/safe-remove.ps1`. Each start is one window, off screen and never activated.

The baseline, saved on a quiet machine later the same morning with the bench's scenarios, gave the same figures within 2 percent: 5 minutes 6 seconds, 44.1 MB, 1.19 seconds and 188.0 MB ("The alpha 3 baseline" in [the bench](bench.md)). The first numbers, on the owner's Windows 11 machine with a graphics card (an NVIDIA GeForce RTX 3060), on Tuesday, November 3, 2026, from `bench --only gui --cold-build`:

- The cold release build of `diro`: 5 minutes 6 seconds. Earlier the same morning, with two other lanes building beside it, a cold debug build (`cargo build -p diro`, an empty target folder, no compiler cache) took 7 minutes 40 seconds and a cold release build 7 minutes 52 seconds; the `dist` build after the release one took 12 minutes 54 seconds.
- The binary: 60.8 MB in the debug profile, 44.1 MB in the release profile, and 39.5 MB in the `dist` profile, which the release files use.
- From the start to the first frame: 1.20 seconds, the median of three starts (1.67, 1.20 and 1.16 seconds), drawn on the graphics card by the release build.
- The working set at the first frame: 189.0 MB, the median of the same three starts.

## Phase 0 measurements

The first clean build of the workspace, its time and its target folder's size are recorded in the Phase 0 report. Phase 0 ran its checks with Rust 1.96.1; it had pinned 1.98.1, which was not installed in the project's rustup home, so the orchestrator repinned to 1.96 at integration, the toolchain textweaver also uses.

## See also

- [Docker](docker.md)
- [The bench](bench.md)
- [Architecture](architecture.md)
- [ADR-0001: Workspace and dependencies](../adr/0001-workspace-and-dependencies.md)
