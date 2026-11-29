//! `diro-mtp`: the phone plugin, which the host starts and speaks to over
//! standard input and output. The one place the real source of phones is
//! built.

use std::io;
use std::process::ExitCode;
use std::sync::Arc;

use diro_mtp::plugin::{Plugin, Setup};
use diro_mtp::real::RealSource;
use diro_mtp::rpc;

fn main() -> ExitCode {
    let plugin = Plugin::new(Setup::with_source(Arc::new(RealSource::new())));
    let code = rpc::serve(io::stdin().lock(), Box::new(io::stdout()), plugin);
    ExitCode::from(u8::try_from(code).unwrap_or(1))
}
