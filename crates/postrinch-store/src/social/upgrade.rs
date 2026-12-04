//! Bringing what older formats kept of social accounts up to this one.

use rhypedb_engine::CompareOp;
use serde_json::Value;

use super::messages::MESSAGE;
use super::places::PLACE;
use super::side::FlatCursors;
use super::{PlaceCursors, RECORD, SocialPlace, scoped};
use crate::codec::{Fields, FieldsBuilder};
use crate::{Store, StoreError, StoreResult};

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
            match Format4::read(&kept) {
                Ok(Some(old)) => {
                    // Its messages are as format 4 kept them, without what
                    // orders those of one instant (format 7): one is only
                    // looked for.
                    let place = scoped(&old.place.account, &old.place.id);
                    let one = self.db.filter_scan_str(
                        MESSAGE,
                        "place",
                        CompareOp::Eq,
                        &place,
                        Some(1),
                    )?;
                    let here = !one.is_empty();
                    let record = old.upgraded(kept.id(), here);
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

    /// From format 8: every side's run is forgotten, and all else stays.
    /// 0.1.39 could begin a run above messages it had missed, 0.1.40 to
    /// 0.1.42 kept those runs when they upgraded its format 4, and such a
    /// run reads as a whole one does. So each side with one is read
    /// again from its newest page, what is here of it stays,
    /// and what is below is fetched again on scrolling back
    /// ([`PlaceCursors::runs_forgotten`]).
    ///
    /// Safe to run again, or after it stopped part-way: a side with no run
    /// is left as it is, so a place done already is not written again. A
    /// place whose record, or whose cursors, do not read is left as it is,
    /// as it is passed over until it is repaired, when both sides begin
    /// again (unreadable.rs).
    pub(crate) fn forget_runs(&self) -> StoreResult<()> {
        let mut forgotten = 0_usize;
        for object in self.db.scan_type_projected(PLACE, &[RECORD])? {
            let kept = Fields::new(PLACE, object);
            let read = kept.json::<Value>(RECORD).and_then(|record| {
                let cursors = record.get(CURSORS).cloned().unwrap_or_default();
                let cursors = serde_json::from_value::<PlaceCursors>(cursors)
                    .map_err(|e| StoreError::corrupt(PLACE, kept.id(), e.to_string()))?;
                Ok((record, cursors))
            });
            let (mut record, mut cursors) = match read {
                Ok(read) => read,
                Err(error) => {
                    tracing::warn!(
                        place = kept.id(),
                        %error,
                        "a place's record does not read; it is left as it is"
                    );
                    continue;
                }
            };
            if !cursors.runs_forgotten() {
                continue;
            }
            record[CURSORS] = cursors_json(&cursors);
            let fields = FieldsBuilder::new().json(RECORD, &record).build();
            self.db_update(PLACE, kept.id(), fields)?;
            forgotten += 1;
        }
        tracing::info!("forgot the runs of {forgotten} places; they are read again");
        Ok(())
    }
}

/// A place's record as format 4 kept it.
struct Format4 {
    /// The record, with the cursors of a place nothing is known of.
    record: Value,
    /// The cursors it had.
    was: Value,
    place: SocialPlace,
}

impl Format4 {
    /// `None` when the record is of format 5 already, and why when it does
    /// not read.
    fn read(kept: &Fields) -> Result<Option<Self>, String> {
        let mut record: Value = kept.json(RECORD).map_err(|e| e.to_string())?;
        let Some(parts) = record.as_object_mut() else {
            return Err("it is no object".into());
        };
        let was = parts.remove(CURSORS).unwrap_or_default();
        if serde_json::from_value::<PlaceCursors>(was.clone()).is_ok() {
            return Ok(None);
        }
        parts.insert(CURSORS.into(), cursors_json(&PlaceCursors::unread()));
        let place = serde_json::from_value(record.clone()).map_err(|e| e.to_string())?;
        Ok(Some(Self { record, was, place }))
    }

    /// The record in format 5, of the place kept as `id`; `here` is whether
    /// any of its messages are here.
    fn upgraded(self, id: u64, here: bool) -> Value {
        let Self {
            mut record,
            was,
            place,
        } = self;
        match serde_json::from_value::<FlatCursors>(was) {
            Ok(flat) => record[CURSORS] = cursors_json(&flat.sides(place.kind, here)),
            Err(error) => tracing::warn!(
                place = id,
                %error,
                "how far a place was read does not read; it is read again"
            ),
        }
        record
    }
}

fn cursors_json(cursors: &PlaceCursors) -> Value {
    serde_json::to_value(cursors).expect("cursors serialize to JSON")
}
