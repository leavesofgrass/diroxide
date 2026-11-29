//! The GitHub half through the fake host and a fake GitHub CLI: recorded
//! answers the tests write, a placeholder account on a placeholder host,
//! and nothing that reaches a network. No real gh ever runs here: without
//! a fake, the host "does not find" gh.

use serde_json::Value;

use super::support::{FakeHost, host, ran, signed_in_gh};
use diro_git::github::lines;

/// The cells of a line, as the Braille display counts them.
fn cells(line: &str) -> usize {
    line.chars().count()
}

/// Every gh call's arguments, joined, for a check that nothing secret or
/// personal was passed.
fn gh_args(host: &FakeHost) -> Vec<String> {
    host.seen
        .gh_calls
        .iter()
        .map(|p| {
            p["args"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a.as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

/// No gh call passed a token or asked gh to show one, and every call
/// told gh never to ask.
fn nothing_secret_passed(host: &FakeHost) {
    for call in &host.seen.gh_calls {
        assert_eq!(call["env"]["GH_PROMPT_DISABLED"], "1");
        assert!(
            call.get("stdin")
                .is_none_or(|s| !s.as_str().unwrap_or("").contains("gho_"))
        );
    }
    for line in gh_args(host) {
        assert!(!line.contains("--show-token"), "{line}");
        assert!(!line.contains("gho_"), "{line}");
        assert!(!line.contains("--with-token"), "{line}");
        assert!(!line.contains("auth login"), "{line}");
    }
}

#[test]
fn a_missing_gh_is_said_with_its_next_step() {
    let (git, mut host) = host();
    host.command("gh_check", git.path(), &[]).unwrap();
    assert_eq!(host.seen.said[0].0, lines::GH_NOT_FOUND);
    assert_eq!(host.seen.said[0].1, "warning");
    assert_eq!(host.seen.said[1].0, lines::GET_GH);
    assert_eq!(cells(lines::GH_NOT_FOUND), 20);
    // gh was looked for through the host, never anything else.
    assert_eq!(host.seen.programs, ["gh"]);
}

#[test]
fn an_old_gh_and_a_signed_out_gh_say_why_in_words() {
    let (git, mut host) = host();
    host.gh = Some(Box::new(|args: &[String], _: &Value| {
        if args == ["--version"] {
            ran(0, "gh version 1.14.0 (2021-08-04)\n", "")
        } else {
            ran(1, "", "unexpected")
        }
    }));
    host.command("gh_check", git.path(), &[]).unwrap();
    assert_eq!(
        host.seen.said[0].0,
        "GitHub CLI is too old: 1.14, needs 2.0"
    );
    assert_eq!(cells(&host.seen.said[0].0), 38);

    let (git, mut host) = super::support::host();
    host.gh = Some(Box::new(|args: &[String], _: &Value| match args {
        [v] if v == "--version" => ran(0, "gh version 2.63.2 (2024-12-05)\n", ""),
        _ => ran(
            1,
            "",
            "You are not logged into any GitHub hosts. To log in, run: gh auth login\n",
        ),
    }));
    host.command("gh_check", git.path(), &[]).unwrap();
    assert_eq!(host.seen.said[0].0, "GitHub CLI is not signed in");
    assert_eq!(cells(&host.seen.said[0].0), 27);
    assert_eq!(host.seen.said[1].0, lines::SIGN_IN_GH);
    // The plugin never signs in for the owner.
    nothing_secret_passed(&host);
}

#[test]
fn a_signed_in_gh_says_its_host_and_never_the_account() {
    let (git, mut host) = host();
    host.gh = Some(signed_in_gh(|_: &[String], _: &Value| {
        ran(1, "", "unexpected")
    }));
    host.command("gh_check", git.path(), &[]).unwrap();
    let said = host.seen.last_said().to_owned();
    assert_eq!(said, "GitHub CLI is signed in: example.invalid");
    assert_eq!(cells(&said), 40);
    assert!(!host.seen.all_said().contains("ada-example"));
    assert_eq!(gh_args(&host), ["--version", "auth status"]);
    // The version is read once a session; the check reads the sign-in
    // again, since the owner asked.
    host.command("gh_check", git.path(), &[]).unwrap();
    assert_eq!(gh_args(&host), ["--version", "auth status", "auth status"]);
    nothing_secret_passed(&host);
    // Nothing the plugin keeps shows the account's name.
    assert!(!format!("{:?}", host.plugin).contains("ada-example"));
}
