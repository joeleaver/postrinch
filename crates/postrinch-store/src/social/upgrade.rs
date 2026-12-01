//! Bringing what older formats kept of social accounts up to this one.

use serde_json::Value;

use super::places::PLACE;
use super::side::FlatCursors;
use super::{PlaceCursors, RECORD, SocialPlace};
use crate::codec::{Fields, FieldsBuilder};
use crate::{Store, StoreResult};

const CURSORS: &str = "cursors";

impl Store {
    /// From format 4: each place's sides, whose parts were kept apart. Safe
    /// to run again: a place kept as sides is left as it is.
    ///
    /// Of a place whose cursors alone do not read, nothing is known: it is
    /// read again, and all else of it stays. One whose record does not read
    /// otherwise is left untouched, with its messages. Neither keeps the
    /// store, with the mail in it, from opening.
    pub(crate) fn keep_sides_of_places(&self) -> StoreResult<()> {
        for object in self.db.scan_type_projected(PLACE, &[RECORD])? {
            let kept = Fields::new(PLACE, object);
            match upgraded(&kept) {
                Ok(Some(record)) => {
                    let fields = FieldsBuilder::new().json(RECORD, &record).build();
                    self.db_update(PLACE, kept.id(), fields)?;
                }
                Ok(None) => {}
                Err(detail) => tracing::warn!(
                    place = kept.id(),
                    %detail,
                    "a place's record does not read; it is left as it is"
                ),
            }
        }
        Ok(())
    }
}

/// What the place's record is in format 5; `None` when it is that already,
/// and why when it does not read.
fn upgraded(kept: &Fields) -> Result<Option<Value>, String> {
    let mut record: Value = kept.json(RECORD).map_err(|e| e.to_string())?;
    let Some(parts) = record.as_object_mut() else {
        return Err("it is no object".into());
    };
    let was = parts.remove(CURSORS).unwrap_or_default();
    if serde_json::from_value::<PlaceCursors>(was.clone()).is_ok() {
        return Ok(None);
    }
    parts.insert(CURSORS.into(), cursors_json(&PlaceCursors::unread()));
    let place: SocialPlace = serde_json::from_value(record.clone()).map_err(|e| e.to_string())?;
    match serde_json::from_value::<FlatCursors>(was) {
        Ok(flat) => record[CURSORS] = cursors_json(&flat.sides(place.kind)),
        Err(error) => tracing::warn!(
            place = kept.id(),
            %error,
            "how far a place was read does not read; it is read again"
        ),
    }
    Ok(Some(record))
}

fn cursors_json(cursors: &PlaceCursors) -> Value {
    serde_json::to_value(cursors).expect("cursors serialize to JSON")
}
