//! Every call to a phone runs under a limit on its stillness (the lead's
//! ruling 12), and one at a time on each phone.
//!
//! - **On a thread of its own.** The crate's calls are futures with no
//!   clock, and the Windows driver can stall one for minutes. So each call
//!   runs on a thread of its own, and the request's thread waits for it on
//!   a channel, watching its [`Motion`].
//! - **Progress while it moves.** While bytes or entries move, a
//!   `$/progress` report goes out from the waiting thread (never the one
//!   blocked on the phone) at most every [`REPORT_GAP`] and at least every
//!   [`PROGRESS_EVERY`]. Each report restarts the host's own limit, 30
//!   seconds of inactivity, which stays as a second net: the plugin never
//!   lifts it.
//! - **Given up when still.** A call that moves nothing for
//!   [`STILL_LIMIT`] is given up by the plugin itself, in words, before the
//!   host's limit can cut it: the longest the host waits between two signs
//!   of life is `REPORT_GAP + STILL_LIMIT`, 25 seconds. A call that has
//!   moved nothing since it began is still from its start. There is no
//!   limit on a call's total time.
//! - **After a time limit, the phone is busy.** The stuck call may still
//!   finish, and later calls would queue behind it on the phone; so the
//!   phone is marked busy, every later call is answered at once with the
//!   busy line, and the mark is cleared only when the stuck call really
//!   ends. Its late answer is dropped: it reaches no cache, no spool and no
//!   reply.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use diroxide_plugins::protocol::{Params, methods};
use serde_json::{Value, json};

use crate::lines;
use crate::phone::Motion;
use crate::rpc::{Cancel, Peer};

/// A report goes out at least this often while a call moves.
pub const PROGRESS_EVERY: Duration = Duration::from_secs(10);

/// A report goes out at most this often: half of [`PROGRESS_EVERY`].
pub const REPORT_GAP: Duration = Duration::from_secs(5);

/// A call that moves nothing for this long is given up.
pub const STILL_LIMIT: Duration = Duration::from_secs(20);

/// The host's own limit on a request: 30 seconds of inactivity, its
/// default (`crates/diroxide-plugins/src/manifest.rs`), which the manifest
/// leaves alone.
pub const HOST_LIMIT: Duration = Duration::from_secs(30);

/// The limits, as values, so a test gives milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// [`REPORT_GAP`].
    pub report_gap: Duration,
    /// [`STILL_LIMIT`].
    pub still_limit: Duration,
    /// How often the waiting thread looks.
    pub step: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            report_gap: REPORT_GAP,
            still_limit: STILL_LIMIT,
            step: Duration::from_millis(50),
        }
    }
}

impl Limits {
    /// The longest the host can wait between two signs of life while a
    /// call is not yet given up.
    pub fn longest_silence(&self) -> Duration {
        self.report_gap + self.still_limit + self.step
    }
}

/// Why a call to a phone did not give its answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// An earlier call is stuck on this phone: nothing was sent.
    Busy,
    /// The call moved nothing for the stillness limit; it may still finish.
    Still,
    /// The host cancelled before the call's turn came: nothing was sent.
    Cancelled,
    /// The call's thread could not start, or it stopped without an answer.
    Lost,
}

/// One phone's turn and its busy mark: one call at a time, in order.
#[derive(Debug, Default)]
pub struct Gate {
    taken: Mutex<bool>,
    freed: Condvar,
    busy: Arc<AtomicBool>,
}

impl Gate {
    /// A free gate.
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Whether an earlier call is stuck on this phone.
    pub fn is_busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst)
    }

    fn release(&self) {
        *self.taken.lock().unwrap_or_else(PoisonError::into_inner) = false;
        self.freed.notify_one();
    }
}

/// Where a request's progress goes: the host, by the request's own
/// `progress_token`, from the thread that waits. Also remembers when the
/// host last heard from this request, across all its calls.
pub struct Tell {
    peer: Option<Arc<Peer>>,
    token: Option<Value>,
    last: Mutex<Instant>,
}

impl Tell {
    /// Progress for the request whose parameters are `params`.
    pub fn new(peer: &Arc<Peer>, params: &Params) -> Self {
        Self {
            peer: Some(Arc::clone(peer)),
            token: params.get("progress_token").cloned(),
            last: Mutex::new(Instant::now()),
        }
    }

    /// The same request's progress, for steps that must run after the
    /// host cancelled (removing a partial file, finishing a replace).
    pub fn again(&self) -> Self {
        Self {
            peer: self.peer.clone(),
            token: self.token.clone(),
            last: Mutex::new(*self.last.lock().unwrap_or_else(PoisonError::into_inner)),
        }
    }

    /// Progress that goes nowhere.
    pub fn quiet() -> Self {
        Self {
            peer: None,
            token: None,
            last: Mutex::new(Instant::now()),
        }
    }

    fn send(&self, value: Value) {
        *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
        if let (Some(peer), Some(token)) = (&self.peer, &self.token) {
            let mut params = Params::new();
            params.insert("token".into(), token.clone());
            params.insert("value".into(), value);
            peer.notify(methods::PROGRESS, params);
        }
    }

    /// A report in words.
    pub fn say(&self, message: &str) {
        self.send(json!({"kind": "report", "message": message}));
    }

    /// The waiting-for-the-owner state, said once, at once, by the host.
    pub fn waiting(&self, message: &str) {
        self.send(json!({"kind": "report", "state": "waiting_for_user", "message": message}));
    }

    /// The end of the waiting state.
    pub fn running(&self) {
        self.send(json!({"kind": "report", "state": "running"}));
    }

    fn since_last(&self) -> Duration {
        self.last
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
    }
}

/// The words of a call's progress, from how much has moved.
pub type Words<'a> = &'a dyn Fn(u64) -> String;

/// The call's fate, shared by its thread and the waiter.
#[derive(Default)]
struct Fate {
    abandoned: bool,
}

/// Runs one call to a phone: waits for the phone's turn (answering at once
/// when it is busy), runs `work` on a thread of its own, says progress
/// while it moves, and gives it up when it is still for the limit.
pub fn run<R: Send + 'static>(
    gate: &Arc<Gate>,
    limits: Limits,
    cancel: &Cancel,
    tell: &Tell,
    words: Words<'_>,
    work: impl FnOnce(&Motion) -> R + Send + 'static,
) -> Result<R, Stop> {
    take_turn(gate, limits, cancel, tell)?;
    let _turn = Turn(gate);
    let motion = Motion::new();
    let fate = Arc::new(Mutex::new(Fate::default()));
    let (tx, rx) = mpsc::channel();
    let spawned = {
        let motion = motion.clone();
        let fate = Arc::clone(&fate);
        let busy = Arc::clone(&gate.busy);
        thread::Builder::new()
            .name("phone-call".into())
            .spawn(move || {
                let answer = work(&motion);
                let fate = fate.lock().unwrap_or_else(PoisonError::into_inner);
                if fate.abandoned {
                    // The late answer is dropped with the channel; the
                    // phone is free again only now.
                    busy.store(false, Ordering::SeqCst);
                } else {
                    let _ = tx.send(answer);
                }
            })
    };
    if spawned.is_err() {
        return Err(Stop::Lost);
    }
    let mut last_count = 0;
    let mut last_move = Instant::now();
    loop {
        match rx.recv_timeout(limits.step) {
            Ok(answer) => return Ok(answer),
            Err(RecvTimeoutError::Disconnected) => return Err(Stop::Lost),
            Err(RecvTimeoutError::Timeout) => {}
        }
        if cancel.is_cancelled() {
            motion.cancel();
        }
        let count = motion.count();
        if count != last_count {
            last_count = count;
            last_move = Instant::now();
            if tell.since_last() >= limits.report_gap {
                tell.say(&words(count));
            }
        }
        if last_move.elapsed() >= limits.still_limit {
            let mut fate = fate.lock().unwrap_or_else(PoisonError::into_inner);
            if let Ok(answer) = rx.try_recv() {
                return Ok(answer);
            }
            fate.abandoned = true;
            gate.busy.store(true, Ordering::SeqCst);
            return Err(Stop::Still);
        }
    }
}

/// Holds the phone's turn until dropped.
struct Turn<'a>(&'a Arc<Gate>);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        self.0.release();
    }
}

fn take_turn(gate: &Gate, limits: Limits, cancel: &Cancel, tell: &Tell) -> Result<(), Stop> {
    let mut taken = gate.taken.lock().unwrap_or_else(PoisonError::into_inner);
    loop {
        if gate.is_busy() {
            return Err(Stop::Busy);
        }
        if cancel.is_cancelled() {
            return Err(Stop::Cancelled);
        }
        if !*taken {
            *taken = true;
            return Ok(());
        }
        if tell.since_last() >= limits.report_gap {
            tell.say(lines::WAITING_TURN);
        }
        taken = gate
            .freed
            .wait_timeout(taken, limits.step)
            .unwrap_or_else(PoisonError::into_inner)
            .0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::Sender;

    fn fast() -> Limits {
        Limits {
            report_gap: Duration::from_millis(40),
            still_limit: Duration::from_millis(200),
            step: Duration::from_millis(5),
        }
    }

    #[test]
    fn the_plugins_limit_comes_before_the_hosts() {
        let limits = Limits::default();
        assert_eq!(PROGRESS_EVERY, Duration::from_secs(10));
        assert_eq!(STILL_LIMIT, Duration::from_secs(20));
        assert!(limits.report_gap <= PROGRESS_EVERY);
        assert!(limits.longest_silence() < HOST_LIMIT, "{limits:?}");
        // The margin is the bigger part of five seconds.
        assert!(HOST_LIMIT - limits.longest_silence() > Duration::from_secs(4));
    }

    #[test]
    fn an_answer_comes_back_and_a_moving_call_is_never_cut() {
        let gate = Gate::new();
        let cancel = Cancel::new();
        let tell = Tell::quiet();
        let answer = run(&gate, fast(), &cancel, &tell, &|_| String::new(), |m| {
            // Moves for twice the stillness limit, a little at a time.
            for _ in 0..40 {
                m.moved(1);
                thread::sleep(Duration::from_millis(10));
            }
            7
        });
        assert_eq!(answer, Ok(7));
        assert!(!gate.is_busy());
    }

    #[test]
    fn a_still_call_is_given_up_the_phone_is_busy_and_the_late_answer_is_dropped() {
        let gate = Gate::new();
        let cancel = Cancel::new();
        let tell = Tell::quiet();
        let (release, held): (Sender<()>, _) = mpsc::channel();
        let began = Instant::now();
        let answer = run(
            &gate,
            fast(),
            &cancel,
            &tell,
            &|_| String::new(),
            move |_| {
                let _ = held.recv();
                "late"
            },
        );
        assert_eq!(answer, Err(Stop::Still));
        assert!(began.elapsed() >= Duration::from_millis(200));
        assert!(gate.is_busy());
        // The next call is answered at once, and never runs.
        let ran = Arc::new(AtomicBool::new(false));
        let ran2 = Arc::clone(&ran);
        let quick = Instant::now();
        let next = run(
            &gate,
            fast(),
            &cancel,
            &tell,
            &|_| String::new(),
            move |_| {
                ran2.store(true, Ordering::SeqCst);
            },
        );
        assert_eq!(next, Err(Stop::Busy));
        assert!(quick.elapsed() < Duration::from_millis(100));
        assert!(!ran.load(Ordering::SeqCst));
        // Released late: the mark clears; nothing else changes.
        release.send(()).unwrap();
        for _ in 0..200 {
            if !gate.is_busy() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!gate.is_busy());
        assert_eq!(
            run(&gate, fast(), &cancel, &tell, &|_| String::new(), |_| 1),
            Ok(1)
        );
    }

    #[test]
    fn calls_on_one_phone_take_turns() {
        let gate = Gate::new();
        let order = Arc::new(Mutex::new(Vec::new()));
        let (began, begun) = mpsc::channel();
        let first = {
            let gate = Arc::clone(&gate);
            let order = Arc::clone(&order);
            thread::spawn(move || {
                run(
                    &gate,
                    fast(),
                    &Cancel::new(),
                    &Tell::quiet(),
                    &|_| String::new(),
                    move |m| {
                        order.lock().unwrap().push("first begins");
                        let _ = began.send(());
                        for _ in 0..10 {
                            m.moved(1);
                            thread::sleep(Duration::from_millis(10));
                        }
                        order.lock().unwrap().push("first ends");
                    },
                )
            })
        };
        // The first call holds the turn before the second asks for it.
        begun.recv().unwrap();
        let order2 = Arc::clone(&order);
        run(
            &gate,
            fast(),
            &Cancel::new(),
            &Tell::quiet(),
            &|_| String::new(),
            move |_| {
                order2.lock().unwrap().push("second");
            },
        )
        .unwrap();
        first.join().unwrap().unwrap();
        assert_eq!(
            *order.lock().unwrap(),
            ["first begins", "first ends", "second"]
        );
    }
}
