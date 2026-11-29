//! New GitHub repositories (plan section 5.16; alpha 6, commits 99 and
//! 100): from this folder, or from the marked entries copied first into a
//! new folder in the other panel (the orthodox rule: the originals never
//! move).
//!
//! The steps, each said before it happens:
//!
//! 1. The form: the name first (the folder's, checked against the
//!    plain-name rule), Private or Public with Private the default, a
//!    description, the owner (the account itself, never by its name, or
//!    one of its organizations), and, for a folder that is not yet a
//!    repository, a `.gitignore` template and the first commit's message.
//! 2. On this computer only: the folder becomes a repository with a first
//!    commit, when it is not one.
//! 3. The scan for files that look like secrets, over every file the
//!    commit holds.
//! 4. The question, which starts on No: "New repository: private, 14
//!    files, 2 MB", what was found, the visibility's words, the owner and
//!    the name. A no sends nothing.
//! 5. `gh repo create` with `--source` and `--remote origin`, then git's
//!    own push with its progress, so a push that fails says git's words
//!    and the repository on GitHub is said to exist.

use std::path::Path;

use serde_json::{Value, json};

use super::create::{TEMPLATES, plain_name};
use super::remote::progress_sink;
use super::{Ctx, git_refused, needs_sign_in, place_of};
use crate::error::GitError;
use crate::folder;
use crate::git::{self, LONG_TIMEOUT, Run};
use crate::github::gh::{self, GhRun, Missing};
use crate::github::secrets::{self, Finding};
use crate::github::{NotReady, lines, ready};
use crate::host::Host;
use crate::lines as git_lines;
use crate::repo::Repo;

/// What the owner chose in the form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// The repository's name.
    pub name: String,
    /// Private, the default, or public.
    pub private: bool,
    /// The description, maybe empty.
    pub description: String,
    /// An organization, or `None` for the account itself.
    pub organization: Option<String>,
    /// The `.gitignore` template's name, for a new repository.
    pub template: String,
    /// The first commit's message, for a new repository.
    pub message: String,
}

/// The form. `fresh` is a folder that becomes a repository first.
pub fn repo_form(name: &str, organizations: &[String], fresh: bool, summary: &str) -> Value {
    let mut owners = vec![lines::YOUR_ACCOUNT.to_owned()];
    owners.extend(organizations.iter().cloned());
    let mut fields = vec![
        json!({"id": "name", "label": "Name", "kind": "text", "default": name}),
        json!({"id": "visibility", "label": "Who can read it", "kind": "choice",
            "choices": [lines::PRIVATE, lines::PUBLIC], "default": lines::PRIVATE}),
        json!({"id": "description", "label": "Description", "kind": "text", "default": ""}),
        json!({"id": "owner", "label": "Owner", "kind": "choice",
            "choices": owners, "default": lines::YOUR_ACCOUNT}),
    ];
    if fresh {
        let templates: Vec<&str> = TEMPLATES.iter().map(|(n, _)| *n).collect();
        fields.push(
            json!({"id": "template", "label": ".gitignore template", "kind": "choice",
            "choices": templates, "default": "None"}),
        );
        fields.push(
            json!({"id": "message", "label": "First commit's message", "kind": "text",
            "default": "First commit"}),
        );
    }
    json!({
        "title": lines::NEW_REPO_TITLE,
        "summary": summary,
        "fields": fields,
        "focus": "name",
        "default_button": "Next",
    })
}

/// Reads the form's answer; a name outside the plain-name rule is
/// refused.
pub fn read_choice(
    values: &serde_json::Map<String, Value>,
    default_name: &str,
) -> Result<Choice, GitError> {
    let text = |id: &str, default: &str| {
        values
            .get(id)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .unwrap_or(default)
            .to_owned()
    };
    let name = text("name", default_name);
    if !plain_name(&name) {
        return Err(GitError::refused(git_lines::PLAIN_NAME, None));
    }
    let owner = text("owner", lines::YOUR_ACCOUNT);
    Ok(Choice {
        name,
        private: values.get("visibility").and_then(Value::as_str) != Some(lines::PUBLIC),
        description: text("description", ""),
        organization: (owner != lines::YOUR_ACCOUNT).then_some(owner),
        template: text("template", "None"),
        message: text("message", "First commit"),
    })
}

fn gh_run(host: Host<'_>, run: &GhRun) -> Result<git::Output, GitError> {
    gh::run(host.peer, Some(host.cancel), run).map_err(|missing| match missing {
        Missing::NotFound => NotReady::NotFound.for_command(),
        Missing::Call(error) => error,
    })
}

fn git_run(ctx: &Ctx<'_>, cwd: &Path, args: &[&str]) -> Result<git::Output, GitError> {
    git::run(ctx.host.peer, Some(ctx.host.cancel), &Run::new(cwd, args))
}

/// The account's organizations, by their names, for the owner's choice;
/// none when gh cannot say.
pub fn organizations(host: Host<'_>) -> Vec<String> {
    let Ok(out) = gh_run(
        host,
        &GhRun::new(&["api", "user/orgs", "--jq", ".[].login"]),
    ) else {
        return Vec::new();
    };
    if !out.ok() {
        return Vec::new();
    }
    out.text()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'))
        .map(str::to_owned)
        .collect()
}

/// What `git ls-tree -r -z --long HEAD` says the commit holds: the paths
/// of its files and their bytes in all. A submodule counts as a path with
/// no bytes.
pub fn read_tree(raw: &[u8]) -> (Vec<String>, u64) {
    let mut paths = Vec::new();
    let mut bytes = 0u64;
    for record in raw.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let text = String::from_utf8_lossy(record);
        let Some((head, path)) = text.split_once('\t') else {
            continue;
        };
        let mut parts = head.split_whitespace();
        let (_mode, kind, _object, size) = (parts.next(), parts.next(), parts.next(), parts.next());
        if kind == Some("blob") {
            bytes = bytes.saturating_add(size.and_then(|s| s.parse().ok()).unwrap_or(0));
        }
        paths.push(path.to_owned());
    }
    (paths, bytes)
}

/// The question's lines: what was found first, then who can read it, the
/// owner, the name and the branch.
pub fn question_lines(choice: &Choice, found: &[Finding], branch: &str) -> Vec<String> {
    let mut out = Vec::new();
    if !found.is_empty() {
        out.push(lines::secrets_found(found.len()));
        for finding in found.iter().take(5) {
            out.push(lines::secret_row(&finding.path, finding.why));
        }
        if found.len() > 5 {
            out.push(format!("and {} more", found.len() - 5));
        }
    }
    out.push(if choice.private {
        lines::PRIVATE.to_owned()
    } else {
        lines::PUBLIC.to_owned()
    });
    out.push(lines::owner_line(
        choice
            .organization
            .as_deref()
            .unwrap_or(lines::YOUR_ACCOUNT),
    ));
    out.push(lines::name_line(&choice.name));
    out.push(lines::branch_line(branch));
    out
}

/// `gh repo create`'s arguments: the repository, its visibility, the
/// folder as its source and `origin` as the remote, and the description.
pub fn create_args(choice: &Choice, root: &Path) -> Vec<String> {
    let full = match &choice.organization {
        Some(org) => format!("{org}/{}", choice.name),
        None => choice.name.clone(),
    };
    let mut args = vec![
        "repo".to_owned(),
        "create".to_owned(),
        full,
        if choice.private {
            "--private"
        } else {
            "--public"
        }
        .to_owned(),
        "--source".to_owned(),
        root.display().to_string(),
        "--remote".to_owned(),
        "origin".to_owned(),
    ];
    if !choice.description.is_empty() {
        args.push("--description".to_owned());
        args.push(choice.description.clone());
    }
    args
}

/// Makes a folder a repository with a first commit of everything in it,
/// on this computer: `git init`, the template's `.gitignore` through the
/// host, `git add --all`, `git commit -F -`.
pub fn make_repository(ctx: &Ctx<'_>, folder: &Path, choice: &Choice) -> Result<Repo, GitError> {
    let out = git_run(ctx, folder, &["init", "-q", "--initial-branch=main"])?;
    if !out.ok() {
        return Err(git_refused("Could not make the repository", &out.reason()));
    }
    let ignore = folder.join(".gitignore");
    if let Some((_, body)) = TEMPLATES
        .iter()
        .find(|(name, body)| *name == choice.template && !body.is_empty())
        && !ignore.exists()
    {
        ctx.host.write_file(&place_of(&ignore), body.as_bytes())?;
    }
    let add = git::run(
        ctx.host.peer,
        Some(ctx.host.cancel),
        &Run::new(folder, &["add", "--all"]).with_paths(&["."]),
    )?;
    if !add.ok() {
        return Err(git_refused("Could not stage the files", &add.reason()));
    }
    let out = git::run(
        ctx.host.peer,
        Some(ctx.host.cancel),
        &Run::new(folder, &["commit", "-q", "-F", "-"])
            .with_stdin(choice.message.clone())
            .with_timeout(LONG_TIMEOUT),
    )?;
    if !out.ok() {
        if super::commit::no_identity(&out.stderr) {
            return Err(GitError::refused(
                git_lines::NO_IDENTITY,
                Some(git_lines::SET_IDENTITY),
            ));
        }
        if out.text().contains("nothing to commit") || out.stderr.contains("nothing to commit") {
            return Err(GitError::refused(lines::NOTHING_TO_SEND, None));
        }
        return Err(GitError::refused(
            git_lines::commit_stopped(&out.reason()),
            None,
        ));
    }
    ctx.plugin
        .find_repo(folder)
        .filter(|r| r.root == folder)
        .ok_or(GitError::NotARepository)
}

/// Whether a folder holds anything but a `.git`.
fn has_entries(folder: &Path) -> bool {
    std::fs::read_dir(folder)
        .map(|mut entries| entries.any(|e| e.is_ok_and(|e| e.file_name() != ".git")))
        .unwrap_or(false)
}

/// The scan, the question and the sending, for a repository with a
/// commit. `fresh` says it became one in this command, so a no keeps it.
pub fn send(ctx: &Ctx<'_>, repo: &Repo, choice: &Choice, fresh: bool) -> Result<Value, GitError> {
    let root = repo.root.clone();
    let branch = git_run(ctx, &root, &["symbolic-ref", "--short", "-q", "HEAD"])?;
    let branch = branch.text().trim().to_owned();
    if branch.is_empty() {
        return Err(GitError::refused(super::branch::DETACHED, None));
    }
    let tree = git_run(ctx, &root, &["ls-tree", "-r", "-z", "--long", "HEAD"])?;
    if !tree.ok() {
        return Err(GitError::refused(lines::NO_COMMITS, None));
    }
    let (paths, bytes) = read_tree(&tree.stdout);
    if paths.is_empty() {
        return Err(GitError::refused(lines::NOTHING_TO_SEND, None));
    }
    let found = secrets::scan(&root, &paths);
    let title = lines::new_repo_question(choice.private, paths.len(), bytes);
    let question = question_lines(choice, &found, &branch);
    if ctx.host.confirm(&title, &question, true)? != Some(true) {
        if fresh {
            ctx.plugin.statuses.drop_repository(&root);
            return Ok(ctx.nothing(lines::NOTHING_SENT_KEPT));
        }
        return Err(GitError::Cancelled);
    }
    ctx.progress.begin("Making the repository");
    let out = gh_run(
        ctx.host,
        &GhRun::new(&create_args(choice, &root)).in_folder(&root),
    )?;
    if !out.ok() {
        return Err(GitError::refused(
            lines::repo_not_made(&gh::reason(&out)),
            None,
        ));
    }
    let address = gh::printed_address(&out.text());
    let remotes = git_run(ctx, &root, &["remote"])?.text();
    if !remotes.lines().any(|l| l.trim() == "origin")
        && let Some(address) = &address
    {
        let added = git_run(ctx, &root, &["remote", "add", "origin", address.as_str()])?;
        if !added.ok() {
            return Err(GitError::refused(
                lines::made_push_stopped(&added.reason()),
                None,
            ));
        }
    }
    let push = git::run(
        ctx.host.peer,
        Some(ctx.host.cancel),
        &Run::new(
            &root,
            &[
                "push",
                "--progress",
                "--set-upstream",
                "origin",
                branch.as_str(),
            ],
        )
        .with_timeout(LONG_TIMEOUT)
        .with_progress(progress_sink(&ctx.progress, "Pushing")),
    )?;
    ctx.plugin.statuses.drop_repository(&root);
    if !push.ok() {
        if let Some(address) = &address {
            ctx.host.announce(&lines::address(address), "info");
        }
        if needs_sign_in(&push.stderr) {
            return Err(GitError::refused(
                git_lines::SIGN_IN,
                Some(git_lines::SIGN_IN_HINT),
            ));
        }
        return Err(GitError::refused(
            lines::made_push_stopped(&push.reason()),
            None,
        ));
    }
    let result = ctx.done(Some(repo), &lines::repo_pushed(paths.len()), paths.len());
    if let Some(address) = &address {
        ctx.host.announce(&lines::address(address), "info");
    }
    Ok(result)
}

/// gh not ready, as a command's refusal.
pub fn not_ready(error: NotReady) -> GitError {
    error.for_command()
}

/// GitHub: new repository from this folder.
pub fn from_folder(ctx: &Ctx<'_>) -> Result<Value, GitError> {
    let folder = ctx.folder()?;
    ready(ctx.plugin, ctx.host).map_err(not_ready)?;
    folder::git_ready(ctx.plugin, ctx.host)?;
    let existing = ctx.plugin.find_repo(&folder);
    let fresh = match &existing {
        Some(repo) if repo.root != folder => {
            return Err(GitError::refused(lines::INSIDE_REPOSITORY, None));
        }
        Some(repo) => {
            ctx.ready(repo)?;
            let remotes = git_run(ctx, &repo.root, &["remote"])?.text();
            if remotes.lines().any(|l| l.trim() == "origin") {
                return Err(GitError::refused(lines::REMOTE_SET, Some(lines::USE_PUSH)));
            }
            if !git_run(ctx, &repo.root, &["rev-parse", "--verify", "-q", "HEAD"])?.ok() {
                return Err(GitError::refused(lines::NO_COMMITS, None));
            }
            false
        }
        None => {
            if !has_entries(&folder) {
                return Err(GitError::refused(lines::NOTHING_TO_SEND, None));
            }
            true
        }
    };
    let name = folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let summary = if fresh {
        lines::NEW_FOLDER_SUMMARY
    } else {
        lines::REPO_SUMMARY
    };
    let orgs = organizations(ctx.host);
    let Some(values) = ctx.host.form(repo_form(&name, &orgs, fresh, summary))? else {
        return Err(GitError::Cancelled);
    };
    let choice = read_choice(&values, &name)?;
    let repo = match existing {
        Some(repo) => repo,
        None => make_repository(ctx, &folder, &choice)?,
    };
    send(ctx, &repo, &choice, fresh)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice() -> Choice {
        Choice {
            name: "notes".into(),
            private: true,
            description: String::new(),
            organization: None,
            template: "None".into(),
            message: "First commit".into(),
        }
    }

    #[test]
    fn the_form_puts_the_name_first_and_private_by_default() {
        let form = repo_form("notes", &["example-team".into()], true, "summary");
        assert_eq!(form["focus"], "name");
        assert_eq!(form["fields"][0]["default"], "notes");
        assert_eq!(form["fields"][1]["default"], lines::PRIVATE);
        assert_eq!(form["fields"][3]["choices"][0], lines::YOUR_ACCOUNT);
        assert_eq!(form["fields"][3]["choices"][1], "example-team");
        assert_eq!(form["fields"][4]["id"], "template");
        let existing = repo_form("notes", &[], false, "summary");
        assert_eq!(existing["fields"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn the_answer_reads_with_its_defaults_and_plain_names() {
        let mut values = serde_json::Map::new();
        assert_eq!(read_choice(&values, "notes").unwrap(), choice());
        values.insert("visibility".into(), json!(lines::PUBLIC));
        values.insert("owner".into(), json!("example-team"));
        let chosen = read_choice(&values, "notes").unwrap();
        assert!(!chosen.private);
        assert_eq!(chosen.organization.as_deref(), Some("example-team"));
        values.insert("name".into(), json!("two words"));
        assert!(read_choice(&values, "notes").is_err());
    }

    #[test]
    fn the_tree_counts_files_and_bytes() {
        let raw = [
            "100644 blob aaaa     120\tREADME.md",
            "100755 blob bbbb      30\tbin/run.sh",
            "160000 commit cccc       -\tvendor/lib",
            "",
        ]
        .join("\0");
        let (paths, bytes) = read_tree(raw.as_bytes());
        assert_eq!(paths, ["README.md", "bin/run.sh", "vendor/lib"]);
        assert_eq!(bytes, 150);
        assert_eq!(read_tree(b""), (Vec::new(), 0));
    }

    #[test]
    fn the_question_says_what_was_found_first_and_names_no_account() {
        let found = vec![Finding {
            path: ".env".into(),
            why: "an environment file",
        }];
        let mut public = choice();
        public.private = false;
        let lines_said = question_lines(&public, &found, "main");
        assert_eq!(lines_said[0], "Found 1 file that looks like a secret");
        assert_eq!(lines_said[1], ".env: an environment file");
        assert_eq!(lines_said[2], lines::PUBLIC);
        assert_eq!(lines_said[3], "Owner: Your account");
        assert_eq!(lines_said[5], "Sends the branch main");
        let args = create_args(&public, Path::new("work"));
        assert_eq!(
            args,
            [
                "repo", "create", "notes", "--public", "--source", "work", "--remote", "origin"
            ]
        );
        let mut team = choice();
        team.organization = Some("example-team".into());
        team.description = "Shared notes".into();
        let args = create_args(&team, Path::new("work"));
        assert_eq!(args[2], "example-team/notes");
        assert_eq!(args[3], "--private");
        assert_eq!(&args[8..], ["--description", "Shared notes"]);
    }
}
