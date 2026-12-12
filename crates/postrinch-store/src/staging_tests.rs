//! What a batch's writes do, as its reads see them.

use rhypedb_engine::object::{FieldMap, Value};
use rhypedb_schema::Schema;

use super::*;
use crate::codec::FieldsBuilder;

fn schema() -> Schema {
    rhypedb_schema::parser::parse_schema(crate::SCHEMA).unwrap()
}

fn links(staging: &Staging, type_name: &str, id: u64, relation: &str, stored: &[u64]) -> Vec<u64> {
    let mut linked = stored.to_vec();
    staging.links_now(type_name, id, relation, &mut linked);
    linked
}

fn thread(key: &str) -> FieldMap {
    FieldsBuilder::new()
        .str("key", key)
        .str("provider_id", key)
        .build()
}

#[test]
fn a_create_links_its_relations_on_both_sides() {
    let (schema, mut staging) = (schema(), Staging::default());
    let thread = staging.create(&schema, "Thread", thread("t1")).unwrap();
    assert!(is_staged(thread));
    let message = FieldsBuilder::new()
        .str("key", "m1")
        .relation("thread", thread)
        .build();
    let message = staging.create(&schema, "Message", message).unwrap();
    assert_eq!(message, thread + 1);
    assert_eq!(links(&staging, "Message", message, "thread", &[]), [thread]);
    assert_eq!(
        links(&staging, "Thread", thread, "messages", &[]),
        [message]
    );
    let fields = staging.created("Message", message).unwrap();
    assert_eq!(fields.get("key"), Some(&Value::String("m1".into())));
    assert!(
        !fields.contains_key("thread"),
        "a relation is a link, not a field"
    );
    assert_eq!(staging.claimed("Message", "key", "m1"), Some(Some(message)));
    assert_eq!(staging.claimed("Message", "key", "m2"), None);
}

#[test]
fn a_to_one_link_replaces_what_it_linked_to() {
    let (schema, mut staging) = (schema(), Staging::default());
    let edge = |target| Edge {
        type_name: "Message".into(),
        id: 7,
        relation: "thread".into(),
        target,
    };
    staging.link(&schema, edge(2), &[1]).unwrap();
    assert_eq!(links(&staging, "Message", 7, "thread", &[1]), [2]);
    assert_eq!(links(&staging, "Thread", 1, "messages", &[7, 8]), [8]);
    assert_eq!(links(&staging, "Thread", 2, "messages", &[9]), [7, 9]);
    staging.unlink(&schema, edge(2)).unwrap();
    assert_eq!(
        links(&staging, "Message", 7, "thread", &[1]),
        Vec::<u64>::new()
    );
    assert_eq!(links(&staging, "Thread", 2, "messages", &[9]), [9]);
}

#[test]
fn a_to_many_link_keeps_the_others() {
    let (schema, mut staging) = (schema(), Staging::default());
    let edge = |target| Edge {
        type_name: "Message".into(),
        id: 7,
        relation: "labels".into(),
        target,
    };
    staging.link(&schema, edge(3), &[]).unwrap();
    staging.unlink(&schema, edge(1)).unwrap();
    assert_eq!(links(&staging, "Message", 7, "labels", &[1, 2]), [2, 3]);
    assert_eq!(links(&staging, "Label", 3, "messages", &[]), [7]);
    assert_eq!(links(&staging, "Label", 1, "messages", &[5, 7]), [5]);
}

#[test]
fn an_update_patches_a_stored_object_and_moves_its_unique_value() {
    let (schema, mut staging) = (schema(), Staging::default());
    let before = thread("t1");
    let renamed = FieldsBuilder::new().str("key", "t2").build();
    staging
        .update(&schema, "Thread", 4, renamed, Some(&before))
        .unwrap();
    let latest = FieldsBuilder::new().datetime("latest", 9).build();
    staging.update(&schema, "Thread", 4, latest, None).unwrap();
    let patch = staging.patch("Thread", 4).unwrap();
    assert_eq!(patch.get("key"), Some(&Value::String("t2".into())));
    assert_eq!(patch.get("latest"), Some(&Value::DateTime(9)));
    assert_eq!(staging.claimed("Thread", "key", "t1"), Some(None));
    assert_eq!(staging.claimed("Thread", "key", "t2"), Some(Some(4)));
    assert_eq!(staging.touched("Thread"), [4]);
}

#[test]
fn an_update_of_a_created_object_changes_its_fields() {
    let (schema, mut staging) = (schema(), Staging::default());
    let id = staging.create(&schema, "Thread", thread("t1")).unwrap();
    let latest = FieldsBuilder::new().datetime("latest", 9).build();
    staging.update(&schema, "Thread", id, latest, None).unwrap();
    let fields = staging.created("Thread", id).unwrap();
    assert_eq!(fields.get("latest"), Some(&Value::DateTime(9)));
    assert!(staging.patch("Thread", id).is_none());
    // Created as it ends up: one write, with nothing to change after.
    let (ops, _) = staging.close();
    let [Op::Create { fields, .. }] = &ops[..] else {
        panic!("one creation, not {ops:?}");
    };
    assert_eq!(fields.get("latest"), Some(&Value::DateTime(9)));
    assert_eq!(fields.get("key"), Some(&Value::String("t1".into())));
}

#[test]
fn a_created_object_given_another_unique_value_is_changed_after() {
    // The value may be one a write between them frees: claimed at the
    // creation, it would not be free yet.
    let (schema, mut staging) = (schema(), Staging::default());
    let id = staging.create(&schema, "Thread", thread("t1")).unwrap();
    let renamed = FieldsBuilder::new().str("key", "t2").build();
    let before = staging.created("Thread", id).cloned();
    staging
        .update(&schema, "Thread", id, renamed, before.as_ref())
        .unwrap();
    let fields = staging.created("Thread", id).unwrap();
    assert_eq!(fields.get("key"), Some(&Value::String("t2".into())));
    let (ops, _) = staging.close();
    let [Op::Create { fields, .. }, Op::Update { .. }] = &ops[..] else {
        panic!("a creation, then a change, not {ops:?}");
    };
    assert_eq!(fields.get("key"), Some(&Value::String("t1".into())));
}

#[test]
fn a_change_after_one_committed_after_the_creation_comes_after_it() {
    // Made part of the creation, the later change would be undone by the
    // earlier one, committed after it.
    let (schema, mut staging) = (schema(), Staging::default());
    let id = staging.create(&schema, "Thread", thread("t1")).unwrap();
    let renamed = FieldsBuilder::new()
        .str("key", "t2")
        .datetime("latest", 5)
        .build();
    let before = staging.created("Thread", id).cloned();
    staging
        .update(&schema, "Thread", id, renamed, before.as_ref())
        .unwrap();
    let latest = FieldsBuilder::new().datetime("latest", 9).build();
    staging.update(&schema, "Thread", id, latest, None).unwrap();
    let fields = staging.created("Thread", id).unwrap();
    assert_eq!(fields.get("latest"), Some(&Value::DateTime(9)));
    let (ops, _) = staging.close();
    let [
        Op::Create { .. },
        Op::Update { .. },
        Op::Update { fields, .. },
    ] = &ops[..]
    else {
        panic!("a creation, then two changes, not {ops:?}");
    };
    assert_eq!(fields.get("latest"), Some(&Value::DateTime(9)));
}

#[test]
fn nothing_is_written_once_closed() {
    let (schema, mut staging) = (schema(), Staging::default());
    staging.close();
    let created = staging.create(&schema, "Thread", thread("t1"));
    assert!(matches!(created, Err(StoreError::NotInOneWrite(_))));
    let updated = staging.update(&schema, "Thread", 1, FieldMap::new(), None);
    assert!(matches!(updated, Err(StoreError::NotInOneWrite(_))));
}

#[test]
fn a_relation_is_linked_not_updated() {
    let (schema, mut staging) = (schema(), Staging::default());
    let fields = FieldsBuilder::new().relation("thread", 1).build();
    let updated = staging.update(&schema, "Message", 7, fields, None);
    assert!(matches!(updated, Err(StoreError::NotInOneWrite(_))));
    let inverse = Edge {
        type_name: "Thread".into(),
        id: 1,
        relation: "messages".into(),
        target: 7,
    };
    let linked = staging.link(&schema, inverse, &[]);
    assert!(matches!(linked, Err(StoreError::NotInOneWrite(_))));
}
