//! The phone plugin's skeleton through the host's own checks: its
//! manifest, and the conformance suite against the built program, which
//! plays the handshake and the session's rules. No test here opens, lists
//! or asks for a device of any kind.

// Test helpers may unwrap: a failure is the test's failure.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};

use diroxide_plugins::Manifest;
use diroxide_plugins::conformance::{Group, Verdict, run};

/// The built plugin program.
fn plugin_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_diro-mtp"))
}

/// The plugin's own manifest with its program replaced by `exe`, in a
/// folder of its own under `root`.
fn plugin_folder(root: &Path, exe: &Path) -> PathBuf {
    let manifest =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin.toml")).unwrap();
    let command = format!("['{}']", exe.display());
    let manifest = manifest
        .replace("[\"./diro-mtp.exe\"]", &command)
        .replace("[\"./diro-mtp\"]", &command);
    let folder = root.join("mtp");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("plugin.toml"), manifest).unwrap();
    folder
}

/// A folder for the test under the build's target folder, never the
/// system's temporary folder.
fn scratch() -> tempfile::TempDir {
    let exe = std::env::current_exe().unwrap();
    let base = exe
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .join("mtp-it-tmp");
    std::fs::create_dir_all(&base).unwrap();
    tempfile::Builder::new()
        .prefix("mtp-")
        .tempdir_in(base)
        .unwrap()
}

#[test]
fn the_skeleton_answers_the_handshake_and_declares_nothing() {
    // The manifest reads, keeps the 40-cell rule, and lists nothing yet.
    let text = include_str!("../../plugin.toml");
    let report = Manifest::check(text);
    assert_eq!(report.text().trim(), "Pass.", "{}", report.text());
    let manifest = Manifest::from_toml(text).unwrap();
    assert_eq!(manifest.id, "mtp");
    assert_eq!(manifest.name, diro_mtp::plugin::NAME);
    assert!(manifest.providers.is_empty(), "no place yet");
    assert!(manifest.commands.is_empty(), "no command yet");
    assert!(manifest.permissions.tools.is_empty(), "no tool");
    assert!(manifest.permissions.launch.is_empty(), "no program");
    assert!(manifest.permissions.commands.is_empty());

    // The built program, through the suite: the handshake, the framing
    // and the method rules pass; there is nothing else to play.
    let root = scratch();
    let report = run(&plugin_folder(root.path(), &plugin_exe()));
    assert!(report.passed(), "{}", report.text());
    for group in [
        Group::Manifest,
        Group::Accessibility,
        Group::Lifecycle,
        Group::Framing,
        Group::Methods,
    ] {
        assert!(
            matches!(report.verdict(group), Some(Verdict::Pass(_))),
            "{group:?}: {}",
            report.text()
        );
    }
    for group in [Group::Commands, Group::Providers] {
        assert!(
            matches!(report.verdict(group), Some(Verdict::Skipped(_))),
            "{group:?}: {}",
            report.text()
        );
    }
}
