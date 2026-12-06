//! Every line the GitHub half says or hands the host, in one place, each
//! tested at 40 cells with its meaning first, as the git half's
//! [`crate::lines`] are. The host adds the plugin's name last, so no line
//! here names it. No line holds the account's name: the commands say
//! "Your account", and the `github:` place calls the account's own
//! repositories `your_repositories`.

use diroxide_core::format::count;

use super::gh::{GhVersion, MINIMUM};

// ---- gh itself ----

/// A command's cause when the host finds no gh (20).
pub const GH_NOT_FOUND: &str = "GitHub CLI not found";

/// The next step when gh is missing or too old.
pub const GET_GH: &str = "Install the GitHub CLI, gh, from your package manager, then try again.";

/// "GitHub CLI is too old: 1.14, needs 2.0" (38).
pub fn gh_too_old(version: GhVersion) -> String {
    format!("GitHub CLI is too old: {version}, needs {MINIMUM}")
}

/// gh ran and did not say its version (34).
pub const GH_NO_VERSION: &str = "GitHub CLI did not say its version";

/// The call to gh failed in the host: its cause after the house's words.
pub fn gh_could_not_run(cause: &str) -> String {
    format!("GitHub CLI could not run: {cause}")
}

/// gh is not signed in to any host (27).
pub const NOT_SIGNED_IN: &str = "GitHub CLI is not signed in";

/// Its next step: the owner signs in, in a terminal; the plugin never
/// automates a sign-in.
pub const SIGN_IN_GH: &str = "Run gh auth login in a terminal, then try again.";

/// "GitHub CLI is signed in: example.invalid", with "and 1 more" when gh
/// knows more hosts. No account's name.
pub fn signed_in(host: &str, more: usize) -> String {
    if more == 0 {
        format!("GitHub CLI is signed in: {host}")
    } else {
        format!("GitHub CLI is signed in: {host} and {more} more")
    }
}

/// A size in whole decimal units, for a line that must stay short: "0
/// bytes", "1 byte", "512 bytes", "2 KB", "2 MB", "1 GB".
pub fn whole_size(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["KB", "MB", "GB", "TB", "PB"];
    if bytes < 1000 {
        return match bytes {
            1 => "1 byte".to_owned(),
            n => format!("{n} bytes"),
        };
    }
    let mut unit = 0;
    let mut scale: u64 = 1000;
    // Up a unit while the rounded number would reach 1000.
    while unit + 1 < UNITS.len() && bytes.saturating_add(scale / 2) / scale >= 1000 {
        scale = scale.saturating_mul(1000);
        unit += 1;
    }
    let whole = bytes.saturating_add(scale / 2) / scale;
    format!("{whole} {}", UNITS[unit])
}

// ---- gists ----

/// The gist form's title (14).
pub const GIST_TITLE: &str = "Post as a gist";

/// The secret choice, gh's default (36).
pub const SECRET_GIST: &str = "Secret: only people with the address";

/// The public choice (32).
pub const PUBLIC_GIST: &str = "Public: anyone online can see it";

/// "Post 2 files as a secret gist?" (30): what changes and where.
pub fn gist_question(files: usize, secret: bool) -> String {
    let files = count(files as u64, "file", "files");
    let kind = if secret { "secret" } else { "public" };
    format!("Post {files} as a {kind} gist?")
}

/// "Gist posted: secret, 2 files" (28).
pub fn gist_posted(secret: bool, files: usize) -> String {
    let kind = if secret { "secret" } else { "public" };
    format!(
        "Gist posted: {kind}, {}",
        count(files as u64, "file", "files")
    )
}

/// The address of what was made, said after the sentence that made it.
pub fn address(url: &str) -> String {
    format!("Address: {url}")
}

/// A gist refused for a binary file: "Binary file refused: logo.png".
pub fn binary_refused(name: &str) -> String {
    format!("Binary file refused: {name}")
}

/// Its next step.
pub const TEXT_ONLY: &str = "Gists hold text only.";

/// A gist refused for a folder: "A folder cannot go in a gist: src".
pub fn folder_refused(name: &str) -> String {
    format!("A folder cannot go in a gist: {name}")
}

/// Nothing marked to post (28).
pub const MARK_FILES: &str = "Mark the files to post first";

/// gh refused the gist: its words after the house's.
pub fn gist_stopped(reason: &str) -> String {
    format!("Gist not posted: {reason}")
}

/// The list of the owner's gists: "My gists: 12".
pub fn gists_title(n: usize) -> String {
    format!("My gists: {n}")
}

/// No gists (12).
pub const NO_GISTS: &str = "No gists yet";

/// When the list holds the first page only (28).
pub const NEWEST_100: &str = "Showing the newest 100 gists";

/// A gist's row: its description first, "notes: secret, 2 files".
pub fn gist_row(description: &str, secret: bool, files: usize) -> String {
    let description = if description.trim().is_empty() {
        NO_DESCRIPTION
    } else {
        description.trim()
    };
    let kind = if secret { "secret" } else { "public" };
    format!(
        "{description}: {kind}, {}",
        count(files as u64, "file", "files")
    )
}

/// A gist with no description (14).
pub const NO_DESCRIPTION: &str = "No description";

/// The viewer's title for a gist: "Gist: notes".
pub fn gist_view_title(description: &str) -> String {
    let description = if description.trim().is_empty() {
        NO_DESCRIPTION
    } else {
        description.trim()
    };
    format!("Gist: {description}")
}

/// A file of a gist in the viewer, before its text: "File notes.txt, 2
/// KB".
pub fn gist_file_heading(name: &str, bytes: u64) -> String {
    format!("File {name}, {}", whole_size(bytes))
}

/// A file GitHub cut short in its answer.
pub const CUT_SHORT: &str = "GitHub sent only the start of this file.";

/// The delete question (29): what changes and where.
pub const DELETE_GIST: &str = "Delete this gist from GitHub?";

/// The line after it.
pub const CANNOT_UNDO: &str = "It cannot be undone.";

/// "Gist deleted: notes".
pub fn gist_deleted(description: &str) -> String {
    let description = if description.trim().is_empty() {
        NO_DESCRIPTION
    } else {
        description.trim()
    };
    format!("Gist deleted: {description}")
}

/// gh refused the delete.
pub fn gist_not_deleted(reason: &str) -> String {
    format!("Gist not deleted: {reason}")
}

/// A command for a gist's row run elsewhere (26).
pub const PICK_A_GIST: &str = "Pick a gist in My gists";

// ---- new repositories ----

/// The form's title (21).
pub const NEW_REPO_TITLE: &str = "New GitHub repository";

/// The private choice, the default (36).
pub const PRIVATE: &str = "Private: only you and people you add";

/// The public choice (36).
pub const PUBLIC: &str = "Public: anyone online can read these";

/// The account itself among the owners; never its name (12).
pub const YOUR_ACCOUNT: &str = "Your account";

/// "New repository: private, 14 files, 2 MB" (39): the question that
/// starts on No.
pub fn new_repo_question(private: bool, files: usize, bytes: u64) -> String {
    let kind = if private { "private" } else { "public" };
    format!(
        "New repository: {kind}, {}, {}",
        count(files as u64, "file", "files"),
        whole_size(bytes)
    )
}

/// "Found 2 files that look like secrets" (36).
pub fn secrets_found(n: usize) -> String {
    if n == 1 {
        "Found 1 file that looks like a secret".to_owned()
    } else {
        format!("Found {n} files that look like secrets")
    }
}

/// A file that looks like a secret, its path first: ".env: an
/// environment file".
pub fn secret_row(path: &str, why: &str) -> String {
    format!("{path}: {why}")
}

/// The question's line for the owner: "Owner: Your account".
pub fn owner_line(owner: &str) -> String {
    format!("Owner: {owner}")
}

/// The question's line for the name: "Name: notes".
pub fn name_line(name: &str) -> String {
    format!("Name: {name}")
}

/// The question's line for the branch: "Sends the branch main".
pub fn branch_line(branch: &str) -> String {
    format!("Sends the branch {branch}")
}

/// The question for a folder that is not yet a repository (37): both
/// acts, here and on GitHub. It starts on No.
pub const MAKE_HERE_TITLE: &str = "Make a repository here and on GitHub?";

/// The question's line for the act on this computer (37).
pub const HERE_NEW_REPO: &str = "Here: a new repository and one commit";

/// The question's line when a template writes a `.gitignore` here (27).
pub const ADDS_IGNORE_HERE: &str = "Adds a .gitignore file here";

/// The question for marked entries (33). It starts on No.
pub const COPY_TITLE: &str = "Copy, make a repository and send?";

/// "Copies 2 entries into bundle" (28): the count and the new folder.
pub fn copies_into(entries: usize, folder: &str) -> String {
    format!(
        "Copies {} into {folder}",
        count(entries as u64, "entry", "entries")
    )
}

/// The question's line for the act in the new folder (38).
pub const THERE_NEW_REPO: &str = "There: a new repository and one commit";

/// The question's line when a template writes a `.gitignore` there (28).
pub const ADDS_IGNORE_THERE: &str = "Adds a .gitignore file there";

/// "On GitHub: private, 14 files, 2 MB" (34): the act on GitHub.
pub fn on_github(private: bool, files: usize, bytes: u64) -> String {
    let kind = if private { "private" } else { "public" };
    format!(
        "On GitHub: {kind}, {}, {}",
        count(files as u64, "file", "files"),
        whole_size(bytes)
    )
}

/// A No or an Escape before anything was made (38).
pub const NOTHING_MADE: &str = "Nothing was made and nothing was sent.";

/// A No or an Escape for marked entries (33).
pub const NOTHING_COPIED: &str = "Nothing was copied, made or sent.";

/// After the Yes, the folder is not what it was when asked (37).
pub const FOLDER_CHANGED: &str = "Stopped: folder changed; nothing sent";

/// After the Yes, the commit holds what the owner was not shown (40).
pub const FILES_CHANGED: &str = "Stopped: files changed; nothing was sent";

/// What stays after a failure past the Yes, with its commit (32).
pub const LOCAL_STAYS: &str = "The local repository stays here.";

/// What stays when the first commit was not made (39).
pub const NO_COMMIT_STAYS: &str = "A repository with no commit stays here.";

/// What stays when the copy stopped after the Yes (36).
pub const PARTLY_COPIED: &str = "The new folder stays, partly copied.";

/// No state folder from the host, so nothing can be listed (35).
pub const NO_STATE_FOLDER: &str = "No state folder: nothing was listed";

/// The list of files passed git's output cap (36).
pub const LIST_CUT: &str = "Too many files to list: nothing sent";

/// A marked entry is, or holds, a link or a repository of its own (39).
pub const LINK_OR_REPO: &str = "Refused: a link or repository is marked";

/// A marked entry that is not directly in the active folder (32).
pub const MARK_HERE_ONLY: &str = "Mark entries of this folder only";

/// The plugin's own scratch folder could not be removed: its name.
pub fn scratch_not_removed(name: &str) -> String {
    format!("Scratch not removed: {name}")
}

/// A folder inside another repository (39).
pub const INSIDE_REPOSITORY: &str = "Inside a repository: use its top folder";

/// A repository that has a remote already (28).
pub const REMOTE_SET: &str = "Remote origin is set already";

/// Its next step.
pub const USE_PUSH: &str = "Use Git: push instead.";

/// A repository with no commit (35).
pub const NO_COMMITS: &str = "Nothing committed yet: commit first";

/// A folder with nothing to send (36).
pub const NOTHING_TO_SEND: &str = "Nothing to send: the folder is empty";

/// gh refused to make the repository: its words after the house's.
pub fn repo_not_made(reason: &str) -> String {
    format!("Repository not made: {reason}")
}

/// The repository was made and git's push failed: both said.
pub fn made_push_stopped(reason: &str) -> String {
    format!("Made, but the push stopped: {reason}")
}

/// "New repository pushed: 14 files" (31).
pub fn repo_pushed(files: usize) -> String {
    format!(
        "New repository pushed: {}",
        count(files as u64, "file", "files")
    )
}

/// The owner said no before anything changed (17).
pub const NOTHING_SENT: &str = "Nothing was sent.";

/// From marked entries, with nothing marked (30).
pub const MARK_ENTRIES: &str = "Mark the entries to copy first";

/// From marked entries, when the other panel is not a local folder (37).
pub const OTHER_NOT_LOCAL: &str = "The other panel is not a local folder";

/// The copy into the new folder did not finish (30).
pub const COPY_STOPPED: &str = "Copy stopped: nothing was sent";

/// The form's summary for marked entries.
pub fn copy_summary(entries: usize) -> String {
    format!(
        "Asks before anything is copied, made or sent. A Yes copies {} into a new folder in the other panel, makes it a repository with a first commit, then sends it.",
        count(entries as u64, "entry", "entries")
    )
}

/// The form's summary for a folder that is not a repository.
pub const NEW_FOLDER_SUMMARY: &str = "Asks before anything is made or sent. A Yes makes this folder a repository with a first commit, then sends it.";

/// The form's summary for a repository.
pub const REPO_SUMMARY: &str = "Asks before anything is sent; the current branch is pushed.";

// ---- the github: place ----

/// The folder at the place's top that holds the account's own
/// repositories; GitHub's names never hold `_`, so it never clashes with
/// one.
pub const YOUR_REPOSITORIES: &str = "your_repositories";

/// Its row's words (17).
pub const YOUR_REPOSITORIES_ABOUT: &str = "Your repositories";

/// An organization's row (12).
pub const ORGANIZATION: &str = "Organization";

/// A repository's row: "private: the description".
pub fn repo_about(private: bool, description: &str) -> String {
    let kind = if private { "Private" } else { "Public" };
    if description.trim().is_empty() {
        kind.to_owned()
    } else {
        format!("{kind}: {}", description.trim())
    }
}

/// A submodule's row (9).
pub const SUBMODULE: &str = "Submodule";

/// Said once when a `github:` place opens (29).
pub const READ_ONLY: &str = "Read only here: clone to edit";

/// The place's name in words.
pub const PLACE_NAME: &str = "GitHub";

/// A file too large for the place to read (the cause, lowercase).
pub const TOO_LARGE: &str = "too large to read here: clone it";

/// A command that needs a signed-in host for the place.
pub fn not_signed_in_to(host: &str) -> String {
    format!("GitHub CLI is not signed in to {host}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use diroxide_core::format::{BRAILLE_CELLS, within_cells};

    fn fits(line: &str) {
        assert!(
            line.chars().count() <= BRAILLE_CELLS,
            "{line} is {} cells",
            line.chars().count()
        );
    }

    #[test]
    fn every_fixed_line_fits_40_cells_with_its_meaning_first() {
        for line in [
            GH_NOT_FOUND,
            GH_NO_VERSION,
            NOT_SIGNED_IN,
            GIST_TITLE,
            SECRET_GIST,
            PUBLIC_GIST,
            MARK_FILES,
            NO_GISTS,
            NEWEST_100,
            NO_DESCRIPTION,
            CUT_SHORT,
            DELETE_GIST,
            CANNOT_UNDO,
            PICK_A_GIST,
            NEW_REPO_TITLE,
            PRIVATE,
            PUBLIC,
            YOUR_ACCOUNT,
            MAKE_HERE_TITLE,
            HERE_NEW_REPO,
            ADDS_IGNORE_HERE,
            COPY_TITLE,
            THERE_NEW_REPO,
            ADDS_IGNORE_THERE,
            NOTHING_MADE,
            NOTHING_COPIED,
            FOLDER_CHANGED,
            FILES_CHANGED,
            LOCAL_STAYS,
            NO_COMMIT_STAYS,
            PARTLY_COPIED,
            NO_STATE_FOLDER,
            LIST_CUT,
            LINK_OR_REPO,
            MARK_HERE_ONLY,
            INSIDE_REPOSITORY,
            REMOTE_SET,
            NO_COMMITS,
            NOTHING_TO_SEND,
            NOTHING_SENT,
            MARK_ENTRIES,
            OTHER_NOT_LOCAL,
            COPY_STOPPED,
            YOUR_REPOSITORIES,
            YOUR_REPOSITORIES_ABOUT,
            ORGANIZATION,
            SUBMODULE,
            READ_ONLY,
            PLACE_NAME,
            TOO_LARGE,
        ] {
            fits(line);
        }
        // The lines the plan names, with their counts.
        for (line, cells) in [
            (NOT_SIGNED_IN, 27),
            (PUBLIC, 36),
            (PRIVATE, 36),
            (SECRET_GIST, 36),
            (PUBLIC_GIST, 32),
            (DELETE_GIST, 29),
            (READ_ONLY, 29),
            (MAKE_HERE_TITLE, 37),
            (HERE_NEW_REPO, 37),
            (ADDS_IGNORE_HERE, 27),
            (COPY_TITLE, 33),
            (THERE_NEW_REPO, 38),
            (ADDS_IGNORE_THERE, 28),
            (NOTHING_MADE, 38),
            (NOTHING_COPIED, 33),
            (FOLDER_CHANGED, 37),
            (FILES_CHANGED, 40),
            (LOCAL_STAYS, 32),
            (NO_COMMIT_STAYS, 39),
            (PARTLY_COPIED, 36),
            (NO_STATE_FOLDER, 35),
            (LIST_CUT, 36),
            (LINK_OR_REPO, 39),
            (MARK_HERE_ONLY, 32),
            (INSIDE_REPOSITORY, 39),
            (REMOTE_SET, 28),
            (GH_NOT_FOUND, 20),
        ] {
            assert_eq!(line.chars().count(), cells, "{line}");
        }
    }

    #[test]
    fn the_built_lines_say_their_numbers_within_the_line() {
        let built = [
            (
                gh_too_old(GhVersion {
                    major: 1,
                    minor: 14,
                }),
                "GitHub CLI is too old: 1.14, needs 2.0",
                38,
            ),
            (
                signed_in("example.invalid", 0),
                "GitHub CLI is signed in: example.invalid",
                40,
            ),
            (gist_question(2, true), "Post 2 files as a secret gist?", 30),
            (gist_question(1, false), "Post 1 file as a public gist?", 29),
            (gist_posted(true, 2), "Gist posted: secret, 2 files", 28),
            (gist_posted(false, 1), "Gist posted: public, 1 file", 27),
            (
                binary_refused("logo.png"),
                "Binary file refused: logo.png",
                29,
            ),
            (gists_title(12), "My gists: 12", 12),
            (
                gist_row("notes for the net", true, 2),
                "notes for the net: secret, 2 files",
                34,
            ),
            (
                gist_row("  ", false, 1),
                "No description: public, 1 file",
                30,
            ),
            (gist_deleted("notes"), "Gist deleted: notes", 19),
            (
                new_repo_question(true, 14, 2_000_000),
                "New repository: private, 14 files, 2 MB",
                39,
            ),
            (
                new_repo_question(false, 14, 2_000_000),
                "New repository: public, 14 files, 2 MB",
                38,
            ),
            (secrets_found(2), "Found 2 files that look like secrets", 36),
            (
                secrets_found(1),
                "Found 1 file that looks like a secret",
                37,
            ),
            (repo_pushed(14), "New repository pushed: 14 files", 31),
            (
                on_github(true, 14, 2_000_000),
                "On GitHub: private, 14 files, 2 MB",
                34,
            ),
            (
                on_github(false, 14, 2_000_000),
                "On GitHub: public, 14 files, 2 MB",
                33,
            ),
            (
                on_github(true, 3, 12),
                "On GitHub: private, 3 files, 12 bytes",
                37,
            ),
            (copies_into(2, "bundle"), "Copies 2 entries into bundle", 28),
            (
                scratch_not_removed("github-list-1"),
                "Scratch not removed: github-list-1",
                34,
            ),
            (owner_line(YOUR_ACCOUNT), "Owner: Your account", 19),
            (branch_line("main"), "Sends the branch main", 21),
            (repo_about(true, "tools"), "Private: tools", 14),
            (repo_about(false, ""), "Public", 6),
        ];
        for (line, words, cells) in built {
            assert_eq!(line, words);
            assert_eq!(line.chars().count(), cells, "{line}");
            fits(&line);
        }
        // The cause comes first however long the outside words run.
        assert!(within_cells(
            &gist_stopped("HTTP 422: Validation Failed (a very long reason)"),
            "Gist not posted"
        ));
        assert!(within_cells(
            &repo_not_made("Name already exists on this account"),
            "Repository not made"
        ));
        assert!(within_cells(
            &made_push_stopped("failed to push some refs"),
            "Made, but the push stopped"
        ));
        assert!(within_cells(
            &secret_row("config/.env", "an environment file"),
            "config/.env"
        ));
        assert!(within_cells(
            &copy_summary(3),
            "Asks before anything is copied"
        ));
        assert!(within_cells(
            NEW_FOLDER_SUMMARY,
            "Asks before anything is made or sent"
        ));
    }

    #[test]
    fn sizes_are_whole_units() {
        assert_eq!(whole_size(0), "0 bytes");
        assert_eq!(whole_size(1), "1 byte");
        assert_eq!(whole_size(999), "999 bytes");
        assert_eq!(whole_size(1000), "1 KB");
        assert_eq!(whole_size(1499), "1 KB");
        assert_eq!(whole_size(1500), "2 KB");
        assert_eq!(whole_size(999_499), "999 KB");
        assert_eq!(whole_size(999_500), "1 MB");
        assert_eq!(whole_size(2_000_000), "2 MB");
        assert_eq!(whole_size(2_400_000), "2 MB");
        assert_eq!(whole_size(1_000_000_000), "1 GB");
    }
}
