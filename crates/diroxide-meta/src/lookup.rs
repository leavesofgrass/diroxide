//! The rename engine's field lookup over the details fields (alpha 6,
//! lane RT): `{meta:FIELD}` in a rename template takes the value of the
//! details view's field of that key, the date taken to the second among
//! them (`image.taken_second`). Slow fields are read before planning, by
//! [`DetailsLookup::read_rename_fields`]; a missing value stays that row's
//! problem, never an empty string.
//!
//! A date and time is said in the details view with colons ("2026-03-05
//! 14:30:22"), which Windows refuses in a name. The lookup gives such a
//! value with periods in the time instead ("2026-03-05 14.30.22"), so a
//! template of the date taken makes a name every system takes. Every
//! other value is the details view's own words.
//!
//! [`DetailsLookup`] implements the engine's [`FieldLookup`] (the metadata
//! crate may use the engine, never the other way). Lane RT owns this
//! file.

use std::collections::HashMap;

use diroxide_core::Place;
use diroxide_core::details::DetailGroup;
use diroxide_ops::rename_rules::{FieldLookup, RenameSource};
use diroxide_vfs::{OpContext, Provider};

use crate::field::Field;
use crate::pipeline::Pipeline;
use crate::reader::{Cost, ReadLimits, ReadRequest};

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

    /// How many files the lookup knows fields of.
    pub fn file_count(&self) -> usize {
        self.fields.len()
    }

    /// Keeps one file's fields for a rename: each by its key, the first of
    /// a key kept, an empty value left out (so it stays the row's
    /// problem), and a date and time given with periods in the time.
    pub fn insert_rename_fields(&mut self, place: Place, fields: &[Field]) {
        let kept = self.fields.entry(place).or_default();
        for field in fields {
            let value = field.value.trim();
            if value.is_empty() || kept.contains_key(&field.key) {
                continue;
            }
            let value = if field.group == DetailGroup::Dates {
                rename_safe_time(value)
            } else {
                value.to_owned()
            };
            kept.insert(field.key.clone(), value);
        }
    }

    /// Reads the fields a rename names (`keys`, from
    /// [`Recipe::meta_field_keys`](diroxide_ops::rename_rules::Recipe::meta_field_keys))
    /// for every file among `sources`, before planning: each file through
    /// the pipeline's readers of every cost class those keys need, fast,
    /// background and on demand alike, each under the pipeline's guard and
    /// `limits`. Folders and sources that are gone are skipped. A field no
    /// reader gives, or a reader that fails, leaves that file without the
    /// value: its row says so. A cancel stops between files.
    pub fn read_rename_fields(
        pipeline: &Pipeline,
        provider: &dyn Provider,
        sources: &[RenameSource],
        keys: &[String],
        limits: &ReadLimits,
        ctx: &OpContext,
    ) -> Self {
        let mut lookup = Self::new();
        let mut classes: Vec<Cost> = keys
            .iter()
            .filter_map(|key| pipeline.cost_of(key))
            .collect();
        classes.sort();
        classes.dedup();
        if classes.is_empty() {
            return lookup;
        }
        for source in sources {
            if ctx.check().is_err() {
                break;
            }
            if source.gone || source.is_folder() {
                continue;
            }
            let request = ReadRequest::new(&source.place, &source.entry);
            let mut outcomes = Vec::new();
            for class in &classes {
                outcomes.extend(pipeline.read(provider, &request, *class, limits, ctx));
            }
            let fields: Vec<Field> = Pipeline::fields(&outcomes)
                .into_iter()
                .filter(|field| keys.contains(&field.key))
                .collect();
            lookup.insert_rename_fields(source.place.clone(), &fields);
        }
        lookup
    }
}

/// A date and time in the details view's words ("2026-03-05 14:30" or
/// "2026-03-05 14:30:22") with periods for the colons of its time; any
/// other value as it is.
fn rename_safe_time(value: &str) -> String {
    let bytes = value.as_bytes();
    let digit = |i: usize| bytes.get(i).is_some_and(u8::is_ascii_digit);
    let date = (0..4).all(digit)
        && bytes.get(4) == Some(&b'-')
        && digit(5)
        && digit(6)
        && bytes.get(7) == Some(&b'-')
        && digit(8)
        && digit(9)
        && bytes.get(10) == Some(&b' ')
        && digit(11)
        && digit(12)
        && bytes.get(13) == Some(&b':')
        && digit(14)
        && digit(15);
    let rest_ok = match bytes.len() {
        16 => true,
        19 => bytes[16] == b':' && digit(17) && digit(18),
        _ => false,
    };
    if date && rest_ok {
        value.replace(':', ".")
    } else {
        value.to_owned()
    }
}

impl FieldLookup for DetailsLookup {
    fn field(&self, source: &RenameSource, key: &str) -> Option<String> {
        self.value(&source.place, key).map(str::to_owned)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use diroxide_core::{Entry, EntryKind};
    use diroxide_ops::rename_rules::{RenameContext, RowState, Rule, plan_rename};
    use diroxide_vfs::LocalProvider;

    use super::*;
    use crate::reader::{MetaError, Reader};

    fn place(name: &str) -> Place {
        let root = if cfg!(windows) { "C:\\music" } else { "/music" };
        Place::parse(root).unwrap().join(name).unwrap()
    }

    fn source(name: &str) -> RenameSource {
        RenameSource::new(place(name), Entry::new(name, EntryKind::File))
    }

    /// The empty lookup knows no field: every value is a row's problem.
    #[test]
    fn an_empty_lookup_knows_no_field() {
        let source = source("song.mp3");
        let lookup = DetailsLookup::new();
        assert_eq!(lookup.field(&source, "image.taken_second"), None);
        assert_eq!(lookup.value(&source.place, "image.taken_second"), None);
        assert_eq!(lookup.file_count(), 0);
    }

    #[test]
    fn the_date_taken_to_the_second_makes_a_name_every_system_takes() {
        let photo = source("IMG_0001.jpg");
        let other = source("IMG_0002.jpg");
        let mut lookup = DetailsLookup::new();
        lookup.insert_rename_fields(
            photo.place.clone(),
            &[
                Field::new(
                    "image.taken_second",
                    "Taken to the second",
                    "2026-03-05 14:30:22",
                    DetailGroup::Dates,
                ),
                Field::new(
                    "image.taken",
                    "Taken",
                    "2026-03-05 14:30",
                    DetailGroup::Dates,
                ),
                Field::new("image.camera", "Camera", "Ada: 1", DetailGroup::Source),
                Field::new("image.comment", "Comment", "  ", DetailGroup::Yours),
            ],
        );
        assert_eq!(
            lookup.value(&photo.place, "image.taken_second"),
            Some("2026-03-05 14.30.22")
        );
        assert_eq!(
            lookup.value(&photo.place, "image.taken"),
            Some("2026-03-05 14.30")
        );
        // Only date and time values change; other words stay.
        assert_eq!(lookup.value(&photo.place, "image.camera"), Some("Ada: 1"));
        assert_eq!(lookup.value(&photo.place, "image.comment"), None);

        let recipe = diroxide_ops::rename_rules::Recipe::of(vec![Rule::template(
            "{meta:image.taken_second}",
        )]);
        let context = RenameContext::new().with_lookup(&lookup);
        let plan = plan_rename(&[photo, other], &recipe, &context).unwrap();
        assert_eq!(plan.rows()[0].new, "2026-03-05 14.30.22.jpg");
        assert_eq!(
            plan.rows()[0].line(),
            "IMG_0001.jpg becomes 2026-03-05 14.30.22.jpg"
        );
        // The file with no value is its row's problem, in words.
        assert!(matches!(plan.rows()[1].state, RowState::NotAllowed(_)));
        let line = plan.rows()[1].line();
        assert_eq!(
            line,
            "Problem, no value for {meta:image.taken_second}: IMG_0002.jpg"
        );
        assert!(line.starts_with("Problem, no value for "));
    }

    #[test]
    fn only_date_and_time_words_are_made_safe() {
        assert_eq!(
            rename_safe_time("2026-03-05 14:30:22"),
            "2026-03-05 14.30.22"
        );
        assert_eq!(rename_safe_time("2026-03-05 14:30"), "2026-03-05 14.30");
        assert_eq!(rename_safe_time("2026-03-05"), "2026-03-05");
        assert_eq!(rename_safe_time("about 14:30"), "about 14:30");
        assert_eq!(rename_safe_time("2026-03-05 14:30:2"), "2026-03-05 14:30:2");
    }

    /// A slow reader of one field, so the lookup is seen to read every
    /// class a rename names before planning.
    struct Slow;

    impl Reader for Slow {
        fn id(&self) -> &'static str {
            "slow-test"
        }
        fn cost(&self) -> Cost {
            Cost::OnDemand
        }
        fn keys(&self) -> &'static [&'static str] {
            &["test.slow"]
        }
        fn accepts(&self, request: &ReadRequest<'_>) -> bool {
            request.entry.name.ends_with(".txt")
        }
        fn read(
            &self,
            source: &mut dyn diroxide_vfs::ReadSeek,
            _request: &ReadRequest<'_>,
            _limits: &ReadLimits,
        ) -> Result<Vec<Field>, MetaError> {
            let mut text = String::new();
            std::io::Read::read_to_string(source, &mut text).map_err(|e| MetaError::from_io(&e))?;
            Ok(vec![Field::new(
                "test.slow",
                "Slow",
                text.trim(),
                DetailGroup::Content,
            )])
        }
    }

    #[test]
    fn slow_fields_are_read_before_planning() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("note.txt");
        std::fs::write(&file, "first draft").unwrap();
        let place = Place::parse(&file.display().to_string()).unwrap();
        let entry = Entry::new("note.txt", EntryKind::File);
        let sources = vec![
            RenameSource::new(place.clone(), entry),
            RenameSource::new(
                Place::parse(&dir.path().display().to_string()).unwrap(),
                Entry::new("folder", EntryKind::Folder),
            ),
        ];
        let pipeline = Pipeline::new().with(Arc::new(Slow));
        let keys = vec!["test.slow".to_owned(), "not.a.key".to_owned()];
        let lookup = DetailsLookup::read_rename_fields(
            &pipeline,
            &LocalProvider::new(),
            &sources,
            &keys,
            &ReadLimits::default(),
            &OpContext::new(),
        );
        assert_eq!(lookup.value(&place, "test.slow"), Some("first draft"));
        assert_eq!(lookup.file_count(), 1);
        // No key a reader knows: nothing is read at all.
        let none = DetailsLookup::read_rename_fields(
            &pipeline,
            &LocalProvider::new(),
            &sources,
            &["not.a.key".to_owned()],
            &ReadLimits::default(),
            &OpContext::new(),
        );
        assert_eq!(none.file_count(), 0);
    }
}
