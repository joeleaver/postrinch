use super::*;

fn reply(id: &str, parent: &str, created: i64) -> SocialMessage {
    SocialMessage {
        parent: Some(parent.into()),
        ..message(ADA, GENERAL, id, created)
    }
}

fn ids(messages: &[SocialMessage]) -> Vec<&str> {
    messages.iter().map(|m| m.id.as_str()).collect()
}

fn put(store: &Store, m: &SocialMessage) {
    store.put_social_message(m, &m.id).unwrap();
}

#[test]
fn replies_list_oldest_first_and_are_stamped() {
    let (_dir, store) = ada_with_general();
    put(&store, &message(ADA, GENERAL, "m1", 1));
    put(&store, &reply("r2", "m1", 3));
    let mut read = reply("r1", "m1", 2);
    read.unread = false;
    put(&store, &read);
    let replies = store.social_replies(ADA, GENERAL, "m1").unwrap();
    assert_eq!(ids(&replies), ["r1", "r2"]);
    assert_eq!(replies[0].parent.as_deref(), Some("m1"));
    let stamps = store.social_reply_stamps(ADA, GENERAL, "m1").unwrap();
    let stamp = |id: &str, created, unread| ReplyStamp {
        id: id.into(),
        created,
        seq: 0,
        unread,
    };
    assert_eq!(stamps, [stamp("r1", 2, false), stamp("r2", 3, true)]);
    assert!(
        store
            .social_reply_stamps(ADA, GENERAL, "r1")
            .unwrap()
            .is_empty()
    );
    assert!(
        store
            .social_reply_stamps(BOB, GENERAL, "m1")
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_reply_whose_parent_is_not_kept_begins_its_thread_here() {
    let (_dir, store) = ada_with_general();
    put(&store, &message(ADA, GENERAL, "m1", 1));
    put(&store, &reply("r1", "m1", 2));
    // What r5 answers is older than what is kept; r6 answers r5.
    put(&store, &reply("r5", "gone", 5));
    put(&store, &reply("r6", "r5", 6));
    let listed = store.social_messages(ADA, GENERAL, None, 10, &[]).unwrap();
    assert_eq!(ids(&listed), ["r5", "m1"]);
}

#[test]
fn a_reply_listed_apart_stays_listed_once_its_parent_comes() {
    let (_dir, store) = ada_with_general();
    put(&store, &reply("r5", "m0", 5));
    put(&store, &reply("r6", "r5", 6));
    put(&store, &message(ADA, GENERAL, "m0", 0));
    let listed = store.social_messages(ADA, GENERAL, None, 10, &[]).unwrap();
    assert_eq!(ids(&listed), ["m0"], "the thread is whole");
    let listed = store
        .social_messages(ADA, GENERAL, None, 10, &["r5", "nowhere"])
        .unwrap();
    assert_eq!(ids(&listed), ["r5", "m0"]);
    let before = store
        .social_messages(ADA, GENERAL, Some((5, 0)), 10, &["r5"])
        .unwrap();
    assert_eq!(ids(&before), ["m0"], "it pages like any other");
}

/// What `store` lists of Ada's channel, newest first.
fn listed(store: &Store) -> Vec<String> {
    let listed = store.social_messages(ADA, GENERAL, None, 10, &[]).unwrap();
    listed.into_iter().map(|m| m.id).collect()
}

#[test]
fn replies_whose_parents_go_round_are_listed_once_by_their_oldest() {
    let (dir, store) = ada_with_general();
    // One that answers itself.
    put(&store, &reply("self", "self", 1));
    // Two that answer each other, the newer first; and two more, the older
    // first, with a reply into their circle.
    put(&store, &reply("b2", "a2", 3));
    // Held before the circle closes, the order is let go when it does.
    assert_eq!(listed(&store), ["b2", "self"]);
    put(&store, &reply("a2", "b2", 2));
    put(&store, &reply("a4", "b4", 4));
    put(&store, &reply("b4", "a4", 5));
    put(&store, &reply("c6", "b4", 6));
    let expected = ["a4", "a2", "self"];
    assert_eq!(listed(&store), expected);
    // An edit of one changes nothing of that.
    let mut edited = reply("a2", "b2", 2);
    edited.message = serde_json::json!({ "id": "a2", "content": { "text": "edited" } });
    put(&store, &edited);
    assert_eq!(listed(&store), expected);
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 6);

    drop(store);
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(listed(&store), expected, "the same once opened again");
    // Walked up from any of them, a thread begins where it is listed.
    let root = |id: &str| {
        let root = store.social_thread_root(ADA, GENERAL, id).unwrap();
        root.map(|m| m.id)
    };
    for (from, begins) in [
        ("self", "self"),
        ("a2", "a2"),
        ("b2", "a2"),
        ("a4", "a4"),
        ("b4", "a4"),
        ("c6", "a4"),
    ] {
        assert_eq!(root(from).as_deref(), Some(begins), "from {from}");
    }
    assert_eq!(root("nowhere"), None);
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 6);
    // They can be read, one by one or up to the newest.
    assert!(
        store
            .set_social_message_unread(ADA, GENERAL, "self", false)
            .unwrap()
    );
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 5);
    let marked = store
        .set_social_messages_read(ADA, GENERAL, (6, 0))
        .unwrap();
    assert_eq!(marked, 5);
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 0);
    assert!(
        store
            .social_unread_messages(ADA, GENERAL)
            .unwrap()
            .is_empty()
    );
}
