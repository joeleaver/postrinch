//! Bringing what older formats kept of social accounts up to this one.

use serde_json::Value;

use super::places::PLACE;
use super::side::FlatCursors;
use super::{PlaceKind, RECORD};
use crate::codec::FieldsBuilder;
use crate::{Store, StoreError, StoreResult};

const CURSORS: &str = "cursors";

impl Store {
    /// From format 4: each place's sides, whose parts were kept apart. Safe
    /// to run again: a place kept as sides is left as it is.
    pub(crate) fn keep_sides_of_places(&self) -> StoreResult<()> {
        for kind in [PlaceKind::Channel, PlaceKind::Conversation] {
            for kept in self.social_where(PLACE, "kind", kind.name())? {
                let mut record: Value = kept.json(RECORD)?;
                let cursors = &mut record[CURSORS];
                if cursors.get("host").is_some() {
                    continue;
                }
                let corrupt = |e| StoreError::corrupt(PLACE, kept.id(), format!("{CURSORS}: {e}"));
                let flat: FlatCursors = serde_json::from_value(cursors.take()).map_err(corrupt)?;
                *cursors = serde_json::to_value(flat.sides(kind)).map_err(corrupt)?;
                let fields = FieldsBuilder::new().json(RECORD, &record).build();
                self.db_update(PLACE, kept.id(), fields)?;
            }
        }
        Ok(())
    }
}
