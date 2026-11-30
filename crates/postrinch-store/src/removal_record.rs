//! The notes the store keeps of removals (removal.rs), as StoreInfo
//! objects.

use std::collections::BTreeMap;

use crate::codec::{Fields, FieldsBuilder};
use crate::{Store, StoreResult};

pub(crate) const INFO: &str = "StoreInfo";
/// A removal's record is named this and then the account's key.
pub(crate) const REMOVAL: &str = "removal\u{1f}";
/// `version` of a removal's record: its data is being deleted.
pub(crate) const ERASING: u32 = 1;
/// `version` of a removal's record: the store has nothing left of it, and
/// what the window keeps for it is to be cleared.
pub(crate) const TO_TIDY: u32 = 2;
/// Set when a removal left files in the blob store that a message being
/// written may still hold: they are collected at the next start.
pub(crate) const COLLECT: &str = "collect";
/// Set when data was deleted that the database's files still hold: they
/// are written anew without it, at the next start if not at once.
pub(crate) const SHED: &str = "shed";
/// When an account was added, told from any other time it was: named this
/// and then the account's key.
const ADDED: &str = "added\u{1f}";

pub(crate) fn record_of(key: &str) -> String {
    format!("{REMOVAL}{key}")
}

pub(crate) fn added_of(key: &str) -> String {
    format!("{ADDED}{key}")
}

impl Store {
    /// The accounts whose removal's record says `stage`.
    pub(crate) fn removals(&self, stage: u32) -> StoreResult<Vec<String>> {
        let mut found = BTreeMap::new();
        for object in self.db.scan_type_projected(INFO, &["key", "version"])? {
            let info = Fields::new(INFO, object);
            if let Some(key) = info.str("key")?.strip_prefix(REMOVAL)
                && info.u32("version")? == stage
            {
                found.insert(info.id(), key.to_owned());
            }
        }
        Ok(found.into_values().collect())
    }

    /// The ids and versions of the StoreInfo objects named `key`: looked
    /// for among them all, as a key that another starts with can be missed
    /// after a reopen (rhypedb#27), and one address often starts another.
    pub(crate) fn infos(&self, key: &str) -> StoreResult<Vec<(u64, u32)>> {
        let mut found = Vec::new();
        for object in self.db.scan_type_projected(INFO, &["key", "version"])? {
            let info = Fields::new(INFO, object);
            if info.str("key")? == key {
                found.push((info.id(), info.u32("version")?));
            }
        }
        Ok(found)
    }

    pub(crate) fn info(&self, key: &str) -> StoreResult<Option<u32>> {
        Ok(self.infos(key)?.first().map(|(_, version)| *version))
    }

    pub(crate) fn put_info(&self, key: &str, version: u32) -> StoreResult<()> {
        let fields = FieldsBuilder::new().str("key", key).u32("version", version);
        match self.infos(key)?.first() {
            Some((id, _)) => self.db_update(INFO, *id, fields.build()),
            None => self.db_create(INFO, fields.build()).map(drop),
        }
    }

    pub(crate) fn remove_info(&self, key: &str) -> StoreResult<()> {
        for (id, _) in self.infos(key)? {
            self.erase_object(INFO, id, |_| true)?;
        }
        Ok(())
    }
}
