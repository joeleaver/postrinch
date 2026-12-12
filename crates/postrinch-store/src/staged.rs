//! A store inside a batch ([`Store::in_one_write`]): its writes are
//! staged (staging.rs) rather than committed, and its reads see them over
//! what is stored. objects.rs sends each read and write here when the
//! store is a batch's; so does every read that goes to the database
//! another way on the way a message is stored: [`Store::written`]'s
//! content links and [`Store::filter_str`]'s scan.
//!
//! Each read of an object already stored is noted as the database gave it
//! (seen.rs), for the commit to check that the object is still so.

use std::collections::HashSet;
use std::sync::{Mutex, MutexGuard};

use rhypedb_engine::object::{FieldMap, Object, Value};
use rhypedb_engine::{CompareOp, EngineError};

use crate::codec::Fields;
use crate::gate;
use crate::staging::{self, Edge, Staging, is_staged};
use crate::{Store, StoreError, StoreResult};

/// Types a batch does not write, as they are read past it: the accounts,
/// read whole ([`Store::accounts`]), and the outbox, kept in memory once
/// read (outbox_cache.rs). Adding an account takes `account_lock`, which
/// comes before the locks a batch holds, so it could not be done in one
/// anyway.
const NOT_STAGED: &[&str] = &["Account", "OutboxEntry"];

pub(crate) fn lock(batch: &Mutex<Staging>) -> MutexGuard<'_, Staging> {
    batch.lock().unwrap_or_else(|e| e.into_inner())
}

/// An object the batch created, with the fields asked for (all of them
/// for `None`).
fn created(type_name: &str, id: u64, fields: &FieldMap, only: Option<&[&str]>) -> Object {
    let fields = fields
        .iter()
        .filter(|(name, _)| only.is_none_or(|only| only.contains(&name.as_str())))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect();
    Object {
        type_name: type_name.to_owned(),
        id,
        fields,
        raw_fields: None,
    }
}

/// A stored object read as of before the batch, with the batch's changes
/// to the fields asked for (all of them for `None`).
fn patched(staging: &Staging, mut object: Object, only: Option<&[&str]>) -> Object {
    if let Some(patch) = staging.patch(&object.type_name, object.id) {
        object.ensure_fields_deserialized();
        object.raw_fields = None;
        for (name, value) in patch {
            if only.is_none_or(|only| only.contains(&name.as_str())) {
                object.fields.insert(name.clone(), value.clone());
            }
        }
    }
    object
}

fn refused(type_name: &str) -> StoreResult<()> {
    if NOT_STAGED.contains(&type_name) {
        return Err(StoreError::NotInOneWrite(
            "a write of an account or the outbox",
        ));
    }
    Ok(())
}

impl Store {
    /// Take one of the locks a batch holds from its start to its commit
    /// (`referring`, `content_lock`, `thread_lock`, `people_lock`), unless
    /// this store is a batch's: it holds it already, and none of them may
    /// be taken twice by one thread.
    pub(crate) fn unless_batched<G>(&self, take: impl FnOnce() -> G) -> Option<G> {
        match self.batch {
            Some(_) => None,
            None => Some(take()),
        }
    }

    pub(crate) fn staged_find(
        &self,
        batch: &Mutex<Staging>,
        type_name: &'static str,
        field: &str,
        key: &str,
    ) -> StoreResult<Option<Fields>> {
        let claimed = lock(batch).claimed(type_name, field, key);
        match claimed {
            Some(Some(id)) => self.staged_get(batch, type_name, id).map(Some),
            Some(None) => Ok(None),
            None => {
                let value = Value::String(key.to_owned());
                let Some(found) = self.db.find_by_unique(type_name, field, &value)? else {
                    return Ok(None);
                };
                let mut staging = lock(batch);
                staging.seen.whole(&found);
                Ok(Some(Fields::new(type_name, patched(&staging, found, None))))
            }
        }
    }

    pub(crate) fn staged_get(
        &self,
        batch: &Mutex<Staging>,
        type_name: &'static str,
        id: u64,
    ) -> StoreResult<Fields> {
        let mut staging = lock(batch);
        if let Some(fields) = staging.created(type_name, id) {
            return Ok(Fields::new(type_name, created(type_name, id, fields, None)));
        }
        if is_staged(id) {
            return Err(StoreError::Engine(EngineError::ObjectNotFound {
                type_name: type_name.to_owned(),
                object_id: id,
            }));
        }
        let object = self.db.get(type_name, id)?;
        staging.seen.whole(&object);
        Ok(Fields::new(type_name, patched(&staging, object, None)))
    }

    /// [`Store::get_many`], or with `only` [`Store::get_many_projected`]:
    /// sorted by id and without those that are not there, as rhypedb gives
    /// them.
    pub(crate) fn staged_get_many(
        &self,
        batch: &Mutex<Staging>,
        type_name: &'static str,
        ids: &[u64],
        only: Option<&[&str]>,
    ) -> StoreResult<Vec<Fields>> {
        let (mut new, stored): (Vec<u64>, Vec<u64>) = ids.iter().partition(|&&id| is_staged(id));
        let read = match (stored.is_empty(), only) {
            (true, _) => Vec::new(),
            (false, None) => self.db.get_many(type_name, &stored)?,
            (false, Some(only)) => self.db.get_many_projected(type_name, &stored, only)?,
        };
        let mut staging = lock(batch);
        for object in &read {
            match only {
                None => staging.seen.whole(object),
                Some(only) => staging.seen.projected(object, only),
            }
        }
        let mut objects: Vec<Fields> = read
            .into_iter()
            .map(|object| Fields::new(type_name, patched(&staging, object, only)))
            .collect();
        // Every id the batch gives is above every stored one.
        new.sort_unstable();
        new.dedup();
        for id in new {
            if let Some(fields) = staging.created(type_name, id) {
                objects.push(Fields::new(type_name, created(type_name, id, fields, only)));
            }
        }
        Ok(objects)
    }

    pub(crate) fn staged_links(
        &self,
        batch: &Mutex<Staging>,
        type_name: &str,
        id: u64,
        relation: &str,
    ) -> StoreResult<Vec<u64>> {
        let mut staging = lock(batch);
        let mut linked = Vec::new();
        if !is_staged(id) {
            linked = self.db.get_link_ids(type_name, id, relation)?;
            let schema = self.db.schema();
            (staging.seen).links(schema, type_name, id, relation, &linked);
        }
        staging.links_now(type_name, id, relation, &mut linked);
        Ok(linked)
    }

    /// What `relation` links each of `ids` to, in their order.
    pub(crate) fn staged_links_many(
        &self,
        batch: &Mutex<Staging>,
        type_name: &str,
        ids: &[u64],
        relation: &str,
    ) -> StoreResult<Vec<Vec<u64>>> {
        let stored: Vec<u64> = ids.iter().copied().filter(|&id| !is_staged(id)).collect();
        let mut read = match stored.is_empty() {
            true => Vec::new(),
            false => self.db.get_links_many(type_name, &stored, relation)?,
        }
        .into_iter();
        let mut staging = lock(batch);
        let schema = self.db.schema();
        let mut all = Vec::with_capacity(ids.len());
        for &id in ids {
            let mut linked: Vec<u64> = Vec::new();
            if !is_staged(id) {
                let stored = read.next().unwrap_or_default();
                linked = stored.into_iter().map(|(target, _)| target).collect();
                (staging.seen).links(schema, type_name, id, relation, &linked);
            }
            staging.links_now(type_name, id, relation, &mut linked);
            all.push(linked);
        }
        Ok(all)
    }

    pub(crate) fn staged_filter_str(
        &self,
        batch: &Mutex<Staging>,
        type_name: &'static str,
        field: &str,
        value: &str,
    ) -> StoreResult<Vec<Fields>> {
        let found = self
            .db
            .filter_scan_str(type_name, field, CompareOp::Eq, value, None)?;
        let mut staging = lock(batch);
        let wanted = Value::String(value.to_owned());
        let matches = |object: &Object| object.fields.get(field) == Some(&wanted);
        let mut seen = HashSet::new();
        let mut objects = Vec::new();
        for object in found {
            seen.insert(object.id);
            staging.seen.whole(&object);
            let mut object = patched(&staging, object, None);
            object.ensure_fields_deserialized();
            if matches(&object) {
                objects.push(object);
            }
        }
        // Those the batch made match, or changed and the scan did not find.
        for id in staging.touched(type_name) {
            if seen.contains(&id) {
                continue;
            }
            let mut object = match staging.created(type_name, id) {
                Some(fields) => created(type_name, id, fields, None),
                None => {
                    let stored = self.db.get(type_name, id)?;
                    staging.seen.whole(&stored);
                    patched(&staging, stored, None)
                }
            };
            object.ensure_fields_deserialized();
            if matches(&object) {
                objects.push(object);
            }
        }
        objects.sort_by_key(|o| o.id);
        Ok(objects
            .into_iter()
            .map(|o| Fields::new(type_name, o))
            .collect())
    }

    /// The object that has the unique `value` as its `field` now, if any.
    fn unique_holder(
        &self,
        batch: &Mutex<Staging>,
        type_name: &str,
        field: &str,
        value: &str,
    ) -> StoreResult<Option<u64>> {
        if let Some(holder) = lock(batch).claimed(type_name, field, value) {
            return Ok(holder);
        }
        let value = Value::String(value.to_owned());
        Ok(self
            .db
            .find_by_unique(type_name, field, &value)?
            .map(|o| o.id))
    }

    /// Refuses a unique value another object has, as the write would be
    /// refused if it were made now.
    fn check_unique(
        &self,
        batch: &Mutex<Staging>,
        type_name: &str,
        id: Option<u64>,
        fields: &FieldMap,
    ) -> StoreResult<()> {
        for (field, value) in staging::unique_values(self.db.schema(), type_name, fields) {
            let holder = self.unique_holder(batch, type_name, field, value)?;
            if holder.is_some_and(|holder| Some(holder) != id) {
                return Err(StoreError::Engine(EngineError::UniqueViolation {
                    type_name: type_name.to_owned(),
                    field: field.to_owned(),
                    value: value.to_owned(),
                }));
            }
        }
        Ok(())
    }

    pub(crate) fn staged_create(
        &self,
        batch: &Mutex<Staging>,
        type_name: &str,
        fields: FieldMap,
    ) -> StoreResult<u64> {
        refused(type_name)?;
        // Asked again under the gate when the batch commits.
        self.may_write(&self.here(), gate::owner_in(type_name, &fields))?;
        self.check_unique(batch, type_name, None, &fields)?;
        lock(batch).create(self.db.schema(), type_name, fields)
    }

    pub(crate) fn staged_update(
        &self,
        batch: &Mutex<Staging>,
        type_name: &str,
        id: u64,
        fields: FieldMap,
    ) -> StoreResult<()> {
        refused(type_name)?;
        self.check_unique(batch, type_name, Some(id), &fields)?;
        let schema = self.db.schema();
        let touches_unique = fields
            .keys()
            .any(|f| staging::is_unique(schema, type_name, f));
        let before = match touches_unique {
            false => None,
            true => {
                let mut staging = lock(batch);
                Some(match staging.created(type_name, id) {
                    Some(fields) => created(type_name, id, fields, None),
                    None => {
                        let stored = self.db.get(type_name, id)?;
                        staging.seen.whole(&stored);
                        patched(&staging, stored, None)
                    }
                })
            }
        }
        .map(|mut object| {
            object.ensure_fields_deserialized();
            object.fields
        });
        lock(batch).update(schema, type_name, id, fields, before.as_ref())
    }

    pub(crate) fn staged_link(
        &self,
        batch: &Mutex<Staging>,
        type_name: &str,
        id: u64,
        relation: &str,
        target: u64,
    ) -> StoreResult<()> {
        refused(type_name)?;
        let schema = self.db.schema();
        let to_one = staging::relation(schema, type_name, relation).is_some_and(|r| r.to_one);
        let linked = match to_one {
            true => self.staged_links(batch, type_name, id, relation)?,
            false => Vec::new(),
        };
        let edge = Edge {
            type_name: type_name.to_owned(),
            id,
            relation: relation.to_owned(),
            target,
        };
        lock(batch).link(schema, edge, &linked)
    }

    pub(crate) fn staged_unlink(
        &self,
        batch: &Mutex<Staging>,
        type_name: &str,
        id: u64,
        relation: &str,
        target: u64,
    ) -> StoreResult<()> {
        refused(type_name)?;
        let edge = Edge {
            type_name: type_name.to_owned(),
            id,
            relation: relation.to_owned(),
            target,
        };
        lock(batch).unlink(self.db.schema(), edge)
    }
}
