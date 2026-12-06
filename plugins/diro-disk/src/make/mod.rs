//! "Create disk image" and "Convert disk image" (alpha 6, lane DI): the
//! plugin's first commands that write.
//!
//! The order every run keeps:
//!
//! 1. **The plan first.** What goes in is read and checked before a byte
//!    is written: the kind and the size, the label, every name against
//!    the kind's rules, and for FAT the room, from a dry run of the
//!    format in memory. A problem is said with the plan and nothing is
//!    made; the owner is asked before the image is written, the question
//!    starting on No.
//! 2. **Never over a file.** A name that is taken is refused in words
//!    before anything is written; the image is written to diroxide's
//!    stage beside its place (`fs/stage`), a `.diro-part-` name, and
//!    moved into place only when it is whole and read back (`fs/commit`),
//!    which joins the command's Undo. A cancel or a failure removes the
//!    plugin's own stage, so no half image is left under the image's
//!    name or beside it.
//! 3. **Read back before it is placed.** The plugin's own reader opens
//!    the new image and every folder, name, size and byte is compared.
//!
//! The answer, as the encryption plugin's:
//! `{"done": 1, "skipped": 0, "failed": [], "made": [{"from": FOLDER, "to": IMAGE}]}`.

pub mod convert;
pub mod fat;
pub mod iso;
pub mod rules;
pub mod source;
pub mod verify;

use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use diroxide_core::Place;
use diroxide_plugins::protocol::{ErrorKind, Params, RpcError, methods};
use diroxide_vfs::archive::limits::Limits;
use serde_json::{Map, Value, json};

use crate::error::DiskError;
use crate::image::source::{Backing, SpoolFile};
use crate::lines::make as words;
use crate::rpc::{Cancel, Peer};
use rules::ImageKind;
use source::Gathered;
use verify::Differs;

/// The commands this plugin answers (its local ids), in the manifest's
/// order.
pub const IDS: &[&str] = &["create_image", "convert_image"];

/// How long a question to the owner may stay open: the owner's time is
/// the owner's.
pub const OWNER_WAIT: Duration = Duration::from_secs(24 * 3600);

/// How long a stage or a commit may take.
pub const STAGE_WAIT: Duration = Duration::from_secs(120);

/// How many problems are said one by one before "And N more".
pub const PROBLEMS_SAID: usize = 8;

/// How many times a form is shown again after an answer that does not
/// fit.
pub const TRIES: usize = 3;

/// The error a stopped read carries, so a writer's failure is known as a
/// cancel.
#[derive(Debug)]
pub struct Stopped;

impl std::fmt::Display for Stopped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the command was cancelled")
    }
}

impl std::error::Error for Stopped {}

/// A job's progress for the host (`$/progress`): begin, reports, end.
/// Without a token from the request it says nothing.
#[derive(Clone)]
pub struct Progress {
    peer: Arc<Peer>,
    token: Option<Value>,
    begun: Arc<AtomicBool>,
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Progress")
            .field("token", &self.token)
            .finish()
    }
}

fn object(value: Value) -> Params {
    match value {
        Value::Object(map) => map,
        _ => Params::new(),
    }
}

impl Progress {
    /// Progress under a request's token, if it gave one.
    pub fn new(peer: &Arc<Peer>, token: Option<Value>) -> Self {
        Self {
            peer: Arc::clone(peer),
            token,
            begun: Arc::new(AtomicBool::new(false)),
        }
    }

    fn send(&self, value: Value) {
        if let Some(token) = &self.token {
            self.peer.notify(
                methods::PROGRESS,
                object(json!({"token": token, "value": value})),
            );
        }
    }

    /// The job begins, with its plan line; said once.
    pub fn begin(&self, title: &str) {
        if !self.begun.swap(true, Ordering::SeqCst) {
            self.send(json!({"kind": "begin", "title": title}));
        }
    }

    /// A sentence while it runs; the host says it at its own interval.
    pub fn report(&self, message: &str) {
        if !self.begun.load(Ordering::SeqCst) {
            self.begin(message);
        }
        self.send(json!({"kind": "report", "message": message}));
    }

    /// The job ends; nothing when it never began.
    pub fn end(&self) {
        if self.begun.swap(false, Ordering::SeqCst) {
            self.send(json!({"kind": "end"}));
        }
    }
}

/// Counts the bytes a job moves, says each tenth of a job of a megabyte
/// or more ("Writing 40 percent of disk.iso"), and stops a read when the
/// command is cancelled.
pub struct Meter {
    cancel: Cancel,
    done: AtomicU64,
    total: u64,
    step: AtomicU64,
    progress: Option<Progress>,
    name: String,
    words: fn(u64, &str) -> String,
}

impl std::fmt::Debug for Meter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Meter")
            .field("done", &self.done)
            .field("total", &self.total)
            .finish_non_exhaustive()
    }
}

impl Meter {
    /// A meter of `total` bytes for the image `name`, said in `words`.
    pub fn new(
        cancel: Cancel,
        total: u64,
        progress: Option<Progress>,
        name: &str,
        words: fn(u64, &str) -> String,
    ) -> Arc<Self> {
        Arc::new(Self {
            cancel,
            done: AtomicU64::new(0),
            total,
            step: AtomicU64::new(0),
            progress,
            name: name.to_owned(),
            words,
        })
    }

    /// A meter that says nothing, for the tests and the estimates.
    pub fn quiet(cancel: Cancel) -> Arc<Self> {
        Self::new(cancel, 0, None, "", words::writing)
    }

    /// Whether the command was cancelled.
    pub fn stopped(&self) -> bool {
        self.cancel.is_cancelled()
    }

    /// The bytes counted so far.
    pub fn done(&self) -> u64 {
        self.done.load(Ordering::SeqCst)
    }

    /// Sets the bytes done, saying each tenth.
    pub fn set(&self, done: u64) {
        self.done.store(done, Ordering::SeqCst);
        self.say(done);
    }

    /// Adds bytes done, saying each tenth.
    pub fn add(&self, n: u64) {
        let done = self.done.fetch_add(n, Ordering::SeqCst) + n;
        self.say(done);
    }

    fn say(&self, done: u64) {
        let Some(progress) = &self.progress else {
            return;
        };
        if self.total < 1024 * 1024 {
            return;
        }
        let step = done.saturating_mul(100) / self.total / 10 * 10;
        let last = self.step.load(Ordering::SeqCst);
        if step > last && step < 100 && self.step.swap(step, Ordering::SeqCst) < step {
            progress.report(&(self.words)(step, &self.name));
        }
    }

    /// A reader that counts what it reads and stops on a cancel.
    pub fn reader(self: &Arc<Self>, inner: Box<dyn Read + Send>) -> Counting {
        Counting {
            inner,
            meter: Arc::clone(self),
        }
    }
}

/// A file read through a [`Meter`].
pub struct Counting {
    inner: Box<dyn Read + Send>,
    meter: Arc<Meter>,
}

impl Read for Counting {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.meter.stopped() {
            return Err(io::Error::other(Stopped));
        }
        let n = self.inner.read(buf)?;
        self.meter.add(n as u64);
        Ok(n)
    }
}

/// A command's request: the host, the cancel, the progress and the
/// parameters.
pub struct Ctx<'a> {
    /// The connection.
    pub peer: &'a Arc<Peer>,
    /// The request's cancel flag.
    pub cancel: &'a Cancel,
    /// The job's progress.
    pub progress: Progress,
    params: &'a Params,
}

impl Ctx<'_> {
    /// Says a line: `status`, `info`, `warning` or `error`.
    pub fn say(&self, text: &str, importance: &str) {
        crate::host::announce(self.peer, text, importance);
    }

    /// Whether the request was cancelled.
    pub fn cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }

    fn call(&self, method: &str, params: Value, wait: Duration) -> Result<Value, DiskError> {
        self.peer
            .call(method, object(params), Some(self.cancel), wait)
            .map_err(DiskError::from)
    }

    /// Shows a form: its values, or `None` for Escape.
    pub fn form(&self, form: Value) -> Result<Option<Map<String, Value>>, DiskError> {
        let mut answer = self.call(methods::UI_FORM, form, OWNER_WAIT)?;
        if answer.get("cancelled").and_then(Value::as_bool) == Some(true) {
            return Ok(None);
        }
        Ok(match answer.get_mut("values").map(Value::take) {
            Some(Value::Object(values)) => Some(values),
            _ => Some(Map::new()),
        })
    }

    /// Asks a yes or no question that starts on No (its Cancel button):
    /// destructive, so the host starts on Cancel and keeps both labels.
    /// True only for Yes.
    pub fn confirm(&self, title: &str, lines: &[String], yes: &str) -> Result<bool, DiskError> {
        let answer = self.call(
            methods::UI_ASK,
            json!({"kind": "confirm", "title": title, "message": lines,
                "destructive": true, "yes_label": yes, "no_label": "Cancel"}),
            OWNER_WAIT,
        )?;
        Ok(answer.get("answer").and_then(Value::as_bool) == Some(true))
    }

    /// A stage for an output at `place`: its id and the path to write.
    pub fn stage(&self, place: &Path) -> Result<(String, PathBuf), DiskError> {
        let answer = self.call(
            methods::FS_STAGE,
            json!({"place": place.display().to_string()}),
            STAGE_WAIT,
        )?;
        match (
            answer.get("stage").and_then(Value::as_str),
            answer.get("path").and_then(Value::as_str),
        ) {
            (Some(id), Some(path)) => Ok((id.to_owned(), PathBuf::from(path))),
            _ => Err(DiskError::Io("diroxide gave no stage for it".to_owned())),
        }
    }

    /// Moves a written stage into place; where it went. Not cancelled
    /// with the request: a whole, checked image is placed.
    pub fn commit(&self, id: &str) -> Result<String, DiskError> {
        let answer = self
            .peer
            .call(
                methods::FS_COMMIT,
                object(json!({"stage": id})),
                None,
                STAGE_WAIT,
            )
            .map_err(DiskError::from)?;
        answer
            .get("place")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| DiskError::Io("diroxide did not say where it is".to_owned()))
    }

    fn context(&self) -> &Map<String, Value> {
        static EMPTY: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
        self.params
            .get("context")
            .and_then(Value::as_object)
            .unwrap_or_else(|| EMPTY.get_or_init(Map::new))
    }

    /// A panel's folder on this computer: `active` or `other`.
    pub fn panel_folder(&self, panel: &str) -> Option<PathBuf> {
        let place = self.context().get(panel)?.get("place")?.as_str()?;
        local(place)
    }

    /// The marked entries, when the owner marked some (not the cursor's
    /// entry alone): each its name and place.
    pub fn marked(&self) -> Vec<(String, String, bool)> {
        let context = self.context();
        if context
            .get("selection_from_cursor")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Vec::new();
        }
        context
            .get("selection")
            .and_then(Value::as_array)
            .map(|s| {
                s.iter()
                    .map(|e| {
                        let place = e
                            .get("place")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let name = e
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned();
                        let folder = e.get("kind").and_then(Value::as_str) == Some("folder");
                        (name, place, folder)
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The cursor's entry, or the one marked entry: its name and place.
    pub fn one_entry(&self) -> Option<(String, String)> {
        let context = self.context();
        let selection = context.get("selection").and_then(Value::as_array);
        let entry = match selection {
            Some(s) if s.len() > 1 => return None,
            Some(s) if s.len() == 1 => s.first(),
            _ => context.get("cursor").filter(|c| !c.is_null()),
        }?;
        Some((
            entry.get("name")?.as_str()?.to_owned(),
            entry.get("place")?.as_str()?.to_owned(),
        ))
    }
}

/// A place's path on this computer.
pub fn local(place: &str) -> Option<PathBuf> {
    Place::parse(place)
        .ok()
        .and_then(|p| p.local_path().map(PathBuf::from))
}

/// What a run answers.
pub fn answer(made: Option<(String, String)>) -> Value {
    let made: Vec<Value> = made
        .into_iter()
        .map(|(from, to)| json!({"from": from, "to": to}))
        .collect();
    json!({
        "done": made.len(),
        "skipped": 0,
        "failed": [],
        "made": made,
    })
}

/// `command/run`: runs one command.
pub fn run(peer: &Arc<Peer>, cancel: &Cancel, params: &Params) -> Result<Value, DiskError> {
    let command = params
        .get("command")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let command = command.rsplit('.').next().unwrap_or(command).to_owned();
    let ctx = Ctx {
        peer,
        cancel,
        progress: Progress::new(peer, params.get("progress_token").cloned()),
        params,
    };
    let result = match command.as_str() {
        "create_image" => create(&ctx),
        "convert_image" => convert::convert(&ctx),
        other => Err(DiskError::Host(RpcError::new(
            ErrorKind::MethodNotFound,
            format!("no command {other}"),
        ))),
    };
    ctx.progress.end();
    result
}

/// The create form, with the note of an answer that did not fit read
/// first.
pub fn create_form(into: &str, name: &str, note: Option<&str>) -> Value {
    let summary = match note {
        Some(note) => format!("{note}. {}", words::summary(into)),
        None => words::summary(into),
    };
    json!({
        "title": words::TITLE,
        "summary": summary,
        "fields": [
            {"id": "kind", "label": words::KIND_LABEL, "kind": "choice",
                "choices": rules::KIND_CHOICES, "default": rules::KIND_CHOICES[0]},
            {"id": "size", "label": words::SIZE_LABEL, "kind": "text"},
            {"id": "name", "label": words::NAME_LABEL, "kind": "text", "default": name},
            {"id": "label", "label": words::VOLUME_LABEL, "kind": "text"},
        ],
        "focus": "kind",
        "default_button": words::MAKE_BUTTON,
    })
}

/// A form field's text, trimmed; empty when missing.
pub fn text(values: &Map<String, Value>, id: &str) -> String {
    values
        .get(id)
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .to_owned()
}

/// What the create form's answer comes to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Chosen {
    /// The kind and its size.
    pub kind: ImageKind,
    /// The image's name.
    pub name: String,
    /// The volume label.
    pub label: String,
}

/// Reads the create form's answer: the chosen kind, name and label, or
/// the line that says why not.
pub fn read_create(values: &Map<String, Value>, folder: &Path) -> Result<Chosen, String> {
    let kind = rules::read_kind(&text(values, "kind"), &text(values, "size"))?;
    let name = rules::image_name(&text(values, "name"), &kind)?;
    let label = rules::read_label(&text(values, "label"), &name, &kind)?;
    if std::fs::symlink_metadata(folder.join(&name)).is_ok() {
        return Err(words::exists(&name));
    }
    Ok(Chosen { kind, name, label })
}

fn stem_of(name: &str) -> &str {
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    }
}

fn folder_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".to_owned())
}

/// What the plan said, and what it found.
struct Planned {
    lines: Vec<String>,
    problems: Vec<String>,
    notes: Vec<String>,
    layout: Option<fat::Layout>,
}

fn plan(gathered: &Gathered, chosen: &Chosen) -> Planned {
    let findings = rules::check(gathered, &chosen.kind);
    let mut problems = findings.problems;
    let mut lines = Vec::new();
    let mut layout = None;
    match &chosen.kind {
        ImageKind::Iso => lines.push(words::iso_plan(
            gathered.files,
            iso::estimate(&gathered.top, &chosen.label),
        )),
        ImageKind::Fat(size) => {
            lines.push(words::fat_plan(&size.words, gathered.files));
            match fat::dry_run(size, &chosen.label) {
                Ok(found) => {
                    lines.push(words::fat_layout(
                        fat::type_words(found.fat_type),
                        found.cluster,
                        found.free_bytes(),
                    ));
                    match fat::room(&gathered.top, &found) {
                        Ok(()) => {}
                        Err(fat::RoomShort::TopFull(most)) => {
                            problems.push(words::top_too_full(most));
                        }
                        Err(fat::RoomShort::Files {
                            needs,
                            holds,
                            first,
                        }) => {
                            problems.push(words::will_not_fit(needs, holds));
                            problems.push(words::first_not_fitting(&first));
                        }
                    }
                    layout = Some(found);
                }
                Err(error) => problems.push(words::failed(&crate::error::lowercase_first(
                    &error.to_string(),
                ))),
            }
        }
    }
    Planned {
        lines,
        problems,
        notes: findings.notes,
        layout,
    }
}

/// Removes the plugin's own stage, a file it wrote and does not commit,
/// so nothing half made is left (diroxide also removes an uncommitted
/// stage when the session ends).
fn discard(path: &Path) {
    if std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file()) {
        let _ = std::fs::remove_file(path);
    }
}

/// Create disk image.
pub fn create(ctx: &Ctx<'_>) -> Result<Value, DiskError> {
    let Some(into) = ctx.panel_folder("other") else {
        ctx.say(words::NEEDS_LOCAL, "warning");
        ctx.say(words::NEEDS_LOCAL_HINT, "info");
        return Ok(answer(None));
    };
    let marked = ctx.marked();
    let (roots, default_stem, from) = if marked.is_empty() {
        let Some(folder) = ctx.panel_folder("active") else {
            ctx.say(words::SOURCE_NOT_LOCAL, "warning");
            return Ok(answer(None));
        };
        let roots = source::children_of(&folder).map_err(|e| DiskError::from_io(&e))?;
        (roots, folder_name(&folder), folder.display().to_string())
    } else {
        let mut roots = Vec::new();
        for (name, place, _) in &marked {
            let Some(path) = local(place) else {
                ctx.say(words::SOURCE_NOT_LOCAL, "warning");
                return Ok(answer(None));
            };
            roots.push((name.clone(), path));
        }
        let stem = if marked.len() == 1 {
            stem_of(&marked[0].0).to_owned()
        } else {
            ctx.panel_folder("active")
                .map(|f| folder_name(&f))
                .unwrap_or_else(|| "image".to_owned())
        };
        let from = ctx
            .panel_folder("active")
            .map(|f| f.display().to_string())
            .unwrap_or_default();
        (roots, stem, from)
    };
    let into_name = folder_name(&into);
    let mut note: Option<String> = None;
    let mut chosen = None;
    for _ in 0..TRIES {
        let Some(values) = ctx.form(create_form(&into_name, &default_stem, note.as_deref()))?
        else {
            ctx.say(words::CANCELLED, "info");
            return Ok(answer(None));
        };
        match read_create(&values, &into) {
            Ok(c) => {
                chosen = Some(c);
                break;
            }
            Err(why) => note = Some(why),
        }
    }
    let Some(chosen) = chosen else {
        if let Some(why) = note {
            ctx.say(&why, "warning");
        }
        ctx.say(words::CANCELLED, "info");
        return Ok(answer(None));
    };
    let gathered = source::gather(&roots, &|| ctx.cancelled());
    if gathered.cancelled {
        ctx.say(words::CANCELLED, "info");
        return Ok(answer(None));
    }
    let planned = plan(&gathered, &chosen);
    if gathered.is_empty() && planned.problems.is_empty() {
        ctx.say(words::NOTHING, "warning");
        return Ok(answer(None));
    }
    ctx.say(&planned.lines[0], "status");
    for line in &planned.lines[1..] {
        ctx.say(line, "info");
    }
    if !planned.problems.is_empty() {
        for line in planned.problems.iter().take(PROBLEMS_SAID) {
            ctx.say(line, "warning");
        }
        if planned.problems.len() > PROBLEMS_SAID {
            let more = (planned.problems.len() - PROBLEMS_SAID) as u64;
            ctx.say(&words::more_problems(more), "warning");
        }
        ctx.say(&words::not_made(planned.problems.len() as u64), "warning");
        return Ok(answer(None));
    }
    for line in &planned.notes {
        ctx.say(line, "info");
    }
    let mut question = planned.lines.clone();
    question.push(words::contents(gathered.folders, gathered.files));
    question.push(words::named(&chosen.name, &into_name));
    question.extend(planned.notes.iter().cloned());
    if !ctx.confirm(words::TITLE, &question, words::MAKE_BUTTON)? {
        ctx.say(words::CANCELLED, "info");
        return Ok(answer(None));
    }
    ctx.progress.begin(&planned.lines[0]);
    let target = into.join(&chosen.name);
    let (stage, path) = match ctx.stage(&target) {
        Ok(staged) => staged,
        Err(DiskError::Host(e)) if e.kind() == Some(ErrorKind::AlreadyExists) => {
            ctx.say(&words::exists(&chosen.name), "warning");
            ctx.say(words::CHOOSE_ANOTHER, "info");
            return Ok(answer(None));
        }
        Err(e) => return Err(e),
    };
    match make_and_check(ctx, &gathered, &chosen, planned.layout.as_ref(), &path) {
        Ok(bytes) => {
            let place = match ctx.commit(&stage) {
                Ok(place) => place,
                Err(error) => {
                    discard(&path);
                    return Err(error);
                }
            };
            let made = Path::new(&place)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| chosen.name.clone());
            ctx.say(&words::written(bytes), "status");
            ctx.say(&words::made_as(&made), "info");
            Ok(answer(Some((from, place))))
        }
        Err(line) => {
            discard(&path);
            ctx.say(
                &line,
                if line == words::CANCELLED {
                    "info"
                } else {
                    "warning"
                },
            );
            Ok(answer(None))
        }
    }
}

/// Writes the image to the stage at `path` and reads it back; the
/// image's size, or the line that says why it was not kept.
fn make_and_check(
    ctx: &Ctx<'_>,
    gathered: &Gathered,
    chosen: &Chosen,
    layout: Option<&fat::Layout>,
    path: &Path,
) -> Result<u64, String> {
    let io_line = |e: &io::Error| words::failed(&crate::error::lowercase_first(&e.to_string()));
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| io_line(&e))?;
    let meter = Meter::new(
        ctx.cancel.clone(),
        gathered.bytes,
        Some(ctx.progress.clone()),
        &chosen.name,
        words::writing,
    );
    let written = make_image(&mut file, gathered, chosen, layout, &meter);
    drop(file);
    written?;
    let meter = Meter::new(
        ctx.cancel.clone(),
        gathered.bytes,
        Some(ctx.progress.clone()),
        &chosen.name,
        words::checking,
    );
    read_back(path, gathered, &chosen.kind, &meter)
}

/// Writes the image into `file`, a new empty file; the line that says
/// why not.
pub fn make_image(
    file: &mut std::fs::File,
    gathered: &Gathered,
    chosen: &Chosen,
    layout: Option<&fat::Layout>,
    meter: &Arc<Meter>,
) -> Result<(), String> {
    let cause =
        |e: &dyn std::fmt::Display| words::failed(&crate::error::lowercase_first(&e.to_string()));
    match &chosen.kind {
        ImageKind::Iso => {
            let out = file.try_clone().map_err(|e| cause(&e))?;
            iso::write(out, &gathered.top, &chosen.label, meter).map_err(|e| {
                if meter.stopped() {
                    words::CANCELLED.to_owned()
                } else {
                    cause(&e)
                }
            })
        }
        ImageKind::Fat(size) => {
            let Some(layout) = layout else {
                return Err(words::failed("the FAT layout was not planned"));
            };
            let volume_id = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs() as u32)
                .unwrap_or(0x5205_0001);
            fat::write(
                file,
                size,
                &chosen.label,
                volume_id,
                &gathered.top,
                layout.fat_type,
                meter,
            )
            .map_err(|failure| match failure {
                fat::Failure::Cancelled => words::CANCELLED.to_owned(),
                fat::Failure::Io(why) => words::failed(&why),
                fat::Failure::TypeDiffers(made) => {
                    words::fat_type_differs(fat::type_words(made), fat::type_words(layout.fat_type))
                }
            })
        }
    }
}

/// Opens the image at `path` with the plugin's own reader and compares
/// it with what went in; its size, or the line that says why it is not
/// kept.
pub fn read_back(
    path: &Path,
    gathered: &Gathered,
    kind: &ImageKind,
    meter: &Arc<Meter>,
) -> Result<u64, String> {
    let file = std::fs::File::open(path)
        .map_err(|e| words::failed(&crate::error::lowercase_first(&e.to_string())))?;
    let backing: Arc<dyn Backing> = Arc::new(
        SpoolFile::open(file)
            .map_err(|e| words::failed(&crate::error::lowercase_first(&e.to_string())))?,
    );
    let size = backing.len();
    let limits = Limits::default();
    let opened = match kind {
        ImageKind::Iso => crate::image::fs::iso::open(Arc::clone(&backing), &limits),
        ImageKind::Fat(_) => crate::image::fs::fat::open(Arc::clone(&backing), &limits),
    };
    let mut fs = opened.map_err(|_| words::IMAGE_NOT_OPEN.to_owned())?;
    let cancelled = || meter.stopped();
    let mut progress = |done: u64| meter.set(done);
    let mut watch = verify::Watch {
        cancelled: &cancelled,
        progress: &mut progress,
    };
    let case_sensitive = matches!(kind, ImageKind::Iso);
    match verify::verify(fs.as_mut(), &gathered.top, case_sensitive, &mut watch) {
        Ok(()) => Ok(size),
        Err(Differs::Cancelled) => Err(words::CANCELLED.to_owned()),
        Err(Differs::Top) => Err(words::TOP_DIFFERS.to_owned()),
        Err(Differs::At(at)) => Err(words::read_back_differs(&at)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_create_form_starts_on_the_kind_and_offers_the_name() {
        let form = create_form("backups", "photos", None);
        assert_eq!(form["title"], words::TITLE);
        assert_eq!(form["fields"][0]["kind"], "choice");
        assert_eq!(form["fields"][0]["choices"][0], "ISO image");
        assert_eq!(form["fields"][2]["default"], "photos");
        assert_eq!(form["summary"], "Into backups. Nothing is overwritten.");
        let again = create_form(
            "backups",
            "photos",
            Some("FAT size not read: type 64 MB or 2 GB"),
        );
        assert!(
            again["summary"]
                .as_str()
                .unwrap()
                .starts_with("FAT size not read")
        );
    }
}
