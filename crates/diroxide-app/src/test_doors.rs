//! Test support, never used by the program: a runtime whose four doors to
//! the system start nothing (lane NW, after a native test run opened
//! Notepad on the owner's desktop).
//!
//! The runtime has four doors to the system: the opener (open a file or
//! an address with its program), the launcher (start a program, F4's
//! editor among them), Open with (list and start the programs for a file,
//! and the system's own Open with dialog) and the Security dialog. A test
//! builds every runtime through [`runtime`] or [`local`], which close all
//! four with [`NoStart`], fetch components from no public address, and
//! run helper programs through a runner that finds none.
//!
//! A closed door that is reached fails its test in words that say what
//! was tried first and then name the test, and starts nothing: on the
//! test's own thread it panics; on a worker (the runtime opens files on
//! one) it writes the words to the error stream and ends the test's
//! process with code 101, so the test fails there too. A test that
//! means to see a start gives the runtime a recorder after the quiet
//! set-up (`with_opener`, `with_launcher`, `with_open_with`,
//! `with_security_dialog`).
//!
//! The source check in `xtask` (`quiet_tests.rs`) fails when a test builds
//! a runtime or names a system door any other way.
//!
//! Built for this crate's own tests, and for other crates' tests through
//! the `test-doors` feature, which only their dev-dependencies turn on.
//! The app's own integration tests cannot turn it on (the app may not
//! depend on itself), so `tests/it/support.rs` keeps the same set-up as
//! `quiet_runtime` and `quiet_local`.

use std::ffi::OsString;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::{Arc, Mutex};

use diroxide_core::{Entry, EntryKind, Place, Timestamp};
use diroxide_search::SearchHit;
use diroxide_vfs::{
    LocalPlace, OpContext, PlaceRole, PurgeCheck, Registry, TrashBin, TrashId, TrashedItem,
    VfsError, VolumeKind,
};

use crate::AppEvent;
use crate::panel::place_leaf;
use crate::runtime::{Launcher, OpenWithPrograms, Opener, Program, Runtime, SecurityDialog};
use crate::typing::OpenWithRows;

/// These places as removable volumes, for `with_local_volumes` before the
/// first volumes command: a test never lists the computer's own drives.
pub fn mounts(places: impl IntoIterator<Item = Place>) -> Vec<LocalPlace> {
    places
        .into_iter()
        .map(|place| LocalPlace::new(place, PlaceRole::Mount, VolumeKind::Removable))
        .collect()
}

/// The event a running search sends when it found the files at `places`
/// (lane RP5): a screen's test plays the walk with it, since the search's
/// own types are not the screens' to name. Nothing is read; each file has
/// its name alone, with no size and no time.
pub fn search_found(search: u64, places: impl IntoIterator<Item = Place>) -> AppEvent {
    let hits = places
        .into_iter()
        .map(|place| {
            let entry = Entry::new(place_leaf(&place), EntryKind::File);
            SearchHit::new(place, entry)
        })
        .collect();
    AppEvent::SearchFound { search, hits }
}

/// A runtime over `registry` with its four doors to the system closed:
/// the test's own form of [`Runtime::new`].
pub fn runtime(registry: Arc<Registry>) -> Runtime {
    quiet(Runtime::new(registry))
}

/// A runtime with only the local provider and its four doors closed: the
/// test's own form of [`Runtime::with_local`].
pub fn local() -> Runtime {
    runtime(Arc::new(Registry::with_local()))
}

/// The same runtime with its four doors closed for the test running on
/// this thread, components fetched from no public address, and helper
/// programs run through a runner that finds none.
///
/// It first checks the tripwire: it fails the test in words when
/// `DIRO_NO_START` is not `1` in this process (lane PG), so a test run
/// that goes round the repository's `.cargo/config.toml` stops before it
/// reaches any door.
pub fn quiet(runtime: Runtime) -> Runtime {
    tripwire();
    close(runtime, Arc::new(NoStart::for_this_test()))
}

/// Fails the test in words unless `DIRO_NO_START` is `1` in this
/// process: the second layer under the closed doors.
fn tripwire() {
    if let Err(words) = diroxide_core::no_start::test_run() {
        panic!("{words}");
    }
}

/// The quiet set-up with these doors: [`quiet`]'s one body, which this
/// module's own test checks door by door without reaching one.
fn close(runtime: Runtime, doors: Arc<NoStart>) -> Runtime {
    runtime
        .with_opener(doors.clone())
        .with_launcher(doors.clone())
        .with_open_with(doors.clone())
        .with_security_dialog(doors)
        .with_components_offline()
        .with_tool_runner(Arc::new(diroxide_vfs::NoTools))
}

/// The four doors closed: each one, when reached, fails the test it was
/// made for, in words that name the test, and starts nothing.
#[derive(Clone, Debug)]
pub struct NoStart {
    /// The test's name: the name of the thread that made the doors,
    /// which the test harness names after the test.
    test: String,
}

impl NoStart {
    /// Doors for the test running on this thread.
    pub fn for_this_test() -> Self {
        let test = std::thread::current()
            .name()
            .unwrap_or("a test on a thread with no name")
            .to_owned();
        Self { test }
    }

    /// The test these doors were made for.
    pub fn test(&self) -> &str {
        &self.test
    }

    /// The words a reached door says: what was tried first, within a
    /// 40-cell line, then the test.
    pub fn words(&self, tried: &str) -> String {
        format!(
            "Fail: tried to {tried} through the system, in the test {}. \
             A test never starts a program, opens a file or an address, \
             or opens a system dialog. Give the runtime a recorder \
             (lane NW, crates/diroxide-app/src/test_doors.rs).",
            self.test
        )
    }

    /// Fails the test: a panic on the test's own thread; elsewhere the
    /// words on the error stream and the test's process ended, since a
    /// panic on a worker would not reach the test.
    fn reached(&self, tried: &str) -> ! {
        let words = self.words(tried);
        if std::thread::current().name() == Some(self.test.as_str()) {
            panic!("{words}");
        }
        eprintln!("{words}");
        std::process::exit(101);
    }
}

impl Opener for NoStart {
    fn open(&self, path: &Path) -> Result<(), String> {
        self.reached(&format!("open the file {}", path.display()))
    }

    fn open_address(&self, address: &str) -> Result<(), String> {
        self.reached(&format!("open the address {address}"))
    }
}

impl Launcher for NoStart {
    fn run(&self, program: &Program) -> Result<Option<i32>, String> {
        self.reached(&format!(
            "start the program {}",
            program.program.to_string_lossy()
        ))
    }

    /// The shell a test sees, the same on every machine; nothing is run.
    fn shell(&self) -> (OsString, Vec<OsString>) {
        if cfg!(windows) {
            (OsString::from("cmd.exe"), vec![OsString::from("/C")])
        } else {
            (OsString::from("/bin/sh"), vec![OsString::from("-c")])
        }
    }

    /// The platform's editor, as the system launcher names it when no
    /// editor is chosen; nothing is started.
    fn editor(&self) -> OsString {
        if cfg!(windows) {
            OsString::from("notepad.exe")
        } else if cfg!(target_os = "macos") {
            OsString::from("nano")
        } else {
            OsString::from("vi")
        }
    }
}

impl OpenWithPrograms for NoStart {
    /// No programs: the system's lists are never read in a test.
    fn list(&self, _file: &Path, _mime: Option<&str>) -> OpenWithRows {
        OpenWithRows::default()
    }

    fn start(&self, id: &str, file: &Path, _mime: Option<&str>) -> Result<(), String> {
        self.reached(&format!("start the program {id} on {}", file.display()))
    }

    fn choose_another(&self, file: &Path) -> Result<(), String> {
        self.reached(&format!("open the Open with dialog for {}", file.display()))
    }
}

impl SecurityDialog for NoStart {
    fn open(&self, file: &Path) -> Result<(), String> {
        self.reached(&format!("open the Security dialog for {}", file.display()))
    }
}

/// A trash held in memory, for a test that lists the trash (lane LP1): it
/// holds the items it is given and touches no disk, so the computer's own
/// trash is never read or changed. Give it to the runtime with
/// `with_trash_bin` before the first command. An item restored or deleted
/// for good leaves the memory, and nothing else happens.
#[derive(Debug, Default)]
pub struct HeldTrash {
    items: Mutex<Vec<TrashedItem>>,
}

impl HeldTrash {
    /// A trash holding these places, each with the time it was deleted.
    pub fn holding(items: impl IntoIterator<Item = (Place, Timestamp)>) -> Arc<Self> {
        let items = items
            .into_iter()
            .enumerate()
            .map(|(n, (place, at))| {
                TrashedItem::new(TrashId::new(format!("held-{n}")), place, Some(at))
            })
            .collect();
        Arc::new(Self {
            items: Mutex::new(items),
        })
    }

    fn take(&self, item: &TrashedItem) -> Result<(), VfsError> {
        let mut items = self.items.lock().unwrap_or_else(|held| held.into_inner());
        let at = items
            .iter()
            .position(|held| held.id == item.id)
            .ok_or(VfsError::NotFound)?;
        items.remove(at);
        Ok(())
    }
}

impl TrashBin for HeldTrash {
    fn list(
        &self,
        _ctx: &OpContext,
        batch: &mut dyn FnMut(Vec<TrashedItem>) -> ControlFlow<()>,
    ) -> Result<(), VfsError> {
        let mut items = self
            .items
            .lock()
            .unwrap_or_else(|held| held.into_inner())
            .clone();
        items.sort_by_key(|item| std::cmp::Reverse(item.deleted));
        let _ = batch(items);
        Ok(())
    }

    fn restore(&self, item: &TrashedItem, _ctx: &OpContext) -> Result<(), VfsError> {
        self.take(item)
    }

    fn purge(&self, item: &TrashedItem, _ctx: &OpContext) -> Result<PurgeCheck, VfsError> {
        self.take(item).map(|()| PurgeCheck::Gone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The guard bites: a quiet runtime asked to open a file fails the
    /// test in words that name it, and starts nothing.
    #[test]
    fn a_closed_door_fails_the_test_in_words_that_name_it() {
        let doors = NoStart::for_this_test();
        assert!(
            doors
                .test()
                .ends_with("a_closed_door_fails_the_test_in_words_that_name_it")
        );
        let reached = std::panic::catch_unwind(|| {
            let _ = Opener::open(&doors, Path::new("notes.txt"));
        });
        let words = reached
            .expect_err("a closed door must fail the test")
            .downcast::<String>()
            .expect("the failure is in words");
        // What was tried comes first, on a 40-cell line; the test after.
        assert!(
            words.starts_with("Fail: tried to open the file notes.txt through the system"),
            "{words}"
        );
        assert!(
            words.contains(&format!(", in the test {}.", doors.test())),
            "{words}"
        );
    }

    /// Each of the four doors fails on the test's thread, and the shell
    /// and the editor are named without starting anything.
    #[test]
    fn every_door_is_closed() {
        let doors = NoStart::for_this_test();
        let fails = |tried: &str, attempt: &dyn Fn(&NoStart)| {
            let words = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| attempt(&doors)))
                .expect_err(tried)
                .downcast::<String>()
                .expect("the failure is in words");
            assert!(words.contains(tried), "{words}");
            assert!(words.contains(doors.test()), "{words}");
        };
        fails("open the address", &|d| {
            let _ = d.open_address("https://example.invalid/");
        });
        fails("start the program editor", &|d| {
            let _ = d.run(&Program {
                program: OsString::from("editor"),
                args: Vec::new(),
                folder: std::path::PathBuf::from("."),
                env: Vec::new(),
            });
        });
        fails("start the program app.desktop", &|d| {
            let _ = d.start("app.desktop", Path::new("a.txt"), None);
        });
        fails("open the Open with dialog", &|d| {
            let _ = d.choose_another(Path::new("a.txt"));
        });
        fails("open the Security dialog", &|d| {
            let _ = SecurityDialog::open(d, Path::new("a.txt"));
        });
        assert!(doors.list(Path::new("a.txt"), None).rows.is_empty());
        assert!(!doors.editor().is_empty());
        assert!(!doors.shell().0.is_empty());
    }

    /// The tripwire holds in this test run: cargo's settings set
    /// DIRO_NO_START to 1 for the test runner (lane PG). Its words for a
    /// run without it are tested in diroxide-core, from the value alone.
    #[test]
    fn the_tripwire_holds_in_this_test_run() {
        tripwire();
        assert!(diroxide_core::no_start::closed());
    }

    /// The variable that lets the child below run.
    const CHILD: &str = "DIRO_NW_CHILD";

    /// The file the child asks to open: in a folder that does not exist,
    /// with an extension no program claims.
    const MISSING: &str = "no-such-file.nw2-none";

    /// The child of the next test, alone: a quiet runtime asked to open
    /// a file. Ignored in every run but that one, where the closed door
    /// ends the child's process in words.
    ///
    /// It starts nothing even if the quiet set-up were broken (lane
    /// NW2): before it asks, it proves the runtime's opener is the very
    /// closed door the set-up was given, by its address, without calling
    /// it, and stops in other words if not; and the file it asks for does
    /// not exist, so even an open opener would have nothing to open.
    #[test]
    #[ignore = "run only as the child of a_quiet_runtime_asked_to_open_a_file_fails_in_words"]
    fn child_a_quiet_runtime_opens_a_file() {
        if std::env::var_os(CHILD).is_none() {
            return;
        }
        let doors = Arc::new(NoStart::for_this_test());
        let mut runtime = close(local(), Arc::clone(&doors));
        assert!(
            std::ptr::addr_eq(Arc::as_ptr(runtime.opener()), Arc::as_ptr(&doors)),
            "Stopped: the quiet set-up left the opener open; nothing was asked."
        );
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("no-such-folder-nw2");
        assert!(!folder.exists(), "Stopped: {} exists.", folder.display());
        let file = Place::parse(folder.join(MISSING).to_str().unwrap()).unwrap();
        runtime.execute(&diroxide_core::Effect::OpenExternally(file));
        // The runtime opens on a worker; the closed door ends this
        // process there. Reaching the end of the wait is the failure.
        std::thread::sleep(std::time::Duration::from_secs(20));
        panic!("the closed door was not reached in 20 seconds");
    }

    /// The guard bites through a whole runtime: built by the quiet
    /// set-up and asked to open a file, it ends its test (here a child
    /// test binary, this same one, a console program started with no
    /// window on Windows) with code 101 and words that name the test, and
    /// nothing is opened.
    #[test]
    fn a_quiet_runtime_asked_to_open_a_file_fails_in_words() {
        let name = "test_doors::tests::child_a_quiet_runtime_opens_a_file";
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                name,
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD, "1");
        // A console child of a parent with no console gets a window of
        // its own on Windows: CREATE_NO_WINDOW keeps it out of sight.
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let output = command.output().unwrap();
        let errors = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(101), "{errors}");
        assert!(errors.contains("Fail: tried to open the file "), "{errors}");
        let tail = format!("{MISSING} through the system, in the test {name}.");
        assert!(errors.contains(&tail), "{errors}");
    }
}
