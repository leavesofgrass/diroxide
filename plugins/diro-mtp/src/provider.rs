//! The `mtp` provider: the `provider/*` methods the host calls for a
//! phone's place, `mtp://pixel-7/internal-shared-storage/DCIM`.
//!
//! - **The phones by word.** A phone's word is made from its model; two of
//!   one model each get a tag of four hex digits from a hash of the serial
//!   number (the lead's ruling 14). The word never depends on the order
//!   the phones are found in; a bare word that two phones match is
//!   refused in words, never guessed.
//! - **One connection a phone, one call at a time,** each under the
//!   limits of [`crate::calls`].
//! - **The handle cache holds handles, never rows** (ruling 5): a path's
//!   object handle, so a deep folder is not walked from the root each
//!   time. Every listing asks the phone for the folder's rows again. A
//!   handle the phone no longer knows is dropped and the path walked once
//!   more. The cache lives for the session: the host's list call cannot
//!   tell the owner's Refresh from any other.
//! - **A listing gathers every row,** tells two files of one name apart
//!   ([`crate::names`]), then answers; the count is said while rows
//!   arrive.
//! - **Nothing is decided for the owner.** A phone has no trash, so the
//!   manifest declares none and the engine asks its own question for a
//!   place with no trash; a file is removed only when the host sends
//!   `provider/remove` for it, and replaced only when its write says
//!   `overwrite`.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use diroxide_core::{EntryKind, Timestamp};
use diroxide_plugins::base64;
use diroxide_plugins::protocol::{ErrorKind, Params, RpcError, methods};
use diroxide_plugins::shapes::{WireEntry, WirePlaceRow, WireVolume, format_time};
use serde_json::{Value, json};

use crate::calls::{self, Gate, Limits, Stop, Tell};
use crate::lines;
use crate::names::{self, ForChange, NEW_SUFFIX, OLD_SUFFIX, Shown};
use crate::phone::{Found, Kind, Motion, Obj, Phone, Source, Store, UploadFailure, tag_of};
use crate::place::{MtpPlace, PlaceProblem, tagged, word_of};
use crate::rpc::{Cancel, Peer};
use crate::spool::{self, Spool};

/// The most bytes one read answers: the host's chunk, 1 MiB.
pub const CHUNK: usize = 1024 * 1024;

/// How long the plugin waits for the owner to unlock the phone, under the
/// host's own pause of five minutes for a request that waits for the
/// owner.
pub const UNLOCK_WAIT: Duration = Duration::from_secs(270);

/// How often a locked phone is asked again.
pub const UNLOCK_POLL: Duration = Duration::from_secs(2);

/// The provider's limits and waits, as values so a test gives
/// milliseconds.
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// The limits on each call.
    pub limits: Limits,
    /// [`UNLOCK_WAIT`].
    pub unlock_wait: Duration,
    /// [`UNLOCK_POLL`].
    pub unlock_poll: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            limits: Limits::default(),
            unlock_wait: UNLOCK_WAIT,
            unlock_poll: UNLOCK_POLL,
        }
    }
}

/// One request: the host, its cancel flag and its progress.
pub struct Ctx<'a> {
    /// The host.
    pub peer: &'a Arc<Peer>,
    /// The request's cancel flag.
    pub cancel: &'a Cancel,
    /// The request's progress.
    pub tell: Tell,
}

impl Ctx<'_> {
    /// The same request under another cancel flag, for the steps that run
    /// after the host cancelled.
    fn again<'b>(&'b self, cancel: &'b Cancel) -> Ctx<'b> {
        Ctx {
            peer: self.peer,
            cancel,
            tell: self.tell.again(),
        }
    }
}

/// What went wrong on the way to an answer.
enum Fault {
    /// The phone answered with an error.
    Kind(Kind),
    /// The call was not answered (busy, still, cancelled before its turn).
    Stop(Stop),
    /// A refusal in the plugin's own words, already made.
    Rpc(RpcError),
}

impl From<RpcError> for Fault {
    fn from(error: RpcError) -> Self {
        Fault::Rpc(error)
    }
}

type Done<T> = Result<T, Fault>;

/// A phone the source found, with its word and, once opened, its
/// connection.
struct Known {
    found: Found,
    /// The word its places use.
    word: String,
    /// The model's word alone.
    base: String,
    /// True when it cannot be told apart from another of its model.
    alike: bool,
    /// One turn for every call to it, kept across openings.
    gate: Arc<Gate>,
    open: Option<Arc<Open>>,
}

/// A phone a word names, as found.
struct Named {
    key: u64,
    gate: Arc<Gate>,
    open: Option<Arc<Open>>,
    model: String,
    word: String,
}

/// An opened phone.
pub struct Open {
    key: u64,
    word: String,
    model: String,
    phone: Arc<dyn Phone>,
    gate: Arc<Gate>,
    stores: Mutex<Option<Vec<StoreWord>>>,
    /// `storage id / path` to handle.
    handles: Mutex<HashMap<String, u64>>,
}

#[derive(Clone)]
struct StoreWord {
    store: Store,
    word: String,
    bare: String,
}

/// What a place names on an open phone.
enum Target {
    /// The phone's own root: its storages.
    Device,
    /// A storage's root.
    Storage(StoreWord),
    /// An object inside a storage.
    Entry { store: StoreWord, obj: Obj },
}

/// A write session: its place, and whether it may replace.
struct Writing {
    place: MtpPlace,
    overwrite: bool,
}

/// The `mtp` provider.
pub struct Phones {
    source: Arc<dyn Source>,
    config: Config,
    known: Mutex<Vec<Known>>,
    spool: Mutex<Arc<Spool>>,
    writes: Mutex<HashMap<String, Writing>>,
    next_write: AtomicU64,
}

fn failed(words: &str) -> RpcError {
    RpcError::new(ErrorKind::Failed, words)
}

/// The protocol's error for a refusal in words.
fn refuse<T>(words: &str) -> Done<T> {
    Err(Fault::Rpc(failed(words)))
}

/// The protocol's error for a phone's error, in the plugin's own words.
fn kind_error(kind: Kind) -> RpcError {
    let words = kind.sentence();
    match kind {
        Kind::NotFound | Kind::Stale => RpcError::new(ErrorKind::NotFound, words),
        Kind::Exists => RpcError::new(ErrorKind::AlreadyExists, words),
        Kind::Refused => RpcError::new(ErrorKind::PermissionDenied, words),
        Kind::Unsupported => RpcError::new(ErrorKind::Unsupported, words),
        Kind::Full => RpcError::new(ErrorKind::NoSpace, words),
        Kind::Cancelled => RpcError::new(ErrorKind::RequestCancelled, words),
        Kind::Slow => RpcError::new(ErrorKind::TimedOut, words),
        _ => failed(words),
    }
}

fn place_error(problem: PlaceProblem) -> RpcError {
    let _ = problem;
    RpcError::new(ErrorKind::InvalidParams, lines::BAD_PLACE)
}

fn cancelled() -> RpcError {
    RpcError::new(ErrorKind::RequestCancelled, "Cancelled")
}

impl Phones {
    /// The provider over a source of phones.
    pub fn new(source: Arc<dyn Source>, config: Config) -> Self {
        Self {
            source,
            config,
            known: Mutex::new(Vec::new()),
            spool: Mutex::new(Arc::new(Spool::none())),
            writes: Mutex::new(HashMap::new()),
            next_write: AtomicU64::new(1),
        }
    }

    /// Uses this spool from now on.
    pub fn set_spool(&self, spool: Arc<Spool>) {
        *self.spool.lock().unwrap_or_else(PoisonError::into_inner) = spool;
    }

    /// The spool in use.
    pub fn spool(&self) -> Arc<Spool> {
        Arc::clone(&self.spool.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Closes every phone and removes what the spool holds.
    pub fn close_all(&self) {
        for known in self
            .known
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter_mut()
        {
            known.open = None;
        }
        self.spool().clear();
    }

    /// Answers one `provider/*` request.
    pub fn request(
        &self,
        peer: &Arc<Peer>,
        method: &str,
        params: &Params,
        cancel: &Cancel,
    ) -> Result<Value, RpcError> {
        let ctx = Ctx {
            peer,
            cancel,
            tell: Tell::new(peer, params),
        };
        let answer = match method {
            methods::PROVIDER_PLACES => self.places(),
            methods::PROVIDER_CONNECT => self.connect(&ctx, params),
            methods::PROVIDER_VOLUMES => self.volumes(&ctx, params),
            methods::PROVIDER_LIST => self.list(&ctx, params),
            methods::PROVIDER_STAT => self.stat(&ctx, params),
            methods::PROVIDER_READ => self.read(&ctx, params),
            methods::PROVIDER_WRITE_BEGIN => self.write_begin(&ctx, params),
            methods::PROVIDER_WRITE_CHUNK => self.write_chunk(params),
            methods::PROVIDER_WRITE_END => self.write_end(&ctx, params),
            methods::PROVIDER_CREATE_DIR => self.create_dir(&ctx, params),
            methods::PROVIDER_RENAME => self.rename(&ctx, params),
            methods::PROVIDER_REMOVE => self.remove(&ctx, params),
            other => {
                return Err(RpcError::new(
                    ErrorKind::MethodNotFound,
                    format!("no method {other}"),
                ));
            }
        };
        answer.map_err(|fault| match fault {
            Fault::Rpc(error) => error,
            Fault::Kind(kind) => kind_error(kind),
            Fault::Stop(stop) => stop_error(stop, lines::TRY_AGAIN),
        })
    }

    /// `provider/disconnect`: the phone's connection is closed.
    pub fn disconnect(&self, params: &Params) {
        let text = params
            .get("authority")
            .or_else(|| params.get("place"))
            .and_then(Value::as_str)
            .unwrap_or_default();
        let Ok(place) = MtpPlace::parse(text) else {
            return;
        };
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        for k in known.iter_mut().filter(|k| k.word == place.device) {
            if let Some(open) = k.open.take() {
                self.spool().drop_phone(open.key);
            }
        }
    }

    // ----- The phones and their words -----

    /// Asks the source again, keeping the connections of the phones still
    /// there and giving every phone its word.
    fn scan(&self) -> Result<(), Kind> {
        let found = self.source.scan()?;
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let mut next: Vec<Known> = Vec::new();
        for f in found {
            let (gate, open) = match known.iter_mut().position(|k| k.found.key == f.key) {
                Some(at) => {
                    let k = &mut known[at];
                    (Arc::clone(&k.gate), k.open.take())
                }
                None => (Gate::new(), None),
            };
            let base = word_of(&f.model);
            next.push(Known {
                word: base.clone(),
                base,
                alike: false,
                gate,
                open,
                found: f,
            });
        }
        // Phones that left: their copies go.
        for gone in known
            .iter()
            .filter(|k| !next.iter().any(|n| n.found.key == k.found.key))
        {
            self.spool().drop_phone(gone.found.key);
        }
        let bases: Vec<String> = next.iter().map(|k| k.base.clone()).collect();
        for i in 0..next.len() {
            let same: Vec<usize> = (0..next.len()).filter(|j| bases[*j] == bases[i]).collect();
            if same.len() == 1 {
                continue;
            }
            let tag = next[i].found.tag;
            let alike = tag.is_none() || same.iter().any(|j| *j != i && next[*j].found.tag == tag);
            next[i].alike = alike;
            if let (false, Some(tag)) = (alike, tag) {
                next[i].word = tagged(&next[i].base, tag);
            }
        }
        *known = next;
        Ok(())
    }

    /// The phone a word names.
    fn find(&self, word: &str) -> Result<Named, RpcError> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let bare: Vec<&Known> = known.iter().filter(|k| k.base == word).collect();
        let found = match bare.as_slice() {
            [one] if !one.alike => Some(*one),
            [_] => return Err(failed(lines::TWO_ALIKE)),
            [_, _, ..] => return Err(failed(lines::TWO_PHONES)),
            [] => {
                let by_tag: Vec<&Known> = known
                    .iter()
                    .filter(|k| k.found.tag.is_some_and(|t| tagged(&k.base, t) == word))
                    .collect();
                match by_tag.as_slice() {
                    [one] if !one.alike => Some(*one),
                    [] => None,
                    _ => return Err(failed(lines::TWO_ALIKE)),
                }
            }
        };
        let k = found.ok_or_else(|| failed(lines::NO_PHONE))?;
        Ok(Named {
            key: k.found.key,
            gate: Arc::clone(&k.gate),
            open: k.open.clone(),
            model: k.found.model.clone(),
            word: k.word.clone(),
        })
    }

    /// The open phone a word names, opened now when it is not.
    fn phone(&self, ctx: &Ctx<'_>, word: &str) -> Done<Arc<Open>> {
        let found = match self.find(word) {
            Ok(found) => found,
            Err(_) => {
                self.scan().map_err(Fault::Kind)?;
                self.find(word)?
            }
        };
        let Named {
            key,
            gate,
            open,
            model,
            word,
        } = found;
        if let Some(open) = open {
            return Ok(open);
        }
        let source = Arc::clone(&self.source);
        let phone = calls::run(
            &gate,
            self.config.limits,
            ctx.cancel,
            &ctx.tell,
            &|_| lines::WAITING_TURN.to_owned(),
            move |m| source.open(key, m),
        )
        .map_err(Fault::Stop)?
        .map_err(Fault::Kind)?;
        let open = Arc::new(Open {
            key,
            word,
            model,
            phone,
            gate,
            stores: Mutex::new(None),
            handles: Mutex::new(HashMap::new()),
        });
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(k) = known.iter_mut().find(|k| k.found.key == key) {
            k.open = Some(Arc::clone(&open));
        }
        Ok(open)
    }

    /// One call to an open phone, under the limits; a lost phone is told
    /// to the host with `reason`.
    fn call<R: Send + 'static>(
        &self,
        ctx: &Ctx<'_>,
        open: &Arc<Open>,
        words: &dyn Fn(u64) -> String,
        work: impl FnOnce(&dyn Phone, &Motion) -> Result<R, Kind> + Send + 'static,
    ) -> Done<R> {
        let phone = Arc::clone(&open.phone);
        let answer = calls::run(
            &open.gate,
            self.config.limits,
            ctx.cancel,
            &ctx.tell,
            words,
            move |m| work(phone.as_ref(), m),
        );
        match answer {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(kind)) => {
                log(ctx.peer, kind);
                if kind.is_lost() {
                    let reason = if kind == Kind::Reset {
                        lines::LOST_SESSION
                    } else {
                        lines::LOST_UNPLUGGED
                    };
                    self.lose(ctx.peer, open, reason);
                }
                Err(Fault::Kind(kind))
            }
            Err(stop) => Err(Fault::Stop(stop)),
        }
    }

    /// The phone is gone for this session: its connection and its copy
    /// go, and the host hears the reason once.
    fn lose(&self, peer: &Arc<Peer>, open: &Arc<Open>, reason: &str) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(k) = known.iter_mut().find(|k| k.found.key == open.key) {
            k.open = None;
        }
        drop(known);
        self.spool().drop_phone(open.key);
        let mut params = Params::new();
        params.insert(
            "authority".into(),
            json!(MtpPlace::device_root(&open.word).authority()),
        );
        params.insert("reason".into(), json!(reason));
        params.insert("final".into(), json!(true));
        peer.notify(methods::PROVIDER_LOST, params);
    }

    /// The phone's storages, read once a connection. A locked phone shows
    /// none: the owner is asked to unlock it, and it is asked again until
    /// it answers, the request is cancelled, or the wait is over.
    fn stores(&self, ctx: &Ctx<'_>, open: &Arc<Open>) -> Done<Vec<StoreWord>> {
        if let Some(stores) = open
            .stores
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
        {
            return Ok(stores);
        }
        let began = Instant::now();
        let mut waiting = false;
        let found = loop {
            let answer = self.call(ctx, open, &|_| lines::UNLOCK.to_owned(), |p, m| {
                p.storages(m)
            });
            match answer {
                Ok(stores) if !stores.is_empty() => break stores,
                Ok(_) | Err(Fault::Kind(Kind::Refused)) => {}
                Err(other) => return Err(other),
            }
            if !waiting {
                waiting = true;
                ctx.tell.waiting(lines::UNLOCK);
            }
            if began.elapsed() >= self.config.unlock_wait {
                ctx.tell.running();
                return refuse(lines::STILL_LOCKED);
            }
            let until = Instant::now() + self.config.unlock_poll;
            while Instant::now() < until {
                if ctx.cancel.is_cancelled() {
                    ctx.tell.running();
                    return Err(Fault::Rpc(cancelled()));
                }
                std::thread::sleep(Duration::from_millis(10).min(self.config.unlock_poll));
            }
        };
        if waiting {
            ctx.tell.running();
        }
        let words = store_words(&found);
        *open.stores.lock().unwrap_or_else(PoisonError::into_inner) = Some(words.clone());
        Ok(words)
    }

    fn store(&self, ctx: &Ctx<'_>, open: &Arc<Open>, word: &str) -> Done<StoreWord> {
        let stores = self.stores(ctx, open)?;
        if let Some(one) = stores.iter().find(|s| s.word == word) {
            if stores.iter().filter(|s| s.bare == word).count() > 1 && one.word == one.bare {
                return refuse(lines::TWO_STORAGES);
            }
            return Ok(one.clone());
        }
        if stores.iter().any(|s| s.bare == word) {
            return refuse(lines::TWO_STORAGES);
        }
        Err(Fault::Kind(Kind::NotFound))
    }

    // ----- Paths, handles and listings -----

    fn cached(open: &Open, store: &StoreWord, path: &[String]) -> Option<u64> {
        open.handles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&cache_key(store, path))
            .copied()
    }

    fn remember(open: &Open, store: &StoreWord, folder: &[String], rows: &[Shown]) {
        let mut handles = open.handles.lock().unwrap_or_else(PoisonError::into_inner);
        for row in rows {
            let mut path = folder.to_vec();
            path.push(row.name.clone());
            handles.insert(cache_key(store, &path), row.obj.handle);
        }
    }

    /// Drops the cache's entries for a path and everything under it.
    fn forget(open: &Open, store: &StoreWord, path: &[String]) {
        let key = cache_key(store, path);
        let under = format!("{key}/");
        open.handles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|k, _| k != &key && !k.starts_with(&under));
    }

    /// A folder's rows, fresh from the phone, with their shown names; the
    /// count is said while they arrive.
    fn rows(
        &self,
        ctx: &Ctx<'_>,
        open: &Arc<Open>,
        store: &StoreWord,
        folder: &[String],
        handle: Option<u64>,
    ) -> Done<Vec<Shown>> {
        let id = store.store.id;
        let shown_name = folder.last().cloned().unwrap_or_else(|| store.word.clone());
        let rows = self.call(
            ctx,
            open,
            &move |n| lines::listing(&shown_name, n.saturating_sub(1)),
            move |p, m| p.list(id, handle, m),
        )?;
        let shown = names::shown(&rows);
        Self::remember(open, store, folder, &shown);
        Ok(shown)
    }

    /// The handle of a folder (`None`: the storage's root), from the cache
    /// or by walking from the nearest cached folder.
    fn folder(
        &self,
        ctx: &Ctx<'_>,
        open: &Arc<Open>,
        store: &StoreWord,
        path: &[String],
    ) -> Done<Option<u64>> {
        if path.is_empty() {
            return Ok(None);
        }
        if let Some(handle) = Self::cached(open, store, path) {
            return Ok(Some(handle));
        }
        let parent = self.folder(ctx, open, store, &path[..path.len() - 1])?;
        let rows = self.rows(ctx, open, store, &path[..path.len() - 1], parent)?;
        let name = &path[path.len() - 1];
        match names::find(&rows, name) {
            Some(row) if row.obj.folder => Ok(Some(row.obj.handle)),
            Some(_) => Err(Fault::Rpc(RpcError::new(
                ErrorKind::NotADirectory,
                "Not a folder",
            ))),
            None => Err(Fault::Kind(Kind::NotFound)),
        }
    }

    /// Runs `f` with the folder's handle; a handle the phone no longer
    /// knows is dropped and the path walked again, once.
    fn with_folder<R>(
        &self,
        ctx: &Ctx<'_>,
        open: &Arc<Open>,
        store: &StoreWord,
        path: &[String],
        mut f: impl FnMut(Option<u64>) -> Done<R>,
    ) -> Done<R> {
        let handle = self.folder(ctx, open, store, path)?;
        match f(handle) {
            Err(Fault::Kind(Kind::Stale | Kind::NotFound)) if handle.is_some() => {
                Self::forget(open, store, path);
                let handle = self.folder(ctx, open, store, path)?;
                f(handle)
            }
            other => other,
        }
    }

    /// What a place names, for a read: the cache's handle when it has
    /// one, else the folder's listing.
    fn target(&self, ctx: &Ctx<'_>, place: &MtpPlace) -> Done<(Arc<Open>, Target)> {
        let open = self.phone(ctx, &place.device)?;
        let Some(word) = &place.storage else {
            return Ok((open, Target::Device));
        };
        let store = self.store(ctx, &open, word)?;
        if place.path.is_empty() {
            return Ok((open, Target::Storage(store)));
        }
        let id = store.store.id;
        if let Some(handle) = Self::cached(&open, &store, &place.path) {
            match self.call(ctx, &open, &|_| String::new(), move |p, m| {
                p.object(id, handle, m)
            }) {
                Ok(obj) => return Ok((open, Target::Entry { store, obj })),
                Err(Fault::Kind(Kind::Stale | Kind::NotFound)) => {
                    Self::forget(&open, &store, &place.path);
                }
                Err(other) => return Err(other),
            }
        }
        let (folder, name) = place.path.split_at(place.path.len() - 1);
        let rows = self.with_folder(ctx, &open, &store, folder, |h| {
            self.rows(ctx, &open, &store, folder, h)
        })?;
        let obj = names::find(&rows, &name[0])
            .map(|row| row.obj.clone())
            .ok_or(Fault::Kind(Kind::NotFound))?;
        Ok((open, Target::Entry { store, obj }))
    }

    // ----- Methods -----

    fn place_param(params: &Params, key: &str) -> Done<MtpPlace> {
        let text = params
            .get(key)
            .and_then(Value::as_str)
            .ok_or_else(|| RpcError::new(ErrorKind::InvalidParams, lines::BAD_PLACE))?;
        MtpPlace::parse(text).map_err(|p| Fault::Rpc(place_error(p)))
    }

    fn places(&self) -> Done<Value> {
        self.scan().map_err(Fault::Kind)?;
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let several = |base: &str| known.iter().filter(|k| k.base == base).count() > 1;
        let rows: Vec<WirePlaceRow> = known
            .iter()
            .map(|k| {
                let name = match (several(&k.base), k.found.tag, k.alike) {
                    (true, Some(tag), false) => format!("{}, tag {tag:04x}", k.found.model),
                    _ => k.found.model.clone(),
                };
                let state = if k.alike {
                    lines::STATE_ALIKE
                } else if k.gate.is_busy() {
                    lines::STATE_BUSY
                } else if k.open.is_some() {
                    lines::STATE_CONNECTED
                } else {
                    lines::STATE_PLUGGED_IN
                };
                WirePlaceRow {
                    name,
                    place: MtpPlace::device_root(&k.word).to_string(),
                    state: state.to_owned(),
                    detail: None,
                }
            })
            .collect();
        Ok(json!({"places": rows}))
    }

    fn connect(&self, ctx: &Ctx<'_>, params: &Params) -> Done<Value> {
        let place = Self::place_param(params, "place")?;
        let open = self.phone(ctx, &place.device)?;
        self.stores(ctx, &open)?;
        Ok(json!({}))
    }

    fn volumes(&self, ctx: &Ctx<'_>, params: &Params) -> Done<Value> {
        let key = if params.contains_key("place") {
            "place"
        } else {
            "authority"
        };
        let place = Self::place_param(params, key)?;
        let open = self.phone(ctx, &place.device)?;
        let stores = self.stores(ctx, &open)?;
        let one = stores.len() == 1;
        let rows: Vec<WireVolume> = stores
            .iter()
            .filter(|s| key == "authority" || place.storage.as_deref() == Some(s.word.as_str()))
            .map(|s| WireVolume {
                name: if one {
                    format!("{} storage", open.model)
                } else {
                    format!("{}, {}", open.model, s.store.name)
                },
                place: MtpPlace::storage_root(&open.word, &s.word).to_string(),
                free: (s.store.total > 0).then_some(s.store.free),
                total: (s.store.total > 0).then_some(s.store.total),
                removable: true,
            })
            .collect();
        Ok(json!({"volumes": rows}))
    }

    fn list(&self, ctx: &Ctx<'_>, params: &Params) -> Done<Value> {
        let place = Self::place_param(params, "place")?;
        let open = self.phone(ctx, &place.device)?;
        let Some(word) = &place.storage else {
            let stores = self.stores(ctx, &open)?;
            let entries: Vec<WireEntry> = stores.iter().map(|s| folder_entry(&s.word)).collect();
            return Ok(json!({"entries": entries, "complete": true}));
        };
        let store = self.store(ctx, &open, word)?;
        let rows = self
            .with_folder(ctx, &open, &store, &place.path, |h| {
                self.rows(ctx, &open, &store, &place.path, h)
            })
            .map_err(|fault| match fault {
                Fault::Stop(stop) => Fault::Rpc(stop_error(stop, lines::LISTING_STOPPED)),
                other => other,
            })?;
        let entries: Vec<WireEntry> = rows.iter().map(wire_entry).collect();
        Ok(json!({"entries": entries, "complete": true}))
    }

    fn stat(&self, ctx: &Ctx<'_>, params: &Params) -> Done<Value> {
        let place = Self::place_param(params, "place")?;
        let (_, target) = self.target(ctx, &place)?;
        let entry = match target {
            Target::Device => folder_entry(&place.device),
            Target::Storage(store) => folder_entry(&store.word),
            Target::Entry { obj, .. } => {
                let name = place.name().unwrap_or(&obj.name).to_owned();
                wire_entry(&Shown {
                    obj,
                    name,
                    shared: false,
                })
            }
        };
        Ok(json!({"entry": entry}))
    }

    fn read(&self, ctx: &Ctx<'_>, params: &Params) -> Done<Value> {
        let place = Self::place_param(params, "place")?;
        let offset = params.get("offset").and_then(Value::as_u64).unwrap_or(0);
        let length = params
            .get("length")
            .and_then(Value::as_u64)
            .map_or(CHUNK, |n| usize::try_from(n).unwrap_or(CHUNK).min(CHUNK));
        let (open, target) = self.target(ctx, &place)?;
        let Target::Entry { store, obj } = target else {
            return Err(Fault::Rpc(RpcError::new(
                ErrorKind::IsADirectory,
                "It is a folder",
            )));
        };
        if obj.folder {
            return Err(Fault::Rpc(RpcError::new(
                ErrorKind::IsADirectory,
                "It is a folder",
            )));
        }
        if offset >= obj.size {
            return Ok(json!({"data": "", "eof": true}));
        }
        let want = u32::try_from((obj.size - offset).min(length as u64)).unwrap_or(u32::MAX);
        let (id, handle) = (store.store.id, obj.handle);
        if open.phone.caps().ranged_read {
            match self.call(ctx, &open, &|_| String::new(), move |p, m| {
                p.read_range(id, handle, offset, want, m)
            }) {
                Ok(data) => {
                    let eof = offset + data.len() as u64 >= obj.size || data.is_empty();
                    return Ok(json!({"data": base64::encode(&data), "eof": eof}));
                }
                Err(Fault::Kind(Kind::Unsupported)) => {}
                Err(Fault::Stop(stop)) => {
                    return Err(Fault::Rpc(stop_error(stop, lines::READING_STOPPED)));
                }
                Err(other) => return Err(other),
            }
        }
        self.read_spooled(ctx, &open, &store, &obj, offset, length)
    }

    /// A range of a file of a phone that reads no ranges: from the copy
    /// in the spool, fetched once.
    fn read_spooled(
        &self,
        ctx: &Ctx<'_>,
        open: &Arc<Open>,
        store: &StoreWord,
        obj: &Obj,
        offset: u64,
        length: usize,
    ) -> Done<Value> {
        let spool = self.spool();
        let key = (open.key, store.store.id, obj.handle);
        match spool.copy(key, obj.size).map_err(failed)? {
            spool::Copy::Ready => {}
            spool::Copy::Fill(mut file) => {
                let (id, handle, size, name) =
                    (store.store.id, obj.handle, obj.size, obj.name.clone());
                let fetched = self.call(
                    ctx,
                    open,
                    &move |n| lines::fetching(&name, n, size),
                    move |p, m| p.download(id, handle, &mut file, m),
                );
                match fetched {
                    Ok(n) if n == size => spool.filled(key),
                    Ok(_) => {
                        spool.unfilled(key);
                        return refuse(lines::NOT_UNDERSTOOD);
                    }
                    Err(fault) => {
                        spool.unfilled(key);
                        return Err(match fault {
                            Fault::Stop(stop) => {
                                Fault::Rpc(stop_error(stop, lines::READING_STOPPED))
                            }
                            other => other,
                        });
                    }
                }
            }
        }
        let read = spool.read(key, offset, length);
        spool.done_reading(key);
        let (data, eof) = read.map_err(failed)?;
        Ok(json!({"data": base64::encode(&data), "eof": eof}))
    }

    // ----- Writing -----

    /// The folder's rows and what a name finds in them, for a change.
    fn for_change(
        &self,
        ctx: &Ctx<'_>,
        open: &Arc<Open>,
        store: &StoreWord,
        folder: &[String],
        name: &str,
    ) -> Done<(Option<u64>, Vec<Shown>, ForChange)> {
        let mut handle = None;
        let rows = self.with_folder(ctx, open, store, folder, |h| {
            handle = h;
            self.rows(ctx, open, store, folder, h)
        })?;
        let found = names::for_change(&rows, name);
        Ok((handle, rows, found))
    }

    fn writable(open: &Open, store: &StoreWord) -> Done<()> {
        if !store.store.writable {
            return Err(Fault::Kind(Kind::Refused));
        }
        if !open.phone.caps().upload {
            return refuse(lines::UNSUPPORTED);
        }
        Ok(())
    }

    fn file_place(place: &MtpPlace) -> Done<String> {
        let name = place
            .name()
            .ok_or_else(|| RpcError::new(ErrorKind::InvalidParams, lines::BAD_PLACE))?;
        if let Some(words) = names::refused(name) {
            return refuse(words);
        }
        Ok(name.to_owned())
    }

    fn write_begin(&self, ctx: &Ctx<'_>, params: &Params) -> Done<Value> {
        let place = Self::place_param(params, "place")?;
        let name = Self::file_place(&place)?;
        let overwrite = params.get("conflict").and_then(Value::as_str) == Some("overwrite");
        let open = self.phone(ctx, &place.device)?;
        let word = place.storage.clone().unwrap_or_default();
        let store = self.store(ctx, &open, &word)?;
        Self::writable(&open, &store)?;
        let folder = &place.path[..place.path.len() - 1];
        let (_, rows, found) = self.for_change(ctx, &open, &store, folder, &name)?;
        match found {
            ForChange::Shared => return refuse(lines::SHARED_NAME),
            ForChange::One(obj) if obj.folder => {
                return Err(Fault::Rpc(RpcError::new(
                    ErrorKind::IsADirectory,
                    "It is a folder",
                )));
            }
            ForChange::One(_) if !overwrite => return Err(Fault::Kind(Kind::Exists)),
            ForChange::One(_) => {
                if !open.phone.caps().rename {
                    return refuse(lines::CANNOT_REPLACE);
                }
                Self::replace_names_free(&rows, &name)?;
            }
            ForChange::Free => {}
        }
        let id = format!("w{}", self.next_write.fetch_add(1, Ordering::SeqCst));
        self.spool().begin_upload(&id).map_err(failed)?;
        self.writes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id.clone(), Writing { place, overwrite });
        Ok(json!({"write_id": id, "offset": 0}))
    }

    /// The two temporary names of a replace are free, and fit.
    fn replace_names_free(rows: &[Shown], name: &str) -> Done<()> {
        for temp in [format!("{name}{NEW_SUFFIX}"), format!("{name}{OLD_SUFFIX}")] {
            if names::refused(&temp).is_some() {
                return refuse(lines::NAME_TOO_LONG);
            }
            if names::for_change(rows, &temp) != ForChange::Free {
                return refuse(lines::REPLACE_LEFTOVER);
            }
        }
        Ok(())
    }

    fn write_chunk(&self, params: &Params) -> Done<Value> {
        let id = params
            .get("write_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let offset = params
            .get("offset")
            .and_then(Value::as_u64)
            .unwrap_or(u64::MAX);
        let data = params
            .get("data")
            .and_then(Value::as_str)
            .and_then(base64::decode)
            .ok_or_else(|| RpcError::new(ErrorKind::InvalidParams, lines::OUT_OF_ORDER))?;
        let spool = self.spool();
        if let Err(words) = spool.append(&id, offset, &data) {
            self.writes
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&id);
            return refuse(words);
        }
        Ok(json!({}))
    }

    fn write_end(&self, ctx: &Ctx<'_>, params: &Params) -> Done<Value> {
        let id = params
            .get("write_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let commit = params
            .get("commit")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let writing = self
            .writes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        let spool = self.spool();
        let Some(writing) = writing else {
            spool.end_upload(&id);
            return if commit {
                refuse(lines::OUT_OF_ORDER)
            } else {
                Ok(json!({}))
            };
        };
        if !commit {
            // Nothing was sent: the file lived in the spool alone.
            spool.end_upload(&id);
            return Ok(json!({}));
        }
        let sent = self.send(ctx, &id, &writing);
        spool.end_upload(&id);
        sent.map(|()| json!({}))
    }

    /// Sends a spooled upload to the phone: a new file, or a replace in
    /// the lead's order (ruling 9).
    fn send(&self, ctx: &Ctx<'_>, id: &str, writing: &Writing) -> Done<()> {
        let place = &writing.place;
        let name = Self::file_place(place)?;
        let open = self.phone(ctx, &place.device)?;
        let store = self.store(ctx, &open, place.storage.as_deref().unwrap_or_default())?;
        Self::writable(&open, &store)?;
        let folder = &place.path[..place.path.len() - 1];
        let (parent, rows, found) = self.for_change(ctx, &open, &store, folder, &name)?;
        match found {
            ForChange::Shared => refuse(lines::SHARED_NAME),
            ForChange::One(obj) if obj.folder => Err(Fault::Rpc(RpcError::new(
                ErrorKind::IsADirectory,
                "It is a folder",
            ))),
            ForChange::One(_) if !writing.overwrite => Err(Fault::Kind(Kind::Exists)),
            ForChange::One(old) => {
                if !open.phone.caps().rename {
                    return refuse(lines::CANNOT_REPLACE);
                }
                Self::replace_names_free(&rows, &name)?;
                self.replace(ctx, &open, &store, folder, parent, id, &name, &old)
            }
            ForChange::Free => {
                let handle = match self.upload(ctx, &open, &store, parent, id, &name) {
                    Ok(handle) => handle,
                    Err(Upload::Words(error)) => return Err(Fault::Rpc(error)),
                    Err(Upload::Stopped {
                        partial,
                        cancelled,
                        kind,
                    }) => {
                        return Err(self.clean_upload(
                            ctx, &open, &store, &name, partial, cancelled, kind, None,
                        ));
                    }
                };
                let mut path = folder.to_vec();
                path.push(name.clone());
                // The file is on the phone: its check goes out whatever
                // the host's cancel.
                let fresh = Cancel::new();
                let after = ctx.again(&fresh);
                let ctx = &after;
                match self.size_check(ctx, &open, &store, handle, id) {
                    Ok(true) => {
                        Self::remember_one(&open, &store, &path, handle);
                        Ok(())
                    }
                    Ok(false) => {
                        let h = handle;
                        let sid = store.store.id;
                        match self.call(ctx, &open, &|_| String::new(), move |p, m| {
                            p.delete(sid, h, m)
                        }) {
                            Ok(()) => refuse(lines::WRONG_SIZE),
                            Err(Fault::Stop(_)) => refuse(&lines::upload_not_confirmed(&name)),
                            Err(_) => refuse(&lines::partial_left(&name)),
                        }
                    }
                    Err(_) => {
                        Self::forget(&open, &store, &path);
                        Err(Fault::Rpc(RpcError::new(
                            ErrorKind::TimedOut,
                            lines::upload_not_confirmed(&name),
                        )))
                    }
                }
            }
        }
    }

    fn remember_one(open: &Open, store: &StoreWord, path: &[String], handle: u64) {
        open.handles
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(cache_key(store, path), handle);
    }

    /// Sends the spooled file under `name`; its handle.
    fn upload(
        &self,
        ctx: &Ctx<'_>,
        open: &Arc<Open>,
        store: &StoreWord,
        parent: Option<u64>,
        id: &str,
        name: &str,
    ) -> Result<u64, Upload> {
        let (reader, size) = self
            .spool()
            .upload_reader(id)
            .map_err(|w| Upload::Words(failed(w)))?;
        let sid = store.store.id;
        let shown = name.to_owned();
        let target = name.to_owned();
        let phone = Arc::clone(&open.phone);
        let answer = calls::run(
            &open.gate,
            self.config.limits,
            ctx.cancel,
            &ctx.tell,
            &move |n| lines::sending(&shown, n, size),
            move |m| phone.upload(sid, parent, &target, size, Box::new(reader), m),
        );
        match answer {
            Ok(Ok(handle)) => Ok(handle),
            Ok(Err(UploadFailure { kind, partial })) => {
                log(ctx.peer, kind);
                if kind.is_lost() {
                    self.lose(ctx.peer, open, lines::LOST_UNPLUGGED);
                }
                Err(Upload::Stopped {
                    partial,
                    cancelled: kind == Kind::Cancelled || ctx.cancel.is_cancelled(),
                    kind: Some(kind),
                })
            }
            Err(Stop::Still) => Err(Upload::Stopped {
                partial: None,
                cancelled: false,
                kind: None,
            }),
            Err(stop) => Err(Upload::Words(stop_error(stop, lines::TRY_AGAIN))),
        }
    }

    /// Whether the phone holds the file at its full size.
    fn size_check(
        &self,
        ctx: &Ctx<'_>,
        open: &Arc<Open>,
        store: &StoreWord,
        handle: u64,
        id: &str,
    ) -> Done<bool> {
        let (_, size) = self.spool().upload_reader(id).map_err(failed)?;
        let sid = store.store.id;
        let obj = self.call(ctx, open, &|_| String::new(), move |p, m| {
            p.object(sid, handle, m)
        })?;
        Ok(obj.size == size)
    }

    /// What an upload that did not finish leaves, said in words; a still
    /// upload gets no cleanup call at all (ruling 13). `replace` is the
    /// old file's name when this was a replace's first step.
    #[allow(clippy::too_many_arguments)]
    fn clean_upload(
        &self,
        ctx: &Ctx<'_>,
        open: &Arc<Open>,
        store: &StoreWord,
        name: &str,
        partial: Option<u64>,
        cancelled: bool,
        kind: Option<Kind>,
        replace: Option<&str>,
    ) -> Fault {
        let Some(kind) = kind else {
            // The time limit: nothing more goes to the phone.
            let words = match replace {
                Some(old) => lines::replace_not_confirmed(&[old, name]),
                None => lines::upload_not_confirmed(name),
            };
            return Fault::Rpc(RpcError::new(ErrorKind::TimedOut, words));
        };
        let removed = match partial {
            None => None,
            Some(_) if kind.is_lost() => Some(Err(false)),
            Some(handle) => {
                let sid = store.store.id;
                // The removal goes out even after the host cancelled.
                let fresh = Cancel::new();
                let after = ctx.again(&fresh);
                Some(
                    match self.call(&after, open, &|_| String::new(), move |p, m| {
                        p.delete(sid, handle, m)
                    }) {
                        Ok(()) => Ok(()),
                        Err(Fault::Stop(Stop::Still)) => Err(true),
                        Err(_) => Err(false),
                    },
                )
            }
        };
        let words = match (removed, replace) {
            (None, Some(_)) => lines::REPLACE_STOPPED.to_owned(),
            (None, None) if cancelled => return Fault::Rpc(cancelled_error()),
            (None, None) => return Fault::Rpc(kind_error(kind)),
            (Some(Ok(())), Some(_)) => lines::REPLACE_STOPPED.to_owned(),
            (Some(Ok(())), None) if cancelled => lines::UPLOAD_CANCELLED_REMOVED.to_owned(),
            (Some(Ok(())), None) => lines::UPLOAD_STOPPED_REMOVED.to_owned(),
            (Some(Err(true)), _) => lines::upload_not_confirmed(name),
            (Some(Err(false)), Some(_)) => lines::replace_stopped_left(name),
            (Some(Err(false)), None) => lines::partial_left(name),
        };
        if cancelled {
            announce(ctx.peer, &words);
            return Fault::Rpc(cancelled_error());
        }
        Fault::Rpc(failed(&words))
    }

    /// A replace in the lead's order (ruling 9): upload the new file under
    /// a temporary name; check its size; rename the old file aside; rename
    /// the new file into place; only then remove the old one. At no step
    /// is the old file gone while the new one is not under its name; after
    /// a time limit nothing more is sent.
    #[allow(clippy::too_many_arguments)]
    fn replace(
        &self,
        ctx: &Ctx<'_>,
        open: &Arc<Open>,
        store: &StoreWord,
        folder: &[String],
        parent: Option<u64>,
        id: &str,
        name: &str,
        old: &Obj,
    ) -> Done<()> {
        let temp = format!("{name}{NEW_SUFFIX}");
        let aside = format!("{name}{OLD_SUFFIX}");
        let sid = store.store.id;
        let path_of = |n: &str| {
            let mut path = folder.to_vec();
            path.push(n.to_owned());
            path
        };
        let forget_all = || {
            for n in [name, &temp, &aside] {
                Self::forget(open, store, &path_of(n));
            }
        };
        let not_confirmed = |names: &[&str]| {
            forget_all();
            Err(Fault::Rpc(RpcError::new(
                ErrorKind::TimedOut,
                lines::replace_not_confirmed(names),
            )))
        };
        // 1. The new file under its temporary name.
        let new = match self.upload(ctx, open, store, parent, id, &temp) {
            Ok(handle) => handle,
            Err(Upload::Words(error)) => return Err(Fault::Rpc(error)),
            Err(Upload::Stopped {
                partial,
                cancelled,
                kind,
            }) => {
                if kind.is_none() {
                    forget_all();
                }
                return Err(self.clean_upload(
                    ctx,
                    open,
                    store,
                    &temp,
                    partial,
                    cancelled,
                    kind,
                    Some(name),
                ));
            }
        };
        // Once the new file is on the phone the replace is finished, or
        // undone, whatever the host's cancel: stopping halfway would leave
        // two names for one file.
        let fresh = Cancel::new();
        let after = ctx.again(&fresh);
        let ctx = &after;
        // Removes the new file by its handle after an error; the words say
        // what is left.
        let drop_new = |left_words: String| -> Done<()> {
            match self.call(ctx, open, &|_| String::new(), move |p, m| {
                p.delete(sid, new, m)
            }) {
                Ok(()) => refuse(lines::REPLACE_STOPPED),
                Err(Fault::Stop(Stop::Still)) => not_confirmed(&[name, &temp]),
                Err(_) => refuse(&left_words),
            }
        };
        // 2. Its size.
        match self.size_check(ctx, open, store, new, id) {
            Ok(true) => {}
            Ok(false) => return drop_new(lines::replace_stopped_left(&temp)),
            Err(Fault::Stop(Stop::Still)) => return not_confirmed(&[name, &temp]),
            Err(_) => return drop_new(lines::replace_stopped_left(&temp)),
        }
        // The names are looked at again just before they are used.
        let rows = match self.rows(ctx, open, store, folder, parent) {
            Ok(rows) => rows,
            Err(Fault::Stop(Stop::Still)) => return not_confirmed(&[name, &temp]),
            Err(_) => return drop_new(lines::replace_stopped_left(&temp)),
        };
        if names::for_change(&rows, name) != ForChange::One(old.clone()) {
            return drop_new(lines::replace_stopped_left(&temp));
        }
        if names::for_change(&rows, &aside) != ForChange::Free {
            return drop_new(lines::replace_stopped_left(&temp));
        }
        // 3. The old file aside.
        let old_handle = old.handle;
        let aside_name = aside.clone();
        match self.call(ctx, open, &|_| String::new(), move |p, m| {
            p.rename(sid, old_handle, &aside_name, m)
        }) {
            Ok(()) => {}
            Err(Fault::Stop(Stop::Still)) => return not_confirmed(&[name, &aside, &temp]),
            Err(Fault::Kind(kind)) if kind.is_lost() => {
                return refuse(&lines::replace_stopped_left(&temp));
            }
            Err(_) => return drop_new(lines::replace_stopped_left(&temp)),
        }
        // 4. The new file into place. Between the two renames the final
        // name is empty by design: the old file is whole under its aside
        // name.
        let final_name = name.to_owned();
        match self.call_mid_replace(ctx, open, &[&aside, &temp], move |p, m| {
            p.rename(sid, new, &final_name, m)
        }) {
            Ok(()) => {}
            Err(Fault::Stop(Stop::Still)) => return not_confirmed(&[&aside, &temp, name]),
            Err(Fault::Kind(kind)) if kind.is_lost() => {
                forget_all();
                return refuse(&lines::lost_mid_replace(&[&aside, &temp]));
            }
            Err(_) => {
                // The old file goes back under its own name.
                let back = name.to_owned();
                return match self.call_mid_replace(ctx, open, &[&aside, &temp], move |p, m| {
                    p.rename(sid, old_handle, &back, m)
                }) {
                    Ok(()) => drop_new(lines::replace_stopped_left(&temp)),
                    Err(Fault::Stop(Stop::Still)) => not_confirmed(&[&aside, &temp, name]),
                    Err(_) => {
                        forget_all();
                        refuse(&lines::replace_both_kept(&aside, &temp))
                    }
                };
            }
        }
        forget_all();
        Self::remember_one(open, store, &path_of(name), new);
        // 5. Only now the old file.
        match self.call(ctx, open, &|_| String::new(), move |p, m| {
            p.delete(sid, old_handle, m)
        }) {
            Ok(()) => {}
            Err(Fault::Stop(Stop::Still)) => {
                announce(ctx.peer, &lines::replaced_old_may_stay(&aside));
            }
            Err(_) => announce(ctx.peer, &lines::replaced_old_left(&aside)),
        }
        Ok(())
    }

    /// A call between the two renames of a replace: a phone lost there is
    /// told with both temporary names.
    fn call_mid_replace<R: Send + 'static>(
        &self,
        ctx: &Ctx<'_>,
        open: &Arc<Open>,
        kept: &[&str],
        work: impl FnOnce(&dyn Phone, &Motion) -> Result<R, Kind> + Send + 'static,
    ) -> Done<R> {
        let phone = Arc::clone(&open.phone);
        match calls::run(
            &open.gate,
            self.config.limits,
            ctx.cancel,
            &ctx.tell,
            &|_| String::new(),
            move |m| work(phone.as_ref(), m),
        ) {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(kind)) => {
                log(ctx.peer, kind);
                if kind.is_lost() {
                    self.lose(ctx.peer, open, &lines::lost_mid_replace(kept));
                }
                Err(Fault::Kind(kind))
            }
            Err(stop) => Err(Fault::Stop(stop)),
        }
    }

    fn create_dir(&self, ctx: &Ctx<'_>, params: &Params) -> Done<Value> {
        let place = Self::place_param(params, "place")?;
        let name = Self::file_place(&place)?;
        let open = self.phone(ctx, &place.device)?;
        let store = self.store(ctx, &open, place.storage.as_deref().unwrap_or_default())?;
        Self::writable(&open, &store)?;
        let folder = &place.path[..place.path.len() - 1];
        let (parent, _, found) = self.for_change(ctx, &open, &store, folder, &name)?;
        match found {
            ForChange::Free => {}
            ForChange::Shared => return refuse(lines::SHARED_NAME),
            ForChange::One(_) => return Err(Fault::Kind(Kind::Exists)),
        }
        let sid = store.store.id;
        let new = name.clone();
        match self.call(ctx, &open, &|_| String::new(), move |p, m| {
            p.create_folder(sid, parent, &new, m)
        }) {
            Ok(handle) => {
                Self::remember_one(&open, &store, &place.path, handle);
                Ok(json!({}))
            }
            Err(Fault::Stop(Stop::Still)) => Err(Fault::Rpc(RpcError::new(
                ErrorKind::TimedOut,
                lines::FOLDER_MAY_APPEAR,
            ))),
            Err(other) => Err(other),
        }
    }

    fn rename(&self, ctx: &Ctx<'_>, params: &Params) -> Done<Value> {
        let from = Self::place_param(params, "from")?;
        let to = Self::place_param(params, "to")?;
        let old = Self::file_place(&from)?;
        let new = Self::file_place(&to)?;
        if from.device != to.device || from.storage != to.storage || from.parent() != to.parent() {
            // Nothing here moves between folders: the engine copies and
            // removes with its own steps instead.
            return Err(Fault::Rpc(RpcError::new(ErrorKind::Unsupported, "")));
        }
        let open = self.phone(ctx, &from.device)?;
        let store = self.store(ctx, &open, from.storage.as_deref().unwrap_or_default())?;
        if !store.store.writable {
            return Err(Fault::Kind(Kind::Refused));
        }
        if !open.phone.caps().rename {
            return Err(Fault::Rpc(RpcError::new(
                ErrorKind::Unsupported,
                lines::CANNOT_RENAME,
            )));
        }
        let folder = &from.path[..from.path.len() - 1];
        let (_, rows, found) = self.for_change(ctx, &open, &store, folder, &old)?;
        let obj = match found {
            ForChange::One(obj) => obj,
            ForChange::Shared => return refuse(lines::SHARED_NAME),
            ForChange::Free => return Err(Fault::Kind(Kind::NotFound)),
        };
        match names::for_change(&rows, &new) {
            ForChange::Free => {}
            ForChange::One(other) if other.handle == obj.handle => {}
            ForChange::One(_) => return Err(Fault::Kind(Kind::Exists)),
            ForChange::Shared => return refuse(lines::SHARED_NAME),
        }
        let sid = store.store.id;
        let handle = obj.handle;
        let to_name = new.clone();
        let renamed = self.call(ctx, &open, &|_| String::new(), move |p, m| {
            p.rename(sid, handle, &to_name, m)
        });
        Self::forget(&open, &store, &from.path);
        Self::forget(&open, &store, &to.path);
        match renamed {
            Ok(()) => {
                Self::remember_one(&open, &store, &to.path, handle);
                Ok(json!({}))
            }
            Err(Fault::Stop(Stop::Still)) => Err(Fault::Rpc(RpcError::new(
                ErrorKind::TimedOut,
                lines::RENAME_MAY_FINISH,
            ))),
            Err(other) => Err(other),
        }
    }

    fn remove(&self, ctx: &Ctx<'_>, params: &Params) -> Done<Value> {
        let place = Self::place_param(params, "place")?;
        let name = Self::file_place(&place)?;
        let open = self.phone(ctx, &place.device)?;
        let store = self.store(ctx, &open, place.storage.as_deref().unwrap_or_default())?;
        if !store.store.writable {
            return Err(Fault::Kind(Kind::Refused));
        }
        if !open.phone.caps().delete {
            return refuse(lines::UNSUPPORTED);
        }
        let folder = &place.path[..place.path.len() - 1];
        let (_, _, found) = self.for_change(ctx, &open, &store, folder, &name)?;
        let obj = match found {
            ForChange::One(obj) => obj,
            ForChange::Shared => return refuse(lines::SHARED_NAME),
            ForChange::Free => return Err(Fault::Kind(Kind::NotFound)),
        };
        if obj.folder {
            // A folder that is not empty is answered not-empty: the engine
            // empties it with its own steps. Never a recursive delete.
            let inside = self.rows(ctx, &open, &store, &place.path, Some(obj.handle))?;
            if !inside.is_empty() {
                return Err(Fault::Rpc(RpcError::new(
                    ErrorKind::NotEmpty,
                    "The folder is not empty",
                )));
            }
        }
        let sid = store.store.id;
        let handle = obj.handle;
        let deleted = self.call(ctx, &open, &|_| String::new(), move |p, m| {
            p.delete(sid, handle, m)
        });
        Self::forget(&open, &store, &place.path);
        match deleted {
            Ok(()) => Ok(json!({})),
            Err(Fault::Stop(Stop::Still)) => Err(Fault::Rpc(RpcError::new(
                ErrorKind::TimedOut,
                lines::DELETE_MAY_FINISH,
            ))),
            Err(other) => Err(other),
        }
    }
}

/// An upload that did not give a handle.
enum Upload {
    /// Refused or stopped before anything was sent, in words.
    Words(RpcError),
    /// Stopped while sending: what the phone may keep. `kind` is `None`
    /// after the time limit.
    Stopped {
        partial: Option<u64>,
        cancelled: bool,
        kind: Option<Kind>,
    },
}

fn cancelled_error() -> RpcError {
    cancelled()
}

/// The protocol's error for a call that was not answered.
fn stop_error(stop: Stop, still: &str) -> RpcError {
    match stop {
        Stop::Busy => failed(lines::BUSY),
        Stop::Still => RpcError::new(ErrorKind::TimedOut, still),
        Stop::Cancelled => cancelled(),
        Stop::Lost => failed(lines::UNREACHABLE),
    }
}

/// Tells the owner one line, the host adding the plugin's name.
fn announce(peer: &Arc<Peer>, text: &str) {
    let mut params = Params::new();
    params.insert("text".into(), json!(text));
    params.insert("importance".into(), json!("warning"));
    peer.notify(methods::UI_ANNOUNCE, params);
}

/// The plugin's debug log: the kind of a phone's error and nothing else,
/// so no serial number and none of the crate's own text is ever in it.
fn log(peer: &Arc<Peer>, kind: Kind) {
    let mut params = Params::new();
    params.insert("level".into(), json!("debug"));
    params.insert(
        "message".into(),
        json!(format!("phone call ended: {}", kind.log_name())),
    );
    peer.notify(methods::LOG, params);
}

fn cache_key(store: &StoreWord, path: &[String]) -> String {
    let mut key = store.store.id.to_string();
    for part in path {
        key.push('/');
        key.push_str(part);
    }
    key
}

/// The storages' words: each from its own name, and two of one name told
/// apart by a tag from the storage's id, never by their order.
fn store_words(stores: &[Store]) -> Vec<StoreWord> {
    let bares: Vec<String> = stores.iter().map(|s| word_of(&s.name)).collect();
    stores
        .iter()
        .enumerate()
        .map(|(i, store)| {
            let bare = bares[i].clone();
            let several = bares.iter().filter(|b| **b == bare).count() > 1;
            let word = if several {
                tagged(&bare, tag_of(&store.id.to_le_bytes()))
            } else {
                bare.clone()
            };
            StoreWord {
                store: store.clone(),
                word,
                bare,
            }
        })
        .collect()
}

fn folder_entry(name: &str) -> WireEntry {
    WireEntry {
        name: name.to_owned(),
        name_raw: None,
        place: None,
        kind: EntryKind::Folder,
        size: None,
        modified: None,
        mode: None,
        attributes: Vec::new(),
        owner: None,
        link_target: None,
        mime: None,
        revision: None,
        extra: std::collections::BTreeMap::new(),
    }
}

fn wire_entry(row: &Shown) -> WireEntry {
    let mut entry = folder_entry(&row.name);
    if !row.obj.folder {
        entry.kind = EntryKind::File;
        entry.size = Some(row.obj.size);
    }
    entry.modified = row
        .obj
        .modified
        .map(|secs| format_time(Timestamp::from_unix(secs, 0)));
    if row.shared {
        entry
            .extra
            .insert(lines::ABOUT.to_owned(), lines::SHARED_NAME.to_owned());
    }
    entry
}
