//! A place's whole timeline, replies among its messages, for a stream that
//! shows replies at their own time (social/timeline.rs,
//! `newest_social_messages_all`): it follows every write as the order of
//! threads does.

use super::*;
use crate::social::scoped;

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

/// All of a place's messages are held only once a stream asks for them:
/// a place read for its threads and tallies holds its threads alone, and
/// one that holds them all serves those reads too.
#[test]
fn all_its_messages_are_held_only_once_asked_for() {
    let (_dir, store) = ada_with_general();
    put(&store, "a", 1, None);
    put(&store, "r", 2, Some("a"));
    let place = scoped(ADA, GENERAL);
    let threads = |store: &Store| {
        store
            .newest_social_messages(ADA, GENERAL, None, &[])
            .unwrap()
            .map(|m| m.unwrap().id)
            .collect::<Vec<_>>()
    };
    assert_eq!(threads(&store), ["a"]);
    assert!(store.timeline(&place, false).unwrap().every.is_none());
    assert_eq!(all(&store, None), ["r", "a"]);
    let held = store.timeline(&place, false).unwrap();
    assert_eq!(held.every.as_ref().map(Vec::len), Some(2));
    // Kept on, it takes what comes after.
    put(&store, "rr", 3, Some("r"));
    let held = store.timeline(&place, false).unwrap();
    assert_eq!(
        held.every.as_ref().map(Vec::len),
        Some(3),
        "changed, not read again"
    );
    assert_eq!(threads(&store), ["a"]);
    assert_eq!(all(&store, None), ["rr", "r", "a"]);
}
