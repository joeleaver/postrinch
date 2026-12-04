//! What a place's timeline keeps of its unread messages
//! (social/unread_facts.rs) is what reading them says, after every kind of
//! write, and what a store opened afresh reads.

use super::*;

/// What is kept of `m`, as reading it would say.
fn facts_of(m: &SocialMessage) -> SocialUnreadFacts {
    SocialUnreadFacts {
        id: m.id.clone(),
        author: m.author.clone(),
        kind: m.kind.clone(),
        created: m.created,
        seq: m.seq,
        parent: m.parent.clone(),
        deleted: m.deleted,
        mentions_me: m.mentions_me,
    }
}

fn kept(store: &Store) -> Vec<SocialUnreadFacts> {
    store.social_unread_facts(ADA, GENERAL).unwrap()
}

/// What reading GENERAL's unread messages, each decoded, says of them.
fn read(store: &Store) -> Vec<SocialUnreadFacts> {
    let messages = store.social_unread_messages(ADA, GENERAL).unwrap();
    messages.iter().map(facts_of).collect()
}

/// That what is kept is what reading says, and return its ids.
fn same(store: &Store) -> Vec<String> {
    let kept = kept(store);
    assert_eq!(kept, read(store));
    kept.into_iter().map(|f| f.id).collect()
}

fn put(store: &Store, m: &SocialMessage) {
    store.put_social_message(m, &m.id).unwrap();
}

#[test]
fn what_is_kept_of_unread_messages_follows_every_write() {
    let (dir, store) = ada_with_general();
    let mut memo = message(ADA, GENERAL, "m1", 1);
    memo.kind = "memo".into();
    memo.mentions_me = true;
    put(&store, &memo);
    let mut reply = message(ADA, GENERAL, "r1", 2);
    reply.parent = Some("m1".into());
    put(&store, &reply);
    // What Ada wrote is never unread.
    let own = SocialMessage {
        author: ADA.into(),
        ..message(ADA, GENERAL, "m2", 3)
    };
    put(&store, &own);
    assert_eq!(same(&store), ["r1", "m1"]);

    // Edited while unread, once the timeline is kept: kind, deletion,
    // mention and author follow.
    memo.kind = "article".into();
    memo.deleted = true;
    memo.mentions_me = false;
    memo.author = "carl@other.example".into();
    put(&store, &memo);
    assert_eq!(kept(&store)[1], facts_of(&memo));
    assert_eq!(same(&store), ["r1", "m1"]);

    // Read, unread again, and read by a marker.
    store
        .set_social_message_unread(ADA, GENERAL, "r1", false)
        .unwrap();
    assert_eq!(same(&store), ["m1"]);
    store
        .set_social_message_unread(ADA, GENERAL, "r1", true)
        .unwrap();
    assert_eq!(same(&store), ["r1", "m1"]);
    store
        .set_social_messages_read(ADA, GENERAL, (1, 0))
        .unwrap();
    assert_eq!(same(&store), ["r1"]);

    // A guessed read state corrected to no marker: all but Ada's unread.
    store
        .change_social_account(ADA, |a| {
            a.read_guessed.insert(GENERAL.into());
        })
        .unwrap();
    store
        .correct_social_read_guess(ADA, GENERAL, None, true)
        .unwrap();
    assert_eq!(same(&store), ["r1", "m1"]);

    // A store opened afresh reads the same.
    let before = kept(&store);
    drop(store);
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(kept(&store), before);
    assert_eq!(same(&store), ["r1", "m1"]);
}

#[test]
fn a_message_without_its_content_counts_but_is_not_read() {
    let (_dir, store) = ada_with_general();
    put(&store, &message(ADA, GENERAL, "m1", 1));
    let m2 = message(ADA, GENERAL, "m2", 2);
    put(&store, &m2);
    // As if m2's put had stopped between the message and its content,
    // before the place's timeline was read.
    let key = format!("{ADA}\u{1f}{GENERAL}\u{1f}m2");
    let content = store
        .find(crate::social::messages::CONTENT, KEY, &key)
        .unwrap()
        .unwrap();
    store
        .db_delete(crate::social::messages::CONTENT, content.id())
        .unwrap();
    assert_eq!(same(&store), ["m1"]);
    assert_eq!(store.social_unread(ADA, GENERAL).unwrap().unread, 2);
    assert_eq!(
        store.social_message_author(ADA, GENERAL, "m2").unwrap(),
        None
    );
    // Its repeat finishes it.
    put(&store, &m2);
    assert_eq!(same(&store), ["m2", "m1"]);
    assert_eq!(
        store.social_message_author(ADA, GENERAL, "m2").unwrap(),
        Some(m2.author)
    );
}

#[test]
fn the_last_message_follows_writes_once_read() {
    let (_dir, store) = ada_with_general();
    let last = || {
        store
            .social_last_message(ADA, GENERAL)
            .unwrap()
            .map(|m| m.id)
    };
    put(&store, &message(ADA, GENERAL, "m1", 10));
    assert_eq!(last().as_deref(), Some("m1"));
    // A reply newer than every thread's start, then an older message.
    let mut reply = message(ADA, GENERAL, "r1", 30);
    reply.parent = Some("m1".into());
    put(&store, &reply);
    put(&store, &message(ADA, GENERAL, "m0", 5));
    assert_eq!(last().as_deref(), Some("r1"));
    // One of the same instant, after it.
    put(&store, &message(ADA, GENERAL, "m3", 30));
    assert_eq!(last().as_deref(), Some("m3"));
    // Moved back, then removed: the newest before it again.
    let mut moved = message(ADA, GENERAL, "m3", 1);
    moved.seq = 0;
    put(&store, &moved);
    assert_eq!(last().as_deref(), Some("r1"));
    store.remove_social_message(ADA, GENERAL, "r1").unwrap();
    assert_eq!(last().as_deref(), Some("m1"));
}
