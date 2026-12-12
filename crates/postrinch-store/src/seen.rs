//! What a batch ([`crate::Store::in_one_write`]) read of the objects
//! already stored, as it first read them, and the guards its commit puts
//! on its writes to them.
//!
//! A batch reads, then commits much later. What it writes to an object
//! already stored was worked out from what it read: a message stored by
//! its headers only because it was not downloaded, or marked unread as
//! the provider said because no change made here said otherwise. A writer
//! that commits to the object in between (backfill downloading it, the
//! window marking it read) would be overwritten. So the first write of the
//! commit to each such object the batch read is guarded: it goes only if
//! the object is still as the batch first read it, its fields and the
//! links it read of it. If not, the commit is refused and the batch runs
//! again from the start, reading what is there now.
//!
//! What is compared is what the database gave the batch the first time it
//! read each field and each relation, never what the batch staged over it.
//! A later read of the same object, after another writer changed it, does
//! not move what is compared: the batch may have worked something out from
//! the first, so the change still refuses the commit.
//!
//! A field the batch never read is not compared: when it read only some
//! fields (a projected read), a writer that changes another field in
//! between is overwritten if the batch writes that field too. That is
//! safe only while no batch works a field's value out from anything but
//! what it read of the object itself, or from the provider; a write that
//! reads one field to work out another must read both.
//!
//! Only the first write to an object carries the guard: the transaction
//! runs its writes in order, each seeing those before it, so a later one
//! would see the batch's own. The guard pins what it read until the commit
//! (rhypedb's `GuardView`), so a writer that changes the object after it
//! still makes the commit fail.
//!
//! Links are compared through relations written from the object's side
//! only. One read through an inverse (a thread's messages, a message's
//! content) is not: the batch's own earlier writes in the transaction
//! change it, so the guard could not tell them from another writer's. The
//! batch holds the locks every writer takes to change a thread's latest
//! activity or a person's counts (batch.rs), and a message's content is
//! found by its unique key, so one written meanwhile refuses the batch's
//! as a unique value taken.

use std::collections::{HashMap, HashSet};

use rhypedb_engine::database::GuardView;
use rhypedb_engine::object::{Object, Value};
use rhypedb_schema::Schema;

use crate::staging::relation;

/// One object as the batch first read it.
#[derive(Debug, Default)]
struct Read {
    type_name: String,
    /// Each field read, as first read: `None` for one it did not have.
    fields: HashMap<String, Option<Value>>,
    /// Whether it was read whole once: then a field it has now that it did
    /// not have then is a change too.
    whole: bool,
    /// What each relation (written from this side) linked to, sorted, as
    /// first read.
    links: HashMap<String, Vec<u64>>,
}

/// What a batch read of the objects already stored (see the module docs).
#[derive(Debug, Default)]
pub(crate) struct Seen {
    objects: HashMap<u64, Read>,
    /// Every stored object the batch saw there: read, or linked to.
    named: HashSet<u64>,
}

/// A guard for the first write to one object.
pub(crate) type Guard<'a> = Box<dyn Fn(&GuardView<'_>) -> bool + 'a>;

impl Seen {
    fn read(&mut self, type_name: &str, id: u64) -> &mut Read {
        self.named.insert(id);
        let read = self.objects.entry(id).or_default();
        if read.type_name.is_empty() {
            read.type_name = type_name.to_owned();
        }
        read
    }

    /// An object read from the database whole, before any of the batch's
    /// changes are put over it.
    pub(crate) fn whole(&mut self, object: &Object) {
        let decoded;
        let object = match object.fields.is_empty() && object.raw_fields.is_some() {
            true => {
                let mut copy = object.clone();
                copy.ensure_fields_deserialized();
                decoded = copy;
                &decoded
            }
            false => object,
        };
        let read = self.read(&object.type_name, object.id);
        read.whole = true;
        for (name, value) in &object.fields {
            read.fields
                .entry(name.clone())
                .or_insert_with(|| Some(value.clone()));
        }
    }

    /// An object read from the database with only the fields `only`.
    pub(crate) fn projected(&mut self, object: &Object, only: &[&str]) {
        let read = self.read(&object.type_name, object.id);
        for &name in only {
            read.fields
                .entry(name.to_owned())
                .or_insert_with(|| object.fields.get(name).cloned());
        }
    }

    /// What `relation_name` of the stored object `id` linked to, as read
    /// from the database.
    pub(crate) fn links(
        &mut self,
        schema: &Schema,
        type_name: &str,
        id: u64,
        relation_name: &str,
        linked: &[u64],
    ) {
        self.named.extend(linked.iter().copied());
        let written_from_here = relation(schema, type_name, relation_name).is_some();
        let read = self.read(type_name, id);
        if written_from_here {
            read.links
                .entry(relation_name.to_owned())
                .or_insert_with(|| {
                    let mut sorted = linked.to_vec();
                    sorted.sort_unstable();
                    sorted
                });
        }
    }

    /// Whether the batch saw the stored object `id` there: a write naming
    /// it that finds it gone met a concurrent removal.
    pub(crate) fn saw(&self, id: u64) -> bool {
        self.named.contains(&id)
    }

    /// The guard for the first write to the stored object `id`, if the
    /// batch read it: whether it is still as the batch first read it.
    pub(crate) fn guard<'a>(&'a self, schema: &'a Schema, id: u64) -> Option<Guard<'a>> {
        let read = self.objects.get(&id)?;
        Some(Box::new(move |view: &GuardView<'_>| {
            read.unchanged(schema, view)
        }))
    }
}

impl Read {
    fn unchanged(&self, schema: &Schema, view: &GuardView<'_>) -> bool {
        let now = view.fields();
        if !(self.fields.iter()).all(|(name, then)| now.get(name) == then.as_ref()) {
            return false;
        }
        // A field it has now that a whole read did not see. One that is
        // not in the schema (retired, or a migration's own) is never read.
        let live = |name: &str| {
            schema
                .get_type(&self.type_name)
                .is_some_and(|t| t.get_field(name).is_some())
        };
        if self.whole
            && now
                .keys()
                .any(|name| !self.fields.contains_key(name) && live(name))
        {
            return false;
        }
        self.links.iter().all(|(relation, then)| {
            view.link_ids(relation).is_ok_and(|mut now| {
                now.sort_unstable();
                now == *then
            })
        })
    }
}
