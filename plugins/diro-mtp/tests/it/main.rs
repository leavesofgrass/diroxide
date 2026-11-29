//! The phone plugin's tests. Every phone here is the crate's virtual
//! device over a folder under the build's target folder, or a fake of the
//! tests' own (`phones.rs`); no test lists, opens or asks for a real
//! device, and the one test that starts the built program gives it a
//! manifest with no provider, so no call of the conformance suite can
//! reach the code that would.

// Test helpers may unwrap: a failure is the test's failure.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod guard;
mod limits;
mod phones;
mod read;
mod spool;
mod waiting;
mod write;

use std::path::{Path, PathBuf};

use diroxide_plugins::Manifest;
use diroxide_plugins::conformance::{Group, Verdict, run};

/// The built plugin program.
fn plugin_exe() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_diro-mtp"))
}

/// The plugin's own manifest with its program replaced by `exe` and its
/// `[[provider]]` table taken out, in a folder of its own under `root`.
fn plugin_folder_without_provider(root: &Path, exe: &Path) -> PathBuf {
    let manifest =
        std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("plugin.toml")).unwrap();
    let command = format!("['{}']", exe.display());
    let manifest = manifest
        .replace("[\"./diro-mtp.exe\"]", &command)
        .replace("[\"./diro-mtp\"]", &command);
    let at = manifest.find("[[provider]]").unwrap();
    let manifest = &manifest[..at];
    assert!(
        Manifest::from_toml(manifest).unwrap().providers.is_empty(),
        "the copy declares no provider"
    );
    let folder = root.join("mtp");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("plugin.toml"), manifest).unwrap();
    folder
}

#[test]
fn the_manifest_declares_the_phones_and_what_mtp_cannot_do() {
    let text = include_str!("../../plugin.toml");
    let report = Manifest::check(text);
    assert_eq!(report.text().trim(), "Pass.", "{}", report.text());
    let manifest = Manifest::from_toml(text).unwrap();
    assert_eq!(manifest.id, "mtp");
    assert_eq!(manifest.name, diro_mtp::plugin::NAME);
    assert_eq!(manifest.providers.len(), 1);
    let provider = &manifest.providers[0];
    assert_eq!(provider.scheme, "mtp");
    assert_eq!(provider.max_name_length, Some(254));
    for flag in [
        "trash",
        "links",
        "attributes",
        "watch",
        "server_side_copy",
        "atomic_rename",
        "case_sensitive",
    ] {
        assert!(!provider.flags.contains(flag), "{flag}");
    }
    assert!(provider.flags.contains("writable"));
    for method in ["trash", "set_attributes", "copy", "watch", "copy_hint"] {
        assert!(!provider.methods.contains(method), "{method}");
    }
    for method in [
        "connect",
        "list",
        "stat",
        "read",
        "write_begin",
        "write_chunk",
        "write_end",
        "create_dir",
        "rename",
        "remove",
        "volumes",
        "places",
    ] {
        assert!(provider.methods.contains(method), "{method}");
    }
    assert!(manifest.commands.is_empty(), "no command");
    assert!(manifest.permissions.tools.is_empty(), "no tool");
    assert!(manifest.permissions.launch.is_empty(), "no program");
    // The host's request limit is left alone: no `request` line, no
    // "none".
    assert!(!text.contains("[timeouts]"));
    assert!(!text.contains("request ="));
}

#[test]
fn the_built_program_passes_the_suite_with_no_provider_declared() {
    // The copy has no [[provider]], so the suite's provider group (which
    // lists and opens places) is skipped: nothing reaches a device path.
    let root = phones::scratch();
    let report = run(&plugin_folder_without_provider(root.path(), &plugin_exe()));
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

#[test]
fn the_fuzz_body_takes_any_text() {
    for text in [
        "mtp://pixel-7/s/DCIM/a.jpg",
        "mtp://pixel-7/s/../../x",
        "mtp://",
        "mtp://a/b/c/",
        "mtp:// /x",
        "\u{0}",
        "mtp://p/s/a\u{7}",
        "mtp://p/s/a!b.zip!c",
    ] {
        diro_mtp::fuzzing::place(text.as_bytes());
    }
    diro_mtp::fuzzing::place(&[0xff, 0xfe]);
}
