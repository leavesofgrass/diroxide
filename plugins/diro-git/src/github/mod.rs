//! The GitHub half of the git plugin (plan section 5.16; alpha 6, lane
//! GH): the GitHub CLI found and its sign-in read once, gists posted and
//! listed, new repositories made from a folder or from marked entries, and
//! the read-only `github:` place.
//!
//! The rules this half keeps, above everything else:
//!
//! - **gh's own sign-in.** Every call goes to the `gh` program through the
//!   host's `tools/run` ([`gh`]); the plugin makes no network call of its
//!   own, never asks for, sees, stores, prints or logs a token, and passes
//!   nothing secret on a command line. The account's name is never written
//!   to a file or a log.
//! - **Nothing changes on GitHub unasked.** Posting a gist, making a
//!   repository and deleting a gist each wait behind a question that
//!   starts on No and says what changes and where in its first 40 cells.
//! - **gh's own words.** A failure of gh is said after the house's first
//!   words ("Gist not posted: ..."), never swallowed.
//! - **Words first.** Every line is in [`lines`], tested at 40 cells.

pub mod auth;
pub mod gh;
pub mod lines;
pub mod listing;
pub mod place;
pub mod secrets;

use crate::commands::Ctx;
use crate::error::GitError;

pub use auth::{GhState, NotReady, SignIn, ready};

/// GitHub: my repositories: opens the `github:` place of gh's first
/// signed-in host in the active panel.
pub fn repositories(ctx: &Ctx<'_>) -> Result<serde_json::Value, GitError> {
    let sign_in = ready(ctx.plugin, ctx.host).map_err(|e| e.for_command())?;
    let host = sign_in.host().unwrap_or_default();
    ctx.host
        .open_place(&format!("{}://{host}/", place::SCHEME))?;
    Ok(serde_json::json!({"done": 1, "skipped": 0, "failed": []}))
}

/// GitHub: check the GitHub CLI: reads the sign-in again and says where
/// gh is signed in, never as whom.
pub fn check(ctx: &Ctx<'_>) -> Result<serde_json::Value, GitError> {
    ctx.plugin.github.forget();
    let sign_in = ready(ctx.plugin, ctx.host).map_err(|e| e.for_command())?;
    let host = sign_in.host().unwrap_or_default();
    let more = sign_in.hosts.len().saturating_sub(1);
    Ok(ctx.done(None, &lines::signed_in(host, more), 1))
}
