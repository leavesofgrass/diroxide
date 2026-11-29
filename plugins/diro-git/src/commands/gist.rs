//! Gists through the GitHub CLI (plan section 5.16; alpha 6, commits 98
//! and 101): post the marked text files as a gist, secret unless the owner
//! chooses public, after a question that starts on No; list the owner's
//! gists, show one, and delete one after a question that starts on No.
//!
//! A binary file, or a folder, is refused with the reason before anything
//! is asked: gists hold text. gh posts the files by their paths, so the
//! plugin passes no file's text on a command line; a description is the
//! owner's own words and never a secret.

use std::io::Read;
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use super::{Ctx, Row, RowData, Target, View};
use crate::error::GitError;
use crate::github::gh::{self, GhRun, Missing};
use crate::github::{NotReady, lines, ready};
use crate::host::Host;

/// How much of a file is read to tell text from binary.
pub const SNIFF: usize = 8000;

/// How many gists one page of GitHub's list holds; the list asks for one
/// page.
pub const PAGE: usize = 100;

/// A file to post: its path, its name and its size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GistFile {
    /// Its path.
    pub path: PathBuf,
    /// Its name, as the gist will show it.
    pub name: String,
    /// Its size in bytes.
    pub size: u64,
}

/// Whether the start of a file reads as text: no NUL byte, and UTF-8 but
/// for a character cut at the end of the sample.
pub fn looks_like_text(sample: &[u8]) -> bool {
    if sample.contains(&0) {
        return false;
    }
    match std::str::from_utf8(sample) {
        Ok(_) => true,
        Err(error) => error.error_len().is_none(),
    }
}

/// The marked files, each checked: a folder or a binary file refuses the
/// whole post, with the reason.
pub fn gist_files(targets: &[Target]) -> Result<Vec<GistFile>, GitError> {
    let mut files = Vec::new();
    for target in targets {
        let Target::File { path, folder } = target else {
            continue;
        };
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        if *folder || path.is_dir() {
            return Err(GitError::refused(lines::folder_refused(&name), None));
        }
        let mut sample = Vec::with_capacity(SNIFF);
        let size = std::fs::File::open(path)
            .and_then(|file| {
                let size = file.metadata()?.len();
                file.take(SNIFF as u64).read_to_end(&mut sample)?;
                Ok(size)
            })
            .map_err(|e| GitError::refused(format!("Could not read {name}: {e}"), None))?;
        if !looks_like_text(&sample) {
            return Err(GitError::refused(
                lines::binary_refused(&name),
                Some(lines::TEXT_ONLY),
            ));
        }
        files.push(GistFile {
            path: path.clone(),
            name,
            size,
        });
    }
    if files.is_empty() {
        return Err(GitError::refused(lines::MARK_FILES, None));
    }
    Ok(files)
}

/// The files as words: "notes.txt, 2 KB".
fn file_lines(files: &[GistFile]) -> Vec<String> {
    files
        .iter()
        .map(|f| format!("{}, {}", f.name, lines::whole_size(f.size)))
        .collect()
}

/// The gist form: the description first, then Secret or Public, Secret
/// the default; the files with their sizes in its summary.
pub fn gist_form(files: &[GistFile]) -> Value {
    json!({
        "title": lines::GIST_TITLE,
        "summary": file_lines(files).join("; "),
        "fields": [
            {"id": "description", "label": "Description", "kind": "text", "default": ""},
            {"id": "visibility", "label": "Who can see it", "kind": "choice",
                "choices": [lines::SECRET_GIST, lines::PUBLIC_GIST], "default": lines::SECRET_GIST},
        ],
        "focus": "description",
        "default_button": "Next",
    })
}

fn not_ready(error: NotReady) -> GitError {
    error.for_command()
}

fn gh_run(host: Host<'_>, run: &GhRun) -> Result<crate::git::Output, GitError> {
    gh::run(host.peer, Some(host.cancel), run).map_err(|missing| match missing {
        Missing::NotFound => NotReady::NotFound.for_command(),
        Missing::Call(error) => error,
    })
}

/// GitHub: post as a gist.
pub fn post(ctx: &Ctx<'_>) -> Result<Value, GitError> {
    let files = gist_files(&ctx.targets()?)?;
    ready(ctx.plugin, ctx.host).map_err(not_ready)?;
    let Some(values) = ctx.host.form(gist_form(&files))? else {
        return Err(GitError::Cancelled);
    };
    let description = values
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim()
        .to_owned();
    let secret = values.get("visibility").and_then(Value::as_str) != Some(lines::PUBLIC_GIST);
    let mut question = vec![if secret {
        lines::SECRET_GIST.to_owned()
    } else {
        lines::PUBLIC_GIST.to_owned()
    }];
    question.extend(file_lines(&files));
    if !description.is_empty() {
        question.push(format!("Description: {description}"));
    }
    let title = lines::gist_question(files.len(), secret);
    if ctx.host.confirm(&title, &question, true)? != Some(true) {
        return Err(GitError::Cancelled);
    }
    let mut args: Vec<String> = vec!["gist".into(), "create".into()];
    if !secret {
        args.push("--public".into());
    }
    if !description.is_empty() {
        args.push("--desc".into());
        args.push(description);
    }
    args.push("--".into());
    args.extend(files.iter().map(|f| f.path.display().to_string()));
    let mut run = GhRun::new(&args);
    if let Some(folder) = files[0].path.parent().filter(|p| p.is_dir()) {
        run = run.in_folder(folder);
    }
    ctx.progress.begin("Posting the gist");
    let out = gh_run(ctx.host, &run)?;
    if !out.ok() {
        return Err(GitError::refused(
            lines::gist_stopped(&gh::reason(&out)),
            None,
        ));
    }
    let result = ctx.done(None, &lines::gist_posted(secret, files.len()), files.len());
    if let Some(url) = gh::printed_address(&out.text()) {
        ctx.host.announce(&lines::address(&url), "info");
    }
    Ok(result)
}

/// One gist as GitHub's list says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gist {
    /// Its id.
    pub id: String,
    /// Its description, maybe empty.
    pub description: String,
    /// Whether it is secret.
    pub secret: bool,
    /// How many files it has.
    pub files: usize,
    /// When it last changed: GitHub's time, "2026-11-20T10:00:00Z".
    pub updated: String,
}

/// Reads `gh api gists`: an array of gists, or several arrays one after
/// another when gh pages.
pub fn read_gists(text: &str) -> Result<Vec<Gist>, GitError> {
    let mut gists = Vec::new();
    for page in serde_json::Deserializer::from_str(text).into_iter::<Value>() {
        let page = page.map_err(|e| GitError::Bad(format!("GitHub's list did not read: {e}")))?;
        for item in page.as_array().map(Vec::as_slice).unwrap_or_default() {
            let Some(id) = item.get("id").and_then(Value::as_str) else {
                continue;
            };
            gists.push(Gist {
                id: id.to_owned(),
                description: item
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                secret: !item.get("public").and_then(Value::as_bool).unwrap_or(false),
                files: item
                    .get("files")
                    .and_then(Value::as_object)
                    .map_or(0, Map::len),
                updated: item
                    .get("updated_at")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            });
        }
    }
    Ok(gists)
}

/// The gists' rows: the description first, then secret or public and the
/// file count; the date in its column.
pub fn gist_rows(gists: &[Gist]) -> Vec<Row> {
    gists
        .iter()
        .map(|g| {
            let name = lines::gist_row(&g.description, g.secret, g.files);
            Row {
                name: name.clone(),
                columns: vec![
                    (
                        "visibility",
                        if g.secret { "secret" } else { "public" }.to_owned(),
                    ),
                    ("files", g.files.to_string()),
                    ("updated", g.updated.chars().take(10).collect()),
                ],
                data: RowData {
                    gist: Some((g.id.clone(), g.description.clone())),
                    word: name,
                    ..RowData::default()
                },
            }
        })
        .collect()
}

/// The owner's gists, newest first, one page.
pub fn list_gists(host: Host<'_>) -> Result<Vec<Gist>, GitError> {
    let path = format!("gists?per_page={PAGE}");
    let out = gh_run(host, &GhRun::new(&["api", path.as_str()]))?;
    if !out.ok() {
        return Err(GitError::refused(
            lines::gh_could_not_run(&gh::reason(&out)),
            None,
        ));
    }
    read_gists(&out.text())
}

/// GitHub: my gists.
pub fn gists(ctx: &Ctx<'_>) -> Result<Value, GitError> {
    ready(ctx.plugin, ctx.host).map_err(not_ready)?;
    let gists = list_gists(ctx.host)?;
    if gists.is_empty() {
        return Ok(ctx.nothing(lines::NO_GISTS));
    }
    let rows = gist_rows(&gists);
    let result = ctx.open("gists", &lines::gists_title(rows.len()), View::Gists, rows)?;
    if gists.len() >= PAGE {
        ctx.host.announce(lines::NEWEST_100, "status");
    }
    Ok(result)
}

/// The gist on the command's row: its id and description.
fn the_gist(ctx: &Ctx<'_>) -> Result<(String, String), GitError> {
    ctx.targets()?
        .into_iter()
        .find_map(|t| match t {
            Target::Row(RowData { gist: Some(g), .. }) => Some(g),
            _ => None,
        })
        .ok_or_else(|| GitError::refused(lines::PICK_A_GIST, None))
}

/// A gist's files as one text: each file's heading, then its text.
pub fn gist_text(answer: &Value) -> String {
    let mut text = String::new();
    if let Some(files) = answer.get("files").and_then(Value::as_object) {
        for (name, file) in files {
            let content = file.get("content").and_then(Value::as_str).unwrap_or("");
            let size = file
                .get("size")
                .and_then(Value::as_u64)
                .unwrap_or(content.len() as u64);
            text.push_str(&lines::gist_file_heading(name, size));
            text.push_str("\n\n");
            text.push_str(content);
            if !content.ends_with('\n') {
                text.push('\n');
            }
            if file.get("truncated").and_then(Value::as_bool) == Some(true) {
                text.push_str(lines::CUT_SHORT);
                text.push('\n');
            }
            text.push('\n');
        }
    }
    text
}

/// GitHub: show this gist, in the viewer.
pub fn view(ctx: &Ctx<'_>) -> Result<Value, GitError> {
    let (id, description) = the_gist(ctx)?;
    ready(ctx.plugin, ctx.host).map_err(not_ready)?;
    let path = format!("gists/{}", gh::encode_segment(&id));
    let out = gh_run(ctx.host, &GhRun::new(&["api", path.as_str()]))?;
    if !out.ok() {
        return Err(GitError::refused(
            lines::gh_could_not_run(&gh::reason(&out)),
            None,
        ));
    }
    let answer: Value = serde_json::from_slice(&out.stdout)
        .map_err(|e| GitError::Bad(format!("GitHub's gist did not read: {e}")))?;
    ctx.host.show_text(
        &lines::gist_view_title(&description),
        &gist_text(&answer),
        "plain",
    )?;
    Ok(json!({"done": 1, "skipped": 0, "failed": []}))
}

/// GitHub: delete this gist, after a question that starts on No.
pub fn delete(ctx: &Ctx<'_>) -> Result<Value, GitError> {
    let (id, description) = the_gist(ctx)?;
    ready(ctx.plugin, ctx.host).map_err(not_ready)?;
    let words = ctx
        .targets()?
        .into_iter()
        .find_map(|t| match t {
            Target::Row(row) if row.gist.is_some() => Some(row.word),
            _ => None,
        })
        .unwrap_or_default();
    let question = vec![words, lines::CANNOT_UNDO.to_owned()];
    if ctx.host.confirm(lines::DELETE_GIST, &question, true)? != Some(true) {
        return Err(GitError::Cancelled);
    }
    let path = format!("gists/{}", gh::encode_segment(&id));
    let out = gh_run(
        ctx.host,
        &GhRun::new(&["api", "--method", "DELETE", path.as_str()]),
    )?;
    if !out.ok() {
        return Err(GitError::refused(
            lines::gist_not_deleted(&gh::reason(&out)),
            None,
        ));
    }
    Ok(ctx.done(None, &lines::gist_deleted(&description), 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_told_from_binary_by_its_start() {
        assert!(looks_like_text(b"plain text\n"));
        assert!(looks_like_text("caf\u{e9}\n".as_bytes()));
        // A character cut at the end of the sample is still text.
        assert!(looks_like_text(&"caf\u{e9}".as_bytes()[..4]));
        assert!(!looks_like_text(b"PNG\0\0\0"));
        assert!(!looks_like_text(&[0xff, 0xfe, b'a', b'b']));
        assert!(looks_like_text(b""));
    }

    #[test]
    fn gh_s_list_reads_in_pages_and_rows_say_the_description_first() {
        let text = r#"[{"id":"aa11","description":"notes for the net","public":false,
            "files":{"a.txt":{},"b.txt":{}},"updated_at":"2026-11-20T10:00:00Z"}]
            [{"id":"bb22","description":"","public":true,"files":{"c.txt":{}},
            "updated_at":"2026-11-19T09:00:00Z"}]"#;
        let gists = read_gists(text).unwrap();
        assert_eq!(gists.len(), 2);
        let rows = gist_rows(&gists);
        assert_eq!(rows[0].name, "notes for the net: secret, 2 files");
        assert_eq!(rows[1].name, "No description: public, 1 file");
        assert_eq!(rows[0].columns[2], ("updated", "2026-11-20".to_owned()));
        assert_eq!(rows[1].data.gist.as_ref().unwrap().0, "bb22");
        assert!(read_gists("not json").is_err());
        assert!(read_gists("[]").unwrap().is_empty());
    }

    #[test]
    fn the_address_is_the_last_line_that_is_one() {
        assert_eq!(
            gh::printed_address("- Creating gist\nhttps://gist.example.invalid/aa11\n").as_deref(),
            Some("https://gist.example.invalid/aa11")
        );
        assert_eq!(gh::printed_address("nothing"), None);
    }

    #[test]
    fn a_gist_reads_as_one_text_with_its_headings() {
        let answer = json!({"files": {
            "notes.txt": {"content": "one\ntwo", "size": 7, "truncated": false},
            "big.log": {"content": "start", "size": 2_000_000, "truncated": true},
        }});
        let text = gist_text(&answer);
        assert!(
            text.contains("File notes.txt, 7 bytes\n\none\ntwo\n"),
            "{text}"
        );
        assert!(text.contains("File big.log, 2 MB\n\nstart\n"), "{text}");
        assert!(text.contains(lines::CUT_SHORT));
    }
}
