//! The CLI's integration tests' one way to `diro`'s app and runtime (lane
//! NW2): `diroxide_cli::open::build_on`, then the runtime's four doors to
//! the system (the opener, the launcher, Open with and the Security
//! dialog) closed by `diroxide_app::test_doors::quiet`, components fetched
//! from no public address, and helper programs run by a runner that finds
//! none. A reached door fails the test in words and starts nothing.
//!
//! The source check in `xtask` (`quiet_tests.rs`) allows `build_on` and
//! `build_for` in this file only.

use std::sync::Arc;

use diroxide_app::{App, Runtime};
use diroxide_cli::{CliError, OpenOptions};
use diroxide_config::Paths;
use diroxide_core::Place;
use diroxide_vfs::Registry;

/// The app and runtime as `diro` builds them over `registry`, with the
/// runtime's doors to the system closed for the test on this thread.
pub fn quiet_build(
    options: &OpenOptions,
    paths: Option<&Paths>,
    here: &Place,
    registry: Arc<Registry>,
) -> Result<(App, Runtime), CliError> {
    let (app, runtime) = diroxide_cli::open::build_on(options, paths, here, registry)?;
    Ok((app, diroxide_app::test_doors::quiet(runtime)))
}
