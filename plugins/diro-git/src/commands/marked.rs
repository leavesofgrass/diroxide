//! A new GitHub repository from the marked entries (plan section 5.16;
//! alpha 6, commit 100; lane GH2's order): what is under the marked
//! entries is listed and scanned first, with the plugin's own throwaway
//! git folder; then the one question, which starts on No. Only after its
//! Yes are the entries copied into a new folder in the other panel,
//! through the host's own make-folder and copy jobs (the orthodox rule:
//! the originals never move); that folder becomes a repository with a
//! first commit, checked against the listing, and the rest is as from a
//! folder ([`super::publish`]): `gh repo create` and git's push. A marked
//! entry that is, or holds, a link or a repository of its own is refused
//! before the form.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::publish::{
    check_sent, fresh_question, identity, left_here, make_repository, not_ready, organizations,
    push_out, read_choice, repo_form, template_body,
};
use super::{Ctx, Target, git_refused, place_of};
use crate::error::GitError;
use crate::folder;
use crate::github::listing::{self, Ask, Probe, init_probe};
use crate::github::{lines, ready, secrets};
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
    let active = ctx.folder()?;
    let names = marked_names(&active, &entries)?;
    identity(ctx, &other)?;
    let state = ctx
        .plugin
        .state_folder()
        .ok_or_else(|| GitError::refused(lines::NO_STATE_FOLDER, None))?;
    // The throwaway lives until the listing is whole (the template's id
    // comes after the form) and goes when this block ends, on every path.
    let probe = Probe::make(&state, Some(ctx.host))
        .map_err(|e| git_refused("Could not list the files", &e.to_string()))?;
    init_probe(ctx.host, &probe)?;
    let mut listing = listing::list(
        ctx.host,
        &probe,
        &Ask {
            root: &active,
            marked: Some(&names),
            excludes: &[],
        },
    )?;
    if listing.is_empty() {
        return Err(GitError::refused(lines::NOTHING_TO_SEND, None));
    }
    let name = active
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "new-repository".to_owned());
    let orgs = organizations(ctx.host);
    let summary = lines::copy_summary(entries.len());
    let Some(values) = ctx.host.form(repo_form(&name, &orgs, true, &summary))? else {
        return Err(GitError::Cancelled);
    };
    let choice = read_choice(&values, &name)?;
    let target = other.join(&choice.name);
    if std::fs::symlink_metadata(&target).is_ok() {
        return Err(GitError::refused(
            git_lines::folder_exists(&choice.name),
            None,
        ));
    }
    let writes_ignore =
        template_body(&choice).is_some() && !names.iter().any(|n| n == ".gitignore");
    if let Some(body) = template_body(&choice).filter(|_| writes_ignore) {
        listing::add_template(ctx.host, &probe, &mut listing, body)?;
    }
    drop(probe);
    let found = secrets::scan(&active, &listing.scan_paths());
    let mut acts = vec![lines::copies_into(entries.len(), &choice.name)];
    acts.push(lines::THERE_NEW_REPO.to_owned());
    if writes_ignore {
        acts.push(lines::ADDS_IGNORE_THERE.to_owned());
    }
    let acts: Vec<&str> = acts.iter().map(String::as_str).collect();
    let question = fresh_question(&choice, &found, &listing, &acts);
    if ctx.host.confirm(lines::COPY_TITLE, &question, true)? != Some(true) {
        return Ok(ctx.nothing(lines::NOTHING_COPIED));
    }
    // Checked again after the wait at the question, before any act.
    if std::fs::symlink_metadata(&target).is_ok() || ctx.plugin.find_repo(&other).is_some() {
        return Ok(ctx.nothing(lines::FOLDER_CHANGED));
    }
    let made = ctx.host.make_folder(&place_of(&target))?;
    if !job_finished(&made) || !target.is_dir() {
        return Err(GitError::refused(lines::COPY_STOPPED, None));
    }
    let items: Vec<String> = entries.iter().map(|p| place_of(p)).collect();
    let copied = ctx.host.copy(&items, &place_of(&target))?;
    if !job_finished(&copied) {
        return Err(GitError::refused(
            lines::COPY_STOPPED,
            Some(lines::PARTLY_COPIED),
        ));
    }
    let repo = match make_repository(ctx, &target, &choice) {
        Ok(repo) => repo,
        Err(error) => return left_here(ctx, &target, error),
    };
    if let Err(error) = check_sent(ctx, &target, &listing) {
        return left_here(ctx, &target, error);
    }
    match push_out(ctx, &repo, &choice, "main", listing.len()) {
        Ok(value) => Ok(value),
        Err(error) => left_here(ctx, &target, error),
    }
}

/// The marked entries' names: each directly in the active folder, none a
/// link or a repository of its own. Refused in words otherwise, before
/// the form.
pub fn marked_names(active: &Path, entries: &[PathBuf]) -> Result<Vec<String>, GitError> {
    let mut names = Vec::new();
    for entry in entries {
        if entry.parent() != Some(active) {
            return Err(GitError::refused(lines::MARK_HERE_ONLY, None));
        }
        let link = std::fs::symlink_metadata(entry).is_ok_and(|m| m.file_type().is_symlink());
        if link || std::fs::symlink_metadata(entry.join(".git")).is_ok() {
            return Err(GitError::refused(lines::LINK_OR_REPO, None));
        }
        let Some(name) = entry.file_name().and_then(|n| n.to_str()) else {
            return Err(GitError::refused(lines::MARK_HERE_ONLY, None));
        };
        names.push(name.to_owned());
    }
    Ok(names)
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
