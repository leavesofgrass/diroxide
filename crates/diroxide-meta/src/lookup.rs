//! The rename engine's field lookup over the details fields (alpha 6,
//! lane RT): `{meta:FIELD}` in a rename template takes the value of the
//! details view's field of that key, the date taken to the second among
//! them. Slow fields are read before planning; a missing value stays that
//! row's problem, never an empty string.
//!
//! Reserved by the contract step (lane P6): [`DetailsLookup`] implements
//! the engine's [`FieldLookup`] and knows no field yet; lane RT fills it
//! from the details fields (the metadata crate may use the engine, never
//! the other way). Lane RT owns this file.

use std::collections::HashMap;

use diroxide_core::Place;
use diroxide_ops::rename_rules::{FieldLookup, RenameSource};

/// Field values by file and key, read before a rename is planned.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DetailsLookup {
    /// Each file's fields by key.
    fields: HashMap<Place, HashMap<String, String>>,
}

impl DetailsLookup {
    /// A lookup that knows no field.
    pub fn new() -> Self {
        Self::default()
    }

    /// The value of one field of one file, or `None` when it has none.
    pub fn value(&self, place: &Place, key: &str) -> Option<&str> {
        self.fields.get(place)?.get(key).map(String::as_str)
    }
}

impl FieldLookup for DetailsLookup {
    fn field(&self, source: &RenameSource, key: &str) -> Option<String> {
        self.value(&source.place, key).map(str::to_owned)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reserved lookup knows no field: every value is a row's problem.
    #[test]
    fn the_reserved_lookup_knows_no_field() {
        let place = Place::parse(env!("CARGO_MANIFEST_DIR")).unwrap();
        let source = RenameSource::new(
            place.clone(),
            diroxide_core::Entry::new("meta", diroxide_core::EntryKind::Folder),
        );
        let lookup = DetailsLookup::new();
        assert_eq!(lookup.field(&source, "photo.taken"), None);
        assert_eq!(lookup.value(&place, "photo.taken"), None);
    }
}
