//! The tests' phones, all in this one file: the crate's virtual device
//! over a temporary folder (outside the crate's version promise, so a
//! bump changes this file alone), a fake source of devices, a rigged phone
//! that holds or fails chosen calls, and a fake host that collects what
//! the plugin says. Nothing here lists or opens a real device; every
//! name, model and serial number is made up.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use diro_mtp::calls::Limits;
use diro_mtp::device::MtpPhone;
use diro_mtp::phone::{Found, Kind, Motion, Obj, Phone, Source, Store, UploadFailure, tag_of};
use diro_mtp::plugin::{Plugin, Setup};
use diro_mtp::provider::Config;
use diro_mtp::rpc::{Cancel, Handler, Peer};
use diroxide_plugins::protocol::{Params, RpcError};
use futures::executor::block_on;
use mtp_rs::MtpDeviceBuilder;
use mtp_rs::virtual_device::{VirtualDeviceConfig, VirtualStorageConfig};
use serde_json::{Value, json};

/// A folder for the test under the build's target folder, never the
/// system's temporary folder.
pub fn scratch() -> tempfile::TempDir {
    let exe = std::env::current_exe().unwrap();
    let base = exe
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .join("mtp-it-tmp");
    std::fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix("mtp-")
        .tempdir_in(base)
        .unwrap()
}

/// How a virtual phone behaves.
#[derive(Clone, Debug)]
pub struct Shape {
    /// Its model.
    pub model: &'static str,
    /// Its made-up serial number.
    pub serial: String,
    /// Its storages' names.
    pub storages: Vec<&'static str>,
    /// Whether it reads byte ranges.
    pub ranged: bool,
    /// Whether it renames.
    pub rename: bool,
}

impl Shape {
    /// A made-up phone with one storage.
    pub fn new(model: &'static str, serial: &str) -> Self {
        Self {
            model,
            serial: serial.to_owned(),
            storages: vec!["Internal shared storage"],
            ranged: true,
            rename: true,
        }
    }
}

/// A virtual phone over folders under `root`, one a storage, made empty.
pub fn virtual_phone(root: &Path, shape: &Shape) -> (Arc<dyn Phone>, Vec<PathBuf>) {
    let mut storages = Vec::new();
    let mut dirs = Vec::new();
    for (i, name) in shape.storages.iter().enumerate() {
        let dir = root.join(format!("{}-{i}", shape.serial));
        std::fs::create_dir_all(&dir).unwrap();
        storages.push(VirtualStorageConfig {
            description: (*name).to_owned(),
            capacity: 64 * 1024 * 1024 * 1024,
            backing_dir: dir.clone(),
            read_only: false,
        });
        dirs.push(dir);
    }
    let config = VirtualDeviceConfig {
        manufacturer: "Example".into(),
        model: shape.model.into(),
        serial: shape.serial.clone(),
        storages,
        supports_rename: shape.rename,
        supports_partial_object_64: shape.ranged,
        supports_partial_object: shape.ranged,
        event_poll_interval: Duration::ZERO,
        watch_backing_dirs: false,
        ..Default::default()
    };
    let device = block_on(MtpDeviceBuilder::new().open_virtual(config)).unwrap();
    (Arc::new(MtpPhone::new(device)), dirs)
}

/// The virtual device's handle swap for a path, to model the phone
/// re-keying an object.
pub fn rekey(serial: &str, path: &Path) -> bool {
    mtp_rs::virtual_device::rekey_virtual_object(serial, path).is_some()
}

/// One device of the fake source.
pub struct FakeDevice {
    /// Its found facts.
    pub found: Found,
    /// The phone it opens to.
    pub phone: Arc<dyn Phone>,
    /// An error opening it gives instead, when set.
    pub open_error: Option<Kind>,
}

/// A source of made-up devices whose list a test can change.
#[derive(Default)]
pub struct FakeSource {
    pub devices: Mutex<Vec<FakeDevice>>,
    pub opened: Mutex<Vec<u64>>,
}

impl FakeSource {
    pub fn add(&self, key: u64, model: &str, serial: Option<&str>, phone: Arc<dyn Phone>) {
        self.devices.lock().unwrap().push(FakeDevice {
            found: Found {
                key,
                model: model.to_owned(),
                tag: serial.map(|s| tag_of(s.as_bytes())),
            },
            phone,
            open_error: None,
        });
    }

    pub fn reverse(&self) {
        self.devices.lock().unwrap().reverse();
    }

    pub fn unplug(&self, key: u64) {
        self.devices.lock().unwrap().retain(|d| d.found.key != key);
    }
}

impl Source for FakeSource {
    fn scan(&self) -> Result<Vec<Found>, Kind> {
        Ok(self
            .devices
            .lock()
            .unwrap()
            .iter()
            .map(|d| d.found.clone())
            .collect())
    }

    fn open(&self, key: u64, motion: &Motion) -> Result<Arc<dyn Phone>, Kind> {
        motion.moved(1);
        self.opened.lock().unwrap().push(key);
        let devices = self.devices.lock().unwrap();
        let d = devices
            .iter()
            .find(|d| d.found.key == key)
            .ok_or(Kind::NoDevice)?;
        if let Some(kind) = d.open_error {
            return Err(kind);
        }
        Ok(Arc::clone(&d.phone))
    }
}

/// Which call of a phone a rig acts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    Storages,
    List,
    Object,
    ReadRange,
    Download,
    Upload,
    CreateFolder,
    Delete,
    Rename,
}

/// What a rig does to the call.
pub enum Fault {
    /// Answers this error and sends nothing to the phone.
    Error(Kind),
    /// Waits for the test to release it, then sends the call.
    Hold(Receiver<()>),
    /// Storages: answers none, as a locked phone does.
    Empty,
    /// Sends the call, then says it moved `n` times, `every` apart.
    Drip(u64, Duration),
    /// Upload: sends it, then answers this error with the new object as a
    /// partial one.
    Partial(Kind),
    /// Upload: moves `n` times, `every` apart, then as [`Fault::Partial`].
    SlowPartial(u64, Duration, Kind),
}

/// A phone that wraps another and rigs chosen calls: the `n`th call of an
/// op (counted from 1) meets its fault.
pub struct Rigged {
    inner: Arc<dyn Phone>,
    rigs: Mutex<HashMap<(Op, usize), Fault>>,
    counts: Mutex<HashMap<Op, usize>>,
    caps: Mutex<Option<diro_mtp::phone::Caps>>,
    aliases: Mutex<HashMap<String, String>>,
}

impl Rigged {
    pub fn new(inner: Arc<dyn Phone>) -> Arc<Self> {
        Arc::new(Self {
            inner,
            rigs: Mutex::new(HashMap::new()),
            counts: Mutex::new(HashMap::new()),
            caps: Mutex::new(None),
            aliases: Mutex::new(HashMap::new()),
        })
    }

    /// Rigs the `n`th coming call of `op`, counted from now.
    pub fn rig(&self, op: Op, n: usize, fault: Fault) {
        let done = *self.counts.lock().unwrap().get(&op).unwrap_or(&0);
        self.rigs.lock().unwrap().insert((op, done + n), fault);
    }

    /// A hold on the `n`th coming call of `op`; send on the answer to let
    /// it go.
    pub fn hold(&self, op: Op, n: usize) -> Sender<()> {
        let (tx, rx) = mpsc::channel();
        self.rig(op, n, Fault::Hold(rx));
        tx
    }

    /// How many calls of `op` reached this phone.
    pub fn count(&self, op: Op) -> usize {
        *self.counts.lock().unwrap().get(&op).unwrap_or(&0)
    }

    /// Shows the file named `on_disk` under `shown`, as a phone that keeps
    /// two files of one name in a folder does.
    pub fn alias(&self, on_disk: &str, shown: &str) {
        self.aliases
            .lock()
            .unwrap()
            .insert(on_disk.to_owned(), shown.to_owned());
    }

    fn aliased(&self, mut obj: Obj) -> Obj {
        if let Some(shown) = self.aliases.lock().unwrap().get(&obj.name) {
            obj.name = shown.clone();
        }
        obj
    }

    pub fn set_caps(&self, caps: diro_mtp::phone::Caps) {
        *self.caps.lock().unwrap() = Some(caps);
    }

    /// The fault for this call, counting it.
    fn take(&self, op: Op) -> Option<Fault> {
        let mut counts = self.counts.lock().unwrap();
        let n = counts.entry(op).or_insert(0);
        *n += 1;
        let n = *n;
        drop(counts);
        self.rigs.lock().unwrap().remove(&(op, n))
    }

    fn before(&self, op: Op, motion: &Motion) -> Result<Option<Fault>, Kind> {
        match self.take(op) {
            Some(Fault::Error(kind)) => Err(kind),
            Some(Fault::Hold(rx)) => {
                let _ = rx.recv();
                Ok(None)
            }
            Some(Fault::Drip(n, every)) => {
                for _ in 0..n {
                    std::thread::sleep(every);
                    motion.moved(1);
                }
                Ok(None)
            }
            other => Ok(other),
        }
    }
}

impl Phone for Rigged {
    fn model(&self) -> String {
        self.inner.model()
    }

    fn caps(&self) -> diro_mtp::phone::Caps {
        self.caps
            .lock()
            .unwrap()
            .unwrap_or_else(|| self.inner.caps())
    }

    fn storages(&self, motion: &Motion) -> Result<Vec<Store>, Kind> {
        if let Some(Fault::Empty) = self.before(Op::Storages, motion)? {
            return Ok(Vec::new());
        }
        self.inner.storages(motion)
    }

    fn list(&self, storage: u64, parent: Option<u64>, motion: &Motion) -> Result<Vec<Obj>, Kind> {
        self.before(Op::List, motion)?;
        Ok(self
            .inner
            .list(storage, parent, motion)?
            .into_iter()
            .map(|o| self.aliased(o))
            .collect())
    }

    fn object(&self, storage: u64, handle: u64, motion: &Motion) -> Result<Obj, Kind> {
        self.before(Op::Object, motion)?;
        Ok(self.aliased(self.inner.object(storage, handle, motion)?))
    }

    fn read_range(
        &self,
        storage: u64,
        handle: u64,
        offset: u64,
        len: u32,
        motion: &Motion,
    ) -> Result<Vec<u8>, Kind> {
        self.before(Op::ReadRange, motion)?;
        self.inner.read_range(storage, handle, offset, len, motion)
    }

    fn download(
        &self,
        storage: u64,
        handle: u64,
        out: &mut dyn Write,
        motion: &Motion,
    ) -> Result<u64, Kind> {
        self.before(Op::Download, motion)?;
        self.inner.download(storage, handle, out, motion)
    }

    fn upload(
        &self,
        storage: u64,
        parent: Option<u64>,
        name: &str,
        size: u64,
        data: Box<dyn Read + Send>,
        motion: &Motion,
    ) -> Result<u64, UploadFailure> {
        let fault = self
            .before(Op::Upload, motion)
            .map_err(|kind| UploadFailure {
                kind,
                partial: None,
            })?;
        if let Some(Fault::SlowPartial(n, every, kind)) = fault {
            for _ in 0..n {
                std::thread::sleep(every);
                motion.moved(1);
            }
            // The phone keeps what it was sent, whatever the cancel.
            let handle = self
                .inner
                .upload(storage, parent, name, size, data, &Motion::new())?;
            return Err(UploadFailure {
                kind,
                partial: Some(handle),
            });
        }
        let handle = self
            .inner
            .upload(storage, parent, name, size, data, motion)?;
        if let Some(Fault::Partial(kind)) = fault {
            return Err(UploadFailure {
                kind,
                partial: Some(handle),
            });
        }
        Ok(handle)
    }

    fn create_folder(
        &self,
        storage: u64,
        parent: Option<u64>,
        name: &str,
        motion: &Motion,
    ) -> Result<u64, Kind> {
        self.before(Op::CreateFolder, motion)?;
        self.inner.create_folder(storage, parent, name, motion)
    }

    fn delete(&self, storage: u64, handle: u64, motion: &Motion) -> Result<(), Kind> {
        self.before(Op::Delete, motion)?;
        self.inner.delete(storage, handle, motion)
    }

    fn rename(&self, storage: u64, handle: u64, name: &str, motion: &Motion) -> Result<(), Kind> {
        self.before(Op::Rename, motion)?;
        self.inner.rename(storage, handle, name, motion)
    }
}

/// Collects what the plugin writes to the host.
#[derive(Clone, Default)]
pub struct Collected(Arc<Mutex<Vec<u8>>>);

impl Write for Collected {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Collected {
    /// Every line written so far, as text.
    pub fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }

    /// Every message written so far.
    pub fn messages(&self) -> Vec<Value> {
        self.text()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    /// The notifications of one method.
    pub fn notes(&self, method: &str) -> Vec<Value> {
        self.messages()
            .into_iter()
            .filter(|m| m["method"] == method)
            .map(|m| m["params"].clone())
            .collect()
    }

    /// The messages of the progress reports.
    pub fn progress(&self) -> Vec<String> {
        self.notes("$/progress")
            .iter()
            .filter_map(|p| p["value"]["message"].as_str().map(str::to_owned))
            .collect()
    }
}

/// The limits in milliseconds, for tests about time.
pub fn fast() -> Config {
    Config {
        limits: Limits {
            report_gap: Duration::from_millis(40),
            still_limit: Duration::from_millis(300),
            step: Duration::from_millis(5),
        },
        unlock_wait: Duration::from_millis(600),
        unlock_poll: Duration::from_millis(20),
    }
}

/// A plugin over a source, with its fake host and its scratch folder.
pub struct Bench {
    pub plugin: Arc<Plugin>,
    pub source: Arc<FakeSource>,
    pub out: Collected,
    pub peer: Arc<Peer>,
    pub root: tempfile::TempDir,
    pub spool: PathBuf,
    pub free: Arc<Mutex<Option<u64>>>,
    rigs: Mutex<HashMap<u64, Arc<Rigged>>>,
}

/// Plenty of room on the spool's volume, unless a test says otherwise.
pub const ROOMY: u64 = 100 * 1024 * 1024 * 1024;

impl Bench {
    /// A plugin with no phone yet, a spool folder under the scratch folder,
    /// and the fast limits.
    pub fn new() -> Self {
        Self::with_config(fast())
    }

    pub fn with_config(config: Config) -> Self {
        let root = scratch();
        let spool = root.path().join("spool");
        std::fs::create_dir_all(&spool).unwrap();
        let source = Arc::new(FakeSource::default());
        let free = Arc::new(Mutex::new(Some(ROOMY)));
        let free2 = Arc::clone(&free);
        let plugin = Plugin::new(Setup {
            source: Arc::clone(&source) as Arc<dyn Source>,
            config,
            free: Arc::new(move |_| *free2.lock().unwrap()),
            idle: Duration::from_millis(200),
        });
        plugin.use_spool(&spool.display().to_string());
        let out = Collected::default();
        let peer = Arc::new(Peer::new(Box::new(out.clone())));
        Self {
            plugin,
            source,
            out,
            peer,
            root,
            spool,
            free,
            rigs: Mutex::new(HashMap::new()),
        }
    }

    /// The folders a phone of this shape will hold, made now, so a test
    /// can put files there before the phone is plugged in.
    pub fn prepare(&self, shape: &Shape) -> Vec<PathBuf> {
        (0..shape.storages.len())
            .map(|i| {
                let dir = self.root.path().join(format!("{}-{i}", shape.serial));
                std::fs::create_dir_all(&dir).unwrap();
                dir
            })
            .collect()
    }

    /// A virtual phone of this shape, rigged, plugged in under `key`.
    pub fn plug(&self, key: u64, shape: &Shape) -> (Arc<Rigged>, Vec<PathBuf>) {
        let (phone, dirs) = virtual_phone(self.root.path(), shape);
        let rigged = Rigged::new(phone);
        self.rigs.lock().unwrap().insert(key, Arc::clone(&rigged));
        self.source.add(
            key,
            shape.model,
            Some(&shape.serial),
            Arc::clone(&rigged) as Arc<dyn Phone>,
        );
        (rigged, dirs)
    }

    /// One request, as the host sends it, with a progress token.
    pub fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        self.call_with(method, params, &Cancel::new())
    }

    pub fn call_with(
        &self,
        method: &str,
        params: Value,
        cancel: &Cancel,
    ) -> Result<Value, RpcError> {
        let mut params: Params = params.as_object().cloned().unwrap_or_default();
        params.insert("progress_token".into(), json!("t1"));
        self.plugin.request(&self.peer, method, params, cancel)
    }

    /// The rigged phone plugged in under `key`.
    pub fn rigged(&self, key: u64) -> Arc<Rigged> {
        Arc::clone(&self.rigs.lock().unwrap()[&key])
    }

    /// The names a listing answers.
    pub fn names(&self, place: &str) -> Vec<String> {
        self.names_result(place).unwrap()
    }

    /// The names a listing answers, or its error.
    pub fn names_result(&self, place: &str) -> Result<Vec<String>, RpcError> {
        let answer = self.call("provider/list", json!({"place": place}))?;
        Ok(answer["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap().to_owned())
            .collect())
    }

    /// A whole file read as the host does, a chunk at a time.
    pub fn read_all(&self, place: &str) -> Result<Vec<u8>, RpcError> {
        let mut out = Vec::new();
        loop {
            let answer = self.call(
                "provider/read",
                json!({"place": place, "offset": out.len(), "length": 1024 * 1024, "transfer": "inline"}),
            )?;
            let data = diroxide_plugins::base64::decode(answer["data"].as_str().unwrap()).unwrap();
            out.extend_from_slice(&data);
            if answer["eof"].as_bool().unwrap() || data.is_empty() {
                return Ok(out);
            }
        }
    }

    /// A whole write session, as the host's writer sends it: begin, the
    /// chunks, then the end with `commit`.
    pub fn write(
        &self,
        place: &str,
        conflict: &str,
        bytes: &[u8],
        commit: bool,
    ) -> Result<Value, RpcError> {
        let begun = self.call(
            "provider/write_begin",
            json!({"place": place, "conflict": conflict, "transfer": "inline"}),
        )?;
        let id = begun["write_id"].as_str().unwrap().to_owned();
        let mut offset = 0;
        for chunk in bytes.chunks(64 * 1024) {
            self.call(
                "provider/write_chunk",
                json!({"write_id": id, "offset": offset, "data": diroxide_plugins::base64::encode(chunk), "final": false}),
            )?;
            offset += chunk.len();
        }
        self.call(
            "provider/write_end",
            json!({"write_id": id, "commit": commit}),
        )
    }

    /// The files in the spool folder.
    pub fn spool_files(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(&self.spool)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    pub fn shutdown(&self) {
        self.plugin.shutdown();
    }
}

/// The error's words.
pub fn words(error: &RpcError) -> String {
    error.message.clone()
}
