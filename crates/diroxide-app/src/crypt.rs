//! The Encryption submenu's words, and what its commands ask of the
//! runtime (alpha 4, lane AE; R29 3.2 to 3.5, ADR-0015). The app's side
//! is `app::crypt_ui`, the runtime's `runtime::crypt`.
//!
//! - age runs in the `diro-crypt` plugin (the Encryption component):
//!   "Encrypt with a passphrase", "Encrypt for a recipient" and "Decrypt"
//!   run its three commands, which ask every secret in hidden fields and
//!   keep none; without the plugin they offer the component, "Encrypting
//!   with age needs a plugin." After an encryption the app offers to move
//!   the originals to the trash, starting on No, and says the trash is
//!   not secure.
//! - gpg runs as the program the tools registry finds, through ops' jobs:
//!   "Encrypt with gpg" (for keys, or with a passphrase typed twice),
//!   "Decrypt with gpg" (a key the agent holds asks nothing), "Sign with
//!   gpg" (a detached signature) and "Verify signature" (gpg or minisign,
//!   the verdict first). A passphrase goes through the masked prompt,
//!   never a command line.

use diroxide_core::{CommandId, JobId, Place};
use diroxide_ops::crypt::{GpgOptions, GpgPlan, GpgReport, SignatureCheck, SignatureVerdict};

/// What the gpg commands and Verify signature ask of the runtime. Its
/// `Debug` never prints a minisign key (alpha 6, lane VF): the check is
/// shown by its signature and file only.
#[derive(Clone, PartialEq)]
pub enum CryptAsk {
    /// Plan a gpg job on a worker; answered with [`CryptNote::Planned`].
    Plan {
        /// The job.
        job: JobId,
        /// The files.
        sources: Vec<Place>,
        /// What to do.
        options: GpgOptions,
    },
    /// Run a plan the owner confirmed; answered with
    /// [`CryptNote::Finished`].
    Run(GpgToRun),
    /// Check one signature; answered with [`CryptNote::Verified`].
    Verify {
        /// The file the owner chose, for the words.
        file: Place,
        /// What to check.
        check: Box<SignatureCheck>,
    },
}

/// A gpg plan the owner confirmed; two are equal when they are the same
/// job's.
#[derive(Clone, Debug)]
pub struct GpgToRun(pub Box<GpgPlan>);

impl PartialEq for GpgToRun {
    fn eq(&self, other: &Self) -> bool {
        self.0.job == other.0.job
    }
}

impl Eq for GpgToRun {}

/// What the runtime answers the gpg commands and Verify signature. Its
/// `Debug` never prints a minisign key, as [`CryptAsk`]'s.
pub enum CryptNote {
    /// A plan, or the sentence why there is none.
    Planned {
        /// The job.
        job: JobId,
        /// The plan, or why not.
        result: Result<Box<GpgPlan>, String>,
    },
    /// A gpg job ended.
    Finished(Box<GpgReport>),
    /// A signature's verdict.
    Verified {
        /// The file the owner chose.
        file: Place,
        /// What was checked.
        check: Box<SignatureCheck>,
        /// The verdict.
        verdict: Box<SignatureVerdict>,
    },
}

/// A signature check in debug text without its minisign key: whether one
/// is set, never its text or its path.
struct CheckShown<'a>(&'a SignatureCheck);

impl std::fmt::Debug for CheckShown<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let key = self.0.minisign_key.as_ref().map(|_| "set, hidden");
        f.debug_struct("SignatureCheck")
            .field("signature", &self.0.signature)
            .field("data", &self.0.data)
            .field("minisign_key", &key)
            .finish()
    }
}

impl std::fmt::Debug for CryptAsk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CryptAsk::Plan {
                job,
                sources,
                options,
            } => f
                .debug_struct("Plan")
                .field("job", job)
                .field("sources", sources)
                .field("options", options)
                .finish(),
            CryptAsk::Run(plan) => f.debug_tuple("Run").field(plan).finish(),
            CryptAsk::Verify { file, check } => f
                .debug_struct("Verify")
                .field("file", file)
                .field("check", &CheckShown(check))
                .finish(),
        }
    }
}

impl std::fmt::Debug for CryptNote {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CryptNote::Planned { job, result } => f
                .debug_struct("Planned")
                .field("job", job)
                .field("result", result)
                .finish(),
            CryptNote::Finished(report) => f.debug_tuple("Finished").field(report).finish(),
            CryptNote::Verified {
                file,
                check,
                verdict,
            } => f
                .debug_struct("Verified")
                .field("file", file)
                .field("check", &CheckShown(check))
                .field("verdict", verdict)
                .finish(),
        }
    }
}

/// The Encryption submenu's state for the session (alpha 6, lane VF):
/// the minisign public key remembered after a good check. It is the key's
/// own text, read once, never a path, held in memory and gone at exit;
/// nothing of it is written anywhere. Its `Debug` prints no key.
#[derive(Clone, Default)]
pub struct CryptState {
    /// The remembered public key's line, when one is.
    remembered: Option<String>,
    /// The signature now being checked with the remembered key, so its
    /// verdict says so.
    with_remembered: Option<Place>,
}

impl std::fmt::Debug for CryptState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let key = self.remembered.as_ref().map(|_| "remembered key, hidden");
        f.debug_struct("CryptState")
            .field("remembered", &key)
            .field("with_remembered", &self.with_remembered)
            .finish()
    }
}

impl CryptState {
    /// Whether a key is remembered.
    pub fn has_remembered_key(&self) -> bool {
        self.remembered.is_some()
    }

    /// Remembers the key a good check used, when it is the key's own
    /// text (a path is never kept); `true` when the remembered key is new
    /// or another than before, so it is said once.
    pub fn remember_minisign_key(&mut self, key: &diroxide_ops::crypt::MinisignKey) -> bool {
        let diroxide_ops::crypt::MinisignKey::Text(text) = key else {
            return false;
        };
        let Some(line) = minisign_key_line(text) else {
            return false;
        };
        if self.remembered.as_deref() == Some(line) {
            return false;
        }
        self.remembered = Some(line.to_owned());
        true
    }

    /// The remembered key, as its text, for a check the owner chose it
    /// for; the check's verdict will say so.
    pub fn use_remembered_key(
        &mut self,
        signature: &Place,
    ) -> Option<diroxide_ops::crypt::MinisignKey> {
        let line = self.remembered.clone()?;
        self.with_remembered = Some(signature.clone());
        Some(diroxide_ops::crypt::MinisignKey::Text(line))
    }

    /// Whether the check of `signature` used the remembered key; asked
    /// once, by its verdict.
    pub fn checked_with_remembered(&mut self, signature: &Place) -> bool {
        if self.with_remembered.as_ref() == Some(signature) {
            self.with_remembered = None;
            return true;
        }
        false
    }

    /// Forgets the remembered key; `true` when one was.
    pub fn forget_minisign_key(&mut self) -> bool {
        self.with_remembered = None;
        self.remembered.take().is_some()
    }
}

/// A minisign public key's line in its text: the last non-empty line that
/// is not the "untrusted comment:" line.
fn minisign_key_line(text: &str) -> Option<&str> {
    text.lines()
        .map(str::trim)
        .rfind(|l| !l.is_empty() && !l.starts_with("untrusted comment:"))
}

/// The most a public key file may hold, as the check reads it.
const KEY_FILE_MAX: u64 = 64 * 1024;

/// A typed minisign key read once: a key file's path becomes the file's
/// text, so the key checked is the key kept, and a file changed later
/// changes nothing. A file that cannot be read stays a path, which the
/// check then says it cannot read.
pub fn minisign_key_read_once(
    key: diroxide_ops::crypt::MinisignKey,
) -> diroxide_ops::crypt::MinisignKey {
    use diroxide_ops::crypt::MinisignKey;
    use std::io::Read as _;
    let MinisignKey::File(path) = &key else {
        return key;
    };
    let Ok(file) = std::fs::File::open(path) else {
        return key;
    };
    let mut text = String::new();
    match file.take(KEY_FILE_MAX + 1).read_to_string(&mut text) {
        Ok(read) if read as u64 <= KEY_FILE_MAX => MinisignKey::Text(text),
        _ => key,
    }
}

/// The rows offered before the key's field when a key is remembered: its
/// id and its words, the remembered key first.
pub const MINISIGN_KEY_ROWS: [(&str, &str); 3] = [
    ("remembered", "Remembered key: use it"),
    ("another", "Another key"),
    ("forget", "Forget the remembered key"),
];

/// The title of those rows (29 cells).
pub const MINISIGN_CHOICE_TITLE: &str = "Check with which minisign key";

/// Said once, when a good check's key becomes the remembered one.
pub const KEY_REMEMBERED: &str = "Key remembered for this session.";

/// Said with the verdict of a check made with the remembered key.
pub const CHECKED_WITH_REMEMBERED: &str = "Checked with the remembered key.";

/// Said on Forget the remembered key, before the key's field.
pub const KEY_FORGOTTEN: &str = "Remembered key forgotten.";

/// The field for Encrypt with gpg: the recipients, or empty for a
/// passphrase (40 cells).
pub const RECIPIENTS_LABEL: &str = "Encrypt for gpg keys (empty: passphrase)";

/// The field for Sign with gpg (39 cells).
pub const SIGNER_LABEL: &str = "Sign with gpg key (empty: your default)";

/// The field for a minisign public key (37 cells).
pub const MINISIGN_KEY_LABEL: &str = "minisign public key: a file or pasted";

/// The keys typed in the recipients field: split at commas, semicolons
/// and spaces, empty parts dropped.
pub fn recipients_of(text: &str) -> Vec<String> {
    text.split([',', ';', ' ', '\t'])
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A minisign key as typed: a pasted key (minisign's base64 starts
/// "RW") or a file's path, relative to `folder` when it is not whole.
pub fn minisign_key_of(
    text: &str,
    folder: Option<&std::path::Path>,
) -> diroxide_ops::crypt::MinisignKey {
    use diroxide_ops::crypt::MinisignKey;
    let text = text.trim();
    if text.starts_with("RW") && !text.contains(['/', '\\']) {
        return MinisignKey::Text(text.to_owned());
    }
    let path = std::path::PathBuf::from(text);
    match folder {
        Some(folder) if path.is_relative() => MinisignKey::File(folder.join(path)),
        _ => MinisignKey::File(path),
    }
}

/// Said when a file has no signature beside it: "No signature beside
/// report.pdf".
pub fn no_signature(name: &str) -> String {
    format!("No signature beside {name}")
}

/// Said after the verdict when the signature checked is the checksum
/// list's, not the file's own.
pub fn list_signature(list: &str) -> String {
    format!("That signature is on {list}; Verify checksum uses it.")
}

/// The line when a gpg plan cannot be made: gpg missing is a sentence of
/// its own ("gpg not found. Install GnuPG first."), the rest "Could not
/// encrypt: no recipient was given."
pub fn plan_refused(verb: &str, error: &diroxide_ops::crypt::GpgError) -> String {
    match error {
        diroxide_ops::crypt::GpgError::Missing => error.to_string(),
        other => format!("Could not {verb}: {other}."),
    }
}

/// The encryption plugin's id: its commands are `crypt.encrypt_passphrase`,
/// `crypt.encrypt_recipient` and `crypt.decrypt`.
pub const PLUGIN: &str = "crypt";

/// The components' feature the plugin serves.
pub const FEATURE: &str = "encryption";

/// The plugin's command a submenu item runs: `crypt.decrypt`.
pub fn plugin_command(local: &str) -> Option<CommandId> {
    CommandId::new(format!("{PLUGIN}.{local}")).ok()
}

/// Said when the plugin is not here and no component list can offer it:
/// "Encrypting with age needs a plugin. Manage optional components gets
/// it."
pub fn needs_plugin() -> String {
    format!(
        "{} needs a plugin. Manage optional components gets it.",
        diroxide_components::messages::feature_words(FEATURE)
    )
}

/// The question after an encryption, which starts on No: "Move the
/// original to the trash", "Move the 3 originals to the trash" (the
/// dialog adds "? No is the default. y or n").
pub fn trash_question(originals: usize) -> String {
    if originals == 1 {
        "Move the original to the trash".to_owned()
    } else {
        format!("Move the {originals} originals to the trash")
    }
}

/// The line under it: the trash keeps what it holds.
pub fn trash_not_secure(originals: usize) -> String {
    if originals == 1 {
        "The trash is not secure: the original can be restored from it.".to_owned()
    } else {
        "The trash is not secure: the originals can be restored from it.".to_owned()
    }
}

/// Said on No: nothing moved.
pub const ORIGINALS_STAY: &str = "The originals stay where they are.";

/// What an encryption command of the plugin made: each source and its
/// output, from the command's answer (`made: [{from, to}]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    /// Whether the files were encrypted (so the originals may go to the
    /// trash) rather than decrypted.
    pub encrypted: bool,
    /// Each source and what it made.
    pub pairs: Vec<(Place, Place)>,
}

/// What the plugin's answer says it made, for a command of the
/// encryption plugin: `None` for any other command or an answer with
/// nothing made.
pub fn made_by(command: &CommandId, answer: &serde_json::Value) -> Option<Made> {
    let (plugin, local) = command.as_str().split_once('.')?;
    if plugin != PLUGIN {
        return None;
    }
    let encrypted = match local {
        "encrypt_passphrase" | "encrypt_recipient" => true,
        "decrypt" => false,
        _ => return None,
    };
    let pairs: Vec<(Place, Place)> = answer
        .get("made")?
        .as_array()?
        .iter()
        .filter_map(|pair| {
            let from = Place::parse(pair.get("from")?.as_str()?).ok()?;
            let to = Place::parse(pair.get("to")?.as_str()?).ok()?;
            // A file made beside its source, never elsewhere.
            (to.parent() == from.parent()).then_some((from, to))
        })
        .collect();
    (!pairs.is_empty()).then_some(Made { encrypted, pairs })
}

#[cfg(test)]
mod tests {
    use super::*;
    use diroxide_core::format::BRAILLE_CELLS;
    use serde_json::json;

    fn local(name: &str) -> String {
        if cfg!(windows) {
            format!("D:\\work\\{name}")
        } else {
            format!("/work/{name}")
        }
    }

    #[test]
    fn the_words_say_their_meaning_first() {
        assert_eq!(
            needs_plugin(),
            "Encrypting with age needs a plugin. Manage optional components gets it."
        );
        assert!(needs_plugin().split('.').next().unwrap().chars().count() <= BRAILLE_CELLS);
        for line in [
            trash_question(1),
            trash_question(3),
            ORIGINALS_STAY.to_owned(),
        ] {
            assert!(line.chars().count() <= BRAILLE_CELLS, "{line}");
        }
        assert!(trash_not_secure(1).starts_with("The trash is not secure"));
        assert_eq!(
            plugin_command("decrypt").map(|c| c.to_string()),
            Some("crypt.decrypt".to_owned())
        );
        for line in [RECIPIENTS_LABEL, SIGNER_LABEL, MINISIGN_KEY_LABEL] {
            assert!(line.chars().count() <= BRAILLE_CELLS, "{line}");
        }
        assert_eq!(no_signature("report.pdf"), "No signature beside report.pdf");
        assert_eq!(
            plan_refused("encrypt", &diroxide_ops::crypt::GpgError::Missing),
            "gpg not found. Install GnuPG first."
        );
        assert_eq!(
            plan_refused("encrypt", &diroxide_ops::crypt::GpgError::NoRecipient),
            "Could not encrypt: no recipient was given."
        );
    }

    #[test]
    fn recipients_and_keys_are_read_as_typed() {
        assert_eq!(
            recipients_of(" 4E7B, ada@example.invalid;B0B "),
            ["4E7B", "ada@example.invalid", "B0B"]
        );
        assert!(recipients_of("  ").is_empty());
        use diroxide_ops::crypt::MinisignKey;
        assert_eq!(
            minisign_key_of(
                "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3",
                None
            ),
            MinisignKey::Text(
                "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3".to_owned()
            )
        );
        let folder = std::path::Path::new("work");
        assert_eq!(
            minisign_key_of("minisign.pub", Some(folder)),
            MinisignKey::File(folder.join("minisign.pub"))
        );
    }

    /// A public key made up for the tests: never a key of the owner's.
    const TEST_KEY: &str = "RWTestKeyMadeUpForDiroxideTests0123456789AbCdEfGhIjKlMn";

    /// Whether `text` holds any six characters in a row of the key.
    fn holds_key(text: &str) -> bool {
        let key: Vec<char> = TEST_KEY.chars().collect();
        key.windows(6)
            .any(|w| text.contains(&w.iter().collect::<String>()))
    }

    #[test]
    fn the_remembered_key_words_say_their_meaning_first() {
        let counts = [
            (MINISIGN_KEY_ROWS[0].1, 22),
            (MINISIGN_KEY_ROWS[1].1, 11),
            (MINISIGN_KEY_ROWS[2].1, 25),
            (MINISIGN_CHOICE_TITLE, 29),
            (KEY_REMEMBERED, 32),
            (CHECKED_WITH_REMEMBERED, 32),
            (KEY_FORGOTTEN, 25),
        ];
        for (line, cells) in counts {
            assert_eq!(line.chars().count(), cells, "{line}");
            assert!(line.chars().next().unwrap().is_alphabetic(), "{line}");
        }
        assert_eq!(MINISIGN_KEY_ROWS[0].1, "Remembered key: use it");
        assert_eq!(MINISIGN_KEY_ROWS[1].1, "Another key");
        assert_eq!(MINISIGN_KEY_ROWS[2].1, "Forget the remembered key");
        assert_eq!(KEY_REMEMBERED, "Key remembered for this session.");
        assert_eq!(CHECKED_WITH_REMEMBERED, "Checked with the remembered key.");
    }

    /// Safety rule 4: the state's debug text holds no part of the key, a
    /// path is never remembered, and Forget drops it.
    #[test]
    fn a_remembered_key_is_its_text_never_a_path_and_never_printed() {
        use diroxide_ops::crypt::MinisignKey;
        let mut state = CryptState::default();
        assert!(!state.has_remembered_key());
        let path = std::path::PathBuf::from("keys").join("minisign.pub");
        assert!(!state.remember_minisign_key(&MinisignKey::File(path)));
        assert!(!state.has_remembered_key());
        // A minisign.pub's two lines: the key line is kept.
        let text = format!("untrusted comment: minisign public key\n{TEST_KEY}\n");
        assert!(state.remember_minisign_key(&MinisignKey::Text(text)));
        // The same key again is not said again.
        assert!(!state.remember_minisign_key(&MinisignKey::Text(TEST_KEY.to_owned())));
        let shown = format!("{state:?}");
        assert!(!holds_key(&shown), "{shown}");
        assert!(shown.contains("hidden"), "{shown}");
        let signature = Place::parse(&local("report.pdf.minisig")).unwrap();
        assert_eq!(
            state.use_remembered_key(&signature),
            Some(MinisignKey::Text(TEST_KEY.to_owned()))
        );
        assert!(!holds_key(&format!("{state:?}")));
        assert!(state.checked_with_remembered(&signature));
        assert!(!state.checked_with_remembered(&signature), "asked once");
        assert!(state.forget_minisign_key());
        assert!(!state.has_remembered_key());
        assert!(!state.forget_minisign_key());
    }

    /// Safety rule 4: the asks and notes that carry the key print none of
    /// it. (`SignatureCheck` is ops', whose own `Debug` prints the key: a
    /// contract request; no line of this crate formats it alone.)
    #[test]
    fn the_verify_ask_and_its_note_print_no_key_and_no_key_path() {
        use diroxide_ops::crypt::MinisignKey;
        let signature = Place::parse(&local("report.pdf.minisig")).unwrap();
        let file = Place::parse(&local("report.pdf")).unwrap();
        let key_path = std::path::PathBuf::from("secretfolder").join("owner-key.pub");
        for key in [
            MinisignKey::Text(TEST_KEY.to_owned()),
            MinisignKey::File(key_path),
        ] {
            let check =
                SignatureCheck::detached(signature.clone(), file.clone()).with_minisign_key(key);
            let ask = CryptAsk::Verify {
                file: file.clone(),
                check: Box::new(check.clone()),
            };
            let note = CryptNote::Verified {
                file: file.clone(),
                check: Box::new(check),
                verdict: Box::new(SignatureVerdict::Bad { key: None }),
            };
            let request = crate::request::Request::Crypt(Box::new(ask.clone()));
            for shown in [
                format!("{ask:?}"),
                format!("{note:?}"),
                format!("{request:?}"),
            ] {
                assert!(!holds_key(&shown), "{shown}");
                assert!(!shown.contains("owner-key"), "{shown}");
                assert!(!shown.contains("secretfolder"), "{shown}");
                assert!(shown.contains("set, hidden"), "{shown}");
                assert!(shown.contains("report.pdf.minisig"), "{shown}");
            }
        }
    }

    /// A key file is read once, into its text; one that cannot be read
    /// stays a path, which the check says it cannot read.
    #[test]
    fn a_key_file_is_read_once_into_its_text() {
        use diroxide_ops::crypt::MinisignKey;
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("test.pub");
        std::fs::write(&path, format!("untrusted comment: test\n{TEST_KEY}\n")).unwrap();
        let read = minisign_key_read_once(MinisignKey::File(path.clone()));
        let MinisignKey::Text(text) = &read else {
            panic!("the key file was not read");
        };
        assert!(text.contains(TEST_KEY));
        // Changed afterward: the key read stays the one checked.
        std::fs::write(&path, "another").unwrap();
        assert!(matches!(&read, MinisignKey::Text(t) if t.contains(TEST_KEY)));
        let missing = folder.path().join("missing.pub");
        assert_eq!(
            minisign_key_read_once(MinisignKey::File(missing.clone())),
            MinisignKey::File(missing)
        );
        let pasted = MinisignKey::Text(TEST_KEY.to_owned());
        assert_eq!(minisign_key_read_once(pasted.clone()), pasted);
    }

    #[test]
    fn what_the_plugin_made_is_read_from_its_answer_and_nothing_else() {
        let answer = json!({"done": 1, "skipped": 0, "failed": [],
            "made": [{"from": local("report.pdf"), "to": local("report.pdf.age")},
                     {"from": local("a.txt"), "to": "/elsewhere/a.txt.age"}]});
        let made = made_by(&plugin_command("encrypt_passphrase").unwrap(), &answer).unwrap();
        assert!(made.encrypted);
        assert_eq!(made.pairs.len(), 1, "a file made elsewhere is ignored");
        assert_eq!(made.pairs[0].1.name(), Some("report.pdf.age"));
        let decrypt = made_by(&plugin_command("decrypt").unwrap(), &answer).unwrap();
        assert!(!decrypt.encrypted);
        let other = CommandId::new("line-counter.count").unwrap();
        assert!(made_by(&other, &answer).is_none());
        let nothing = json!({"done": 0, "made": []});
        assert!(made_by(&plugin_command("decrypt").unwrap(), &nothing).is_none());
    }
}
