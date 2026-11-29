//! Every line the phone plugin says, in one place, each with its meaning
//! in the first 40 cells and words before any symbol. The host adds the
//! plugin's name, " (Phones)", after each; no line here names the plugin.
//!
//! The crate's own error text is never one of these lines: every error of
//! the crate is said as a plain sentence of the plugin's own, by its kind
//! (see [`crate::phone::Kind::sentence`]).

/// The waiting line while the phone shows its own permission screen.
pub const UNLOCK: &str = "Unlock the phone and allow file transfer";

/// A delete that ran into the time limit: it may still finish.
pub const DELETE_MAY_FINISH: &str = "Phone did not answer; delete may finish";

/// A rename that ran into the time limit: it may still finish.
pub const RENAME_MAY_FINISH: &str = "Phone did not answer; rename may finish";

/// A new folder that ran into the time limit: it may still appear.
pub const FOLDER_MAY_APPEAR: &str = "Phone did not answer; folder may appear";

/// A listing that ran into the time limit.
pub const LISTING_STOPPED: &str = "Phone did not answer; listing stopped";

/// A read that ran into the time limit.
pub const READING_STOPPED: &str = "Phone did not answer; reading stopped";

/// Any other call that ran into the time limit.
pub const TRY_AGAIN: &str = "Phone did not answer; try it again";

/// An upload that ran into the time limit, then the name that may hold a
/// part (the name starts at cell 39).
pub const UPLOAD_NOT_CONFIRMED: &str = "Upload not confirmed; part may be in: ";

/// A later call while an earlier one is stuck on the phone.
pub const BUSY: &str = "Phone busy: an earlier call still runs";

/// A progress line while a call waits its turn behind a moving one.
pub const WAITING_TURN: &str = "Waiting for the phone's earlier call";

/// A cancelled upload whose partial file was removed.
pub const UPLOAD_CANCELLED_REMOVED: &str = "Upload cancelled; partial file removed";

/// A failed upload whose partial file was removed.
pub const UPLOAD_STOPPED_REMOVED: &str = "Upload stopped; partial file removed";

/// A partial file that could not be removed, then its name (from cell 29).
pub const PARTIAL_LEFT: &str = "Partial file left on phone: ";

/// The phone kept a size other than the file's, and the copy was removed.
pub const WRONG_SIZE: &str = "Phone kept the wrong size; removed";

/// macOS: another program (the camera daemon) holds the phone.
pub const EXCLUSIVE: &str = "Another program holds the phone";

/// The system does not let this account open the phone (Linux's rule).
pub const NOT_ALLOWED: &str = "Not allowed to open the phone; see guide";

/// No phone answers to the place's name.
pub const NO_PHONE: &str = "No phone found";

/// A replace that ran into the time limit, then every name that may
/// exist.
pub const REPLACE_NOT_CONFIRMED: &str = "Replace not confirmed; both names kept: ";

/// A replace that stopped on an error before the old file was moved, or
/// after it was moved back: the old file is whole under its own name.
pub const REPLACE_STOPPED: &str = "Replace stopped; old file untouched";

/// As [`REPLACE_STOPPED`], with the temporary file that is left (from
/// cell 34).
pub const REPLACE_STOPPED_LEFT: &str = "Replace stopped; old kept; left: ";

/// A replace whose rename back failed too: both files are whole under
/// their temporary names (from cell 29).
pub const REPLACE_BOTH_KEPT: &str = "Replace stopped; both kept: ";

/// A replace that is done but for the removal of the old copy (its name
/// from cell 29).
pub const REPLACED_OLD_LEFT: &str = "Replaced; old copy left as: ";

/// A replace that is done, whose old copy's removal was not answered
/// (its name from cell 33).
pub const REPLACED_OLD_MAY_STAY: &str = "Replaced; old copy may stay as: ";

/// A file in the folder already bears a replace's temporary name.
pub const REPLACE_LEFTOVER: &str = "A replace leftover is in the folder";

/// The phone was lost during a replace, then every name that may exist
/// (from cell 31).
pub const LOST_MID_REPLACE: &str = "Phone lost mid-replace; kept: ";

/// Two files of one name in one folder of the phone.
pub const SHARED_NAME: &str = "Two files share this name on the phone";

/// A name longer than MTP carries.
pub const NAME_TOO_LONG: &str = "Name too long for a phone: 254 at most";

/// A name the phone does not take.
pub const NAME_REFUSED: &str = "The phone does not take this name";

/// A replace on a phone that cannot rename: refused before any byte.
pub const CANNOT_REPLACE: &str = "Phone cannot rename, so cannot replace";

/// A rename on a phone that cannot rename.
pub const CANNOT_RENAME: &str = "This phone cannot rename files";

/// A write whose chunks did not arrive in order from 0.
pub const OUT_OF_ORDER: &str = "Write out of order; nothing was sent";

/// A place whose text is not `mtp://phone/storage/path`.
pub const BAD_PLACE: &str = "Not a phone place";

/// A bare phone word while two phones of that model are plugged in.
pub const TWO_PHONES: &str = "Two phones of this model; use its tag";

/// Two phones of one model whose tags are alike, or one with no serial.
pub const TWO_ALIKE: &str = "Two phones here cannot be told apart";

/// A bare storage word that matches two storages.
pub const TWO_STORAGES: &str = "Two storages of this name; use its tag";

/// A read or an upload that needs the spool, with no spool folder.
pub const NO_SPOOL: &str = "No spool folder; cannot copy this file";

/// A copy into the spool that would leave less than 2 GiB free.
pub const SPOOL_ROOM: &str = "Too little disk space: 2 GiB must stay";

/// The spool's free space could not be read, so nothing is copied.
pub const SPOOL_FREE_UNKNOWN: &str = "Free disk space not known; not copied";

/// The spool holds another file that is in use.
pub const SPOOL_HELD: &str = "Plugin holds one file now; try again";

/// The phone is still locked after the waiting time.
pub const STILL_LOCKED: &str = "Phone still locked; unlock and retry";

/// Lost: the phone was unplugged or stopped answering.
pub const LOST_UNPLUGGED: &str = "Phone disconnected";

/// Lost: the phone ended its session; it opens again on the next use.
pub const LOST_SESSION: &str = "Phone stopped the connection; open again";

/// The phone refused (read only, write protected, or denied).
pub const REFUSED: &str = "The phone refused; it may be read only";

/// The phone cannot do this.
pub const UNSUPPORTED: &str = "The phone cannot do this";

/// The phone said it is busy.
pub const PHONE_BUSY: &str = "Phone busy; try again";

/// The phone's storage is full.
pub const STORAGE_FULL: &str = "Phone storage full";

/// The crate's own time limit.
pub const SLOW: &str = "Phone did not answer in time";

/// An answer the plugin could not read.
pub const NOT_UNDERSTOOD: &str = "The phone gave an answer not understood";

/// A failure to reach the phone at all.
pub const UNREACHABLE: &str = "Could not reach the phone";

/// A place row's state: the phone is open.
pub const STATE_CONNECTED: &str = "connected";
/// A place row's state: the phone is plugged in and not opened yet.
pub const STATE_PLUGGED_IN: &str = "plugged in";
/// A place row's state: an earlier call is stuck on the phone.
pub const STATE_BUSY: &str = "busy";
/// A place row's state: two phones cannot be told apart.
pub const STATE_ALIKE: &str = "cannot be told apart";

/// The note on a row whose name another file of the folder shares.
pub const ABOUT: &str = "mtp.about";

/// How many cells a line takes on a Braille display: one a character.
pub fn cells(text: &str) -> usize {
    text.chars().count()
}

/// "Partial file left on phone: NAME".
pub fn partial_left(name: &str) -> String {
    format!("{PARTIAL_LEFT}{name}")
}

/// "Upload not confirmed; part may be in: NAME".
pub fn upload_not_confirmed(name: &str) -> String {
    format!("{UPLOAD_NOT_CONFIRMED}{name}")
}

/// "Replace not confirmed; both names kept: A, B".
pub fn replace_not_confirmed(names: &[&str]) -> String {
    format!("{REPLACE_NOT_CONFIRMED}{}", names.join(", "))
}

/// "Replace stopped; old kept; left: NAME".
pub fn replace_stopped_left(name: &str) -> String {
    format!("{REPLACE_STOPPED_LEFT}{name}")
}

/// "Replace stopped; both kept: A, B".
pub fn replace_both_kept(aside: &str, new: &str) -> String {
    format!("{REPLACE_BOTH_KEPT}{aside}, {new}")
}

/// "Replaced; old copy left as: NAME".
pub fn replaced_old_left(name: &str) -> String {
    format!("{REPLACED_OLD_LEFT}{name}")
}

/// "Replaced; old copy may stay as: NAME".
pub fn replaced_old_may_stay(name: &str) -> String {
    format!("{REPLACED_OLD_MAY_STAY}{name}")
}

/// "Phone lost mid-replace; kept: A, B".
pub fn lost_mid_replace(names: &[&str]) -> String {
    format!("{LOST_MID_REPLACE}{}", names.join(", "))
}

/// A listing's progress: "Listing DCIM: 1,200 entries so far", the count
/// after the meaning.
pub fn listing(folder: &str, count: u64) -> String {
    let what = if count == 1 { "entry" } else { "entries" };
    format!("Listing {folder}: {} {what} so far", thousands(count))
}

/// A transfer's progress: "Sending photo.jpg: 3.2 MB of 10.0 MB".
pub fn sending(name: &str, done: u64, total: u64) -> String {
    format!("Sending {name}: {} of {}", size(done), size(total))
}

/// A copy from the phone's progress: "Fetching clip.mp4: 3.2 MB of 9.0 MB".
pub fn fetching(name: &str, done: u64, total: u64) -> String {
    format!("Fetching {name}: {} of {}", size(done), size(total))
}

/// A count with thousands marks: 1,200.
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A size in words: "512 bytes", "3.2 MB", "1.5 GB".
pub fn size(bytes: u64) -> String {
    const KB: f64 = 1000.0;
    #[allow(clippy::cast_precision_loss)]
    let b = bytes as f64;
    if bytes < 1000 {
        format!("{bytes} bytes")
    } else if b < KB * KB {
        format!("{:.1} KB", b / KB)
    } else if b < KB * KB * KB {
        format!("{:.1} MB", b / (KB * KB))
    } else {
        format!("{:.1} GB", b / (KB * KB * KB))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every fixed line, with its cell count as counted by hand.
    const COUNTED: &[(&str, usize)] = &[
        (UNLOCK, 40),
        (DELETE_MAY_FINISH, 39),
        (RENAME_MAY_FINISH, 39),
        (FOLDER_MAY_APPEAR, 39),
        (LISTING_STOPPED, 37),
        (READING_STOPPED, 37),
        (TRY_AGAIN, 34),
        (UPLOAD_NOT_CONFIRMED, 38),
        (BUSY, 38),
        (WAITING_TURN, 36),
        (UPLOAD_CANCELLED_REMOVED, 38),
        (UPLOAD_STOPPED_REMOVED, 36),
        (PARTIAL_LEFT, 28),
        (WRONG_SIZE, 34),
        (EXCLUSIVE, 31),
        (NOT_ALLOWED, 40),
        (NO_PHONE, 14),
        (REPLACE_NOT_CONFIRMED, 40),
        (REPLACE_STOPPED, 35),
        (REPLACE_STOPPED_LEFT, 33),
        (REPLACE_BOTH_KEPT, 28),
        (REPLACED_OLD_LEFT, 28),
        (LOST_MID_REPLACE, 30),
        (REPLACED_OLD_MAY_STAY, 32),
        (REPLACE_LEFTOVER, 35),
        (SHARED_NAME, 38),
        (NAME_TOO_LONG, 38),
        (NAME_REFUSED, 33),
        (CANNOT_REPLACE, 38),
        (CANNOT_RENAME, 30),
        (OUT_OF_ORDER, 36),
        (BAD_PLACE, 17),
        (TWO_PHONES, 37),
        (TWO_ALIKE, 36),
        (TWO_STORAGES, 38),
        (NO_SPOOL, 38),
        (SPOOL_ROOM, 38),
        (SPOOL_FREE_UNKNOWN, 37),
        (SPOOL_HELD, 36),
        (STILL_LOCKED, 36),
        (LOST_UNPLUGGED, 18),
        (LOST_SESSION, 40),
        (REFUSED, 38),
        (UNSUPPORTED, 24),
        (PHONE_BUSY, 21),
        (STORAGE_FULL, 18),
        (SLOW, 28),
        (NOT_UNDERSTOOD, 39),
        (UNREACHABLE, 25),
        (STATE_CONNECTED, 9),
        (STATE_PLUGGED_IN, 10),
        (STATE_BUSY, 4),
        (STATE_ALIKE, 20),
    ];

    #[test]
    fn every_line_fits_forty_cells_and_starts_with_a_word() {
        for (line, count) in COUNTED {
            assert_eq!(cells(line), *count, "{line}");
            assert!(*count <= 40, "{line}");
            assert!(
                line.chars().next().is_some_and(char::is_alphabetic),
                "{line}"
            );
            assert!(!line.contains("Phones"), "the host adds the name: {line}");
            assert!(!line.contains("failed"), "{line}");
        }
    }

    #[test]
    fn the_lines_with_a_name_keep_the_meaning_first() {
        assert_eq!(partial_left("a.jpg"), "Partial file left on phone: a.jpg");
        assert_eq!(
            replace_not_confirmed(&["a.jpg.diro-new", "a.jpg.diro-old"]),
            "Replace not confirmed; both names kept: a.jpg.diro-new, a.jpg.diro-old"
        );
        assert_eq!(listing("DCIM", 1200), "Listing DCIM: 1,200 entries so far");
        assert_eq!(cells(&listing("DCIM", 1200)), 34);
        assert_eq!(thousands(1_234_567), "1,234,567");
        assert_eq!(thousands(12), "12");
        assert_eq!(size(3_200_000), "3.2 MB");
        assert_eq!(
            sending("a.jpg", 3_200_000, 10_000_000),
            "Sending a.jpg: 3.2 MB of 10.0 MB"
        );
    }
}
