//! A fake host for the commands: it speaks the protocol to the plugin in
//! this process, answers its forms and questions from a queue, stages
//! and commits outputs as diroxide does (a `.diro-part-` name beside the
//! output, refused when the output's name is taken; the commit a rename
//! never over a file), and keeps every line the plugin said.
//!
//! `qemu-img` is never run: the fake host says it is found or not, and a
//! "run" of it writes a small file where `qemu-img` would.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use diro_disk::plugin::Plugin;
use diro_disk::rpc;
use serde_json::{Value, json};

struct Lines {
    tx: Sender<String>,
    buffer: Vec<u8>,
}

impl Write for Lines {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.buffer.extend_from_slice(bytes);
        while let Some(at) = self.buffer.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=at).collect();
            let _ = self
                .tx
                .send(String::from_utf8_lossy(&line).trim().to_owned());
        }
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

struct Input {
    rx: Receiver<Vec<u8>>,
    buffer: Vec<u8>,
}

impl Read for Input {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.buffer.is_empty() {
            match self.rx.recv() {
                Ok(bytes) => self.buffer = bytes,
                Err(_) => return Ok(0),
            }
        }
        let n = out.len().min(self.buffer.len());
        out[..n].copy_from_slice(&self.buffer[..n]);
        self.buffer.drain(..n);
        Ok(n)
    }
}

/// What the fake host saw.
#[derive(Debug, Default)]
pub struct Seen {
    /// Each `ui/announce`: its words and importance.
    pub said: Vec<(String, String)>,
    /// Each `ui/ask`'s parameters.
    pub asked: Vec<Value>,
    /// Each `ui/form`'s parameters.
    pub forms: Vec<Value>,
    /// Each `$/progress` value.
    pub progress: Vec<Value>,
    /// Each method the plugin called.
    pub called: Vec<String>,
    /// Each `tools/run`'s arguments.
    pub runs: Vec<Vec<String>>,
    /// Each output placed through `fs/commit`.
    pub committed: Vec<PathBuf>,
    /// Stages handed out and not committed: id, file, output.
    pub open_stages: Vec<(String, PathBuf, PathBuf)>,
}

impl Seen {
    /// Every sentence said, in order.
    pub fn sentences(&self) -> Vec<&str> {
        self.said.iter().map(|(t, _)| t.as_str()).collect()
    }

    /// Every sentence said, joined for a message.
    pub fn all_said(&self) -> String {
        self.said
            .iter()
            .map(|(t, i)| format!("{i}: {t}"))
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

/// The host's end of the plugin.
pub struct FakeHost {
    to_plugin: Option<Sender<Vec<u8>>>,
    from_plugin: Receiver<String>,
    server: Option<JoinHandle<i32>>,
    next: i64,
    /// Answers to `ui/ask` and `ui/form`, in order; Escape when empty.
    pub answers: VecDeque<Value>,
    /// Whether `qemu-img` is found.
    pub qemu: bool,
    /// What it saw.
    pub seen: Seen,
}

const LINE_WAIT: Duration = Duration::from_secs(300);

impl FakeHost {
    /// Starts the plugin and initializes it.
    pub fn start() -> Self {
        let (to_plugin, rx) = mpsc::channel::<Vec<u8>>();
        let (tx, from_plugin) = mpsc::channel::<String>();
        let server = thread::spawn(move || {
            rpc::serve(
                io::BufReader::new(Input {
                    rx,
                    buffer: Vec::new(),
                }),
                Box::new(Lines {
                    tx,
                    buffer: Vec::new(),
                }),
                Plugin::new(),
            )
        });
        let mut host = Self {
            to_plugin: Some(to_plugin),
            from_plugin,
            server: Some(server),
            next: 0,
            answers: VecDeque::new(),
            qemu: false,
            seen: Seen::default(),
        };
        let answer = host
            .request("initialize", json!({"protocol": 1, "plugin_id": "disk"}))
            .unwrap();
        assert_eq!(answer["plugin"]["name"], "Disk images");
        assert_eq!(
            answer["plugin_capabilities"]["commands"],
            json!(["create_image", "convert_image"])
        );
        host
    }

    fn send(&self, message: &Value) {
        let mut line = serde_json::to_vec(message).unwrap();
        line.push(b'\n');
        if let Some(tx) = &self.to_plugin {
            tx.send(line).unwrap();
        }
    }

    /// Sends a request and serves the plugin's own calls until it is
    /// answered.
    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, Value> {
        self.next += 1;
        let id = format!("host-{}", self.next);
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        loop {
            let line = self
                .from_plugin
                .recv_timeout(LINE_WAIT)
                .expect("the plugin answered in time");
            if line.is_empty() {
                continue;
            }
            let message: Value = serde_json::from_str(&line).unwrap();
            if message.get("method").is_none() {
                if message["id"] == json!(id) {
                    return match message.get("error") {
                        Some(error) => Err(error.clone()),
                        None => Ok(message["result"].clone()),
                    };
                }
                continue;
            }
            self.serve(&message);
        }
    }

    fn answer(&self, id: &Value, result: Value) {
        self.send(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }

    fn fail(&self, id: &Value, code: i64, message: &str) {
        self.send(&json!({"jsonrpc": "2.0", "id": id,
            "error": {"code": code, "message": message}}));
    }

    fn serve(&mut self, message: &Value) {
        let method = message["method"].as_str().unwrap_or("").to_owned();
        let params = message.get("params").cloned().unwrap_or(json!({}));
        let Some(id) = message.get("id").cloned() else {
            match method.as_str() {
                "ui/announce" => self.seen.said.push((
                    params["text"].as_str().unwrap_or("").to_owned(),
                    params["importance"].as_str().unwrap_or("info").to_owned(),
                )),
                "$/progress" => self.seen.progress.push(params["value"].clone()),
                _ => {}
            }
            return;
        };
        self.seen.called.push(method.clone());
        match method.as_str() {
            "ui/ask" | "ui/form" => {
                if method == "ui/ask" {
                    self.seen.asked.push(params);
                } else {
                    self.seen.forms.push(params);
                }
                let answer = self
                    .answers
                    .pop_front()
                    .unwrap_or_else(|| json!({"cancelled": true}));
                self.answer(&id, answer);
            }
            "fs/stage" => {
                let output = PathBuf::from(params["place"].as_str().unwrap_or(""));
                if output.exists() {
                    self.fail(&id, -32010, "it exists; stage another name");
                    return;
                }
                self.next += 1;
                let stage = format!("{:08x}", self.next);
                let ext = output
                    .extension()
                    .map(|e| e.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "part".to_owned());
                let path = output
                    .parent()
                    .unwrap()
                    .join(format!(".diro-part-{stage}.{ext}"));
                self.seen
                    .open_stages
                    .push((stage.clone(), path.clone(), output));
                self.answer(
                    &id,
                    json!({"stage": stage, "path": path.display().to_string()}),
                );
            }
            "fs/commit" => {
                let stage = params["stage"].as_str().unwrap_or("");
                let Some(at) = self.seen.open_stages.iter().position(|(s, ..)| s == stage) else {
                    self.fail(&id, -32004, "no stage is named that");
                    return;
                };
                let (_, path, output) = self.seen.open_stages.remove(at);
                if !path.is_file() {
                    self.fail(&id, -32004, "nothing was written to the stage");
                    return;
                }
                assert!(!output.exists(), "a commit never goes over a file");
                std::fs::rename(&path, &output).unwrap();
                self.seen.committed.push(output.clone());
                let name = output.file_name().unwrap().to_string_lossy().into_owned();
                self.answer(
                    &id,
                    json!({"committed": true, "place": output.display().to_string(), "name": name}),
                );
            }
            "tools/find" => {
                let found = self.qemu && params["tool"] == "qemu-img";
                self.answer(&id, json!({"found": found, "path": null, "version": null}));
            }
            "tools/run" => {
                let args: Vec<String> = params["args"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|a| a.as_str().unwrap().to_owned())
                    .collect();
                // As qemu-img convert would: the last argument is written.
                if let Some(out) = args.last() {
                    std::fs::write(out, b"converted by the fake host").unwrap();
                }
                self.seen.runs.push(args);
                self.answer(&id, json!({"exit_code": 0, "stdout": "", "stderr": ""}));
            }
            other => {
                self.fail(
                    &id,
                    -32601,
                    &format!("the fake host does not serve {other}"),
                );
            }
        }
    }

    /// Runs a command between two folders: `marked` names in `active`
    /// (none marked: the cursor's entry only, from the cursor), into
    /// `other`.
    pub fn command(
        &mut self,
        command: &str,
        active: &Path,
        marked: &[&str],
        other: &Path,
    ) -> Result<Value, Value> {
        let selection: Vec<Value> = marked
            .iter()
            .map(|name| {
                let path = active.join(name);
                let kind = if path.is_dir() { "folder" } else { "file" };
                json!({"name": name, "kind": kind, "place": path.display().to_string()})
            })
            .collect();
        let context = json!({
            "protocol": 1, "command": format!("disk.{command}"), "locale": "en-US",
            "active": {"place": active.display().to_string(), "provider": "local", "list": null},
            "other": {"place": other.display().to_string(), "provider": "local", "list": null},
            "cursor": selection.first().cloned().unwrap_or(Value::Null),
            "selection": selection,
            "selection_count": marked.len(), "selection_from_cursor": false,
            "selection_truncated": false,
        });
        self.request(
            "command/run",
            json!({"command": command, "context": context, "progress_token": format!("p-{command}")}),
        )
    }

    /// The create form's answer.
    pub fn create_form(&mut self, kind: &str, size: &str, name: &str, label: &str) {
        self.answers.push_back(
            json!({"values": {"kind": kind, "size": size, "name": name, "label": label}}),
        );
    }

    /// Yes to the next question.
    pub fn yes(&mut self) {
        self.answers.push_back(json!({"answer": true}));
    }

    /// No to the next question.
    pub fn no(&mut self) {
        self.answers.push_back(json!({"answer": false}));
    }
}

impl Drop for FakeHost {
    fn drop(&mut self) {
        self.to_plugin = None;
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
    }
}

/// The names in a folder, sorted.
pub fn names_in(folder: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}
