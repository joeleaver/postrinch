//! A place's whole timeline, replies among its messages, for a stream that
//! shows replies at their own time (social/timeline.rs,
//! `newest_social_messages_all`): it follows every write as the order of
//! threads does.

use super::*;

fn put(store: &Store, id: &str, created: i64, parent: Option<&str>) {
    let mut message = message(ADA, GENERAL, id, created);
    message.parent = parent.map(str::to_owned);
    store.put_social_message(&message, id).unwrap();
}

fn all(store: &Store, before: Option<(i64, i64)>) -> Vec<String> {
    store
        .newest_social_messages_all(ADA, GENERAL, before)
        .unwrap()
        .map(|m| m.unwrap().id)
        .collect()
}

#[test]
fn replies_are_in_it_at_their_own_time() {
    let (_dir, store) = ada_with_general();
    put(&store, "a", 1, None);
    put(&store, "b", 2, None);
    put(&store, "r", 3, Some("a"));
    put(&store, "rr", 4, Some("r"));
    assert_eq!(all(&store, None), ["rr", "r", "b", "a"]);
    assert_eq!(all(&store, Some((3, 0))), ["b", "a"]);
}

#[test]
fn a_reply_kept_after_a_read_is_in_the_next() {
    let (dir, store) = ada_with_general();
    put(&store, "a", 1, None);
    put(&store, "c", 3, None);
    assert_eq!(all(&store, None), ["c", "a"]);
    put(&store, "r", 2, Some("a"));
    // Kept again, it is not there twice.
    put(&store, "r", 2, Some("a"));
    assert_eq!(all(&store, None), ["c", "r", "a"]);
    drop(store);
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(all(&store, None), ["c", "r", "a"]);
}

#[test]
fn a_parent_kept_after_its_reply_leaves_neither_out() {
    let (_dir, store) = ada_with_general();
    put(&store, "r", 2, Some("a"));
    assert_eq!(all(&store, None), ["r"]);
    put(&store, "a", 1, None);
    assert_eq!(all(&store, None), ["r", "a"]);
}

#[test]
fn a_removed_reply_leaves_it() {
    let (_dir, store) = ada_with_general();
    put(&store, "a", 1, None);
    put(&store, "r", 2, Some("a"));
    assert_eq!(all(&store, None), ["r", "a"]);
    store.remove_social_message(ADA, GENERAL, "r").unwrap();
    assert_eq!(all(&store, None), ["a"]);
}
