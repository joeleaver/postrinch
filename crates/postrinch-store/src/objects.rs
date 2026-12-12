//! Generic operations on stored objects: every engine write (retried when it
//! loses a write-write conflict), finding by a unique key, upserting, and
//! making a relation's links match a wanted set.

use std::collections::BTreeSet;

use std::time::{Duration, Instant};

use rhypedb_engine::object::{FieldMap, Value};
use rhypedb_engine::{CompareOp, EngineError, EngineResult};

use crate::codec::Fields;
use crate::gate::{self, Here};
use crate::{Store, StoreError, StoreResult};

/// How many times a write is tried before a conflict is returned.
pub(crate) const CONFLICT_ATTEMPTS: u32 = 20;

/// How long a deletion of many objects holds other writers up at a time.
const ERASE_FOR: Duration = Duration::from_millis(50);

impl Store {
    /// The object of `type_name` whose unique `field` is `key`.
    pub(crate) fn find(
        &self,
        type_name: &'static str,
        field: &str,
        key: &str,
    ) -> StoreResult<Option<Fields>> {
        if let Some(batch) = &self.batch {
            return self.staged_find(batch, type_name, field, key);
        }
        let found = self
            .db
            .find_by_unique(type_name, field, &Value::String(key.to_owned()))?;
        Ok(found.map(|o| Fields::new(type_name, o)))
    }

    pub(crate) fn get(&self, type_name: &'static str, id: u64) -> StoreResult<Fields> {
        if let Some(batch) = &self.batch {
            return self.staged_get(batch, type_name, id);
        }
        Ok(Fields::new(type_name, self.db.get(type_name, id)?))
    }

    pub(crate) fn get_many(
        &self,
        type_name: &'static str,
        ids: &[u64],
    ) -> StoreResult<Vec<Fields>> {
        if let Some(batch) = &self.batch {
            return self.staged_get_many(batch, type_name, ids, None);
        }
        let objects = self.db.get_many(type_name, ids)?;
        Ok(objects
            .into_iter()
            .map(|o| Fields::new(type_name, o))
            .collect())
    }

    /// Like [`Store::get_many`], decoding only `fields`: for reading one or
    /// two fields of many objects, where a full decode builds every field
    /// only to drop it.
    pub(crate) fn get_many_projected(
        &self,
        type_name: &'static str,
        ids: &[u64],
        fields: &[&str],
    ) -> StoreResult<Vec<Fields>> {
        if let Some(batch) = &self.batch {
            return self.staged_get_many(batch, type_name, ids, Some(fields));
        }
        let objects = self.db.get_many_projected(type_name, ids, fields)?;
        Ok(objects
            .into_iter()
            .map(|o| Fields::new(type_name, o))
            .collect())
    }

    /// Every object of `type_name`, decoding only `fields`, handed to `f`
    /// one at a time as the store is read; `f` returns false to stop.
    ///
    /// Use this, not `scan_type_projected`, for a type that grows with the
    /// mail (messages, threads, people, contents, events, social messages):
    /// that one builds every object's fields at once before the first is
    /// looked at, so a search or a count over all mail held a field map per
    /// message (86 MB at the sidebar's counts on a 60,000-message store,
    /// docs/memory.md). Here what is held is one chunk of the engine's scan
    /// and whatever `f` keeps.
    ///
    /// Everything comes from one snapshot, held as a read transaction for
    /// the whole walk, so a compaction meanwhile cannot drop a version it
    /// still has to read: writes `f` makes are not seen, as with a scan read
    /// whole first.
    pub(crate) fn each_projected(
        &self,
        type_name: &'static str,
        fields: &[&str],
        mut f: impl FnMut(Fields) -> StoreResult<bool>,
    ) -> StoreResult<()> {
        if self.batch.is_some() {
            return Err(StoreError::NotInOneWrite("a walk over every object"));
        }
        let held = self.db.storage().begin_txn();
        self.db
            .for_each_raw_object(type_name, held.snapshot(), |id, data| {
                let object = self.db.decode_object_projected(type_name, id, data, fields);
                f(Fields::new(type_name, object))
            })
    }

    /// Create the object whose unique `field` is `key`, or update it if it
    /// exists. `create` is only used for a new object, so it can carry the
    /// to-one relations that are fixed at creation; `update` is applied to
    /// an existing one. Returns the object's id.
    ///
    /// Two writers racing to create the same key both succeed: the loser's
    /// unique violation turns into an update of the winner's object.
    pub(crate) fn upsert(
        &self,
        type_name: &'static str,
        field: &str,
        key: &str,
        create: FieldMap,
        update: FieldMap,
    ) -> StoreResult<u64> {
        if let Some(existing) = self.find(type_name, field, key)? {
            self.db_update(type_name, existing.id(), update)?;
            return Ok(existing.id());
        }
        match self.db_create(type_name, create) {
            Ok(id) => Ok(id),
            Err(StoreError::Engine(EngineError::UniqueViolation { .. })) => {
                let existing = self
                    .find(type_name, field, key)?
                    .expect("a unique violation means the key exists");
                self.db_update(type_name, existing.id(), update)?;
                Ok(existing.id())
            }
            Err(e) => Err(e),
        }
    }

    /// The ids `relation` on object `id` links to.
    pub(crate) fn links(&self, type_name: &str, id: u64, relation: &str) -> StoreResult<Vec<u64>> {
        if let Some(batch) = &self.batch {
            return self.staged_links(batch, type_name, id, relation);
        }
        Ok(self.db.get_link_ids(type_name, id, relation)?)
    }

    /// The objects of `type_name` whose indexed string `field` is `value`,
    /// by id.
    pub(crate) fn filter_str(
        &self,
        type_name: &'static str,
        field: &str,
        value: &str,
    ) -> StoreResult<Vec<Fields>> {
        if let Some(batch) = &self.batch {
            return self.staged_filter_str(batch, type_name, field, value);
        }
        let found = self
            .db
            .filter_scan_str(type_name, field, CompareOp::Eq, value, None)?;
        Ok(found
            .into_iter()
            .map(|o| Fields::new(type_name, o))
            .collect())
    }

    /// The written messages (written.rs) that carry a label, each with its
    /// thread, in one read of the label's links: rhypedb keeps each
    /// message's thread in its link, and looks up any it cannot trust
    /// (rhypedb#52).
    pub(crate) fn label_message_threads(&self, label: u64) -> StoreResult<Vec<(u64, Option<u64>)>> {
        if self.batch.is_some() {
            return Err(StoreError::NotInOneWrite(
                "a read of links with their peers",
            ));
        }
        let mut links =
            self.db
                .get_link_peer_ids(crate::labels::TYPE, label, "messages", "thread")?;
        let ids: Vec<u64> = links.iter().map(|(message, _)| *message).collect();
        let written = self.written(&ids)?;
        links.retain(|(message, _)| written.contains(message));
        Ok(links)
    }

    /// The written messages (written.rs) that carry a label.
    pub(crate) fn label_messages_written(&self, label: u64) -> StoreResult<Vec<u64>> {
        self.only_written(self.links(crate::labels::TYPE, label, "messages")?)
    }

    /// The single object a to-one `relation` links to, if any.
    pub(crate) fn link(
        &self,
        type_name: &str,
        id: u64,
        relation: &str,
    ) -> StoreResult<Option<u64>> {
        Ok(self.links(type_name, id, relation)?.into_iter().next())
    }

    /// Unlink and link so that `relation` on object `id` links to exactly
    /// `wanted`. Unlinking first: linking a to-one relation replaces what it
    /// linked to, so the old target would already be gone.
    pub(crate) fn set_links(
        &self,
        type_name: &str,
        id: u64,
        relation: &str,
        wanted: &[u64],
    ) -> StoreResult<()> {
        let have: BTreeSet<u64> = self.links(type_name, id, relation)?.into_iter().collect();
        let want: BTreeSet<u64> = wanted.iter().copied().collect();
        for target in have.difference(&want) {
            self.db_unlink(type_name, id, relation, *target)?;
        }
        for target in want.difference(&have) {
            self.db_link(type_name, id, relation, *target)?;
        }
        Ok(())
    }

    pub(crate) fn db_create(&self, type_name: &str, fields: FieldMap) -> StoreResult<u64> {
        #[cfg(any(test, feature = "faults"))]
        self.faults.check_create(type_name)?;
        #[cfg(any(test, feature = "faults"))]
        self.faults.write(type_name)?;
        if let Some(batch) = &self.batch {
            return self.staged_create(batch, type_name, fields);
        }
        let owner = gate::owner_in(type_name, &fields).map(str::to_owned);
        self.retrying(owner.as_deref(), || {
            self.db.create(type_name, fields.clone()).map(|o| o.id)
        })
    }

    pub(crate) fn db_update(&self, type_name: &str, id: u64, fields: FieldMap) -> StoreResult<()> {
        #[cfg(any(test, feature = "faults"))]
        self.faults.check(type_name)?;
        #[cfg(any(test, feature = "faults"))]
        self.faults.write(type_name)?;
        if let Some(batch) = &self.batch {
            return self.staged_update(batch, type_name, id, fields);
        }
        self.retrying(None, || {
            self.db.update(type_name, id, fields.clone()).map(drop)
        })
    }

    pub(crate) fn db_delete(&self, type_name: &str, id: u64) -> StoreResult<()> {
        #[cfg(any(test, feature = "faults"))]
        self.faults.write(type_name)?;
        if self.batch.is_some() {
            return Err(StoreError::NotInOneWrite("a deletion"));
        }
        self.retrying(None, || self.db.delete(type_name, id))
    }

    pub(crate) fn db_link(
        &self,
        type_name: &str,
        id: u64,
        relation: &str,
        target: u64,
    ) -> StoreResult<()> {
        if let Some(batch) = &self.batch {
            return self.staged_link(batch, type_name, id, relation, target);
        }
        self.retrying(None, || self.db.link(type_name, id, relation, target, None))
    }

    pub(crate) fn db_unlink(
        &self,
        type_name: &str,
        id: u64,
        relation: &str,
        target: u64,
    ) -> StoreResult<()> {
        if let Some(batch) = &self.batch {
            return self.staged_unlink(batch, type_name, id, relation, target);
        }
        self.retrying(None, || self.db.unlink(type_name, id, relation, target))
    }

    /// Delete an object during a removal, if it is there and `may` says so
    /// of the accounts as they are. No other write is under way meanwhile,
    /// so nothing is being linked to the object as it goes. Returns whether
    /// it went.
    pub(crate) fn erase_object(
        &self,
        type_name: &str,
        id: u64,
        may: impl Fn(&Here) -> bool,
    ) -> StoreResult<bool> {
        if self.batch.is_some() {
            return Err(StoreError::NotInOneWrite("a deletion"));
        }
        let _gate = self.gate.write().unwrap_or_else(|e| e.into_inner());
        if !may(&self.here()) {
            return Ok(false);
        }
        self.erase_held(type_name, id)
    }

    /// [`Store::erase_object`] for many, as many as a short hold of the
    /// gate allows at a time: `may` is asked of each under that hold.
    pub(crate) fn erase_objects(
        &self,
        type_name: &str,
        objects: &[(u64, String)],
        may: impl Fn(&Here, &str) -> bool,
    ) -> StoreResult<()> {
        if self.batch.is_some() {
            return Err(StoreError::NotInOneWrite("a deletion"));
        }
        let mut left = objects.iter();
        while left.len() > 0 {
            {
                let _gate = self.gate.write().unwrap_or_else(|e| e.into_inner());
                let began = Instant::now();
                for (id, owner) in left.by_ref() {
                    if may(&self.here(), owner) {
                        self.erase_held(type_name, *id)?;
                    }
                    if began.elapsed() >= ERASE_FOR {
                        break;
                    }
                }
            }
            self.let_others_write();
        }
        Ok(())
    }

    /// Delete an object if it is there, the gate held by the caller.
    fn erase_held(&self, type_name: &str, id: u64) -> StoreResult<bool> {
        match conflicts_again(|| Ok(self.db.delete(type_name, id)?)) {
            Ok(()) => {
                self.count_write();
                Ok(true)
            }
            Err(StoreError::Engine(EngineError::ObjectNotFound { .. })) => Ok(false),
            Err(e) => Err(e),
        }
    }

    /// Run one engine write, for an object of the account with key `owner`
    /// if it makes one: refused if that account is not here (gate.rs).
    fn retrying<T>(
        &self,
        owner: Option<&str>,
        mut write: impl FnMut() -> EngineResult<T>,
    ) -> StoreResult<T> {
        let value = conflicts_again(|| {
            let _gate = self.gate.read().unwrap_or_else(|e| e.into_inner());
            self.may_write(&self.here(), owner)?;
            Ok(write()?)
        })?;
        self.count_write();
        Ok(value)
    }

    /// Count a write that went through, so what was read before it is
    /// known to be out of date ([`Store::writes`]).
    pub(crate) fn count_write(&self) {
        self.writes
            .fetch_add(1, std::sync::atomic::Ordering::Release);
    }
}

/// Each engine write is a single transaction, and one that loses a
/// write-write conflict to a concurrent writer (two messages linking the
/// same person at once) did not commit, so it is run again, after a short,
/// growing pause.
fn conflicts_again<T>(mut write: impl FnMut() -> StoreResult<T>) -> StoreResult<T> {
    let mut pause = Duration::from_millis(1);
    for _ in 1..CONFLICT_ATTEMPTS {
        match write() {
            Err(StoreError::Engine(EngineError::WriteConflict)) => {
                std::thread::sleep(pause);
                pause = (pause * 2).min(Duration::from_millis(50));
            }
            other => return other,
        }
    }
    write()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::FieldsBuilder;

    fn person(store: &Store, address: &str) -> u64 {
        let fields = || {
            FieldsBuilder::new()
                .str("address", address)
                .str("name", "Someone")
                .build()
        };
        store
            .upsert("Person", "address", address, fields(), fields())
            .unwrap()
    }

    #[test]
    fn each_projected_reads_every_object_once_as_of_its_start() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        // More than one chunk of the engine's walk (1,024 objects).
        let mut made: Vec<(u64, String)> = (0..2_500)
            .map(|i| format!("p{i}@example.org"))
            .map(|a| (person(&store, &a), a))
            .collect();
        let mut seen = Vec::new();
        store
            .each_projected("Person", &["address"], |p| {
                if seen.is_empty() {
                    // Written during the walk: after its snapshot.
                    person(&store, "late@example.org");
                }
                assert!(p.opt_str("name")?.is_none(), "only the fields asked for");
                seen.push((p.id(), p.str("address")?));
                Ok(true)
            })
            .unwrap();
        made.sort();
        assert_eq!(seen, made);
    }

    #[test]
    fn each_projected_stops_when_told() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        for i in 0..10 {
            person(&store, &format!("p{i}@example.org"));
        }
        let mut seen = 0;
        store
            .each_projected("Person", &["address"], |_| {
                seen += 1;
                Ok(seen < 3)
            })
            .unwrap();
        assert_eq!(seen, 3);
    }
}
