//! The plugin's answers to the host: `initialize`, and nothing else yet.
//!
//! A skeleton from alpha 6's contract step (the plan's commit 3): the
//! handshake names the plugin and offers no provider and no command, and
//! every other request is answered -32601, so the conformance suite
//! passes until lane MT declares the `mtp` places.

use std::sync::Arc;

use diroxide_plugins::protocol::{ErrorKind, PROTOCOL, Params, RpcError};
use diroxide_plugins::session::{
    InitializeParams, InitializeResult, Peer as Who, PluginCapabilities,
};
use serde_json::Value;

use crate::rpc::{Cancel, Handler, Peer, WORKERS};

/// The plugin's name, as its manifest says and every line it causes ends
/// with.
pub const NAME: &str = "Phones";

/// The plugin.
#[derive(Debug, Default)]
pub struct Plugin;

impl Plugin {
    /// A plugin that has not been initialized.
    pub fn new() -> Arc<Self> {
        Arc::new(Self)
    }
}

impl Handler for Plugin {
    fn initialize(&self, _params: &InitializeParams) -> InitializeResult {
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
        _peer: &Arc<Peer>,
        method: &str,
        params: Params,
        cancel: &Cancel,
    ) -> Result<Value, RpcError> {
        cancel.check()?;
        let _ = params;
        Err(RpcError::new(
            ErrorKind::MethodNotFound,
            format!("no method {method}"),
        ))
    }
}
