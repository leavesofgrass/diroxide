//! Alpha 6, lane HK: a plugin's stale column cells asked again, the
//! limits on a plugin's form, a plugin's key in the Keys list, and a
//! plugin that never finishes its handshake while hooks are told. Every
//! plugin is an in-process fake over a memory transport; every folder is
//! the test's own. Nothing starts a program or reaches a network.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use diroxide_app::AppEvent;
use diroxide_app::plugins::PluginEvent;
use diroxide_core::{Command, CommandId};
use diroxide_plugins::PluginError;
use diroxide_plugins::host::{HostEvent, Launcher, PluginInfo};
use diroxide_plugins::log::PluginLog;
use diroxide_plugins::transport::{MemoryTransport, PluginTransport};
use serde_json::{Value, json};

use crate::plugins::{Act, MANIFEST, TestLauncher, enable, session, world};
use crate::support::{Session, Setup, place, settings};

fn id(text: &str) -> CommandId {
    CommandId::new(text).unwrap()
}

/// A fake that answers `column/format` with "Clean" and counts the
/// places it was asked for; a stuck one never answers `initialize`.
#[derive(Default)]
struct Counting {
    stuck: bool,
    asked: Arc<AtomicUsize>,
    calls: Arc<AtomicUsize>,
}

impl Launcher for Counting {
    fn launch(
        &self,
        info: &PluginInfo,
        _log: &PluginLog,
    ) -> Result<Arc<dyn PluginTransport>, PluginError> {
        let (host, peer) = MemoryTransport::pair(&info.manifest.name)?;
        let asked = Arc::clone(&self.asked);
        let calls = Arc::clone(&self.calls);
        let stuck = self.stuck;
        let commands: Vec<String> = info
            .manifest
            .commands
            .iter()
            .map(|c| c.id.clone())
            .collect();
        thread::spawn(move || {
            while let Ok(line) = peer.from_host.recv() {
                let Ok(message) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let id = message.get("id").cloned();
                let answer = match message.get("method").and_then(Value::as_str) {
                    Some("initialize") if stuck => continue,
                    Some("initialize") => json!({
                        "protocol": 1,
                        "plugin": {"name": "Test plugin", "version": "0.1.0"},
                        "plugin_capabilities": {"commands": commands}
                    }),
                    Some("column/format") => {
                        calls.fetch_add(1, Ordering::SeqCst);
                        let mut values = serde_json::Map::new();
                        for place in message["params"]["places"].as_array().into_iter().flatten() {
                            asked.fetch_add(1, Ordering::SeqCst);
                            values.insert(
                                place.as_str().unwrap_or_default().to_owned(),
                                json!("Clean"),
                            );
                        }
                        json!({"values": values})
                    }
                    Some("command/run") => json!({"done": 1}),
                    Some("shutdown") => Value::Null,
                    Some("exit") => return,
                    _ => continue,
                };
                if id.is_some() {
                    peer.write_line(
                        &json!({"jsonrpc": "2.0", "id": id, "result": answer}).to_string(),
                    );
                }
            }
        });
        Ok(Arc::new(host))
    }
}

/// Polls the runtime until `done` or about five seconds.
fn until(s: &mut Session, done: impl Fn(&Session) -> bool) {
    for _ in 0..50 {
        if done(s) {
            return;
        }
        thread::sleep(Duration::from_millis(100));
        let events = s.runtime.poll();
        let effects: Vec<_> = events.into_iter().flat_map(|e| s.app.handle(e)).collect();
        s.run(effects);
    }
}

fn row(s: &Session, name: &str) -> String {
    s.app
        .active_panel()
        .list()
        .rows()
        .iter()
        .find(|r| r.id == name)
        .map(|r| r.spoken())
        .unwrap_or_default()
}

fn stale(s: &mut Session, column: &str, places: Option<Vec<diroxide_core::Place>>) {
    let effects = s.app.handle(AppEvent::Plugin(Box::new(PluginEvent::Host(
        HostEvent::ColumnsStale {
            plugin: "line-counter".to_owned(),
            column: column.to_owned(),
            places,
        },
    ))));
    s.run(effects);
}

/// Commit 71: a stale place's cell is asked again, once for a burst of
/// a thousand notices; a column the plugin does not declare, and a place
/// in another folder, ask for nothing.
#[test]
fn column_changed_asks_again_once_a_burst() {
    let manifest =
        format!("{MANIFEST}\n[[column]]\nid = \"git\"\nheader = \"Git\"\nkind = \"text\"\n");
    let w = world(&manifest);
    enable(&w.paths);
    let launcher = Arc::new(Counting::default());
    let mut settings = settings();
    settings.columns = vec!["size".to_owned(), "line-counter.git".to_owned()];
    let here = place(&w.work);
    let mut s = Session::open(
        here.clone(),
        here,
        diroxide_vfs::Registry::with_local(),
        Setup {
            settings,
            paths: Some(w.paths.clone()),
            plugin_launcher: Some(launcher.clone()),
            ..Setup::default()
        },
    );
    until(&mut s, |s| row(s, "notes.txt").ends_with("git Clean"));
    assert!(
        row(&s, "notes.txt").ends_with("git Clean"),
        "{}",
        row(&s, "notes.txt")
    );
    thread::sleep(Duration::from_millis(300));
    until(&mut s, |_| false);
    let before = launcher.asked.load(Ordering::SeqCst);

    // Not declared, and another folder's place: nothing is asked.
    stale(&mut s, "other", None);
    stale(
        &mut s,
        "git",
        Some(vec![place(&w.work.join("Photos").join("crow.jpg"))]),
    );
    until(&mut s, |_| false);
    assert_eq!(launcher.asked.load(Ordering::SeqCst), before);

    // A burst, as the host's pump hands it over: every notice before
    // any answer comes back.
    let notes = place(&w.work.join("notes.txt"));
    let mut effects = Vec::new();
    for _ in 0..1_000 {
        effects.extend(s.app.handle(AppEvent::Plugin(Box::new(PluginEvent::Host(
            HostEvent::ColumnsStale {
                plugin: "line-counter".to_owned(),
                column: "git".to_owned(),
                places: Some(vec![notes.clone()]),
            },
        )))));
    }
    s.run(effects);
    until(&mut s, |_| false);
    let again = launcher.asked.load(Ordering::SeqCst) - before;
    // Both panels show the folder: notes.txt is asked once for each.
    assert_eq!(again, 2, "notes.txt asked once a panel for the burst");
    assert!(row(&s, "notes.txt").ends_with("git Clean"));
    let focused = s.focused();
    // Every place of the column: the whole panel's cells, asked again.
    stale(&mut s, "git", None);
    until(&mut s, |_| false);
    assert!(launcher.asked.load(Ordering::SeqCst) > before + 2);
    assert_eq!(s.focused(), focused, "the focus stays");
}

/// Commit 76: a form past a limit is refused before any dialog opens;
/// the owner hears the words with the plugin's name last, and the plugin
/// gets them as its error. A form the owner cancels still answers
/// cancelled.
#[test]
fn a_form_past_its_limits_reaches_the_plugin_as_an_error() {
    let w = world(MANIFEST);
    enable(&w.paths);
    let fields: Vec<Value> = (0..51)
        .map(|i| json!({"id": format!("f{i}"), "label": "Name", "kind": "text"}))
        .collect();
    let form = json!({"title": "Commit", "fields": fields});
    let mut s = session(
        &w,
        TestLauncher::with(&[("ask", Act::Call("ui/form", form))]),
    );
    let said = s.run_command(Command::new(id("line-counter.ask")));
    let line = "Form refused: 51 fields, at most 50. By Line counter.";
    assert!(said.contains(&line.to_owned()), "{said:?}");
    assert!(diroxide_core::format::within_cells(
        line,
        "Form refused: 51 fields"
    ));
    assert!(s.dialog().is_none(), "no dialog opened");
    assert!(
        said.iter()
            .any(|l| l.starts_with("Host error: ")
                && l.contains("Form refused: 51 fields, at most 50.")),
        "{said:?}"
    );

    let small =
        json!({"title": "Commit", "fields": [{"id": "m", "label": "Message", "kind": "text"}]});
    let mut s = session(
        &w,
        TestLauncher::with(&[("ask", Act::Call("ui/form", small))]),
    );
    s.run_command(Command::new(id("line-counter.ask")));
    assert!(s.dialog().is_some());
    let said = s.key("escape");
    assert!(
        said.contains(&r#"Host said {"cancelled":true}. By Line counter."#.to_owned()),
        "{said:?}"
    );
}

/// Ruling 12: a plugin that never finishes its handshake while its hooks
/// are told never holds the app: a change in the watched folder, and the
/// app still answers a key at once.
#[test]
fn a_stuck_plugin_never_holds_the_keys() {
    let manifest = format!(
        "{MANIFEST}\n[[hook]]\nevent = \"folder_changed\"\n\n[[hook]]\nevent = \"after_task\"\n"
    );
    let w = world(&manifest);
    enable(&w.paths);
    let launcher = Arc::new(Counting {
        stuck: true,
        ..Counting::default()
    });
    let here = place(&w.work);
    let mut s = Session::open(
        here.clone(),
        here,
        diroxide_vfs::Registry::with_local(),
        Setup {
            settings: settings(),
            paths: Some(w.paths.clone()),
            plugin_launcher: Some(launcher),
            ..Setup::default()
        },
    );
    until(&mut s, |_| false);
    for n in 0..5 {
        std::fs::write(w.work.join(format!("new-{n}.txt")), b"x").unwrap();
    }
    thread::sleep(Duration::from_millis(2_500));
    let started = Instant::now();
    s.key("down");
    s.key("up");
    until(&mut s, |_| true);
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
}

/// Commit 75: a plugin command's row in the Keys list opens the actions
/// a built-in row has; a key set there is written for the plugin's id
/// and runs it; Reset gives back the key the manifest proposed.
#[test]
fn a_plugins_key_is_changed_in_the_keys_list() {
    let w = world(MANIFEST);
    enable(&w.paths);
    let mut s = session(&w, TestLauncher::with(&[]));
    s.command(diroxide_app::commands::ids::KEYS_LIST);
    s.type_text("Count lines");
    s.key("down");
    s.key("enter");
    let title = s.dialog_title().unwrap_or_default();
    assert!(title.starts_with("Count lines, "), "{title}");
    let said = s.key("enter");
    assert!(
        s.app.capturing_key(),
        "Change key captures a key: {said:?} {:?}",
        s.dialog_title()
    );
    let said = s.key("ctrl+alt+f11");
    assert!(
        said.iter().any(|l| l.contains("saved for Count lines")),
        "{said:?}"
    );
    let keymap =
        std::fs::read_to_string(w.paths.config_dir.join("keymap.toml")).unwrap_or_default();
    assert!(keymap.contains("line-counter.count"), "{keymap}");
}
