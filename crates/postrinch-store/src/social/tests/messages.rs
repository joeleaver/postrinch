use serde_json::json;

use super::*;
use crate::social::messages::CONTENT;

fn reply(id: &str, parent: &str, created: i64) -> SocialMessage {
    SocialMessage {
        parent: Some(parent.into()),
        ..message(ADA, GENERAL, id, created)
    }
}

fn ids(messages: &[SocialMessage]) -> Vec<&str> {
    messages.iter().map(|m| m.id.as_str()).collect()
}

#[test]
fn a_message_reads_back_as_it_was_kept() {
    let (_dir, store) = ada_with_general();
    let mut kept = reply("m2", "m1", 5);
    kept.account = "Ada@Groups.Example".into();
    kept.reactions = vec![ReactionSum {
        key: "👍".into(),
        count: 2,
        mine: true,
    }];
    kept.mentions_me = true;
    assert!(
        store
            .put_social_message(&kept, "hello ada")
            .unwrap()
            .changed
    );
    let read = store.social_message(ADA, GENERAL, "m2").unwrap().unwrap();
    assert_eq!(
        read,
        SocialMessage {
            account: ADA.into(),
            ..kept.clone()
        }
    );
    // A replayed event changes nothing; an edit does.
    assert!(
        !store
            .put_social_message(&kept, "hello ada")
            .unwrap()
            .changed
    );
    assert!(
        store
            .put_social_message(&kept, "hello ada, edited")
            .unwrap()
            .changed
    );
    let mut edited = kept.clone();
    edited.message = json!({ "id": "m2", "content": { "text": "edited" } });
    assert!(store.put_social_message(&edited, "edited").unwrap().changed);
    let read = store.social_message(ADA, GENERAL, "m2").unwrap().unwrap();
    assert_eq!(read.message, edited.message);
    assert_eq!(store.db.count_type(CONTENT).unwrap(), 1);
}

#[test]
fn a_place_pages_back_through_its_messages_newest_first() {
    let (_dir, store) = ada_with_general();
    for (id, created) in [("m1", 1), ("m2", 2), ("m3", 2), ("m4", 4)] {
        store
            .put_social_message(&message(ADA, GENERAL, id, created), id)
            .unwrap();
    }
    store
        .put_social_message(&reply("r1", "m1", 9), "r1")
        .unwrap();
    // Another account's copy of the place is another place.
    store
        .put_social_message(&message(BOB, GENERAL, "m9", 9), "m9")
        .unwrap();

    let first = store.social_messages(ADA, GENERAL, None, 2).unwrap();
    assert_eq!(ids(&first), ["m4", "m3"]);
    let last = &first[1];
    let next = store
        .social_messages(ADA, GENERAL, Some((last.created, &last.id)), 2)
        .unwrap();
    assert_eq!(ids(&next), ["m2", "m1"], "a tie in time is not skipped");
    let last = &next[1];
    let end = store
        .social_messages(ADA, GENERAL, Some((last.created, &last.id)), 2)
        .unwrap();
    assert!(end.is_empty());
}

#[test]
fn replies_list_oldest_first_and_are_counted() {
    let (_dir, store) = ada_with_general();
    store
        .put_social_message(&message(ADA, GENERAL, "m1", 1), "m1")
        .unwrap();
    for (id, created) in [("r2", 3), ("r1", 2)] {
        store
            .put_social_message(&reply(id, "m1", created), id)
            .unwrap();
    }
    let replies = store.social_replies(ADA, GENERAL, "m1").unwrap();
    assert_eq!(ids(&replies), ["r1", "r2"]);
    assert_eq!(replies[0].parent.as_deref(), Some("m1"));
    assert_eq!(store.social_reply_count(ADA, GENERAL, "m1").unwrap(), 2);
    assert_eq!(store.social_reply_count(ADA, GENERAL, "r1").unwrap(), 0);
    assert_eq!(store.social_reply_count(BOB, GENERAL, "m1").unwrap(), 0);
}

#[test]
fn messages_are_read_up_to_a_time_or_one_at_a_time() {
    let (_dir, store) = ada_with_general();
    for (id, created) in [("m1", 1), ("m2", 2), ("m3", 3)] {
        store
            .put_social_message(&message(ADA, GENERAL, id, created), id)
            .unwrap();
    }
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 3);
    assert_eq!(store.set_social_messages_read(ADA, GENERAL, 2).unwrap(), 2);
    assert_eq!(store.set_social_messages_read(ADA, GENERAL, 2).unwrap(), 0);
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 1);
    assert!(
        store
            .set_social_message_unread(ADA, GENERAL, "m1", true)
            .unwrap()
    );
    assert!(
        !store
            .set_social_message_unread(ADA, GENERAL, "m0", true)
            .unwrap()
    );
    let m1 = store.social_message(ADA, GENERAL, "m1").unwrap().unwrap();
    assert!(m1.unread);
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 2);
    store
        .put_social_message(&reply("r1", "m3", 4), "a reply")
        .unwrap();
    let unread = store.social_unread_messages(ADA, GENERAL).unwrap();
    assert_eq!(
        ids(&unread),
        ["r1", "m3", "m1"],
        "replies too, newest first"
    );
    let every = store.social_place_messages(ADA, GENERAL).unwrap();
    assert_eq!(ids(&every), ["r1", "m3", "m2", "m1"]);
}

#[test]
fn mentions_of_every_account_list_newest_first() {
    let (_dir, store) = ada_with_general();
    let mention = |account: &str, id: &str, created| SocialMessage {
        mentions_me: true,
        ..message(account, GENERAL, id, created)
    };
    store
        .put_social_message(&mention(ADA, "m1", 1), "m1")
        .unwrap();
    store
        .put_social_message(&mention(BOB, "m2", 3), "m2")
        .unwrap();
    store
        .put_social_message(&mention(ADA, "m3", 2), "m3")
        .unwrap();
    store
        .put_social_message(&message(ADA, GENERAL, "m4", 4), "m4")
        .unwrap();
    assert_eq!(ids(&store.social_mentions(10).unwrap()), ["m2", "m3", "m1"]);
    assert_eq!(ids(&store.social_mentions(1).unwrap()), ["m2"]);
}

#[test]
fn messages_are_found_by_their_words() {
    let (_dir, store) = ada_with_general();
    store
        .put_social_message(&message(ADA, GENERAL, "m1", 1), "the rocket launched")
        .unwrap();
    store
        .put_social_message(&message(ADA, GENERAL, "m2", 2), "lunch at noon")
        .unwrap();
    assert_eq!(
        ids(&store.search_social_messages("rocket", 10).unwrap()),
        ["m1"]
    );
    // Edited words are found, the old ones no longer.
    store
        .put_social_message(&message(ADA, GENERAL, "m1", 1), "the boat sailed")
        .unwrap();
    assert!(
        store
            .search_social_messages("rocket", 10)
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        ids(&store.search_social_messages("boat", 10).unwrap()),
        ["m1"]
    );
}

#[test]
fn a_deleted_message_is_kept_marked_and_can_be_forgotten() {
    let (_dir, store) = ada_with_general();
    let mut gone = message(ADA, GENERAL, "m1", 1);
    store.put_social_message(&gone, "m1").unwrap();
    gone.deleted = true;
    store.put_social_message(&gone, "").unwrap();
    assert!(
        store
            .social_message(ADA, GENERAL, "m1")
            .unwrap()
            .unwrap()
            .deleted
    );
    store.remove_social_message(ADA, GENERAL, "m1").unwrap();
    assert_eq!(store.social_message(ADA, GENERAL, "m1").unwrap(), None);
    assert_eq!(store.db.count_type(CONTENT).unwrap(), 0);
}

#[test]
fn an_interrupted_put_is_not_read_and_its_repeat_finishes_it() {
    let (_dir, store) = ada_with_general();
    let kept = message(ADA, GENERAL, "m1", 1);
    store.put_social_message(&kept, "m1").unwrap();
    // As if the put had stopped between the message and its content.
    let key = format!("{ADA}\u{1f}{GENERAL}\u{1f}m1");
    let content = store.find(CONTENT, "key", &key).unwrap().unwrap();
    store.db_delete(CONTENT, content.id()).unwrap();
    assert_eq!(store.social_message(ADA, GENERAL, "m1").unwrap(), None);
    assert!(
        store
            .social_messages(ADA, GENERAL, None, 10)
            .unwrap()
            .is_empty()
    );
    assert!(store.put_social_message(&kept, "m1").unwrap().changed);
    assert_eq!(
        store.social_message(ADA, GENERAL, "m1").unwrap(),
        Some(kept)
    );
}

#[test]
fn an_edit_arriving_never_makes_a_read_message_unread() {
    let (_dir, store) = ada_with_general();
    let mut kept = message(ADA, GENERAL, "m1", 1);
    store.put_social_message(&kept, "m1").unwrap();
    store.set_social_messages_read(ADA, GENERAL, 1).unwrap();
    // Sync writes an edit, with the message as the provider has it.
    kept.reactions = vec![ReactionSum {
        key: "🎉".into(),
        count: 1,
        mine: false,
    }];
    assert!(store.put_social_message(&kept, "m1").unwrap().changed);
    let read = store.social_message(ADA, GENERAL, "m1").unwrap().unwrap();
    assert!(!read.unread);
    assert_eq!(read.reactions, kept.reactions);
    // Unchanged but for `unread`: nothing to write.
    assert!(!store.put_social_message(&kept, "m1").unwrap().changed);
}

#[test]
fn a_places_last_message_is_its_newest_replies_and_all() {
    let (_dir, store) = ada_with_general();
    let last = || store.social_last_message(ADA, GENERAL).unwrap();
    assert_eq!(last(), None);
    // Kept in another order than they were written in.
    for kept in [
        message(ADA, GENERAL, "m1", 10),
        reply("m3", "m1", 30),
        message(ADA, GENERAL, "m2", 20),
        message(ADA, "elsewhere", "m9", 90),
    ] {
        store.put_social_message(&kept, "hi").unwrap();
    }
    assert_eq!(last().unwrap().id, "m3");
}

#[test]
fn the_last_post_is_the_newest_the_account_wrote_in_that_place() {
    let (_dir, store) = ada_with_general();
    let other = "https://groups.example/api/groups/g1/channels/other";
    store.put_social_place(&channel(ADA, other, None)).unwrap();
    assert_eq!(store.social_last_posted(ADA, GENERAL).unwrap(), None);
    let own = |place: &str, id: &str, created: i64, author: &str| SocialMessage {
        author: author.into(),
        ..message(ADA, place, id, created)
    };
    // Bob's message is not hers; nor is her newer one elsewhere.
    store
        .put_social_message(&message(ADA, GENERAL, "b1", 50), "")
        .unwrap();
    store
        .put_social_message(&own(other, "o1", 90, ADA), "")
        .unwrap();
    store
        .put_social_message(&own(GENERAL, "a1", 10, ADA), "")
        .unwrap();
    // A reply counts.
    let mut answer = own(GENERAL, "a2", 30, ADA);
    answer.parent = Some("b1".into());
    store.put_social_message(&answer, "").unwrap();
    assert_eq!(store.social_last_posted(ADA, GENERAL).unwrap(), Some(30));
    // Asked in another spelling, her messages are still found.
    assert_eq!(
        store
            .social_last_posted("Ada@Groups.Example", GENERAL)
            .unwrap(),
        Some(30)
    );
}

#[test]
fn the_last_post_is_found_as_the_account_was_signed_in_as() {
    let (_dir, store) = store();
    let spelled = "Ada@Groups.Example";
    store.put_social_account(&account(spelled)).unwrap();
    store
        .put_social_place(&channel(ADA, GENERAL, None))
        .unwrap();
    let mine = SocialMessage {
        author: spelled.into(),
        ..message(ADA, GENERAL, "a1", 20)
    };
    store.put_social_message(&mine, "").unwrap();
    assert_eq!(store.social_last_posted(ADA, GENERAL).unwrap(), Some(20));
}
