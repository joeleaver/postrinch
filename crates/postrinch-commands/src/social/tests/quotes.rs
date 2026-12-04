//! A stream whose replies show at their own time: every message listed
//! where it was made, each reply quoting what it answers.

use postrinch_store::{ContentKind, SocialReplies};

use super::*;
use crate::{MENTIONS, SocialListing};

fn stream() -> SocialListing {
    SocialListing {
        replies: SocialReplies::Stream,
        ..SocialListing::default()
    }
}

/// A reply from Bob to `parent`, unread.
fn reply(world: &World, id: &str, parent: &str, created: i64, text: &str) -> SocialMessage {
    let mut message = message(ADA, GENERAL, id, created, BOB, text);
    message.parent = Some(parent.into());
    world.put(&message);
    message
}

#[test]
fn replies_are_listed_at_their_own_time_quoting_what_they_answer() {
    let world = world();
    world.bob(GENERAL, "root", 1, "the start");
    world.bob(GENERAL, "other", 2, "something else");
    reply(&world, "r1", "root", 3, "first answer");
    reply(&world, "r2", "r1", 4, "an answer to that");
    let page = world
        .commands
        .social_place_page_listed(ADA, GENERAL, None, 10, &stream())
        .unwrap();
    assert_eq!(ids(&page.items), ["r2", "r1", "other", "root"]);
    let r2 = page.items[0].quote.as_ref().unwrap();
    assert_eq!(
        (r2.id.as_str(), r2.author.as_str(), r2.text.as_str()),
        ("r1", BOB, "first answer")
    );
    assert!(r2.listed);
    assert_eq!((r2.created, r2.seq), (3, 0));
    assert_eq!(page.items[1].quote.as_ref().unwrap().id, "root");
    for item in &page.items {
        assert_eq!(item.replies, 0, "no reply counts in the stream");
        assert!(item.newest_unread_reply.is_none());
        assert!(!item.apart);
    }
    assert!(page.items[2].quote.is_none() && page.items[3].quote.is_none());

    // In threads, the same place lists only what begins a thread.
    let threads = world
        .commands
        .social_place_page(ADA, GENERAL, None, 10)
        .unwrap();
    assert_eq!(ids(&threads.items), ["other", "root"]);
    assert_eq!(threads.items[1].replies, 2);
}

#[test]
fn pages_of_the_stream_go_on_through_replies() {
    let world = world();
    world.bob(GENERAL, "root", 1, "the start");
    reply(&world, "r1", "root", 2, "a");
    reply(&world, "r2", "root", 3, "b");
    let first = world
        .commands
        .social_place_page_listed(ADA, GENERAL, None, 2, &stream())
        .unwrap();
    assert_eq!(ids(&first.items), ["r2", "r1"]);
    let rest = world
        .commands
        .social_place_page_listed(ADA, GENERAL, first.older.as_ref(), 2, &stream())
        .unwrap();
    assert_eq!(ids(&rest.items), ["root"]);
    assert!(rest.older.is_none());
}

#[test]
fn a_reply_whose_parent_isnt_kept_is_apart_and_quotes_nothing() {
    let world = world();
    reply(&world, "r1", "gone", 1, "to something older");
    let page = world
        .commands
        .social_place_page_listed(ADA, GENERAL, None, 10, &stream())
        .unwrap();
    assert_eq!(ids(&page.items), ["r1"]);
    assert!(page.items[0].apart);
    assert!(page.items[0].quote.is_none());
}

#[test]
fn a_deleted_parent_is_quoted_without_its_words() {
    let world = world();
    let mut root = world.bob(GENERAL, "root", 1, "said then unsaid");
    root.deleted = true;
    world.put(&root);
    reply(&world, "r1", "root", 2, "what?");
    let page = world
        .commands
        .social_place_page_listed(ADA, GENERAL, None, 10, &stream())
        .unwrap();
    let quote = page.items[0].quote.as_ref().unwrap();
    assert!(quote.deleted);
    assert!(quote.text.is_empty());
}

#[test]
fn a_reply_being_sent_is_listed_and_quotes_its_parent() {
    let world = world();
    world.bob(GENERAL, "root", 1, "the start");
    let sent = world
        .commands
        .send_social(&world.draft(GENERAL, Some("root"), ContentKind::Chat, "mine"))
        .unwrap();
    let page = world
        .commands
        .social_place_page_listed(ADA, GENERAL, None, 10, &stream())
        .unwrap();
    assert_eq!(ids(&page.items), [sent.message.id.as_str(), "root"]);
    assert_eq!(page.items[0].quote.as_ref().unwrap().id, "root");
    assert!(!page.items[0].posted);
}

#[test]
fn mentions_quote_a_parent_as_listed_only_when_it_mentions_the_person() {
    let world = world();
    let mut root = message(ADA, GENERAL, "root", 1, BOB, "@ada look");
    root.mentions_me = true;
    world.put(&root);
    let mut r1 = message(ADA, GENERAL, "r1", 2, BOB, "@ada and this");
    (r1.parent, r1.mentions_me) = (Some("root".into()), true);
    world.put(&r1);
    reply(&world, "plain", "root", 3, "no mention");
    let mut r2 = message(ADA, GENERAL, "r2", 4, BOB, "@ada again");
    (r2.parent, r2.mentions_me) = (Some("plain".into()), true);
    world.put(&r2);
    let page = world
        .commands
        .social_view_page_listed(MENTIONS, None, None, 10, &stream())
        .unwrap();
    assert_eq!(ids(&page.items), ["r2", "r1", "root"]);
    let r2 = page.items[0].quote.as_ref().unwrap();
    assert_eq!(r2.id, "plain");
    assert!(
        !r2.listed,
        "Mentions doesn't list it: it is read in its thread"
    );
    assert!(page.items[1].quote.as_ref().unwrap().listed);
}
