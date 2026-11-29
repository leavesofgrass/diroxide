//! The form's fields over `lofty`'s common tag: each read as the details
//! view says it, each typed value checked and made plain before it is
//! written, and each written into every tag a file has.

use std::borrow::Cow;

use lofty::tag::{Accessor, ItemKey, Tag};

use super::TagField;

/// A value trimmed, an empty one `None`.
fn text(value: Option<Cow<'_, str>>) -> Option<String> {
    value.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
}

/// "3", or "3 of 12" when the total is known: the reader's words.
fn of_total(number: Option<u32>, total: Option<u32>) -> Option<String> {
    match (number, total) {
        (Some(n), Some(t)) if t > 0 => Some(format!("{n} of {t}")),
        (Some(n), _) => Some(n.to_string()),
        _ => None,
    }
}

/// One field's value in a tag, in the form's words.
pub(super) fn get(tag: &Tag, field: TagField) -> Option<String> {
    match field {
        TagField::Title => text(tag.title()),
        TagField::Artist => text(tag.artist()),
        TagField::Album => text(tag.album()),
        TagField::AlbumArtist => text(tag.get_string(ItemKey::AlbumArtist).map(Cow::Borrowed)),
        TagField::Track => of_total(tag.track(), tag.track_total()),
        TagField::Disc => of_total(tag.disk(), tag.disk_total()),
        TagField::Year => tag
            .date()
            .filter(|date| date.year > 0)
            .map(|date| date.year.to_string()),
        TagField::Genre => text(tag.genre()),
        TagField::Comment => text(tag.comment()),
    }
}

/// Every field of a tag, in the form's order.
pub(super) fn all(tag: Option<&Tag>) -> Vec<(TagField, Option<String>)> {
    TagField::ALL
        .iter()
        .map(|field| (*field, tag.and_then(|tag| get(tag, *field))))
        .collect()
}

/// A number and its total, as typed: "3", "3 of 12", "3/12".
fn number_of(value: &str) -> Option<(u32, Option<u32>)> {
    let value = value.trim();
    let (number, total) = match value.split_once('/') {
        Some((n, t)) => (n, Some(t)),
        None => match value.split_once(" of ") {
            Some((n, t)) => (n, Some(t)),
            None => (value, None),
        },
    };
    let number: u32 = number.trim().parse().ok().filter(|n| *n > 0)?;
    let total = match total {
        Some(t) => Some(t.trim().parse().ok().filter(|t: &u32| *t >= number)?),
        None => None,
    };
    Some((number, total))
}

/// What a typed value is checked into: the value to write, or `None` to
/// empty the field.
pub(super) fn checked(field: TagField, value: Option<&str>) -> Result<Option<String>, ()> {
    let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(None);
    };
    match field {
        TagField::Track | TagField::Disc => {
            let (number, total) = number_of(value).ok_or(())?;
            Ok(of_total(Some(number), total))
        }
        TagField::Year => {
            let year: u16 = value
                .parse()
                .ok()
                .filter(|y| (1..=9999).contains(y) && value.len() == 4)
                .ok_or(())?;
            Ok(Some(year.to_string()))
        }
        _ => {
            if value.chars().any(char::is_control) {
                Err(())
            } else {
                Ok(Some(value.to_owned()))
            }
        }
    }
}

/// Writes one checked value into a tag; `None` removes the field.
pub(super) fn set(tag: &mut Tag, field: TagField, value: Option<&str>) {
    match (field, value) {
        (TagField::Title, Some(v)) => tag.set_title(v.to_owned()),
        (TagField::Title, None) => tag.remove_title(),
        (TagField::Artist, Some(v)) => tag.set_artist(v.to_owned()),
        (TagField::Artist, None) => tag.remove_artist(),
        (TagField::Album, Some(v)) => tag.set_album(v.to_owned()),
        (TagField::Album, None) => tag.remove_album(),
        (TagField::AlbumArtist, Some(v)) => {
            tag.insert_text(ItemKey::AlbumArtist, v.to_owned());
        }
        (TagField::AlbumArtist, None) => tag.remove_key(ItemKey::AlbumArtist),
        (TagField::Track, value) => {
            tag.remove_track();
            tag.remove_track_total();
            if let Some((number, total)) = value.and_then(number_of) {
                tag.set_track(number);
                if let Some(total) = total {
                    tag.set_track_total(total);
                }
            }
        }
        (TagField::Disc, value) => {
            tag.remove_disk();
            tag.remove_disk_total();
            if let Some((number, total)) = value.and_then(number_of) {
                tag.set_disk(number);
                if let Some(total) = total {
                    tag.set_disk_total(total);
                }
            }
        }
        (TagField::Year, value) => {
            // The month and day the date had stay with a new year.
            let before = tag.date();
            tag.remove_date();
            if let Some(year) = value.and_then(|v| v.parse::<u16>().ok()) {
                let mut date = lofty::tag::items::Timestamp {
                    year,
                    ..Default::default()
                };
                if let Some(before) = before {
                    date.month = before.month;
                    date.day = before.day.filter(|_| before.month.is_some());
                }
                tag.set_date(date);
            }
        }
        (TagField::Genre, Some(v)) => tag.set_genre(v.to_owned()),
        (TagField::Genre, None) => tag.remove_genre(),
        (TagField::Comment, Some(v)) => tag.set_comment(v.to_owned()),
        (TagField::Comment, None) => tag.remove_comment(),
    }
}

#[cfg(test)]
mod tests {
    use lofty::tag::TagType;

    use super::*;

    #[test]
    fn numbers_take_a_total_and_years_four_digits() {
        assert_eq!(
            checked(TagField::Track, Some("3/12")),
            Ok(Some("3 of 12".into()))
        );
        assert_eq!(
            checked(TagField::Track, Some(" 03 of 12 ")),
            Ok(Some("3 of 12".into()))
        );
        assert_eq!(checked(TagField::Disc, Some("1")), Ok(Some("1".into())));
        assert_eq!(checked(TagField::Track, Some("three")), Err(()));
        assert_eq!(checked(TagField::Track, Some("0")), Err(()));
        assert_eq!(checked(TagField::Track, Some("5 of 3")), Err(()));
        assert_eq!(
            checked(TagField::Year, Some("2026")),
            Ok(Some("2026".into()))
        );
        assert_eq!(checked(TagField::Year, Some("26")), Err(()));
        assert_eq!(checked(TagField::Year, Some("")), Ok(None));
        assert_eq!(checked(TagField::Title, Some("  ")), Ok(None));
        assert_eq!(checked(TagField::Title, Some("a\nb")), Err(()));
    }

    #[test]
    fn every_field_round_trips_through_a_tag() {
        let mut tag = Tag::new(TagType::Id3v2);
        let values = [
            (TagField::Title, "Quiet Hours"),
            (TagField::Artist, "Ada Example"),
            (TagField::Album, "Example Album"),
            (TagField::AlbumArtist, "Various"),
            (TagField::Track, "3 of 12"),
            (TagField::Disc, "1 of 2"),
            (TagField::Year, "2026"),
            (TagField::Genre, "Ambient"),
            (TagField::Comment, "A note"),
        ];
        for (field, value) in values {
            set(&mut tag, field, Some(value));
        }
        for (field, value) in values {
            assert_eq!(get(&tag, field).as_deref(), Some(value), "{field:?}");
        }
        set(&mut tag, TagField::Track, Some("4"));
        assert_eq!(get(&tag, TagField::Track).as_deref(), Some("4"));
        for (field, _) in values {
            set(&mut tag, field, None);
            assert_eq!(get(&tag, field), None, "{field:?}");
        }
    }
}
