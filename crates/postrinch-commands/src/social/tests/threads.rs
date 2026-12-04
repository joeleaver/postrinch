//! Threads that are trees (a reply may answer a reply, §7.2), and those
//! that begin further back than what a place keeps.

use super::*;
use crate::{HOME, SocialListing, SocialMessageRef, SocialReplyAt};

/// A reply from Bob to `parent`, unread.
fn reply(world: &World, id: &str, parent: &str, created: i64) {
    let mut message = message(ADA, GENERAL, id, created, BOB, "a reply");
    message.parent = Some(parent.into());
    world.put(&message);
}

fn read(world: &World, id: &str) {
    world
        .commands
        .store
        .set_social_message_unread(ADA, GENERAL, id, false)
        .unwrap();
}

#[test]
fn a_reply_to_a_reply_is_in_its_roots_thread_and_count() {
    let world = world();
    world.bob(GENERAL, "root", 1, "root");
    reply(&world, "r1", "root", 2);
    reply(&world, "r2", "r1", 3);
    reply(&world, "r3", "r2", 4);
    let page = world
        .commands
        .social_place_page(ADA, GENERAL, None, 10)
        .unwrap();
    assert_eq!(ids(&page.items), ["root"]);
    assert_eq!(page.items[0].replies, 3, "replies to replies are counted");
    assert!(!page.items[0].apart);
    for from in ["root", "r1", "r3"] {
        let thread = world
            .commands
            .social_thread(ADA, GENERAL, from)
            .unwrap()
            .unwrap();
        assert_eq!(thread.root.message.id, "root", "opened from {from}");
        assert!(!thread.root.apart);
        assert_eq!(ids(&thread.replies), ["r1", "r2", "r3"]);
        assert_eq!(thread.root.replies, 3);
    }
}

#[test]
fn a_reply_whose_thread_begins_further_back_is_listed_apart() {
    let world = world();
    world.bob(GENERAL, "a", 1, "a");
    // r5 answers a message older than what is kept; r6 answers r5.
    reply(&world, "r5", "gone", 5);
    reply(&world, "r6", "r5", 6);
    let page = world
        .commands
        .social_place_page(ADA, GENERAL, None, 10)
        .unwrap();
    assert_eq!(ids(&page.items), ["r5", "a"]);
    assert!(page.items[0].apart);
    assert_eq!(page.items[0].replies, 1);
    assert!(!page.items[1].apart);

    let thread = world
        .commands
        .social_thread(ADA, GENERAL, "r6")
        .unwrap()
        .unwrap();
    assert_eq!(thread.root.message.id, "r5", "what is held of it");
    assert!(thread.root.apart, "it begins further back");
    assert_eq!(ids(&thread.replies), ["r6"]);
}

#[test]
fn a_reply_shown_apart_stays_so_once_its_thread_start_comes() {
    let world = world();
    // A memo, which Home reads.
    let mut r5 = message(ADA, GENERAL, "r5", 5, BOB, "a reply");
    (r5.parent, r5.kind) = (Some("m0".into()), "memo".into());
    world.put(&r5);
    world.bob(GENERAL, "m0", 0, "the start");
    let whole = world
        .commands
        .social_place_page(ADA, GENERAL, None, 10)
        .unwrap();
    assert_eq!(ids(&whole.items), ["m0"]);
    assert_eq!(whole.items[0].replies, 1);

    let listing = SocialListing {
        apart: vec![SocialMessageRef {
            account: ADA.into(),
            place: GENERAL.into(),
            id: "r5".into(),
        }],
        ..SocialListing::default()
    };
    let page = world
        .commands
        .social_place_page_listed(ADA, GENERAL, None, 10, &listing)
        .unwrap();
    assert_eq!(ids(&page.items), ["r5", "m0"]);
    assert!(page.items[0].apart);
    let view = world
        .commands
        .social_view_page_listed(HOME, None, None, 50, &listing)
        .unwrap();
    assert!(view.items.iter().any(|i| i.message.id == "r5" && i.apart));
    let thread = world
        .commands
        .social_thread(ADA, GENERAL, "r5")
        .unwrap()
        .unwrap();
    assert_eq!(thread.root.message.id, "m0", "its thread is whole now");
    assert!(!thread.root.apart);
}

#[test]
fn a_message_says_the_newest_unread_reply_under_it() {
    let world = world();
    world.bob(GENERAL, "root", 1, "root");
    read(&world, "root");
    reply(&world, "r1", "root", 2);
    reply(&world, "r2", "r1", 3);
    reply(&world, "r3", "root", 4);
    read(&world, "r3");
    let page = world
        .commands
        .social_place_page(ADA, GENERAL, None, 10)
        .unwrap();
    assert_eq!(
        page.items[0].newest_unread_reply,
        Some(SocialReplyAt {
            id: "r2".into(),
            created: 3,
            seq: 0,
        }),
        "the newest unread, however deep"
    );
    for id in ["r1", "r2"] {
        read(&world, id);
    }
    let page = world
        .commands
        .social_place_page(ADA, GENERAL, None, 10)
        .unwrap();
    assert_eq!(page.items[0].newest_unread_reply, None);
}

#[test]
fn of_replies_made_at_one_time_the_newest_unread_is_the_later() {
    let world = world();
    world.bob(GENERAL, "root", 1, "root");
    read(&world, "root");
    // "10" came after "9", though it is the lesser as text.
    reply(&world, "9", "root", 2);
    reply(&world, "10", "root", 2);
    let page = world
        .commands
        .social_place_page(ADA, GENERAL, None, 10)
        .unwrap();
    let newest = page.items[0].newest_unread_reply.as_ref().unwrap();
    assert_eq!(newest.id, "10");
    let thread = world
        .commands
        .social_thread(ADA, GENERAL, "root")
        .unwrap()
        .unwrap();
    let ids: Vec<_> = thread
        .replies
        .iter()
        .map(|r| r.message.id.as_str())
        .collect();
    assert_eq!(ids, ["9", "10"]);
}

#[test]
fn replies_answering_in_a_circle_begin_at_the_one_listed() {
    let world = world();
    // x is the older, though y came first; z answers into the circle.
    reply(&world, "y", "x", 2);
    reply(&world, "x", "y", 1);
    reply(&world, "z", "y", 3);
    let page = world
        .commands
        .social_place_page(ADA, GENERAL, None, 10)
        .unwrap();
    assert_eq!(ids(&page.items), ["x"]);
    assert!(!page.items[0].apart);
    for from in ["x", "y", "z"] {
        let thread = world
            .commands
            .social_thread(ADA, GENERAL, from)
            .unwrap()
            .unwrap();
        assert_eq!(thread.root.message.id, "x", "opened from {from}");
        assert!(!thread.root.apart, "what it answers is here");
        assert_eq!(ids(&thread.replies), ["y", "z"]);
    }
}
