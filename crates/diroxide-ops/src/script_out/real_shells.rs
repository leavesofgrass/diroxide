//! The one allowed real-program test group (plan commit 23): each name
//! of spike S6's corpus that the writer accepts is quoted by this module
//! and handed to `sh`, `dash` and `bash` (in the container) or to Windows
//! PowerShell 5.1 (natively), through a script that only prints its
//! arguments back as hex. The test checks that exactly one argument
//! arrived and that its bytes are the name's.
//!
//! **Off by default, run only in the lead's check:** every test here is
//! ignored, and does nothing even with `--ignored` unless
//! `DIRO_REAL_SHELLS=1` is set as well. The only file it writes is its own
//! script, with a plain name (`line.sh` or `line.ps1`), rewritten for each
//! case in `script-out-shells` under the build's target folder. Nothing is
//! copied, moved or removed, and no name of the corpus is ever a file
//! name.

use std::path::PathBuf;
use std::process::Command;

use super::corpus::{Expect, corpus};
use super::{quote_posix, quote_powershell};

/// Whether the lead asked for the real shells.
fn asked() -> bool {
    std::env::var("DIRO_REAL_SHELLS").is_ok_and(|value| value == "1")
}

/// The folder the test's own script goes in, under the target folder.
fn run_folder() -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target"),
        PathBuf::from,
    );
    target.join("script-out-shells")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether the output says one argument, holding these bytes.
fn carried(name: &str, output: &std::process::Output) -> Result<(), String> {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut lines = stdout.lines().map(|line| line.trim_end_matches('\r'));
    match lines.next() {
        Some("argc=1") => {}
        other => {
            return Err(format!(
                "{other:?}, {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
    }
    let got = lines.next().unwrap_or_default();
    if got == hex(name.as_bytes()) {
        Ok(())
    } else {
        Err(format!("got {got}, want {}", hex(name.as_bytes())))
    }
}

/// The POSIX helper: a shell function that prints its argument count,
/// then each argument as hex, through `od`.
const POSIX_HELPER: &str = "#!/bin/sh
set -eu
set -f
set -C
show() {
  printf 'argc=%s\\n' \"$#\"
  for arg in \"$@\"; do
    printf '%s' \"$arg\" | od -An -v -tx1 | tr -d ' \\n'
    printf '\\n'
  done
}
";

#[test]
#[ignore = "real shells: the lead's check only, with DIRO_REAL_SHELLS=1"]
fn real_shells_posix_carry_every_accepted_name() {
    if !asked() || cfg!(windows) {
        return;
    }
    let folder = run_folder();
    std::fs::create_dir_all(&folder).unwrap();
    let script = folder.join("line.sh");
    let mut failed = Vec::new();
    let mut tried = 0;
    for shell in ["sh", "dash", "bash"] {
        let found = Command::new(shell)
            .args(["-c", ":"])
            .output()
            .is_ok_and(|out| out.status.success());
        if !found {
            println!("Not found: {shell}");
            continue;
        }
        for case in corpus().iter().filter(|c| c.expect != Expect::Refused) {
            let body = format!("{POSIX_HELPER}show {}\n", quote_posix(&case.name));
            std::fs::write(&script, body).unwrap();
            let output = Command::new(shell).arg(&script).output().unwrap();
            tried += 1;
            if let Err(why) = carried(&case.name, &output) {
                failed.push(format!("{shell}, {}: {why}", case.label));
            }
        }
    }
    println!("Carried {} of {tried}", tried - failed.len());
    assert!(failed.is_empty(), "{failed:#?}");
}

/// The PowerShell helper, the spike's: a function that takes the name
/// through `-LiteralPath`, never a native program.
const POWERSHELL_HELPER: &str = "#Requires -Version 5.1\r
Set-StrictMode -Version Latest\r
$ErrorActionPreference = 'Stop'\r
function Show-ScriptArg {\r
  param([string]$LiteralPath, [Parameter(ValueFromRemainingArguments = $true)][object[]]$Rest)\r
  if ($null -eq $Rest) { $Rest = @() }\r
  'argc=' + (1 + $Rest.Count)\r
  $all = @($LiteralPath) + @($Rest | ForEach-Object { [string]$_ })\r
  foreach ($a in $all) { (([Text.Encoding]::UTF8.GetBytes($a)) | ForEach-Object { $_.ToString('x2') }) -join '' }\r
}\r
";

#[test]
#[ignore = "real shells: the lead's check only, with DIRO_REAL_SHELLS=1"]
fn real_shells_powershell_carries_every_accepted_name() {
    if !asked() || !cfg!(windows) {
        return;
    }
    let folder = run_folder();
    std::fs::create_dir_all(&folder).unwrap();
    let script = folder.join("line.ps1");
    let mut failed = Vec::new();
    let mut tried = 0;
    for case in corpus().iter().filter(|c| c.expect == Expect::Written) {
        let mut body = String::from("\u{FEFF}");
        body.push_str(POWERSHELL_HELPER);
        body.push_str(&format!(
            "Show-ScriptArg -LiteralPath {}\r\n",
            quote_powershell(&case.name)
        ));
        std::fs::write(&script, body).unwrap();
        let output = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
            ])
            .arg(&script)
            .output()
            .unwrap();
        tried += 1;
        if let Err(why) = carried(&case.name, &output) {
            failed.push(format!("{}: {why}", case.label));
        }
    }
    println!("Carried {} of {tried}", tried - failed.len());
    assert!(failed.is_empty(), "{failed:#?}");
}
