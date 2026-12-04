//! One channel in two of the person's accounts: Ada's and Carl's copies of
//! the home group's #general. A view shows it once, under one account, and
//! reading it reads both.

use postrinch_store::{
    Notices, PlaceRef, ReadAs, SocialAccountState, SocialCount, SocialFilters, SocialMessage,
    SocialView,
};

use super::*;
use crate::HOME;

/// The world, with Carl in the home group's #general too, and Bob's `m1`
/// there as both accounts keep it.
fn twinned() -> World {
    let world = world();
    world
        .store
        .put_social_group(&group(CARL, GROUP, "Home group"))
        .unwrap();
    world
        .store
        .put_social_place(&channel(CARL, GENERAL, GROUP, "general", true))
        .unwrap();
    for account in [ADA, CARL] {
        world.put(&memo(account, "m1", 10, BOB));
    }
    world
}

/// A memo in #general, as `account` keeps it: Home reads memos.
fn memo(account: &str, id: &str, created: i64, author: &str) -> SocialMessage {
    let mut memo = message(account, GENERAL, id, created, author, "a memo");
    memo.kind = "memo".into();
    memo
}

/// The accounts Home shows #general under.
fn general_shown_as(world: &World) -> Vec<String> {
    world
        .commands
        .social_view_places(HOME)
        .unwrap()
        .into_iter()
        .filter(|p| p.place.id == GENERAL)
        .map(|p| p.place.account)
        .collect()
}

/// Keep a message `account` wrote in #general, as both accounts see it.
fn posted(world: &World, account: &str, id: &str, created: i64) {
    for copy in [ADA, CARL] {
        world.put(&memo(copy, id, created, account));
    }
}

/// Note when `actor` was added.
fn added(world: &World, actor: &str, at: Option<i64>) {
    world
        .store
        .change_social_account(actor, |a| a.added = at)
        .unwrap();
}

#[test]
fn a_view_shows_a_message_seen_through_two_accounts_once() {
    let world = twinned();
    assert_eq!(general_shown_as(&world), [ADA]);
    let page = world
        .commands
        .social_view_page(HOME, None, None, 10)
        .unwrap();
    assert_eq!(ids(&page.items), ["m1"]);
    assert_eq!(world.commands.social_view_tally(HOME).unwrap().unread, 1);
}

#[test]
fn the_channel_shows_under_the_account_last_posted_as_there() {
    let world = twinned();
    posted(&world, CARL, "c1", 20);
    assert_eq!(general_shown_as(&world), [CARL]);
    let page = world
        .commands
        .social_view_page(HOME, None, None, 10)
        .unwrap();
    assert_eq!(ids(&page.items), ["c1", "m1"]);
    assert!(page.items.iter().all(|i| i.message.account == CARL));
    posted(&world, ADA, "a1", 30);
    assert_eq!(general_shown_as(&world), [ADA]);
}

#[test]
fn else_the_channel_shows_under_the_account_added_first() {
    let world = twinned();
    added(&world, ADA, Some(200));
    added(&world, CARL, Some(100));
    assert_eq!(general_shown_as(&world), [CARL]);
    // One added before that was kept comes after one known.
    added(&world, CARL, None);
    assert_eq!(general_shown_as(&world), [ADA]);
}

#[test]
fn a_view_holding_both_copies_has_one_tab_for_them() {
    let world = twinned();
    let both = [ADA, CARL].map(|account| PlaceRef {
        account: account.into(),
        id: GENERAL.into(),
    });
    let view = world
        .commands
        .save_social_view(&SocialView {
            id: String::new(),
            order: 0,
            name: "Both".into(),
            places: both.to_vec(),
            groups: vec![],
            filters: SocialFilters::default(),
            read_as: ReadAs::Stream,
            replies: Default::default(),
            count: SocialCount::Unread,
        })
        .unwrap();
    let places = world.commands.social_view_places(&view.id).unwrap();
    assert_eq!(places.len(), 1);
    let page = world
        .commands
        .social_view_page(&view.id, None, None, 10)
        .unwrap();
    assert_eq!(ids(&page.items), ["m1"]);
}

/// Whether `account`'s copy of `id` is unread.
fn unread(world: &World, account: &str, id: &str) -> bool {
    let kept: SocialMessage = world
        .store
        .social_message(account, GENERAL, id)
        .unwrap()
        .unwrap();
    kept.unread
}

#[test]
fn reading_the_channel_through_one_account_reads_its_twin() {
    let world = twinned();
    // Carl's copy has not fetched m2 yet: it is read up to the same moment.
    world.put(&memo(ADA, "m2", 20, BOB));
    world.put(&memo(CARL, "m0", 5, BOB));
    world
        .commands
        .mark_social_read(ADA, GENERAL, Some("m2"))
        .unwrap();
    for (account, id) in [(ADA, "m1"), (ADA, "m2"), (CARL, "m0"), (CARL, "m1")] {
        assert!(!unread(&world, account, id), "{account} {id}");
    }
    // Carl's read marker moved to the newest he keeps up to then.
    let carl = world.store.social_place(CARL, GENERAL).unwrap().unwrap();
    assert_eq!(carl.read_marker.as_deref(), Some("m1"));

    world
        .commands
        .mark_social_unread(ADA, GENERAL, "m1")
        .unwrap();
    assert!(unread(&world, ADA, "m1"));
    assert!(unread(&world, CARL, "m1"));
}

#[test]
fn a_conversation_has_no_twin() {
    let world = twinned();
    world
        .store
        .put_social_place(&conversation(CARL, DM))
        .unwrap();
    for account in [ADA, CARL] {
        world.put(&message(account, DM, "d1", 10, BOB, "psst"));
    }
    world.commands.mark_social_read(ADA, DM, None).unwrap();
    assert!(
        !world
            .store
            .social_message(ADA, DM, "d1")
            .unwrap()
            .unwrap()
            .unread
    );
    assert!(
        world
            .store
            .social_message(CARL, DM, "d1")
            .unwrap()
            .unwrap()
            .unread
    );
}

#[test]
fn a_message_seen_through_two_accounts_is_told_of_once() {
    let world = twinned();
    for account in [ADA, CARL] {
        world
            .store
            .change_social_place(account, GENERAL, |p| p.notices = Some(Notices::Everything))
            .unwrap();
    }
    let told = world.commands.social_notices(0, 10).unwrap();
    assert_eq!(told.noticed, 1);
    assert_eq!(told.arrived.len(), 1);
}

#[test]
fn a_post_as_another_of_the_persons_accounts_is_not_told_of() {
    let world = twinned();
    world
        .store
        .change_social_place(ADA, GENERAL, |p| p.notices = Some(Notices::Everything))
        .unwrap();
    // Carl's post, kept unread in Ada's copy (as before posts by any of
    // the person's accounts came read).
    world.put(&memo(ADA, "c1", 20, CARL));
    let told = world.commands.social_notices(0, 10).unwrap();
    assert_eq!(told.noticed, 1);
}

#[test]
fn reading_reads_the_twins_replies_up_to_then_too() {
    let world = twinned();
    world.put(&memo(ADA, "m2", 20, BOB));
    // Only Carl's copy has fetched a reply to m1, made before m2.
    let mut reply = message(CARL, GENERAL, "r1", 15, BOB, "a reply");
    reply.parent = Some("m1".into());
    world.put(&reply);
    world
        .commands
        .mark_social_read(ADA, GENERAL, Some("m2"))
        .unwrap();
    assert!(!unread(&world, CARL, "r1"));
    assert!(!unread(&world, CARL, "m1"));
}

#[test]
fn of_one_second_a_twin_is_read_up_to_the_same_message_or_all_of_it() {
    let world = twinned();
    // Both copies hold "9" then "10", made in one second; Ada's alone "11".
    posted(&world, BOB, "9", 20);
    posted(&world, BOB, "10", 20);
    world.put(&memo(ADA, "11", 20, BOB));
    world
        .commands
        .mark_social_read(ADA, GENERAL, Some("9"))
        .unwrap();
    // Up to "9" in each: "10" came after it in both.
    for account in [ADA, CARL] {
        assert!(!unread(&world, account, "9"), "{account}");
        assert!(unread(&world, account, "10"), "{account}");
    }
    // Carl's copy lacks "11": which of its second came first is not
    // known there, so all of the second is read.
    world
        .commands
        .mark_social_read(ADA, GENERAL, Some("11"))
        .unwrap();
    assert!(!unread(&world, CARL, "10"));
    let carl = world.store.social_place(CARL, GENERAL).unwrap().unwrap();
    assert_eq!(carl.read_marker.as_deref(), Some("10"));
}

#[test]
fn reading_a_message_both_hold_moves_both_markers_to_it() {
    let world = twinned();
    posted(&world, BOB, "m2", 20);
    world
        .commands
        .mark_social_read(CARL, GENERAL, Some("m2"))
        .unwrap();
    for account in [ADA, CARL] {
        let place = world.store.social_place(account, GENERAL).unwrap().unwrap();
        assert_eq!(place.read_marker.as_deref(), Some("m2"), "{account}");
        assert!(!unread(&world, account, "m1"));
    }
}

#[test]
fn the_channel_shows_under_an_account_signed_in() {
    let world = twinned();
    posted(&world, ADA, "a1", 30);
    world
        .store
        .change_social_account(ADA, |a| a.state = SocialAccountState::NeedsSignIn)
        .unwrap();
    assert_eq!(general_shown_as(&world), [CARL]);
    // With no copy signed in, one still shows.
    world
        .store
        .change_social_account(CARL, |a| a.state = SocialAccountState::NeedsSignIn)
        .unwrap();
    assert_eq!(general_shown_as(&world), [ADA]);
}

#[test]
fn a_tab_naming_the_copy_not_shown_opens_the_one_shown() {
    let world = twinned();
    posted(&world, CARL, "c1", 20);
    assert_eq!(general_shown_as(&world), [CARL]);
    // A notice may name Ada's copy, which Home doesn't show.
    let adas = PlaceRef {
        account: ADA.into(),
        id: GENERAL.into(),
    };
    let page = world
        .commands
        .social_view_page(HOME, Some(&adas), None, 10)
        .unwrap();
    assert_eq!(ids(&page.items), ["c1", "m1"]);
    assert!(page.items.iter().all(|i| i.message.account == CARL));
}
