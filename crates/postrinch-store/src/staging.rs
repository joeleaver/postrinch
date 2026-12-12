//! What a batch ([`crate::Store::in_one_write`]) has written so far: the
//! writes in order, to commit as one transaction, and what they did, for
//! the batch's own reads to see before anything is committed.
//!
//! An object the batch creates has an id of its own until the commit
//! gives it its real one: from [`STAGED_IDS`] up, the top half of the id
//! space, which the database's counter never reaches. The commit puts the
//! real ids in their place wherever the writes name them.
//!
//! What the writes did is kept as the database would show it: the fields
//! of each object created and the changes to each object already stored,
//! which object each unique value now names, and the links added and
//! removed on both sides of every relation that has an inverse, a to-one
//! link replacing what it linked to as rhypedb does.

use std::collections::{BTreeSet, HashMap};

use rhypedb_engine::object::{FieldMap, Value};
use rhypedb_schema::{FieldType, Schema};

use crate::seen::Seen;
use crate::{StoreError, StoreResult};

/// The first id a batch gives an object it creates.
pub(crate) const STAGED_IDS: u64 = 1 << 63;

/// Whether `id` is one a batch gave an object it created, not a real one.
pub(crate) fn is_staged(id: u64) -> bool {
    id >= STAGED_IDS
}

/// One write of a batch, as it is to be committed.
#[derive(Debug, Clone)]
pub(crate) enum Op {
    Create {
        type_name: String,
        id: u64,
        fields: FieldMap,
    },
    Update {
        type_name: String,
        id: u64,
        fields: FieldMap,
    },
    Link(Edge),
    Unlink(Edge),
}

/// A link: `relation` of the object `id` of `type_name` to `target`.
#[derive(Debug, Clone)]
pub(crate) struct Edge {
    pub(crate) type_name: String,
    pub(crate) id: u64,
    pub(crate) relation: String,
    pub(crate) target: u64,
}

/// A relation a link is written through (not an inverse), as the schema
/// has it.
pub(crate) struct Relation {
    target_type: String,
    pub(crate) to_one: bool,
    /// The field on the target type that lists the other side, if any.
    inverse: Option<String>,
}

/// The relation `field` of `type_name`, if it is one written through.
pub(crate) fn relation(schema: &Schema, type_name: &str, field: &str) -> Option<Relation> {
    let def = schema.get_type(type_name)?.get_field(field)?;
    let FieldType::Relation(rel) = &def.field_type else {
        return None;
    };
    if def.inverse().is_some() {
        return None;
    }
    let inverse = schema.get_type(&rel.target_type).and_then(|target| {
        target
            .fields
            .iter()
            .find(|f| {
                f.inverse()
                    .is_some_and(|i| i.type_name == type_name && i.field_name == field)
            })
            .map(|f| f.name.clone())
    });
    Some(Relation {
        target_type: rel.target_type.clone(),
        to_one: !rel.is_many,
        inverse,
    })
}

pub(crate) fn is_unique(schema: &Schema, type_name: &str, field: &str) -> bool {
    schema
        .get_type(type_name)
        .and_then(|t| t.get_field(field))
        .is_some_and(|f| f.is_unique())
}

/// The id a relation value names, read as rhypedb reads it.
pub(crate) fn target_of(value: &Value) -> Option<u64> {
    match value {
        Value::U64(id) => Some(*id),
        Value::U32(id) => Some(u64::from(*id)),
        Value::I32(id) => u64::try_from(*id).ok(),
        Value::I64(id) => u64::try_from(*id).ok(),
        _ => None,
    }
}

/// The unique string fields among `fields`, with their values.
pub(crate) fn unique_values<'a>(
    schema: &'a Schema,
    type_name: &'a str,
    fields: &'a FieldMap,
) -> impl Iterator<Item = (&'a str, &'a str)> + 'a {
    fields.iter().filter_map(move |(name, value)| match value {
        Value::String(s) if is_unique(schema, type_name, name) => Some((name.as_str(), s.as_str())),
        _ => None,
    })
}

/// Links added to and removed from one side of a relation; never both.
#[derive(Debug, Default)]
struct Change {
    added: BTreeSet<u64>,
    removed: BTreeSet<u64>,
}

type ObjectKey = (String, u64);
type LinkKey = (String, u64, String);
type UniqueKey = (String, String, String);

/// The writes of a batch and what they did (see the module docs).
#[derive(Debug, Default)]
pub(crate) struct Staging {
    ops: Vec<Op>,
    /// The scalar fields of each object created.
    created: HashMap<ObjectKey, FieldMap>,
    /// Where in `ops` each object created is created, while its changes
    /// are made part of it: not once one is committed after it.
    create_at: HashMap<ObjectKey, usize>,
    /// The fields changed of each object already stored.
    patched: HashMap<ObjectKey, FieldMap>,
    /// Which object each unique value written names now: `None` for a
    /// value an object had and no longer has.
    unique: HashMap<UniqueKey, Option<u64>>,
    links: HashMap<LinkKey, Change>,
    /// What the batch read of the objects already stored, as it first read
    /// them (seen.rs).
    pub(crate) seen: Seen,
    /// Committed or given up: nothing more is written through it.
    closed: bool,
}

fn closed() -> StoreError {
    StoreError::NotInOneWrite("a write after its batch ended")
}

impl Staging {
    /// Record the creation of an object of `type_name`, its relations
    /// among `fields` as links. The caller has checked that its unique
    /// values are free. Returns its id until the commit.
    pub(crate) fn create(
        &mut self,
        schema: &Schema,
        type_name: &str,
        fields: FieldMap,
    ) -> StoreResult<u64> {
        if self.closed {
            return Err(closed());
        }
        let id = STAGED_IDS + self.created.len() as u64;
        let mut scalars = FieldMap::new();
        for (name, value) in &fields {
            match relation(schema, type_name, name) {
                Some(rel) => {
                    if let Some(target) = target_of(value) {
                        self.add_link(&rel, type_name, id, name, target);
                    }
                }
                None => {
                    scalars.insert(name.clone(), value.clone());
                }
            }
        }
        for (field, value) in unique_values(schema, type_name, &scalars) {
            let key = (type_name.to_owned(), field.to_owned(), value.to_owned());
            self.unique.insert(key, Some(id));
        }
        self.created.insert((type_name.to_owned(), id), scalars);
        self.create_at
            .insert((type_name.to_owned(), id), self.ops.len());
        self.ops.push(Op::Create {
            type_name: type_name.to_owned(),
            id,
            fields,
        });
        Ok(id)
    }

    /// Record a change of `fields` of the object `id`. `before` is the
    /// object's fields as they were, when the change is of a unique one.
    pub(crate) fn update(
        &mut self,
        schema: &Schema,
        type_name: &str,
        id: u64,
        fields: FieldMap,
        before: Option<&FieldMap>,
    ) -> StoreResult<()> {
        if self.closed {
            return Err(closed());
        }
        // The store links relations rather than updating them; a batch
        // would have to stage the update's unlinks and links to show them.
        // Nor the other side of one (an inverse), which is the database's
        // to keep, and which a creation, that a change may become part of,
        // would refuse.
        let is_relation = |name: &String| {
            schema
                .get_type(type_name)
                .and_then(|t| t.get_field(name))
                .is_some_and(|def| matches!(def.field_type, FieldType::Relation(_)))
        };
        if fields.keys().any(is_relation) {
            return Err(StoreError::NotInOneWrite("an update of a relation"));
        }
        if let Some(before) = before {
            for (field, old) in unique_values(schema, type_name, before) {
                if fields
                    .get(field)
                    .is_some_and(|new| *new != Value::String(old.into()))
                {
                    let key = (type_name.to_owned(), field.to_owned(), old.to_owned());
                    self.unique.insert(key, None);
                }
            }
        }
        for (field, value) in unique_values(schema, type_name, &fields) {
            let key = (type_name.to_owned(), field.to_owned(), value.to_owned());
            self.unique.insert(key, Some(id));
        }
        let key = (type_name.to_owned(), id);
        // A change of an object the batch creates is made part of its
        // creation: it is created as it ends up, with nothing to change
        // after. Every write between them that could see the difference is
        // of this batch, which sees the object as staged, and the database
        // copies of it (a relation's covers) made after it is created have
        // to be refreshed for each change, one commit each, after the
        // batch's (rhypedb's cover refresh). Not a change of a unique
        // value: one freed by a write between them would be claimed before
        // it is free, and the commit refused. Such a change is committed
        // after, and so is every later one, which must come after it.
        let moves_unique = fields.keys().any(|name| is_unique(schema, type_name, name));
        if let Some(created) = self.created.get_mut(&key) {
            created.extend(fields.iter().map(|(k, v)| (k.clone(), v.clone())));
            match self.create_at.get(&key).copied() {
                Some(at) if !moves_unique => {
                    let Op::Create { fields: made, .. } = &mut self.ops[at] else {
                        unreachable!("create_at names a creation");
                    };
                    made.extend(fields);
                    return Ok(());
                }
                _ => {
                    self.create_at.remove(&key);
                }
            }
        } else {
            self.patched
                .entry(key)
                .or_default()
                .extend(fields.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        self.ops.push(Op::Update {
            type_name: type_name.to_owned(),
            id,
            fields,
        });
        Ok(())
    }

    /// Record a link. `linked` is what a to-one relation links to now,
    /// which the link replaces.
    pub(crate) fn link(&mut self, schema: &Schema, edge: Edge, linked: &[u64]) -> StoreResult<()> {
        if self.closed {
            return Err(closed());
        }
        let rel = relation(schema, &edge.type_name, &edge.relation)
            .ok_or(StoreError::NotInOneWrite("a link through an inverse"))?;
        if rel.to_one {
            for &old in linked.iter().filter(|&&old| old != edge.target) {
                self.remove_link(&rel, &edge.type_name, edge.id, &edge.relation, old);
            }
        }
        self.add_link(&rel, &edge.type_name, edge.id, &edge.relation, edge.target);
        self.ops.push(Op::Link(edge));
        Ok(())
    }

    pub(crate) fn unlink(&mut self, schema: &Schema, edge: Edge) -> StoreResult<()> {
        if self.closed {
            return Err(closed());
        }
        let rel = relation(schema, &edge.type_name, &edge.relation)
            .ok_or(StoreError::NotInOneWrite("an unlink through an inverse"))?;
        self.remove_link(&rel, &edge.type_name, edge.id, &edge.relation, edge.target);
        self.ops.push(Op::Unlink(edge));
        Ok(())
    }

    fn add_link(&mut self, rel: &Relation, type_name: &str, id: u64, field: &str, target: u64) {
        self.change(type_name, id, field).add(target);
        if let Some(inverse) = &rel.inverse {
            self.change(&rel.target_type, target, inverse).add(id);
        }
    }

    fn remove_link(&mut self, rel: &Relation, type_name: &str, id: u64, field: &str, target: u64) {
        self.change(type_name, id, field).remove(target);
        if let Some(inverse) = &rel.inverse {
            self.change(&rel.target_type, target, inverse).remove(id);
        }
    }

    fn change(&mut self, type_name: &str, id: u64, field: &str) -> &mut Change {
        let key = (type_name.to_owned(), id, field.to_owned());
        self.links.entry(key).or_default()
    }

    /// The fields of an object the batch created.
    pub(crate) fn created(&self, type_name: &str, id: u64) -> Option<&FieldMap> {
        self.created.get(&(type_name.to_owned(), id))
    }

    /// The fields the batch changed of an object already stored.
    pub(crate) fn patch(&self, type_name: &str, id: u64) -> Option<&FieldMap> {
        self.patched.get(&(type_name.to_owned(), id))
    }

    /// Which object a unique value names after the batch's writes: `None`
    /// when they did not touch it, `Some(None)` when no object has it now.
    pub(crate) fn claimed(&self, type_name: &str, field: &str, value: &str) -> Option<Option<u64>> {
        let key = (type_name.to_owned(), field.to_owned(), value.to_owned());
        self.unique.get(&key).copied()
    }

    /// `stored`, what `relation` of the object linked to before the
    /// batch, as the batch's writes leave it: sorted, as rhypedb lists
    /// links (an object created gets an id above any there was).
    pub(crate) fn links_now(
        &self,
        type_name: &str,
        id: u64,
        relation: &str,
        stored: &mut Vec<u64>,
    ) {
        let key = (type_name.to_owned(), id, relation.to_owned());
        if let Some(change) = self.links.get(&key) {
            stored.retain(|t| !change.removed.contains(t));
            stored.extend(change.added.iter().copied());
        }
        stored.sort_unstable();
        stored.dedup();
    }

    /// The objects of `type_name` the batch created or changed.
    pub(crate) fn touched(&self, type_name: &str) -> Vec<u64> {
        let mut ids: Vec<u64> = (self.created.keys())
            .chain(self.patched.keys())
            .filter(|(t, _)| t == type_name)
            .map(|(_, id)| *id)
            .collect();
        ids.sort_unstable();
        ids
    }

    /// The writes to commit, in order, and what the batch read; nothing
    /// more is written through this batch.
    pub(crate) fn close(&mut self) -> (Vec<Op>, Seen) {
        self.closed = true;
        (
            std::mem::take(&mut self.ops),
            std::mem::take(&mut self.seen),
        )
    }
}

impl Change {
    fn add(&mut self, target: u64) {
        self.removed.remove(&target);
        self.added.insert(target);
    }

    fn remove(&mut self, target: u64) {
        self.added.remove(&target);
        self.removed.insert(target);
    }
}

#[cfg(test)]
#[path = "staging_tests.rs"]
mod tests;
