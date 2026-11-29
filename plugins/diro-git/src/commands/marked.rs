//! A new GitHub repository from the marked entries (plan section 5.16;
//! alpha 6, commit 100): the entries are copied first into a new folder in
//! the other panel, through the host's own make-folder and copy jobs, with
//! their listings, questions and progress (the orthodox rule: the
//! originals never move). That folder then becomes a repository with a
//! first commit, and the rest is as from a folder ([`super::publish`]):
//! the scan, the question that starts on No, `gh repo create` and git's
//! push.

use std::path::PathBuf;

use serde_json::Value;

use super::publish::{make_repository, not_ready, organizations, read_choice, repo_form, send};
use super::{Ctx, Target, place_of};
use crate::error::GitError;
use crate::folder;
use crate::github::{lines, ready};
use crate::lines as git_lines;

/// Whether a host job's answer says it ran to its end with nothing
/// failed.
pub fn job_finished(answer: &Value) -> bool {
    !answer
        .get("cancelled")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        && answer
            .get("failed")
            .and_then(Value::as_array)
            .is_none_or(Vec::is_empty)
}

/// GitHub: new repository from the marked entries.
pub fn from_marked(ctx: &Ctx<'_>) -> Result<Value, GitError> {
    let entries: Vec<PathBuf> = ctx
        .targets()?
        .into_iter()
        .filter_map(|t| match t {
            Target::File { path, .. } => Some(path),
            Target::Row(_) => None,
        })
        .collect();
    if entries.is_empty() {
        return Err(GitError::refused(lines::MARK_ENTRIES, None));
    }
    let other = ctx
        .other_folder()
        .ok_or_else(|| GitError::refused(lines::OTHER_NOT_LOCAL, None))?;
    if ctx.plugin.find_repo(&other).is_some() {
        return Err(GitError::refused(lines::INSIDE_REPOSITORY, None));
    }
    ready(ctx.plugin, ctx.host).map_err(not_ready)?;
    folder::git_ready(ctx.plugin, ctx.host)?;
    let name = ctx
        .folder()
        .ok()
        .and_then(|f| f.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "new-repository".to_owned());
    let orgs = organizations(ctx.host);
    let summary = lines::copy_summary(entries.len());
    let Some(values) = ctx.host.form(repo_form(&name, &orgs, true, &summary))? else {
        return Err(GitError::Cancelled);
    };
    let choice = read_choice(&values, &name)?;
    let target = other.join(&choice.name);
    if target.exists() {
        return Err(GitError::refused(
            git_lines::folder_exists(&choice.name),
            None,
        ));
    }
    let made = ctx.host.make_folder(&place_of(&target))?;
    if !job_finished(&made) || !target.is_dir() {
        return Err(GitError::refused(lines::COPY_STOPPED, None));
    }
    let items: Vec<String> = entries.iter().map(|p| place_of(p)).collect();
    let copied = ctx.host.copy(&items, &place_of(&target))?;
    if !job_finished(&copied) {
        return Err(GitError::refused(lines::COPY_STOPPED, None));
    }
    let repo = make_repository(ctx, &target, &choice)?;
    send(ctx, &repo, &choice, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_job_finishes_only_when_nothing_failed_or_stopped() {
        assert!(job_finished(&json!({"done": 2, "failed": []})));
        assert!(job_finished(&json!({"done": 2})));
        assert!(!job_finished(&json!({"done": 0, "cancelled": true})));
        assert!(!job_finished(
            &json!({"done": 1, "failed": [{"place": "x"}]})
        ));
    }
}
