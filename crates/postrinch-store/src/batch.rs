//! Many writes as one: [`Store::in_one_write`].
//!
//! Each engine write commits, and syncs the log to disk, on its own, and a
//! message stored by its headers is ten to sixteen of them (its place, its
//! people, its thread, itself, its links, its content, its thread's latest
//! activity and who answered it, how much its people were written to). A
//! first sync stores thousands, so it waited on the disk, not the network
//! or the processor. A batch stages every write of many messages and
//! commits them in one rhypedb transaction (`WriteTxn`): one sync to disk,
//! and all of them or none, whatever stops it.
//!
//! What it writes to objects already stored was worked out from what it
//! read of them, so each such write commits only if the object is still as
//! the batch read it (seen.rs); if another writer changed it meanwhile, the
//! batch runs again.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rhypedb_engine::EngineError;
use rhypedb_engine::database::ObjectGuard;
use rhypedb_engine::object::Value;

use crate::gate;
use crate::objects::CONFLICT_ATTEMPTS;
use crate::seen::{Guard, Seen};
use crate::staged::lock;
use crate::staging::{self, Op, Staging, is_staged};
use crate::{Store, StoreError, StoreResult};

/// How an attempt at a batch ended without its writes.
enum Failed<E> {
    /// Its commit met what a concurrent writer did since it read: run it
    /// again from the start.
    Again(StoreError),
    /// The batch's own failure, or one that running it again would meet
    /// again.
    Error(E),
}

/// Whether a commit failed for what another writer did after the batch
/// read: an object it read changed or gone (a guard refused, seen.rs), a
/// unique value taken, a write-write conflict rhypedb's own retries did
/// not get past, or an object it saw there gone where no guard looks (a
/// link's target). An object it never saw that is not there is its own
/// mistake, which running it again would make again.
fn again(error: &StoreError, seen: &Seen) -> bool {
    match error {
        StoreError::Engine(
            EngineError::TransactionGuardRejected { .. }
            | EngineError::UniqueViolation { .. }
            | EngineError::WriteConflict,
        ) => true,
        StoreError::Engine(EngineError::ObjectNotFound { object_id, .. }) => seen.saw(*object_id),
        _ => false,
    }
}

impl Store {
    /// Run `work` against this store with every write it makes staged, and
    /// commit them all as one transaction: one sync to disk, and on any
    /// failure none of them.
    ///
    /// The store `work` is given reads its own writes: the store's own
    /// reads (finding, getting, links, the messages written, a place's
    /// copies) see what it staged over what is stored, so the code that
    /// stores one message stores many in one batch unchanged. Ids of
    /// objects it creates are its own until the commit; nothing it returns
    /// may hold one. It cannot delete, nor walk every object of a type
    /// ([`StoreError::NotInOneWrite`]); a batch inside a batch is part of
    /// it.
    ///
    /// The batch holds `referring`, `content_lock`, `thread_lock` and
    /// `people_lock` from its start to its commit, in that order (lib.rs),
    /// so what it read of a thread or a person to change it is not changed
    /// by another writer meanwhile; other writers that take them wait for
    /// it. At the commit the gate is read and each account the batch
    /// writes for asked after, as for a single write (gate.rs).
    ///
    /// If the commit meets a concurrent writer's change since `work` read
    /// (an object it writes changed or removed, a person or thread created
    /// by another account's sync), `work` runs again from the start on a
    /// fresh batch, up to the times a single write is tried. A failure of
    /// `work` itself commits nothing and is returned as it is.
    pub fn in_one_write<T, E: From<StoreError>>(
        &self,
        mut work: impl FnMut(&Store) -> Result<T, E>,
    ) -> Result<T, E> {
        if self.batch.is_some() {
            return work(self);
        }
        let mut pause = Duration::from_millis(1);
        let mut attempt = 1;
        loop {
            match self.batch_attempt(&mut work) {
                Ok(value) => return Ok(value),
                Err(Failed::Error(e)) => return Err(e),
                Err(Failed::Again(e)) if attempt >= CONFLICT_ATTEMPTS => return Err(e.into()),
                Err(Failed::Again(e)) => {
                    tracing::debug!("a batch of writes runs again: {e}");
                    std::thread::sleep(pause);
                    pause = (pause * 2).min(Duration::from_millis(50));
                    attempt += 1;
                }
            }
        }
    }

    fn batch_attempt<T, E: From<StoreError>>(
        &self,
        work: &mut impl FnMut(&Store) -> Result<T, E>,
    ) -> Result<T, Failed<E>> {
        let _referring = self.referring.read().unwrap_or_else(|e| e.into_inner());
        let _content = self.content_lock.read().unwrap_or_else(|e| e.into_inner());
        let _threads = self.thread_lock.lock().unwrap_or_else(|e| e.into_inner());
        let _people = self.people_lock.lock().unwrap_or_else(|e| e.into_inner());
        let batch = Arc::new(Mutex::new(Staging::default()));
        let staged = Store {
            batch: Some(Arc::clone(&batch)),
            ..self.clone()
        };
        let done = work(&staged);
        // Closed whatever came of it: a copy of the batch's store kept past
        // here writes nothing.
        let (ops, seen) = lock(&batch).close();
        let value = done.map_err(Failed::Error)?;
        match self.commit_batch(ops, &seen) {
            Ok(()) => Ok(value),
            Err(e) if again(&e, &seen) => Err(Failed::Again(e)),
            Err(e) => Err(Failed::Error(e.into())),
        }
    }

    /// Commit a batch's writes as one transaction, the staged ids replaced
    /// by those the objects get, the first write to each stored object the
    /// batch read guarded by what it read of it (seen.rs).
    fn commit_batch(&self, ops: Vec<Op>, seen: &Seen) -> StoreResult<()> {
        if ops.is_empty() {
            return Ok(());
        }
        let schema = self.db.schema();
        let _gate = self.gate.read().unwrap_or_else(|e| e.into_inner());
        {
            let here = self.here();
            self.may_write(&here, None)?;
            for op in &ops {
                if let Op::Create {
                    type_name, fields, ..
                } = op
                {
                    self.may_write(&here, gate::owner_in(type_name, fields))?;
                }
            }
        }
        let mut real: HashMap<u64, u64> = HashMap::new();
        let id_of = |real: &HashMap<u64, u64>, id: u64| -> StoreResult<u64> {
            match is_staged(id) {
                false => Ok(id),
                true => real.get(&id).copied().ok_or(StoreError::NotInOneWrite(
                    "a write of another batch's object",
                )),
            }
        };
        // Made before the transaction, which borrows them until it commits.
        let mut guards: HashMap<u64, Guard<'_>> = HashMap::new();
        for op in &ops {
            let id = match op {
                Op::Create { .. } => continue,
                Op::Update { id, .. } => *id,
                Op::Link(edge) | Op::Unlink(edge) => edge.id,
            };
            if !is_staged(id)
                && !guards.contains_key(&id)
                && let Some(guard) = seen.guard(schema, id)
            {
                guards.insert(id, guard);
            }
        }
        let mut guarded: HashSet<u64> = HashSet::new();
        let mut first_guard = |id: u64| -> Option<ObjectGuard<'_>> {
            let guard = guards.get(&id)?;
            guarded.insert(id).then_some(&**guard)
        };
        let mut txn = self.db.write_txn();
        for op in ops {
            match op {
                Op::Create {
                    type_name,
                    id,
                    mut fields,
                } => {
                    for (name, value) in fields.iter_mut() {
                        if staging::relation(schema, &type_name, name).is_some()
                            && let Some(target) = staging::target_of(value)
                        {
                            *value = Value::U64(id_of(&real, target)?);
                        }
                    }
                    let made = txn.create(&type_name, fields);
                    assert!(
                        !is_staged(made),
                        "the database's ids reached those a batch gives its own"
                    );
                    real.insert(id, made);
                }
                Op::Update {
                    type_name,
                    id,
                    fields,
                } => {
                    let id = id_of(&real, id)?;
                    match first_guard(id) {
                        Some(guard) => txn.update_if(&type_name, id, fields, guard),
                        None => txn.update(&type_name, id, fields),
                    };
                }
                Op::Link(edge) => {
                    let (id, target) = (id_of(&real, edge.id)?, id_of(&real, edge.target)?);
                    let parts = (edge.type_name.as_str(), id, edge.relation.as_str(), target);
                    match first_guard(id) {
                        Some(guard) => txn.link_if(parts, None, guard),
                        None => txn.link(&edge.type_name, id, &edge.relation, target, None),
                    };
                }
                Op::Unlink(edge) => {
                    let (id, target) = (id_of(&real, edge.id)?, id_of(&real, edge.target)?);
                    let parts = (edge.type_name.as_str(), id, edge.relation.as_str(), target);
                    match first_guard(id) {
                        Some(guard) => txn.unlink_if(parts, guard),
                        None => txn.unlink(&edge.type_name, id, &edge.relation, target),
                    };
                }
            }
        }
        txn.commit()?;
        self.count_write();
        Ok(())
    }
}

#[cfg(test)]
#[path = "batch_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "batch_race_tests.rs"]
mod race_tests;
