//! The names of a folder on a phone, as the panel shows them.
//!
//! A phone does not keep names unique in a folder (the lead's ruling 17).
//! Two files of one name are both listed, told apart in words: each under
//! its name with "copy" and a number before the ending, "photo copy 1.jpg"
//! and "photo copy 2.jpg", numbered by the phone's handles so the same
//! listing gives the same numbers. A number that would make the name of
//! another entry of the folder is skipped. That number says nothing
//! lasting, so nothing is written over, renamed or removed through the
//! shared name or a told-apart one; reading either is allowed.

use std::collections::{HashMap, HashSet};

use crate::phone::Obj;

/// The suffix of the temporary name a replace uploads the new file under.
pub const NEW_SUFFIX: &str = ".diro-new";

/// The suffix of the name a replace sets the old file aside under.
pub const OLD_SUFFIX: &str = ".diro-old";

/// The longest name MTP carries, in UTF-16 units.
pub const MAX_NAME_UNITS: usize = 254;

/// One entry of a folder with the name it is shown by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// The entry.
    pub obj: Obj,
    /// Its name in the panel.
    pub name: String,
    /// Whether another entry of the folder has its real name.
    pub shared: bool,
}

/// The entries of a folder with their shown names, in the phone's order.
pub fn shown(rows: &[Obj]) -> Vec<Shown> {
    let mut groups: HashMap<&str, Vec<u64>> = HashMap::new();
    for obj in rows {
        groups
            .entry(obj.name.as_str())
            .or_default()
            .push(obj.handle);
    }
    let mut taken: HashSet<String> = rows.iter().map(|o| o.name.to_lowercase()).collect();
    let mut given: HashMap<u64, String> = HashMap::new();
    let mut shared_names: Vec<&str> = groups
        .iter()
        .filter(|(_, handles)| handles.len() > 1)
        .map(|(name, _)| *name)
        .collect();
    shared_names.sort_unstable();
    for name in shared_names {
        let mut handles = groups[name].clone();
        handles.sort_unstable();
        let folder = rows
            .iter()
            .find(|o| o.name == name)
            .is_some_and(|o| o.folder);
        let (stem, ext) = split(name, folder);
        let mut k = 1u64;
        for handle in handles {
            loop {
                let candidate = format!("{stem} copy {k}{ext}");
                k += 1;
                if taken.insert(candidate.to_lowercase()) {
                    given.insert(handle, candidate);
                    break;
                }
            }
        }
    }
    rows.iter()
        .map(|obj| Shown {
            name: given
                .get(&obj.handle)
                .cloned()
                .unwrap_or_else(|| obj.name.clone()),
            shared: given.contains_key(&obj.handle),
            obj: obj.clone(),
        })
        .collect()
}

/// A name split at its last dot into its stem and its ending (with the
/// dot); a folder, or a name whose only dot leads, has no ending.
fn split(name: &str, folder: bool) -> (&str, &str) {
    if folder {
        return (name, "");
    }
    match name.rfind('.') {
        Some(at) if at > 0 => (&name[..at], &name[at..]),
        _ => (name, ""),
    }
}

/// What a name finds in a folder, for a read.
pub fn find<'a>(rows: &'a [Shown], name: &str) -> Option<&'a Shown> {
    if let Some(exact) = rows.iter().find(|s| s.name == name) {
        return Some(exact);
    }
    let lower = name.to_lowercase();
    let mut close = rows.iter().filter(|s| s.name.to_lowercase() == lower);
    match (close.next(), close.next()) {
        (Some(one), None) => Some(one),
        _ => None,
    }
}

/// What a name finds in a folder, for a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForChange {
    /// Nothing has the name.
    Free,
    /// One entry has it.
    One(Obj),
    /// Two or more entries share it, or it is a told-apart name: nothing
    /// is changed through it.
    Shared,
}

/// What a name finds in a folder for a write, a rename or a remove: the
/// real names compared as the phone does, ignoring letter case.
pub fn for_change(rows: &[Shown], name: &str) -> ForChange {
    if rows.iter().any(|s| s.shared && s.name == name) {
        return ForChange::Shared;
    }
    let lower = name.to_lowercase();
    let matches: Vec<&Shown> = rows
        .iter()
        .filter(|s| s.obj.name.to_lowercase() == lower)
        .collect();
    match matches.as_slice() {
        [] => ForChange::Free,
        [one] => ForChange::One(one.obj.clone()),
        _ => ForChange::Shared,
    }
}

/// Why a name cannot go on a phone, if it cannot.
pub fn refused(name: &str) -> Option<&'static str> {
    if name.encode_utf16().count() > MAX_NAME_UNITS {
        return Some(crate::lines::NAME_TOO_LONG);
    }
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\', '\0'])
        || name.chars().any(char::is_control)
    {
        return Some(crate::lines::NAME_REFUSED);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(handle: u64, name: &str) -> Obj {
        Obj {
            handle,
            name: name.into(),
            folder: false,
            size: 1,
            modified: None,
        }
    }

    #[test]
    fn two_files_of_one_name_are_told_apart_by_handle() {
        let rows = [obj(9, "photo.jpg"), obj(3, "photo.jpg"), obj(5, "note.txt")];
        let shown = shown(&rows);
        assert_eq!(shown[0].name, "photo copy 2.jpg");
        assert_eq!(shown[1].name, "photo copy 1.jpg");
        assert_eq!(shown[2].name, "note.txt");
        assert!(shown[0].shared && shown[1].shared && !shown[2].shared);
        assert_eq!(find(&shown, "photo copy 1.jpg").unwrap().obj.handle, 3);
        assert_eq!(for_change(&shown, "photo copy 1.jpg"), ForChange::Shared);
        assert_eq!(for_change(&shown, "photo.jpg"), ForChange::Shared);
        assert_eq!(for_change(&shown, "PHOTO.JPG"), ForChange::Shared);
        assert_eq!(
            for_change(&shown, "NOTE.txt"),
            ForChange::One(obj(5, "note.txt"))
        );
        assert_eq!(for_change(&shown, "other.txt"), ForChange::Free);
    }

    #[test]
    fn a_told_apart_name_never_takes_a_real_one() {
        let rows = [obj(1, "a.jpg"), obj(2, "a.jpg"), obj(3, "a copy 1.jpg")];
        let shown = shown(&rows);
        assert_eq!(shown[0].name, "a copy 2.jpg");
        assert_eq!(shown[1].name, "a copy 3.jpg");
        assert_eq!(shown[2].name, "a copy 1.jpg");
        assert!(!shown[2].shared);
    }

    #[test]
    fn names_the_phone_cannot_take_are_refused() {
        assert_eq!(refused(&"a".repeat(255)), Some(crate::lines::NAME_TOO_LONG));
        assert_eq!(refused(&"a".repeat(254)), None);
        // An emoji is two UTF-16 units.
        assert_eq!(
            refused(&"\u{1F600}".repeat(128)),
            Some(crate::lines::NAME_TOO_LONG)
        );
        assert_eq!(refused("a\u{7}b"), Some(crate::lines::NAME_REFUSED));
        assert_eq!(refused("ok name.txt"), None);
    }
}
