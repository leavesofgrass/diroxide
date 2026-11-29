//! The POSIX shell form and the PowerShell form (plan commit 25; spike
//! S6).
//!
//! Both are text the owner reads before he runs it:
//!
//! - **The first lines say what it does,** in words with the counts, the
//!   plan's own line, the date from the clock and the diroxide version,
//!   and how to run it. A plan that deletes for good has "Deletes for
//!   good." as its first comment line (ruling R10).
//! - **It changes nothing unless started with its run switch** (question
//!   161): started bare, it lists its steps and ends "Dry run: 2 steps,
//!   nothing changed." Any other argument stops it with words.
//! - **Every path is a literal,** quoted by [`super::quote`]: never a
//!   variable, an escape sequence, a bare drive letter or `..`. The only
//!   shell variables are the fixed ones that read the run switch and the
//!   strict modes.
//! - **No overwrite:** a name that is taken when a step runs stops the
//!   script there, "Stopped at step 3 of 14: name taken", then the path.
//! - **A delete for good** is listed, its folder checked to be where the
//!   script was written (no link on the way), its full path printed, and
//!   only then removed, one entry by its own path, never recursively.
//!
//! POSIX: `#!/bin/sh`, `set -eu`, `set -f`, `set -C`, and `--` before the
//! paths of every `cp`, `mv`, `mkdir`, `rmdir` and `rm`. PowerShell 5.1:
//! the text starts with a byte order mark and has CRLF line ends, its
//! first lines are `#Requires -Version 5.1`, `Set-StrictMode -Version
//! Latest` and `$ErrorActionPreference = 'Stop'`, cmdlets take
//! `-LiteralPath`, and the acts are .NET's own file calls, which take a
//! path as it is and never write over a file; no native program is ever
//! given a name.

use diroxide_core::Place;

use super::build::{Act, Body};
use super::quote::{quote_posix, quote_powershell};

/// What the header says besides the plan: the script's file name, the
/// date in words, and the version.
pub(crate) struct Header<'a> {
    pub(crate) file_name: &'a str,
    pub(crate) date: &'a str,
    pub(crate) version: &'a str,
}

/// The last line of a dry run, with the count.
pub(crate) fn dry_run_line(steps: usize) -> String {
    format!(
        "Dry run: {}, nothing changed.",
        diroxide_core::format::count(steps as u64, "step", "steps")
    )
}

/// The last line of a run.
pub(crate) fn done_line(steps: usize) -> String {
    format!(
        "Done: {}.",
        diroxide_core::format::count(steps as u64, "step", "steps")
    )
}

fn text(place: &Place) -> &str {
    place.local_path().unwrap_or_default()
}

fn step_word(at: usize, of: usize) -> String {
    format!("step {at} of {of}")
}

/// The POSIX shell form.
pub(crate) fn posix_script(body: &Body, header: &Header<'_>) -> String {
    let n = body.acts.len();
    let mut out: Vec<String> = vec!["#!/bin/sh".to_owned()];
    if body.deletes_for_good() {
        out.push("# Deletes for good.".to_owned());
    }
    out.push(format!("# {}", body.what()));
    out.push(format!("# The plan: {}", body.from));
    out.push(format!(
        "# Written {} by diroxide {}.",
        header.date, header.version
    ));
    out.push("# It changes nothing unless started with --run:".to_owned());
    out.push(format!("#   sh {}  lists the steps", header.file_name));
    out.push(format!("#   sh {} --run  does them", header.file_name));
    out.push("# A name that is taken stops it; nothing is written over.".to_owned());
    out.push("set -eu".to_owned());
    out.push("set -f".to_owned());
    out.push("set -C".to_owned());
    out.push("if [ \"$#\" -eq 0 ]; then".to_owned());
    let mut listing: Vec<String> = body
        .acts
        .iter()
        .enumerate()
        .map(|(at, (_, line))| format!("Step {} of {n}: {line}", at + 1))
        .collect();
    listing.push(dry_run_line(n));
    posix_say(&listing, "  ", &mut out);
    out.push("  exit 0".to_owned());
    out.push("fi".to_owned());
    out.push("if [ \"$#\" -ne 1 ] || [ \"$1\" != '--run' ]; then".to_owned());
    posix_say(
        &["Nothing changed: use --run, or nothing.".to_owned()],
        "  ",
        &mut out,
    );
    out.push("  exit 2".to_owned());
    out.push("fi".to_owned());
    for (at, (act, line)) in body.acts.iter().enumerate() {
        let step = step_word(at + 1, n);
        out.push(format!("# Step {} of {n}", at + 1));
        posix_say(&[format!("Step {} of {n}: {line}", at + 1)], "", &mut out);
        posix_act(act, &step, &mut out);
    }
    posix_say(&[done_line(n)], "", &mut out);
    let mut script = out.join("\n");
    script.push('\n');
    script
}

/// The end of a POSIX script's printed text: a line no printed line can
/// be, since each starts with its own words ("Step", "Stopped", "Taken").
pub(crate) const POSIX_TEXT_END: &str = "DIROXIDE_END";

/// Lines said by a POSIX script, through a here-document whose end word
/// is quoted, so the shell expands nothing in them: no quoting, no
/// escape sequence, no variable. The lines hold no line break (refused
/// before anything is written).
fn posix_say(lines: &[String], indent: &str, out: &mut Vec<String>) {
    out.push(format!("{indent}cat <<'{POSIX_TEXT_END}'"));
    out.extend(lines.iter().cloned());
    out.push(POSIX_TEXT_END.to_owned());
}

/// The POSIX lines that stop the script when a name is taken.
fn posix_taken(to: &str, step: &str, indent: &str, out: &mut Vec<String>) {
    let q = quote_posix;
    out.push(format!(
        "{indent}if [ -e {} ] || [ -L {} ]; then",
        q(to),
        q(to)
    ));
    posix_say(
        &[
            format!("Stopped at {step}: name taken"),
            format!("Taken: {to}"),
        ],
        &format!("{indent}  "),
        out,
    );
    out.push(format!("{indent}  exit 1"));
    out.push(format!("{indent}fi"));
}

fn posix_act(act: &Act, step: &str, out: &mut Vec<String>) {
    let q = quote_posix;
    match act {
        Act::Copy { from, to } => {
            let (from, to) = (text(from), text(to));
            out.push(format!(
                "if [ -d {} ] && [ ! -L {} ]; then",
                q(from),
                q(from)
            ));
            out.push(format!("  if [ ! -d {} ] || [ -L {} ]; then", q(to), q(to)));
            posix_taken(to, step, "    ", out);
            out.push(format!("    mkdir -- {}", q(to)));
            out.push("  fi".to_owned());
            out.push("else".to_owned());
            posix_taken(to, step, "  ", out);
            out.push(format!("  cp -P -R -p -- {} {}", q(from), q(to)));
            out.push("fi".to_owned());
        }
        Act::Move {
            from,
            to,
            case_only,
        } => {
            let (from, to) = (text(from), text(to));
            if !case_only {
                posix_taken(to, step, "", out);
            }
            out.push(format!("mv -- {} {}", q(from), q(to)));
        }
        Act::Hop { from, via, to } => {
            let (from, via, to) = (text(from), text(via), text(to));
            posix_taken(via, step, "", out);
            out.push(format!("mv -- {} {}", q(from), q(via)));
            posix_taken(to, step, "", out);
            out.push(format!("mv -- {} {}", q(via), q(to)));
        }
        Act::MakeFolder { place } => {
            let place = text(place);
            out.push(format!(
                "if [ ! -d {} ] || [ -L {} ]; then",
                q(place),
                q(place)
            ));
            posix_taken(place, step, "  ", out);
            out.push(format!("  mkdir -- {}", q(place)));
            out.push("fi".to_owned());
        }
        Act::Remove { place } => {
            let folder = place.parent();
            let place = text(place);
            out.push(format!(
                "if [ -e {} ] || [ -L {} ]; then",
                q(place),
                q(place)
            ));
            if let Some(folder) = &folder {
                let folder = text(folder);
                out.push(format!(
                    "  if [ \"$(cd -P -- {} && pwd -P)\" != {} ]; then",
                    q(folder),
                    q(folder)
                ));
                posix_say(
                    &[
                        format!("Stopped at {step}: folder moved"),
                        format!("Not where it was written: {folder}"),
                    ],
                    "    ",
                    out,
                );
                out.push("    exit 1".to_owned());
                out.push("  fi".to_owned());
            }
            posix_say(&[format!("Deleting for good: {place}")], "  ", out);
            out.push(format!(
                "  if [ -d {} ] && [ ! -L {} ]; then",
                q(place),
                q(place)
            ));
            out.push(format!("    rmdir -- {}", q(place)));
            out.push("  else".to_owned());
            out.push(format!("    rm -f -- {}", q(place)));
            out.push("  fi".to_owned());
            out.push("else".to_owned());
            posix_say(&[format!("Already gone: {place}")], "  ", out);
            out.push("fi".to_owned());
        }
        Act::RemoveEmpty { place } => {
            let place = text(place);
            out.push(format!(
                "if [ -d {} ] && [ ! -L {} ]; then",
                q(place),
                q(place)
            ));
            out.push(format!("  rmdir -- {}", q(place)));
            out.push("fi".to_owned());
        }
    }
}

/// The PowerShell form: the text begins with a byte order mark, so a
/// caller that writes it as UTF-8 gives Windows PowerShell 5.1 the file
/// it reads right (S6: without it, every name that is not ASCII came out
/// changed).
pub(crate) fn powershell_script(body: &Body, header: &Header<'_>) -> String {
    let q = quote_powershell;
    let n = body.acts.len();
    let mut out: Vec<String> = vec!["#Requires -Version 5.1".to_owned()];
    if body.deletes_for_good() {
        out.push("# Deletes for good.".to_owned());
    }
    out.push("Set-StrictMode -Version Latest".to_owned());
    out.push("$ErrorActionPreference = 'Stop'".to_owned());
    out.push(format!("# {}", body.what()));
    out.push(format!("# The plan: {}", body.from));
    out.push(format!(
        "# Written {} by diroxide {}.",
        header.date, header.version
    ));
    out.push("# It changes nothing unless started with -Run:".to_owned());
    out.push(format!(
        "#   powershell -NoProfile -File {}  lists the steps",
        header.file_name
    ));
    out.push(format!(
        "#   powershell -NoProfile -File {} -Run  does them",
        header.file_name
    ));
    out.push("# Where scripts are not allowed to run, add".to_owned());
    out.push("# -ExecutionPolicy Bypass after -NoProfile; it changes no setting.".to_owned());
    out.push("# A name that is taken stops it; nothing is written over.".to_owned());
    out.push("if ($args.Count -eq 0) {".to_owned());
    for (at, (_, line)) in body.acts.iter().enumerate() {
        let said = format!("Step {} of {n}: {line}", at + 1);
        out.push(format!("  Write-Output {}", q(&said)));
    }
    out.push(format!("  Write-Output {}", q(&dry_run_line(n))));
    out.push("  exit 0".to_owned());
    out.push("}".to_owned());
    out.push("if ($args.Count -ne 1 -or $args[0] -ne '-Run') {".to_owned());
    out.push(format!(
        "  Write-Output {}",
        q("Nothing changed: use -Run, or nothing.")
    ));
    out.push("  exit 2".to_owned());
    out.push("}".to_owned());
    for (at, (act, line)) in body.acts.iter().enumerate() {
        let step = step_word(at + 1, n);
        out.push(format!("# Step {} of {n}", at + 1));
        out.push(format!(
            "Write-Output {}",
            q(&format!("Step {} of {n}: {line}", at + 1))
        ));
        powershell_act(act, &step, &mut out);
    }
    out.push(format!("Write-Output {}", q(&done_line(n))));
    let mut script = String::from("\u{FEFF}");
    script.push_str(&out.join("\r\n"));
    script.push_str("\r\n");
    script
}

fn powershell_taken(to: &str, step: &str, indent: &str, out: &mut Vec<String>) {
    let q = quote_powershell;
    out.push(format!("{indent}if (Test-Path -LiteralPath {}) {{", q(to)));
    out.push(format!(
        "{indent}  Write-Output {}",
        q(&format!("Stopped at {step}: name taken"))
    ));
    out.push(format!(
        "{indent}  Write-Output {}",
        q(&format!("Taken: {to}"))
    ));
    out.push(format!("{indent}  exit 1"));
    out.push(format!("{indent}}}"));
}

fn powershell_folder(path: &str) -> String {
    format!(
        "(Test-Path -LiteralPath {} -PathType Container)",
        quote_powershell(path)
    )
}

fn powershell_act(act: &Act, step: &str, out: &mut Vec<String>) {
    let q = quote_powershell;
    match act {
        Act::Copy { from, to } => {
            let (from, to) = (text(from), text(to));
            out.push(format!("if {} {{", powershell_folder(from)));
            out.push(format!("  if (-not {}) {{", powershell_folder(to)));
            powershell_taken(to, step, "    ", out);
            out.push(format!(
                "    [void][System.IO.Directory]::CreateDirectory({})",
                q(to)
            ));
            out.push("  }".to_owned());
            out.push("} else {".to_owned());
            powershell_taken(to, step, "  ", out);
            out.push(format!(
                "  [System.IO.File]::Copy({}, {}, $false)",
                q(from),
                q(to)
            ));
            out.push("}".to_owned());
        }
        Act::Move {
            from,
            to,
            case_only,
        } => {
            let (from, to) = (text(from), text(to));
            if !case_only {
                powershell_taken(to, step, "", out);
            }
            powershell_move(from, to, out);
        }
        Act::Hop { from, via, to } => {
            let (from, via, to) = (text(from), text(via), text(to));
            powershell_taken(via, step, "", out);
            powershell_move(from, via, out);
            powershell_taken(to, step, "", out);
            powershell_move(via, to, out);
        }
        Act::MakeFolder { place } => {
            let place = text(place);
            out.push(format!("if (-not {}) {{", powershell_folder(place)));
            powershell_taken(place, step, "  ", out);
            out.push(format!(
                "  [void][System.IO.Directory]::CreateDirectory({})",
                q(place)
            ));
            out.push("}".to_owned());
        }
        Act::Remove { place } => {
            let mut folders = Vec::new();
            let mut up = place.parent();
            while let Some(folder) = up {
                if folder.is_root() {
                    break;
                }
                up = folder.parent();
                folders.push(folder);
            }
            let place = text(place);
            out.push(format!("if (Test-Path -LiteralPath {}) {{", q(place)));
            for folder in &folders {
                let folder = text(folder);
                out.push(format!(
                    "  if ((Get-Item -LiteralPath {} -Force).Attributes -band [System.IO.FileAttributes]::ReparsePoint) {{",
                    q(folder)
                ));
                out.push(format!(
                    "    Write-Output {}",
                    q(&format!("Stopped at {step}: folder is a link"))
                ));
                out.push(format!(
                    "    Write-Output {}",
                    q(&format!("Link: {folder}"))
                ));
                out.push("    exit 1".to_owned());
                out.push("  }".to_owned());
            }
            out.push(format!(
                "  Write-Output {}",
                q(&format!("Deleting for good: {place}"))
            ));
            out.push(format!(
                "  if ((Get-Item -LiteralPath {} -Force).PSIsContainer) {{",
                q(place)
            ));
            out.push(format!(
                "    [System.IO.Directory]::Delete({}, $false)",
                q(place)
            ));
            out.push("  } else {".to_owned());
            out.push(format!("    [System.IO.File]::Delete({})", q(place)));
            out.push("  }".to_owned());
            out.push("} else {".to_owned());
            out.push(format!(
                "  Write-Output {}",
                q(&format!("Already gone: {place}"))
            ));
            out.push("}".to_owned());
        }
        Act::RemoveEmpty { place } => {
            let place = text(place);
            out.push(format!("if {} {{", powershell_folder(place)));
            out.push(format!(
                "  [System.IO.Directory]::Delete({}, $false)",
                q(place)
            ));
            out.push("}".to_owned());
        }
    }
}

fn powershell_move(from: &str, to: &str, out: &mut Vec<String>) {
    let q = quote_powershell;
    out.push(format!("if {} {{", powershell_folder(from)));
    out.push(format!(
        "  [System.IO.Directory]::Move({}, {})",
        q(from),
        q(to)
    ));
    out.push("} else {".to_owned());
    out.push(format!("  [System.IO.File]::Move({}, {})", q(from), q(to)));
    out.push("}".to_owned());
}
