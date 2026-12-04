//! A place's timeline, kept in memory once read (social/timeline.rs),
//! follows every write: what a read after a write finds is what a store
//! opened afresh would find.

use super::*;

fn put(store: &Store, id: &str, created: i64) -> SocialMessage {
    let message = message(ADA, GENERAL, id, created);
    store.put_social_message(&message, id).unwrap();
    message
}

fn newest(store: &Store, before: Option<(i64, i64)>) -> Vec<String> {
    store
        .newest_social_messages(ADA, GENERAL, before, &[])
        .unwrap()
        .map(|m| m.unwrap().id)
        .collect()
}

fn unread(store: &Store) -> SocialUnread {
    store.social_unread(ADA, GENERAL).unwrap()
}

/// What `store` holds, as a store opened afresh on `dir` reads it.
fn afresh(dir: &tempfile::TempDir, store: Store) -> (Vec<String>, SocialUnread) {
    drop(store);
    let store = Store::open(dir.path()).unwrap();
    (newest(&store, None), unread(&store))
}

#[test]
fn newest_first_from_a_cursor() {
    let (_dir, store) = ada_with_general();
    for (id, at) in [("a", 1), ("b", 2), ("c", 3), ("d", 3)] {
        put(&store, id, at);
    }
    assert_eq!(newest(&store, None), ["d", "c", "b", "a"]);
    assert_eq!(newest(&store, Some((3, 0))), ["b", "a"]);
    assert_eq!(newest(&store, Some((3, 1))), ["c", "b", "a"]);
}

#[test]
fn replies_are_not_in_the_order() {
    let (_dir, store) = ada_with_general();
    put(&store, "a", 1);
    let mut reply = message(ADA, GENERAL, "r", 2);
    reply.parent = Some("a".into());
    store.put_social_message(&reply, "r").unwrap();
    assert_eq!(newest(&store, None), ["a"]);
    // But it is unread, like any message.
    assert_eq!(unread(&store).unread, 2);
}

#[test]
fn a_message_kept_after_a_read_is_in_the_next() {
    let (dir, store) = ada_with_general();
    put(&store, "a", 1);
    put(&store, "c", 3);
    assert_eq!(newest(&store, None), ["c", "a"]);
    put(&store, "b", 2);
    // Kept again, it is not there twice.
    put(&store, "b", 2);
    assert_eq!(newest(&store, None), ["c", "b", "a"]);
    let (order, _) = afresh(&dir, store);
    assert_eq!(order, ["c", "b", "a"]);
}

#[test]
fn a_message_that_moves_moves_in_the_order() {
    let (_dir, store) = ada_with_general();
    put(&store, "a", 1);
    let mut b = put(&store, "b", 2);
    assert_eq!(newest(&store, None), ["b", "a"]);
    b.created = 0;
    store.put_social_message(&b, "b").unwrap();
    assert_eq!(newest(&store, None), ["a", "b"]);
    b.parent = Some("a".into());
    store.put_social_message(&b, "b").unwrap();
    assert_eq!(newest(&store, None), ["a"]);
}

#[test]
fn removed_messages_leave_the_order() {
    let (_dir, store) = ada_with_general();
    put(&store, "a", 1);
    put(&store, "b", 2);
    assert_eq!(newest(&store, None), ["b", "a"]);
    store.remove_social_message(ADA, GENERAL, "b").unwrap();
    assert_eq!(newest(&store, None), ["a"]);
    assert_eq!(unread(&store).unread, 1);
}

#[test]
fn a_removed_place_or_account_leaves_nothing() {
    let (_dir, store) = ada_with_general();
    put(&store, "a", 1);
    assert_eq!(newest(&store, None), ["a"]);
    store.remove_social_place(ADA, GENERAL).unwrap();
    assert!(newest(&store, None).is_empty());
    assert_eq!(unread(&store), SocialUnread::default());

    let (_dir, store) = ada_with_general();
    put(&store, "a", 1);
    assert_eq!(newest(&store, None), ["a"]);
    store.remove_social_account(ADA).unwrap();
    assert!(newest(&store, None).is_empty());
    assert_eq!(unread(&store), SocialUnread::default());
}

#[test]
fn unread_counts_follow_markers_and_new_messages() {
    let (dir, store) = ada_with_general();
    put(&store, "a", 1);
    let mut b = message(ADA, GENERAL, "b", 2);
    b.mentions_me = true;
    store.put_social_message(&b, "b").unwrap();
    let both = SocialUnread {
        unread: 2,
        mentions: 1,
    };
    assert_eq!(unread(&store), both);

    store
        .set_social_messages_read(ADA, GENERAL, (1, 0))
        .unwrap();
    assert_eq!(
        unread(&store),
        SocialUnread {
            unread: 1,
            mentions: 1
        }
    );
    store
        .set_social_message_unread(ADA, GENERAL, "a", true)
        .unwrap();
    assert_eq!(unread(&store), both);
    store
        .set_social_message_unread(ADA, GENERAL, "b", false)
        .unwrap();
    assert_eq!(
        unread(&store),
        SocialUnread {
            unread: 1,
            mentions: 0
        }
    );

    // Kept again as the provider has it: read, and it no longer
    // mentions the person.
    b.unread = false;
    b.mentions_me = false;
    store.put_social_message(&b, "b").unwrap();
    put(&store, "c", 3);
    let now = SocialUnread {
        unread: 2,
        mentions: 0,
    };
    assert_eq!(unread(&store), now);
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 2);
    let (_, afresh) = afresh(&dir, store);
    assert_eq!(afresh, now);
}

#[test]
fn a_put_interrupted_then_repeated_otherwise_is_where_the_repeat_says() {
    let (_dir, store) = ada_with_general();
    put(&store, "a", 1);
    let mut b = put(&store, "b", 2);
    // As if b's put had stopped between the message and its content.
    let key = format!("{ADA}\u{1f}{GENERAL}\u{1f}b");
    let content = store
        .find(crate::social::messages::CONTENT, KEY, &key)
        .unwrap()
        .unwrap();
    store
        .db_delete(crate::social::messages::CONTENT, content.id())
        .unwrap();
    assert_eq!(newest(&store, None), ["a"]);
    // Repeated as a reply: it leaves the order.
    b.parent = Some("a".into());
    store.put_social_message(&b, "b").unwrap();
    assert_eq!(newest(&store, None), ["a"]);
    assert_eq!(store.social_replies(ADA, GENERAL, "a").unwrap().len(), 1);
}

#[test]
fn a_reply_begins_the_order_until_what_it_answers_comes() {
    let (dir, store) = ada_with_general();
    put(&store, "a", 1);
    assert_eq!(newest(&store, None), ["a"]);
    // Kept after a read: what r5 answers is older than what is kept, and
    // r6 answers r5.
    let mut r5 = message(ADA, GENERAL, "r5", 5);
    r5.parent = Some("m0".into());
    store.put_social_message(&r5, "r5").unwrap();
    let mut r6 = message(ADA, GENERAL, "r6", 6);
    r6.parent = Some("r5".into());
    store.put_social_message(&r6, "r6").unwrap();
    assert_eq!(newest(&store, None), ["r5", "a"]);
    // What it answers comes: the thread begins with that now.
    put(&store, "m0", 0);
    assert_eq!(newest(&store, None), ["a", "m0"]);
    let listed: Vec<String> = store
        .newest_social_messages(ADA, GENERAL, None, &["r5", "a", "nowhere"])
        .unwrap()
        .map(|m| m.unwrap().id)
        .collect();
    assert_eq!(listed, ["r5", "a", "m0"], "held apart, once each");
    let (order, _) = afresh(&dir, store);
    assert_eq!(order, ["a", "m0"]);
}

fn reply(store: &Store, id: &str, parent: &str, created: i64) -> SocialMessage {
    let mut reply = message(ADA, GENERAL, id, created);
    reply.parent = Some(parent.into());
    store.put_social_message(&reply, id).unwrap();
    reply
}

#[test]
fn a_removed_parent_leaves_its_replies_beginning_the_order() {
    let (dir, store) = ada_with_general();
    put(&store, "a", 1);
    reply(&store, "r", "a", 2);
    assert_eq!(newest(&store, None), ["a"]);
    store.remove_social_message(ADA, GENERAL, "a").unwrap();
    assert_eq!(newest(&store, None), ["r"]);
    let (order, _) = afresh(&dir, store);
    assert_eq!(order, ["r"]);
}

#[test]
fn a_parent_put_interrupted_then_repeated_ends_its_replies_beginning() {
    let (dir, store) = ada_with_general();
    reply(&store, "r", "a", 2);
    let a = put(&store, "a", 1);
    // As if a's put had stopped between the message and its content.
    let key = format!("{ADA}\u{1f}{GENERAL}\u{1f}a");
    let content = store
        .find(crate::social::messages::CONTENT, KEY, &key)
        .unwrap()
        .unwrap();
    store
        .db_delete(crate::social::messages::CONTENT, content.id())
        .unwrap();
    assert!(
        newest(&store, None).is_empty(),
        "a can't be read, r answers it"
    );
    store.put_social_message(&a, "a").unwrap();
    assert_eq!(newest(&store, None), ["a"]);
    let (order, _) = afresh(&dir, store);
    assert_eq!(order, ["a"]);
}

#[test]
fn an_older_page_keeps_its_replies_where_they_begin() {
    let (dir, store) = ada_with_general();
    put(&store, "c", 3);
    assert_eq!(newest(&store, None), ["c"]);
    let older = |id: &str, parent: Option<&str>, created| OlderMessage {
        message: SocialMessage {
            parent: parent.map(Into::into),
            ..message(ADA, GENERAL, id, created)
        },
        search_text: id.into(),
    };
    // r2 answers one older still; r1 answers r2.
    let page = vec![older("r2", Some("gone"), 2), older("r1", Some("r2"), 1)];
    store
        .keep_older_social_messages(ADA, GENERAL, page, &|_| true, |_, _| None, |_| true)
        .unwrap();
    assert_eq!(newest(&store, None), ["c", "r2"]);
    let (order, _) = afresh(&dir, store);
    assert_eq!(order, ["c", "r2"]);
}
