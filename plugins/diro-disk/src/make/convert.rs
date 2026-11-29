//! Convert disk image (alpha 6, lane DI, commit 16): a raw disk to a
//! virtual machine's format, or one of those back to raw, through
//! `qemu-img` when the host finds it. Without it the command is still
//! there and says "Needs qemu-img, not found", with the next step.
//!
//! The output goes into the other panel through diroxide's stage, never
//! over a file, as every image this plugin makes; `qemu-img` writes the
//! stage, and a failed or cancelled convert leaves no file behind.

use std::path::Path;
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::error::DiskError;
use crate::host::{self, Run};
use crate::image::sniff::{self, Container};
use crate::lines::make as words;
use crate::make::{Ctx, answer, discard, folder_name, local, rules, stem_of, text};
use crate::tool::qemu;

/// How long a convert may take.
pub const CONVERT_WAIT: Duration = qemu::CONVERT_WAIT;

/// The formats offered: the words in the form, `qemu-img`'s name and the
/// output's extension.
pub const FORMATS: [(&str, &str, &str); 6] = [
    ("QCOW2", "qcow2", "qcow2"),
    ("VHDX", "vhdx", "vhdx"),
    ("VHD", "vpc", "vhd"),
    ("VDI", "vdi", "vdi"),
    ("VMDK", "vmdk", "vmdk"),
    ("Raw disk", "raw", "img"),
];

/// The format of a container, as `qemu-img` names it.
pub fn source_format(container: Container) -> &'static str {
    qemu::format(container).unwrap_or("raw")
}

/// The container a file is, from its first 4 KiB and its last 512
/// bytes.
pub fn sniff_file(path: &Path) -> std::io::Result<Container> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let mut head = vec![0u8; usize::try_from(len.min(4096)).unwrap_or(4096)];
    file.read_exact(&mut head)?;
    let tail_len = len.min(512);
    let mut tail = vec![0u8; usize::try_from(tail_len).unwrap_or(512)];
    file.seek(SeekFrom::Start(len - tail_len))?;
    file.read_exact(&mut tail)?;
    Ok(sniff::container(&head, &tail))
}

/// The convert form.
pub fn convert_form(name: &str, into: &str, note: Option<&str>) -> Value {
    let summary = match note {
        Some(note) => format!("{note}. {}", words::summary(into)),
        None => words::summary(into),
    };
    let choices: Vec<&str> = FORMATS.iter().map(|f| f.0).collect();
    json!({
        "title": words::CONVERT_TITLE,
        "summary": summary,
        "fields": [
            {"id": "format", "label": words::FORMAT_LABEL, "kind": "choice",
                "choices": choices, "default": choices[0]},
            {"id": "name", "label": words::NAME_LABEL, "kind": "text", "default": name},
        ],
        "focus": "format",
        "default_button": words::CONVERT_BUTTON,
    })
}

/// What the convert form's answer asks: the format's words, its
/// `qemu-img` name, and the output's name.
pub fn read_convert(
    values: &Map<String, Value>,
    from: &str,
    into: &Path,
) -> Result<(&'static str, &'static str, String), String> {
    let chosen = text(values, "format");
    let (words_, format, extension) = FORMATS
        .iter()
        .copied()
        .find(|f| f.0 == chosen)
        .unwrap_or(FORMATS[0]);
    let typed = text(values, "name");
    let typed = if typed.is_empty() {
        format!("{}.{extension}", stem_of(from))
    } else {
        typed
    };
    let name = rules::image_name(&typed, &rules::ImageKind::Iso)?;
    let name = if typed.contains('.') {
        name
    } else {
        format!("{typed}.{extension}")
    };
    if std::fs::symlink_metadata(into.join(&name)).is_ok() {
        return Err(words::exists(&name));
    }
    Ok((words_, format, name))
}

/// Convert disk image.
pub fn convert(ctx: &Ctx<'_>) -> Result<Value, DiskError> {
    match host::find(ctx.peer, "qemu-img") {
        Ok(Some(_)) => {}
        Ok(None) => return Ok(needs_qemu(ctx)),
        Err(error) if host::not_offered(&error) => return Ok(needs_qemu(ctx)),
        Err(error) => return Err(error),
    }
    let Some((name, place)) = ctx.one_entry() else {
        ctx.say(words::ONE_IMAGE, "warning");
        return Ok(answer(None));
    };
    let Some(source) = local(&place).filter(|p| p.is_file()) else {
        ctx.say(words::ONE_IMAGE, "warning");
        return Ok(answer(None));
    };
    let Some(into) = ctx.panel_folder("other") else {
        ctx.say(words::NEEDS_LOCAL, "warning");
        ctx.say(words::NEEDS_LOCAL_HINT, "info");
        return Ok(answer(None));
    };
    let container = sniff_file(&source).map_err(|e| DiskError::from_io(&e))?;
    let from_format = source_format(container);
    let into_name = folder_name(&into);
    let mut note: Option<String> = None;
    let mut chosen = None;
    for _ in 0..super::TRIES {
        let Some(values) = ctx.form(convert_form(stem_of(&name), &into_name, note.as_deref()))?
        else {
            ctx.say(words::CANCELLED, "info");
            return Ok(answer(None));
        };
        match read_convert(&values, &name, &into) {
            Ok((format_words, format, _)) if format == from_format => {
                note = Some(words::already(format_words));
            }
            Ok(c) => {
                chosen = Some(c);
                break;
            }
            Err(why) => note = Some(why),
        }
    }
    let Some((format_words, format, out_name)) = chosen else {
        if let Some(why) = note {
            ctx.say(&why, "warning");
        }
        ctx.say(words::CANCELLED, "info");
        return Ok(answer(None));
    };
    let size = std::fs::metadata(&source).map(|m| m.len()).unwrap_or(0);
    let plan = words::convert_plan(format_words, &name, size);
    ctx.say(&plan, "status");
    ctx.progress.begin(&plan);
    let (stage, path) = ctx.stage(&into.join(&out_name))?;
    let ran = host::run_waiting(
        ctx.peer,
        &Run {
            tool: "qemu-img",
            args: vec![
                "convert".into(),
                "-f".into(),
                from_format.into(),
                "-O".into(),
                format.into(),
                source.display().to_string(),
                path.display().to_string(),
            ],
            timeout: Some(CONVERT_WAIT),
            max_output: Some(64 * 1024),
            ..Run::default()
        },
        CONVERT_WAIT + Duration::from_secs(60),
    );
    let failed = match &ran {
        Ok(ran) if ran.code == Some(0) && path.is_file() => None,
        Ok(ran) => Some(
            ran.stderr
                .lines()
                .map(str::trim)
                .find(|l| !l.is_empty())
                .map(|l| format!("qemu-img: {}", crate::error::lowercase_first(l)))
                .unwrap_or_else(|| "qemu-img stopped".to_owned()),
        ),
        Err(DiskError::Cancelled) => Some(String::new()),
        Err(error) => Some(error.to_string()),
    };
    if ctx.cancelled() {
        discard(&path);
        ctx.say(words::CANCELLED, "info");
        return Ok(answer(None));
    }
    if let Some(why) = failed {
        discard(&path);
        ctx.say(&words::failed(&why), "warning");
        return Ok(answer(None));
    }
    let placed = match ctx.commit(&stage) {
        Ok(placed) => placed,
        Err(error) => {
            discard(&path);
            return Err(error);
        }
    };
    let made = Path::new(&placed)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or(out_name);
    ctx.say(&words::converted(format_words, &made), "status");
    Ok(answer(Some((place, placed))))
}

fn needs_qemu(ctx: &Ctx<'_>) -> Value {
    ctx.say(words::NEEDS_QEMU, "warning");
    ctx.say(words::GET_QEMU, "info");
    answer(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_convert_form_offers_each_format_and_reads_its_answer() {
        let form = convert_form("disk", "backups", None);
        assert_eq!(form["fields"][0]["choices"][0], "QCOW2");
        assert_eq!(form["fields"][0]["choices"][5], "Raw disk");
        let values = |v: Value| match v {
            Value::Object(m) => m,
            _ => Map::new(),
        };
        let here = Path::new("this-folder-is-not-there");
        assert_eq!(
            read_convert(
                &values(json!({"format": "VHD", "name": "disk"})),
                "disk.img",
                here
            ),
            Ok(("VHD", "vpc", "disk.vhd".to_owned()))
        );
        assert_eq!(
            read_convert(&values(json!({"format": "Raw disk"})), "disk.qcow2", here),
            Ok(("Raw disk", "raw", "disk.img".to_owned()))
        );
        assert_eq!(source_format(Container::Raw), "raw");
        assert_eq!(source_format(Container::Vhdx), "vhdx");
    }
}
