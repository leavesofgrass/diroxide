//! Hooks wired in the app (R25 commit 81; R3, section 9): the runtime is
//! the engine's [`HookRunner`], through the plugin hosts.
//!
//! - **Who wakes:** each enabled plugin's `[[hook]]` tables, by their
//!   filters (the event, the schemes, a glob, a kind), in the order the
//!   plugins and their tables come.
//! - **`before_*`** is `hook/before` on the engine's thread for it, after
//!   the plan and before the confirmation. A veto stops the job with the
//!   plugin's reason, its name last (answer 90): "Delete stopped: folder
//!   is protected. By Folder guard." Silence or an error is the hook's
//!   `on_timeout`, said either way: "Delete goes on: no answer. By Folder
//!   guard." The engine waits the hook's limit and a grace, so the line is
//!   the app's own words, never a quiet veto.
//! - **`after_*`** is `hook/after`, sent once with the report, never
//!   waited for.
//! - **Navigation:** `enter_folder` and `select` are notifications only,
//!   debounced: the runtime notes the active panel's place, marks and
//!   focus after each batch of effects, and a thread of its own sends the
//!   last of each kind once things have been still for a moment.
//! - **`folder_changed`** (alpha 6, lane HK): the folder alone, paced by
//!   [`FolderPacing`] on a thread of its own, so a hook that writes into
//!   the folder it watches cannot loop and a folder that never goes
//!   still is still told.
//! - **`after_task`** (alpha 6, lane HK): a task's counts, sent by a
//!   worker of its own, one plugin after another, so the runtime never
//!   waits for a plugin to start. One worker serves every plugin: a slow
//!   one delays the others' notices, never the app.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError, RwLock, Weak};
use std::thread;
use std::time::{Duration, Instant};

use diroxide_core::{Message, Place};
use diroxide_ops::{
    HookCall, HookEvent, HookItem, HookReport, HookRunner, HookVerdict, OnSilence, WakingHook,
};
use diroxide_plugins::PluginError;
use diroxide_plugins::hooks::{
    HookAfter, HookAnswer, HookBefore, HookItem as WireItem, HookTask, wakes,
};
use diroxide_plugins::host::Host;
use diroxide_plugins::log::Source;
use diroxide_plugins::manifest::{HookSpec, OnTimeout};
use diroxide_plugins::protocol::methods;
use diroxide_plugins::services::{MAX_ANNOUNCE_CHARS, clean_text};

/// How much longer the engine waits than a hook's own limit, so the
/// plugin host's time-out reaches the app's words first.
const GRACE: Duration = Duration::from_secs(3);

/// How long the panels must be still before a navigation hook is told.
pub(crate) const NAV_DEBOUNCE: Duration = Duration::from_millis(300);

/// How long a folder must be still before its `folder_changed` hook is
/// told (ruling 14).
pub(crate) const FOLDER_STILL: Duration = Duration::from_secs(2);

/// The longest a change waits to be told, even while the folder never
/// goes still (a download).
pub(crate) const FOLDER_LONGEST: Duration = Duration::from_secs(10);

/// At most this many notices for one folder in [`FOLDER_REST`].
pub(crate) const FOLDER_CAP: usize = 6;

/// The window the cap counts in, and how long a folder's hook rests once
/// the cap is reached.
pub(crate) const FOLDER_REST: Duration = Duration::from_secs(60);

/// The line at the cap, meaning first: 36 cells.
pub(crate) const FOLDER_REST_LINE: &str = "Folder hook paused: too many changes";

/// The event of a task's run.
const AFTER_TASK: &str = "after_task";

/// The event of a watched folder's change.
const FOLDER_CHANGED: &str = "folder_changed";

/// `after_task`'s notice of a run (ruling 4): the counts in `task`, the
/// job's id and status word when the job ran, no item and no place.
fn after_task_of(run: &diroxide_ops::tasks::TaskRun) -> HookAfter {
    after_task_with(
        HookTask {
            name: run.task.clone(),
            done: run.done,
            failed: run.failed,
            unattended: run.unattended,
            stopped: run.stopped.clone(),
        },
        run.report.as_ref(),
    )
}

/// `after_task`'s notice of a run's counts and its job's report.
fn after_task_with(task: HookTask, report: Option<&diroxide_ops::JobReport>) -> HookAfter {
    let status = report.map(|report| {
        if report.cancelled || report.stopped {
            "cancelled"
        } else if report.failed.is_empty() {
            "done"
        } else {
            "failed"
        }
        .to_owned()
    });
    HookAfter {
        event: AFTER_TASK.to_owned(),
        job: report.map(|report| report.job.get()),
        status,
        items: Vec::new(),
        place: None,
        selection_count: None,
        cursor: None,
        task: Some(task),
    }
}

/// `folder_changed`'s notice: the event's name and the folder, nothing
/// else.
fn folder_changed_of(place: &Place) -> HookAfter {
    HookAfter {
        event: FOLDER_CHANGED.to_owned(),
        job: None,
        status: None,
        items: Vec::new(),
        place: Some(place.to_string()),
        selection_count: None,
        cursor: None,
        task: None,
    }
}

/// The line said when a folder's hook rests: "Folder hook paused: too
/// many changes. Downloads. By Thumbnails and Logger." The meaning in
/// the first 36 cells, then the folder, the plugins last.
pub(crate) fn folder_rest_line(place: &Place, plugins: &[String]) -> String {
    let folder = place
        .name()
        .map_or_else(|| place.to_string(), str::to_owned);
    let by = match plugins {
        [] => String::new(),
        [one] => format!(" By {one}."),
        [rest @ .., last] => format!(" By {} and {last}.", rest.join(", ")),
    };
    format!("{FOLDER_REST_LINE}. {folder}.{by}")
}

/// What is due for one folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FolderDue {
    /// Tell its hooks it changed.
    Tell(Place),
    /// It reached the cap: say so once; it rests for [`FOLDER_REST`].
    Rest(Place),
}

/// One folder's pacing.
#[derive(Debug)]
struct Paced {
    place: Place,
    /// The first change not yet told, and the last one.
    pending: Option<(Instant, Instant)>,
    /// When notices were sent, within the last [`FOLDER_REST`].
    sent: VecDeque<Instant>,
    /// Until when the folder rests.
    resting: Option<Instant>,
}

/// The pacing of `folder_changed` (ruling 14), over instants given, so
/// tests need no sleep: a notice when a folder has been still
/// [`FOLDER_STILL`], at the latest [`FOLDER_LONGEST`] after the first
/// change not yet told; at most [`FOLDER_CAP`] in [`FOLDER_REST`] for one
/// folder, after which it rests that long, said once. Both panels on one
/// folder are one folder.
#[derive(Debug, Default)]
pub(crate) struct FolderPacing {
    folders: HashMap<String, Paced>,
}

impl FolderPacing {
    /// A change heard at `now`. A resting folder's change is dropped.
    pub(crate) fn changed(&mut self, place: &Place, now: Instant) {
        let paced = self
            .folders
            .entry(place.to_string())
            .or_insert_with(|| Paced {
                place: place.clone(),
                pending: None,
                sent: VecDeque::new(),
                resting: None,
            });
        if let Some(until) = paced.resting {
            if now < until {
                return;
            }
            paced.resting = None;
            paced.sent.clear();
        }
        paced.pending = Some(match paced.pending {
            Some((first, _)) => (first, now),
            None => (now, now),
        });
    }

    /// What is due at `now`, each folder once.
    pub(crate) fn due(&mut self, now: Instant) -> Vec<FolderDue> {
        let mut due = Vec::new();
        let mut keys: Vec<&String> = self.folders.keys().collect();
        keys.sort();
        let keys: Vec<String> = keys.into_iter().cloned().collect();
        for key in keys {
            let Some(paced) = self.folders.get_mut(&key) else {
                continue;
            };
            let Some((first, last)) = paced.pending else {
                continue;
            };
            let ready = now.saturating_duration_since(last) >= FOLDER_STILL
                || now.saturating_duration_since(first) >= FOLDER_LONGEST;
            if !ready {
                continue;
            }
            paced.pending = None;
            while paced
                .sent
                .front()
                .is_some_and(|sent| now.saturating_duration_since(*sent) >= FOLDER_REST)
            {
                paced.sent.pop_front();
            }
            if paced.sent.len() >= FOLDER_CAP {
                paced.resting = Some(now + FOLDER_REST);
                due.push(FolderDue::Rest(paced.place.clone()));
            } else {
                paced.sent.push_back(now);
                due.push(FolderDue::Tell(paced.place.clone()));
            }
        }
        due
    }

    /// How long until something may be due; `None` when nothing waits.
    pub(crate) fn next_wake(&self, now: Instant) -> Option<Duration> {
        self.folders
            .values()
            .filter_map(|paced| paced.pending)
            .map(|(first, last)| {
                let at = (last + FOLDER_STILL).min(first + FOLDER_LONGEST);
                at.saturating_duration_since(now)
            })
            .min()
    }
}

/// A plugin with hooks, as the runner knows it.
#[derive(Clone)]
pub(crate) struct Hooked {
    /// Its id.
    pub id: String,
    /// Its name, last in every line it causes.
    pub name: String,
    /// Its host.
    pub host: Arc<Host>,
    /// Its `[[hook]]` tables.
    pub hooks: Vec<HookSpec>,
    /// Its `[timeouts] hook`.
    pub limit: Duration,
}

/// What the panels did, for the navigation hooks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NavEvent {
    /// The active panel shows a new folder.
    EnterFolder {
        /// The folder.
        place: Place,
    },
    /// The marks or the focus changed in the active panel.
    Select {
        /// The folder.
        place: Place,
        /// How many rows are marked.
        count: u64,
        /// The focused row's name.
        cursor: Option<String>,
    },
}

impl NavEvent {
    fn event(&self) -> &'static str {
        match self {
            NavEvent::EnterFolder { .. } => "enter_folder",
            NavEvent::Select { .. } => "select",
        }
    }
}

/// The hook runner the engine asks. See the module documentation.
#[derive(Default)]
pub(crate) struct AppHooks {
    plugins: RwLock<Vec<Hooked>>,
    nav: Mutex<Option<Sender<NavEvent>>>,
    tasks: Mutex<Option<Sender<HookAfter>>>,
    folders: Mutex<Option<Sender<Place>>>,
}

impl fmt::Debug for AppHooks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ids: Vec<String> = self.plugins().iter().map(|p| p.id.clone()).collect();
        f.debug_struct("AppHooks").field("plugins", &ids).finish()
    }
}

/// The event's name as manifests write it: `before_mkdir` for a new
/// folder, the engine's own name otherwise.
fn wire_event(event: HookEvent, before: bool) -> &'static str {
    match (event, before) {
        (HookEvent::MakeFolder, true) => "before_mkdir",
        (HookEvent::MakeFolder, false) => "after_mkdir",
        (event, true) => event.before(),
        (event, false) => event.after(),
    }
}

fn wire_item(item: &HookItem) -> WireItem {
    WireItem {
        from: item.from.to_string(),
        to: item.to.as_ref().map(Place::to_string),
        kind: if item.folder { "folder" } else { "file" }.to_owned(),
        result: item.result.map(|result| result.word().to_owned()),
    }
}

/// The line of a veto, the reason first and the plugin's name last:
/// "Delete stopped: folder is protected. By Folder guard."
pub(crate) fn vetoed_line(verb: &str, reason: &str, plugin: &str) -> String {
    let reason = clean_text(reason, MAX_ANNOUNCE_CHARS);
    let reason = reason.trim().trim_end_matches('.');
    let reason = if reason.is_empty() {
        "no reason given"
    } else {
        reason
    };
    format!("{verb} stopped: {reason}. By {plugin}.")
}

/// The line of a hook that did not answer: "Copy goes on: no answer. By
/// Folder guard.", or with `stops`, "Copy stopped: no answer. By Folder
/// guard."
pub(crate) fn silent_line(verb: &str, stops: bool, plugin: &str) -> String {
    let what = if stops { "stopped" } else { "goes on" };
    format!("{verb} {what}: no answer. By {plugin}.")
}

impl AppHooks {
    fn plugins(&self) -> Vec<Hooked> {
        self.plugins
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The plugins with hooks now: called whenever the plugins change.
    pub(crate) fn set(&self, plugins: Vec<Hooked>) {
        *self.plugins.write().unwrap_or_else(PoisonError::into_inner) = plugins;
    }

    /// Whether any plugin hooks the panels' navigation.
    pub(crate) fn wants_nav(&self) -> bool {
        self.plugins().iter().any(|p| {
            p.hooks
                .iter()
                .any(|h| h.event == "enter_folder" || h.event == "select")
        })
    }

    /// A move in the panels: sent to its hooks once things are still.
    pub(crate) fn navigated(self: &Arc<Self>, event: NavEvent) {
        let mut nav = self.nav.lock().unwrap_or_else(PoisonError::into_inner);
        if nav.is_none() {
            let (send, receive) = mpsc::channel::<NavEvent>();
            let runner: Weak<Self> = Arc::downgrade(self);
            let spawned = thread::Builder::new()
                .name("diroxide-nav-hooks".to_owned())
                .spawn(move || {
                    while let Ok(first) = receive.recv() {
                        let mut latest: HashMap<&'static str, NavEvent> = HashMap::new();
                        latest.insert(first.event(), first);
                        let ended = loop {
                            match receive.recv_timeout(NAV_DEBOUNCE) {
                                Ok(event) => {
                                    latest.insert(event.event(), event);
                                }
                                Err(RecvTimeoutError::Timeout) => break false,
                                Err(RecvTimeoutError::Disconnected) => break true,
                            }
                        };
                        let Some(runner) = runner.upgrade() else {
                            return;
                        };
                        for event in ["enter_folder", "select"] {
                            if let Some(event) = latest.remove(event) {
                                runner.notify(&event);
                            }
                        }
                        if ended {
                            return;
                        }
                    }
                });
            if spawned.is_ok() {
                *nav = Some(send);
            }
        }
        if let Some(send) = nav.as_ref() {
            let _ = send.send(event);
        }
    }

    /// Whether any plugin has a hook for `event`, read without a copy.
    fn wants(&self, event: &str) -> bool {
        self.plugins
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .any(|p| p.hooks.iter().any(|h| h.event == event))
    }

    /// A saved task's run ended (question 160; ruling 4): one channel
    /// send to a worker of its own, which tells each plugin with an
    /// `after_task` hook, one by one, so a plugin slow to start holds
    /// only that worker, never the runtime (ruling 12). The run's counts
    /// only: never its line, its warnings or its report's items.
    pub(crate) fn task_ran(self: &Arc<Self>, run: &diroxide_ops::tasks::TaskRun) {
        if self.wants(AFTER_TASK) {
            self.send_task(after_task_of(run));
        }
    }

    /// One channel send to the `after_task` worker, started on first use.
    fn send_task(self: &Arc<Self>, after: HookAfter) {
        let mut tasks = self.tasks.lock().unwrap_or_else(PoisonError::into_inner);
        if tasks.is_none() {
            let (send, receive) = mpsc::channel::<HookAfter>();
            let runner: Weak<Self> = Arc::downgrade(self);
            let spawned = thread::Builder::new()
                .name("diroxide-task-hooks".to_owned())
                .spawn(move || {
                    while let Ok(after) = receive.recv() {
                        let Some(runner) = runner.upgrade() else {
                            return;
                        };
                        runner.notify_task(&after);
                    }
                });
            if spawned.is_ok() {
                *tasks = Some(send);
            }
        }
        if let Some(send) = tasks.as_ref() {
            let _ = send.send(after);
        }
    }

    /// Tells each plugin with an `after_task` hook, on the event's name
    /// alone: a task's run has no place, so a hook's schemes, glob and
    /// kind do not choose here.
    fn notify_task(&self, after: &HookAfter) {
        for plugin in self.plugins() {
            if plugin.hooks.iter().any(|spec| spec.event == AFTER_TASK) {
                let _ = plugin.host.hook_after(&plugin.id, after);
            }
        }
    }

    /// A watched folder changed (rulings 5 and 14): one channel send and
    /// back to the watcher. A thread of its own paces the notices
    /// ([`FolderPacing`]) and tells the hooks the folder alone, whatever
    /// the event held.
    pub(crate) fn folder_changed(
        self: &Arc<Self>,
        place: &Place,
        event: &diroxide_vfs::WatchEvent,
    ) {
        let _ = event;
        if !self.wants(FOLDER_CHANGED) {
            return;
        }
        let mut folders = self.folders.lock().unwrap_or_else(PoisonError::into_inner);
        if folders.is_none() {
            let (send, receive) = mpsc::channel::<Place>();
            let runner: Weak<Self> = Arc::downgrade(self);
            let spawned = thread::Builder::new()
                .name("diroxide-folder-hooks".to_owned())
                .spawn(move || {
                    let mut pacing = FolderPacing::default();
                    loop {
                        let got = match pacing.next_wake(Instant::now()) {
                            Some(wait) => receive.recv_timeout(wait),
                            None => receive.recv().map_err(|_| RecvTimeoutError::Disconnected),
                        };
                        match got {
                            Ok(place) => pacing.changed(&place, Instant::now()),
                            Err(RecvTimeoutError::Timeout) => {}
                            Err(RecvTimeoutError::Disconnected) => return,
                        }
                        let due = pacing.due(Instant::now());
                        if due.is_empty() {
                            continue;
                        }
                        let Some(runner) = runner.upgrade() else {
                            return;
                        };
                        for due in due {
                            match due {
                                FolderDue::Tell(place) => runner.notify_folder(&place),
                                FolderDue::Rest(place) => runner.folder_rests(&place),
                            }
                        }
                    }
                });
            if spawned.is_ok() {
                *folders = Some(send);
            }
        }
        if let Some(send) = folders.as_ref() {
            let _ = send.send(place.clone());
        }
    }

    /// The plugins whose `folder_changed` hook wakes for a folder.
    fn folder_hooked(&self, place: &Place) -> Vec<Hooked> {
        self.plugins()
            .into_iter()
            .filter(|p| {
                p.hooks
                    .iter()
                    .any(|spec| wakes(spec, FOLDER_CHANGED, place, true))
            })
            .collect()
    }

    /// Tells the folder's hooks it changed: its place and nothing else.
    fn notify_folder(&self, place: &Place) {
        let after = folder_changed_of(place);
        for plugin in self.folder_hooked(place) {
            let _ = plugin.host.hook_after(&plugin.id, &after);
        }
    }

    /// The folder reached the cap and rests: said once, through the first
    /// hooking plugin's host, and written to each one's log.
    fn folder_rests(&self, place: &Place) {
        let hooked = self.folder_hooked(place);
        let names: Vec<String> = hooked.iter().map(|p| p.name.clone()).collect();
        let line = folder_rest_line(place, &names);
        for plugin in &hooked {
            if let Some(log) = plugin.host.log(&plugin.id) {
                log.write(Source::Host, &line);
            }
        }
        if let Some(first) = hooked.first() {
            first.host.say(&first.id, Message::warning(line));
        }
    }

    /// Tells each plugin whose hook wakes for a navigation event, once.
    fn notify(&self, event: &NavEvent) {
        let (place, after) = match event {
            NavEvent::EnterFolder { place } => (
                place,
                HookAfter {
                    event: "enter_folder".to_owned(),
                    job: None,
                    status: None,
                    items: Vec::new(),
                    place: Some(place.to_string()),
                    selection_count: None,
                    cursor: None,
                    task: None,
                },
            ),
            NavEvent::Select {
                place,
                count,
                cursor,
            } => (
                place,
                HookAfter {
                    event: "select".to_owned(),
                    job: None,
                    status: None,
                    items: Vec::new(),
                    place: Some(place.to_string()),
                    selection_count: Some(*count),
                    cursor: cursor.clone(),
                    task: None,
                },
            ),
        };
        for plugin in self.plugins() {
            if plugin
                .hooks
                .iter()
                .any(|spec| wakes(spec, event.event(), place, true))
            {
                let _ = plugin.host.hook_after(&plugin.id, &after);
            }
        }
    }
}

impl HookRunner for AppHooks {
    fn waking(&self, call: &HookCall) -> Vec<WakingHook> {
        let event = wire_event(call.event, true);
        let mut waking = Vec::new();
        for plugin in self.plugins() {
            for (index, spec) in plugin.hooks.iter().enumerate() {
                let wakes_here = if call.items.is_empty() {
                    spec.event == event
                } else {
                    call.items
                        .iter()
                        .any(|item| wakes(spec, event, &item.from, item.folder))
                };
                if !wakes_here {
                    continue;
                }
                waking.push(WakingHook {
                    plugin: plugin.id.clone(),
                    name: plugin.name.clone(),
                    index,
                    timeout: spec.timeout.flatten().unwrap_or(plugin.limit) + GRACE,
                    on_timeout: match spec.on_timeout {
                        OnTimeout::Cancel => OnSilence::Cancel,
                        OnTimeout::Continue => OnSilence::Continue,
                    },
                });
            }
        }
        waking
    }

    fn before(&self, hook: &WakingHook, call: &HookCall) -> HookVerdict {
        let verb = call.event.verb();
        let silence = || {
            let stops = hook.on_timeout == OnSilence::Cancel;
            let line = silent_line(verb, stops, &hook.name);
            if stops {
                HookVerdict::Cancel(line)
            } else {
                HookVerdict::ContinueWithWarning(line)
            }
        };
        let Some(plugin) = self.plugins().into_iter().find(|p| p.id == hook.plugin) else {
            return silence();
        };
        let before = HookBefore {
            event: wire_event(call.event, true).to_owned(),
            job: call.job.get(),
            items: call.items.iter().map(wire_item).collect(),
            count: call.count,
            summary: call.summary.clone(),
            destination: call.destination.as_ref().map(Place::to_string),
        };
        let outcome = serde_json::to_value(&before)
            .map_err(|e| PluginError::Protocol(e.to_string()))
            .and_then(|params| plugin.host.call(&plugin.id, methods::HOOK_BEFORE, params));
        let answer = outcome
            .ok()
            .and_then(|value| serde_json::from_value::<HookAnswer>(value).ok());
        match answer {
            Some(HookAnswer::Continue) => HookVerdict::Continue,
            Some(HookAnswer::Cancel { reason }) => {
                HookVerdict::Cancel(vetoed_line(verb, &reason, &hook.name))
            }
            None => silence(),
        }
    }

    fn after(&self, report: &HookReport) {
        let event = wire_event(report.event, false);
        let after = HookAfter {
            event: event.to_owned(),
            job: Some(report.job.get()),
            status: Some(report.status.word().to_owned()),
            items: report.items.iter().map(wire_item).collect(),
            place: None,
            selection_count: None,
            cursor: None,
            task: None,
        };
        for plugin in self.plugins() {
            let wakes_here = plugin.hooks.iter().any(|spec| {
                spec.event == event
                    && (report.items.is_empty()
                        || report
                            .items
                            .iter()
                            .any(|item| wakes(spec, event, &item.from, item.folder)))
            });
            if wakes_here {
                let _ = plugin.host.hook_after(&plugin.id, &after);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use diroxide_core::format::within_cells;

    #[test]
    fn a_veto_says_the_reason_first_and_the_plugin_last() {
        let line = vetoed_line("Delete", "folder is protected.", "Folder guard");
        assert_eq!(
            line,
            "Delete stopped: folder is protected. By Folder guard."
        );
        assert!(within_cells(&line, "Delete stopped: folder is protected."));
        assert_eq!(
            vetoed_line("Copy", "  ", "Folder guard"),
            "Copy stopped: no reason given. By Folder guard."
        );
        assert_eq!(
            silent_line("Delete", false, "Folder guard"),
            "Delete goes on: no answer. By Folder guard."
        );
        assert_eq!(wire_event(HookEvent::MakeFolder, true), "before_mkdir");
        assert_eq!(wire_event(HookEvent::Delete, false), "after_delete");
    }

    fn folder(text: &str) -> Place {
        Place::parse_with(text, diroxide_core::place::PathStyle::Unix).unwrap()
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    /// A burst is one notice, told once the folder has been still.
    #[test]
    fn a_burst_of_changes_is_one_notice() {
        let start = Instant::now();
        let mut pacing = FolderPacing::default();
        let downloads = folder("/home/ada/Downloads");
        for tenth in 0..15 {
            pacing.changed(&downloads, start + Duration::from_millis(tenth * 100));
            assert!(
                pacing
                    .due(start + Duration::from_millis(tenth * 100))
                    .is_empty()
            );
        }
        let last = start + Duration::from_millis(1400);
        assert_eq!(pacing.next_wake(last), Some(FOLDER_STILL));
        assert!(pacing.due(last + secs(1)).is_empty());
        assert_eq!(
            pacing.due(last + FOLDER_STILL),
            [FolderDue::Tell(downloads.clone())]
        );
        assert!(pacing.due(last + secs(30)).is_empty());
        assert_eq!(pacing.next_wake(last + secs(30)), None);
        // Both panels on one folder are one folder.
        pacing.changed(&downloads, last + secs(40));
        pacing.changed(&folder("/home/ada/Downloads"), last + secs(40));
        assert_eq!(pacing.due(last + secs(43)).len(), 1);
    }

    /// A folder that never goes still is told at the longest wait.
    #[test]
    fn a_folder_that_never_goes_still_is_told_at_ten_seconds() {
        let start = Instant::now();
        let mut pacing = FolderPacing::default();
        let downloads = folder("/home/ada/Downloads");
        let mut told = Vec::new();
        for half in 0..=20 {
            let now = start + Duration::from_millis(half * 500);
            pacing.changed(&downloads, now);
            for due in pacing.due(now) {
                told.push((now - start, due));
            }
        }
        assert_eq!(told, [(FOLDER_LONGEST, FolderDue::Tell(downloads))]);
    }

    /// The seventh notice in a minute is not sent: the folder rests a
    /// minute, said once, and then the rules start again.
    #[test]
    fn the_seventh_notice_in_a_minute_rests_the_folder() {
        let start = Instant::now();
        let mut pacing = FolderPacing::default();
        let downloads = folder("/home/ada/Downloads");
        let mut tells = 0;
        let mut rests = Vec::new();
        for n in 0..40u64 {
            let now = start + secs(n * 3);
            pacing.changed(&downloads, now);
            for due in pacing.due(now + FOLDER_STILL) {
                match due {
                    FolderDue::Tell(_) => tells += 1,
                    FolderDue::Rest(_) => rests.push(n),
                }
            }
            if n == 6 {
                assert_eq!(tells, 6);
                assert_eq!(rests, [6]);
            }
        }
        // At n = 6, 20 seconds in, the cap; the rest ends at 80 seconds,
        // n = 27, when the count starts again: 6 more, then a second rest.
        assert_eq!(rests.len(), 2, "{rests:?}");
        assert_eq!(rests[0], 6);
        assert!(rests[1] > 27, "{rests:?}");
        assert_eq!(tells, 12);
        assert_eq!(FOLDER_REST_LINE.chars().count(), 36);
    }

    /// A hook that writes into the folder it watches: each notice makes
    /// a change, and the loop ends at the cap, said once, nothing sent
    /// while the folder rests.
    #[test]
    fn a_hook_that_changes_its_folder_ends_at_the_cap() {
        let start = Instant::now();
        let mut pacing = FolderPacing::default();
        let logs = folder("/home/ada/logs");
        let mut now = start;
        pacing.changed(&logs, now);
        let (mut tells, mut rests) = (0, 0);
        while now < start + secs(59) {
            now += Duration::from_millis(250);
            for due in pacing.due(now) {
                match due {
                    // The fake plugin writes its log line at once.
                    FolderDue::Tell(place) => {
                        tells += 1;
                        pacing.changed(&place, now);
                    }
                    FolderDue::Rest(_) => rests += 1,
                }
            }
        }
        assert_eq!((tells, rests), (FOLDER_CAP, 1));
        assert_eq!(pacing.next_wake(now), None);
    }

    // The hooks over a host whose plugins are in-process fakes over a
    // memory transport: no program starts, nothing reaches a network.

    use diroxide_plugins::host::{Launcher, PluginInfo};
    use diroxide_plugins::log::PluginLog;
    use diroxide_plugins::manifest::Manifest;
    use diroxide_plugins::transport::{MemoryTransport, PluginTransport};
    use serde_json::{Value, json};

    /// Starts fakes that keep every `hook/after`; a stuck one never
    /// answers `initialize`.
    struct Recorder {
        stuck: bool,
        heard: Arc<Mutex<Vec<Value>>>,
    }

    impl Launcher for Recorder {
        fn launch(
            &self,
            info: &PluginInfo,
            _log: &PluginLog,
        ) -> Result<Arc<dyn PluginTransport>, PluginError> {
            let (host, peer) = MemoryTransport::pair(&info.manifest.name)?;
            let heard = Arc::clone(&self.heard);
            let stuck = self.stuck;
            thread::spawn(move || {
                while let Ok(line) = peer.from_host.recv() {
                    let Ok(message) = serde_json::from_str::<Value>(&line) else {
                        continue;
                    };
                    let id = message.get("id").cloned();
                    match message.get("method").and_then(Value::as_str) {
                        Some("initialize") if !stuck => {
                            let answer = json!({"jsonrpc": "2.0", "id": id, "result": {
                                "protocol": 1,
                                "plugin": {"name": "Fake", "version": "0.1.0"},
                                "plugin_capabilities": {"commands": []}
                            }});
                            peer.write_line(&answer.to_string());
                        }
                        Some("hook/after") => {
                            heard.lock().unwrap().push(message["params"].clone());
                        }
                        Some("shutdown") => {
                            let answer = json!({"jsonrpc": "2.0", "id": id, "result": null});
                            peer.write_line(&answer.to_string());
                        }
                        Some("exit") => return,
                        _ => {}
                    }
                }
            });
            Ok(Arc::new(host))
        }
    }

    /// A hooked plugin `id` with these `[[hook]]` lines, over its own
    /// host; `enabled` as the consent would say.
    fn hooked(
        id: &str,
        hooks: &str,
        enabled: bool,
        stuck: bool,
    ) -> (Hooked, Arc<Mutex<Vec<Value>>>) {
        let text = format!(
            "[plugin]\nid = \"{id}\"\nname = \"Fake {id}\"\nversion = \"0.1.0\"\nprotocol = 1\n\n[run]\ncommand = [\"x\"]\nstartup_timeout = \"1s\"\n\n{hooks}\n"
        );
        let report = Manifest::check(&text);
        let problems = report.text();
        let manifest = report.manifest.unwrap_or_else(|| panic!("{problems}"));
        let heard = Arc::new(Mutex::new(Vec::new()));
        let launcher = Arc::new(Recorder {
            stuck,
            heard: Arc::clone(&heard),
        });
        let mut host =
            Host::new(&diroxide_config::PluginSettings::default()).with_launcher(launcher);
        host.add(PluginInfo {
            manifest: manifest.clone(),
            folder: std::path::PathBuf::from("."),
            enabled,
        });
        (
            Hooked {
                id: id.to_owned(),
                name: manifest.name.clone(),
                host: Arc::new(host),
                hooks: manifest.hooks.clone(),
                limit: Duration::from_secs(2),
            },
            heard,
        )
    }

    fn heard_within(heard: &Mutex<Vec<Value>>, count: usize) -> Vec<Value> {
        let deadline = Instant::now() + secs(5);
        while Instant::now() < deadline && heard.lock().unwrap().len() < count {
            thread::sleep(Duration::from_millis(10));
        }
        heard.lock().unwrap().clone()
    }

    fn a_task() -> HookTask {
        HookTask {
            name: "photos-to-nas".to_owned(),
            done: 3,
            failed: 1,
            unattended: true,
            stopped: None,
        }
    }

    /// `after_task` carries the counts only: never a file's name from the
    /// report, never a place; a hook with schemes and a glob wakes all
    /// the same; a plugin with no such hook, and one not enabled, hear
    /// nothing.
    #[test]
    fn after_task_tells_the_counts_and_no_names() {
        let (task_hook, task_heard) = hooked(
            "tasker",
            "[[hook]]\nevent = \"after_task\"\nschemes = [\"sftp\"]\nglob = \"*.png\"\nkind = \"file\"\n",
            true,
            false,
        );
        let (folder_hook, folder_heard) = hooked(
            "watcher",
            "[[hook]]\nevent = \"folder_changed\"\n",
            true,
            false,
        );
        let (off_hook, off_heard) =
            hooked("off", "[[hook]]\nevent = \"after_task\"\n", false, false);
        let hooks = Arc::new(AppHooks::default());
        hooks.set(vec![task_hook, folder_hook, off_hook]);
        let mut report = diroxide_ops::JobReport::new(
            diroxide_core::JobId::new(7),
            diroxide_core::JobKind::Copy,
        );
        report.done.push(folder("/home/ada/photos/secret-name.png"));
        report.failed.push((
            folder("/home/ada/photos/other-name.png"),
            "in use".to_owned(),
        ));
        hooks.send_task(after_task_with(a_task(), Some(&report)));
        let heard = heard_within(&task_heard, 1);
        assert_eq!(
            heard,
            [json!({
                "event": "after_task",
                "job": 7,
                "status": "failed",
                "task": {"name": "photos-to-nas", "done": 3, "failed": 1, "unattended": true}
            })]
        );
        assert!(!heard[0].to_string().contains("name.png"));
        thread::sleep(Duration::from_millis(200));
        assert_eq!(task_heard.lock().unwrap().len(), 1, "exactly one");
        assert!(folder_heard.lock().unwrap().is_empty());
        assert!(off_heard.lock().unwrap().is_empty());
        // A refused run, with no job: sent, with its stop.
        let refused = HookTask {
            stopped: Some("Stopped: Photos to nas needs an answer".to_owned()),
            ..a_task()
        };
        hooks.send_task(after_task_with(refused, None));
        let heard = heard_within(&task_heard, 2);
        assert_eq!(
            heard[1],
            json!({
                "event": "after_task",
                "task": {"name": "photos-to-nas", "done": 3, "failed": 1, "unattended": true,
                         "stopped": "Stopped: Photos to nas needs an answer"}
            })
        );
    }

    /// Ruling 12: a plugin that never finishes its handshake holds only
    /// the worker; the send returns at once, every time.
    #[test]
    fn a_stuck_plugin_never_holds_the_caller() {
        let (stuck, _heard) = hooked(
            "stuck",
            "[[hook]]\nevent = \"after_task\"\n\n[[hook]]\nevent = \"folder_changed\"\n",
            true,
            true,
        );
        let hooks = Arc::new(AppHooks::default());
        hooks.set(vec![stuck]);
        let started = Instant::now();
        for _ in 0..5 {
            hooks.send_task(after_task_with(a_task(), None));
            hooks.folder_changed(&folder("/home/ada/logs"), &diroxide_vfs::WatchEvent::Rescan);
        }
        assert!(
            started.elapsed() < Duration::from_millis(500),
            "{:?}",
            started.elapsed()
        );
    }

    /// `folder_changed` tells the folder and nothing else, whatever the
    /// watcher's event held, and only to a hook that wakes there.
    #[test]
    fn folder_changed_tells_the_folder_alone() {
        let downloads = folder("/home/ada/Downloads");
        let inside = folder("/home/ada/Downloads/secret-name.txt");
        let events = [
            diroxide_vfs::WatchEvent::Created(inside.clone()),
            diroxide_vfs::WatchEvent::Changed(inside.clone()),
            diroxide_vfs::WatchEvent::Removed(inside.clone()),
            diroxide_vfs::WatchEvent::Gone,
            diroxide_vfs::WatchEvent::Rescan,
            diroxide_vfs::WatchEvent::RenamedIn(inside),
        ];
        let expected = json!({"event": "folder_changed", "place": downloads.to_string()});
        assert_eq!(
            serde_json::to_value(folder_changed_of(&downloads)).unwrap(),
            expected
        );
        for event in events {
            let (hook, heard) = hooked(
                "watcher",
                "[[hook]]\nevent = \"folder_changed\"\nglob = \"**/Downloads\"\n",
                true,
                false,
            );
            let (elsewhere, elsewhere_heard) = hooked(
                "elsewhere",
                "[[hook]]\nevent = \"folder_changed\"\nglob = \"**/Music\"\n",
                true,
                false,
            );
            let hooks = Arc::new(AppHooks::default());
            hooks.set(vec![hook, elsewhere]);
            hooks.folder_changed(&downloads, &event);
            let heard = heard_within(&heard, 1);
            assert_eq!(heard, std::slice::from_ref(&expected), "{event:?}");
            assert!(elsewhere_heard.lock().unwrap().is_empty());
        }
    }

    /// The rest's line reaches the owner once, through the host.
    #[test]
    fn the_rest_is_said_once_through_the_host() {
        let (hook, _heard) = hooked(
            "watcher",
            "[[hook]]\nevent = \"folder_changed\"\n",
            true,
            false,
        );
        let host = Arc::clone(&hook.host);
        let hooks = AppHooks::default();
        hooks.set(vec![hook]);
        hooks.folder_rests(&folder("/home/ada/logs"));
        let said: Vec<String> = host
            .take_events()
            .into_iter()
            .filter_map(|event| match event {
                diroxide_plugins::host::HostEvent::Said { message, .. } => Some(message.text),
                _ => None,
            })
            .collect();
        assert_eq!(
            said,
            ["Folder hook paused: too many changes. logs. By Fake watcher."]
        );
    }

    #[test]
    fn the_rest_line_says_the_meaning_first_and_the_plugins_last() {
        let line = folder_rest_line(
            &folder("/home/ada/Downloads"),
            &["Thumbnails".to_owned(), "Logger".to_owned()],
        );
        assert_eq!(
            line,
            "Folder hook paused: too many changes. Downloads. By Thumbnails and Logger."
        );
        assert!(within_cells(&line, FOLDER_REST_LINE));
    }
}
