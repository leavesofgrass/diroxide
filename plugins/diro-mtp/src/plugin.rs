//! The plugin's answers to the host: `initialize`, the `provider/*`
//! methods of the `mtp` places ([`crate::provider`]), `provider/disconnect`
//! and `shutdown`.
//!
//! - `initialize` takes the host's spool folder (only an absolute path
//!   that is a folder counts), removes the plugin's own leftovers there
//!   from an earlier run, and starts the sweeper that removes a copy
//!   nothing has read for the idle time.
//! - `shutdown` stops the sweeper, closes every phone and removes what the
//!   spool holds.
//! - The source of phones is given by the caller: the program's `main`
//!   gives the real one, every test a fake or a virtual one.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use diroxide_plugins::protocol::{ErrorKind, PROTOCOL, Params, RpcError, methods};
use diroxide_plugins::session::{
    InitializeParams, InitializeResult, Peer as Who, PluginCapabilities,
};
use serde_json::Value;

use crate::phone::Source;
use crate::provider::{Config, Phones};
use crate::rpc::{Cancel, Handler, Peer, WORKERS};
use crate::spool::{FreeSpace, SPOOL_IDLE, Spool, local_free};

/// The plugin's name, as its manifest says and every line it causes ends
/// with.
pub const NAME: &str = "Phones";

/// How the plugin is set up: its phones, its limits, the free space of
/// its spool's volume, and the spool's idle time.
pub struct Setup {
    /// Where phones come from.
    pub source: Arc<dyn Source>,
    /// The limits on each call.
    pub config: Config,
    /// Reads the spool volume's free space.
    pub free: FreeSpace,
    /// How long an unread copy stays.
    pub idle: Duration,
}

impl Setup {
    /// The shipped setup over a source: the built limits, the local free
    /// space, [`SPOOL_IDLE`].
    pub fn with_source(source: Arc<dyn Source>) -> Self {
        Self {
            source,
            config: Config::default(),
            free: Arc::new(local_free),
            idle: SPOOL_IDLE,
        }
    }
}

/// The plugin.
pub struct Plugin {
    phones: Arc<Phones>,
    free: FreeSpace,
    idle: Duration,
    stop: Arc<AtomicBool>,
    sweeper: Mutex<Option<JoinHandle<()>>>,
}

impl std::fmt::Debug for Plugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Plugin").finish_non_exhaustive()
    }
}

impl Plugin {
    /// A plugin that has not been initialized.
    pub fn new(setup: Setup) -> Arc<Self> {
        Arc::new(Self {
            phones: Arc::new(Phones::new(setup.source, setup.config)),
            free: setup.free,
            idle: setup.idle,
            stop: Arc::new(AtomicBool::new(false)),
            sweeper: Mutex::new(None),
        })
    }

    /// The provider, for the tests.
    pub fn phones(&self) -> &Arc<Phones> {
        &self.phones
    }

    /// Takes the spool folder the host named, removes the plugin's own
    /// leftovers there, and starts the sweeper; what `initialize` does.
    pub fn use_spool(&self, folder: &str) -> usize {
        let spool = Arc::new(Spool::new(folder, Arc::clone(&self.free), self.idle));
        let removed = spool.remove_leftovers();
        let every = spool.sweep_every();
        let has_dir = spool.dir().is_some();
        self.phones.set_spool(spool);
        if has_dir {
            let weak: Weak<Phones> = Arc::downgrade(&self.phones);
            let stop = Arc::clone(&self.stop);
            let sweeper = thread::Builder::new()
                .name("spool-sweeper".into())
                .spawn(move || {
                    while !stop.load(Ordering::SeqCst) {
                        thread::sleep(every);
                        match weak.upgrade() {
                            Some(phones) => phones.spool().sweep(),
                            None => return,
                        }
                    }
                });
            if let Ok(sweeper) = sweeper {
                *self.sweeper.lock().unwrap_or_else(PoisonError::into_inner) = Some(sweeper);
            }
        }
        removed
    }
}

impl Handler for Plugin {
    fn initialize(&self, params: &InitializeParams) -> InitializeResult {
        self.use_spool(&params.dirs.spool);
        InitializeResult {
            protocol: PROTOCOL,
            plugin: Who {
                name: NAME.to_owned(),
                version: env!("CARGO_PKG_VERSION").to_owned(),
            },
            plugin_capabilities: PluginCapabilities {
                concurrency: u32::try_from(WORKERS).ok(),
                ..PluginCapabilities::default()
            },
            warnings: Vec::new(),
        }
    }

    fn request(
        &self,
        peer: &Arc<Peer>,
        method: &str,
        params: Params,
        cancel: &Cancel,
    ) -> Result<Value, RpcError> {
        cancel.check()?;
        if method.starts_with("provider/") {
            return self.phones.request(peer, method, &params, cancel);
        }
        Err(RpcError::new(
            ErrorKind::MethodNotFound,
            format!("no method {method}"),
        ))
    }

    fn notification(&self, _peer: &Arc<Peer>, method: &str, params: Params) {
        if method == methods::PROVIDER_DISCONNECT {
            self.phones.disconnect(&params);
        }
    }

    fn shutdown(&self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(sweeper) = self
            .sweeper
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
        {
            let _ = sweeper.join();
        }
        self.phones.close_all();
    }
}
