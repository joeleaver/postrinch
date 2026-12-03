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
