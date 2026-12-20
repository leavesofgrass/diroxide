//! Named steps of a test, and a watcher that says where a test is stuck.
//!
//! A test, or the set-up it calls, names each step it takes with
//! [`step`]: "settle begins", "press down". Naming a step prints nothing;
//! it records the words, the step's number in that thread and the time.
//! The first step in a process starts one watcher thread. Every 5 seconds
//! it looks at every thread's last step; a thread that has named no new
//! step for 30 seconds gets a report on the process's standard error, and
//! again every 30 seconds while it stays still. The report's first line
//! puts its meaning first: "No new step for 30 s. Last: step 12, settle
//! begins." The next two name the test and the two steps before.
//!
//! The report is written straight to standard error, never through the
//! print macros, because libtest's capture catches those (also on a
//! thread a test spawned) and would hold the report until the test ends,
//! which a hung test never does. nextest shows a test's standard error
//! when the test fails or is ended for taking too long, and hides it when
//! the test passes, so a passing test shows nothing new.
//!
//! A thread's record goes away when the thread ends, so in a plain
//! `cargo test`, where the tests share one process, a finished test is
//! never reported. The watcher never panics, never ends the process, and
//! gives up in silence when standard error cannot be written. It does not
//! keep the process alive: a process ends when its main thread does.
//!
//! This one file serves the terminal's test program and, by a `#[path]`
//! module, the window's. Its own tests are `steps_tests.rs`, in the
//! terminal's program only.

use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

/// How often the watcher looks, how long a thread may stay still before it
/// is reported, and how long before a still thread is reported again.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// The time between two looks.
    pub every: Duration,
    /// How long a thread may name no new step before a report.
    pub quiet: Duration,
    /// How long after a report the same still thread is reported again.
    pub repeat: Duration,
}

/// The timing of the process's own watcher: a look every 5 seconds, a
/// report after 30 seconds without a new step, again every 30 seconds.
pub const TIMING: Timing = Timing {
    every: Duration::from_secs(5),
    quiet: Duration::from_secs(30),
    repeat: Duration::from_secs(30),
};

/// How many steps a record keeps: the last and the two before it.
const KEPT: usize = 3;

/// One thread's steps.
#[derive(Debug)]
struct Record {
    /// The test's name: the thread's name at its first step.
    name: String,
    /// The number of the last step.
    count: u64,
    /// When the last step was named.
    at: Instant,
    /// The last steps, oldest first, each "step N, words".
    recent: VecDeque<String>,
    /// When this thread was last reported, since its last step.
    said: Option<Instant>,
}

impl Record {
    /// The report's three lines, each ended by a line break.
    fn report(&self, still: Duration) -> String {
        let last = self.recent.back().map_or("no step", String::as_str);
        let before: Vec<&str> = self
            .recent
            .iter()
            .take(self.recent.len().saturating_sub(1))
            .map(String::as_str)
            .collect();
        let before = if before.is_empty() {
            "No step before it.".to_owned()
        } else {
            format!("Before it: {}.", before.join("; "))
        };
        format!(
            "No new step for {} s. Last: {last}.\nTest: {}.\n{before}\n",
            still.as_secs(),
            self.name
        )
    }
}

/// Every thread's steps, by the thread's number in this process.
#[derive(Debug, Default)]
pub struct Board {
    records: BTreeMap<u64, Record>,
}

impl Board {
    /// Records that thread `thread` named a step at `now`. `name` gives
    /// the test's name; it is asked only at the thread's first step.
    /// Returns whether this was the thread's first step on this board.
    pub fn step(
        &mut self,
        thread: u64,
        name: impl FnOnce() -> String,
        words: &str,
        now: Instant,
    ) -> bool {
        let mut first = false;
        let record = self.records.entry(thread).or_insert_with(|| {
            first = true;
            Record {
                name: name(),
                count: 0,
                at: now,
                recent: VecDeque::with_capacity(KEPT),
                said: None,
            }
        });
        record.count += 1;
        record.at = now;
        record.said = None;
        if record.recent.len() == KEPT {
            record.recent.pop_front();
        }
        record
            .recent
            .push_back(format!("step {}, {words}", record.count));
        first
    }

    /// Forgets a thread that has ended.
    pub fn end(&mut self, thread: u64) {
        self.records.remove(&thread);
    }

    /// How many threads the board holds.
    // Read by the helper's own tests, which are in the terminal's test
    // program only; the window's program never calls it.
    #[allow(dead_code)]
    pub fn threads(&self) -> usize {
        self.records.len()
    }

    /// The reports due at `now`: one for each thread that has named no new
    /// step for `quiet` and was not reported in the last `repeat`. Marks
    /// each one reported at `now`.
    pub fn due(&mut self, now: Instant, quiet: Duration, repeat: Duration) -> Vec<String> {
        let mut reports = Vec::new();
        for record in self.records.values_mut() {
            let still = now.saturating_duration_since(record.at);
            if still < quiet {
                continue;
            }
            if let Some(said) = record.said
                && now.saturating_duration_since(said) < repeat
            {
                continue;
            }
            record.said = Some(now);
            reports.push(record.report(still));
        }
        reports
    }
}

/// Takes a board's lock, also after a thread panicked holding it.
fn lock(board: &Mutex<Board>) -> MutexGuard<'_, Board> {
    board.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The test's name, as the thread is named.
fn thread_name() -> String {
    match thread::current().name() {
        Some("main") => "main thread".to_owned(),
        Some(name) => name.to_owned(),
        None => "unnamed thread".to_owned(),
    }
}

/// The number the next thread gets.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// A thread's number and the boards it named steps on. When the thread
/// ends, its records leave every board that is still there.
struct Slot {
    id: u64,
    boards: RefCell<Vec<Weak<Mutex<Board>>>>,
}

impl Drop for Slot {
    fn drop(&mut self) {
        for board in self.boards.get_mut().drain(..) {
            if let Some(board) = board.upgrade() {
                lock(&board).end(self.id);
            }
        }
    }
}

thread_local! {
    static SLOT: Slot = Slot {
        id: NEXT.fetch_add(1, Ordering::Relaxed),
        boards: RefCell::new(Vec::new()),
    };
}

/// Names a step of this thread on `board`.
pub fn step_on(board: &Arc<Mutex<Board>>, words: &str) {
    let now = Instant::now();
    // A thread already ending has no slot; its step is not recorded.
    let _ = SLOT.try_with(|slot| {
        let first = lock(board).step(slot.id, thread_name, words, now);
        if first {
            slot.boards.borrow_mut().push(Arc::downgrade(board));
        }
    });
}

/// Starts a watcher over `board` with `timing`, handing each report to
/// `sink`. The watcher ends when the board is gone, or when `sink` says
/// it could not write. If the thread cannot be started, nothing watches.
pub fn watch(
    board: Weak<Mutex<Board>>,
    timing: Timing,
    mut sink: Box<dyn FnMut(&str) -> bool + Send>,
) {
    let _ = thread::Builder::new()
        .name("step watcher".to_owned())
        .spawn(move || {
            loop {
                thread::sleep(timing.every);
                let Some(board) = board.upgrade() else {
                    return;
                };
                let reports = lock(&board).due(Instant::now(), timing.quiet, timing.repeat);
                drop(board);
                for report in reports {
                    if !sink(&report) {
                        return;
                    }
                }
            }
        });
}

/// Writes a report to the process's standard error, straight past
/// libtest's capture. Says whether it could.
fn to_stderr(report: &str) -> bool {
    let mut err = std::io::stderr().lock();
    err.write_all(report.as_bytes())
        .and_then(|()| err.flush())
        .is_ok()
}

/// The process's own board, its watcher started with it.
fn board() -> &'static Arc<Mutex<Board>> {
    static BOARD: OnceLock<Arc<Mutex<Board>>> = OnceLock::new();
    BOARD.get_or_init(|| {
        let board = Arc::new(Mutex::new(Board::default()));
        watch(Arc::downgrade(&board), TIMING, Box::new(to_stderr));
        board
    })
}

/// Names a step of the calling test: short plain words in lower case.
/// The step's number is added here.
pub fn step(words: &str) {
    step_on(board(), words);
}
