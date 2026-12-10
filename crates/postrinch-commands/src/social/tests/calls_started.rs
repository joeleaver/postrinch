//! Calls started to tell of: only in call channels heard for everything,
//! only those someone else began since the moment asked about, as the
//! engine saw them begin, and each once.

use postrinch_store::Notices;

use super::*;
use crate::HOME;

/// When the window opened, in the tests' clock.
const OPENED: i64 = 1_765_000_000_000;
/// A minute after.
const STARTED: &str = "2025-12-06T05:47:40Z";

/// Make `place` of `account` a call channel heard as `notices`, with
/// `call` as its record keeps it.
fn call_channel(world: &World, account: &str, place: &str, notices: Notices, call: Value) {
    world
        .store
        .change_social_place(account, place, |p| {
            p.notices = Some(notices);
            p.object =
                json!({"id": place, "name": "standup", "type": "call", "call": call.clone()});
        })
        .unwrap();
}

/// A call Bob began a minute after the window opened.
fn bobs_call() -> Value {
    json!({
        "state": "active",
        "id": "call_1",
        "participants": [{"user": BOB}],
        "startedBy": BOB,
        "startedAt": STARTED,
    })
}

fn calls(world: &World) -> Vec<crate::CallStarted> {
    world.commands.social_notices(OPENED, 0).unwrap().calls
}

#[test]
fn a_call_begun_in_a_channel_heard_for_everything_is_told() {
    let world = world();
    call_channel(&world, ADA, GENERAL, Notices::Everything, bobs_call());
    let found = calls(&world);
    assert_eq!(found.len(), 1, "{found:?}");
    let call = &found[0];
    assert_eq!(call.place.id, GENERAL);
    assert_eq!(call.place_name, "standup");
    assert_eq!(call.group_name.as_deref(), Some("Home group"));
    assert_eq!(call.call, "call_1");
    assert_eq!(call.started_by, BOB);
    assert!(call.started_at >= OPENED);
    // Followed, in none of Ada's own views: Home, as a message there.
    assert_eq!(call.view, HOME);
    assert_eq!(call.key(), format!("{GENERAL}|call_1"));
    assert!(!call.with_me, "only Bob is in it");
}

#[test]
fn a_call_one_of_ones_own_accounts_is_in_is_marked() {
    // Any of the person's accounts, in any spelling, on any device.
    for me in ["ADA@groups.example", CARL] {
        let world = world();
        let mut call = bobs_call();
        call["participants"] = json!([{"user": BOB}, {"user": me}]);
        call_channel(&world, ADA, GENERAL, Notices::Everything, call);
        let found = calls(&world);
        assert_eq!(found.len(), 1, "{me}: still going, {found:?}");
        assert!(found[0].with_me, "{me} is in it");
    }
    let world = world();
    let mut call = bobs_call();
    call.as_object_mut().unwrap().remove("participants");
    call_channel(&world, ADA, GENERAL, Notices::Everything, call);
    assert!(!calls(&world)[0].with_me, "no one listed");
}

#[test]
fn a_channel_heard_less_tells_of_no_call() {
    for notices in [Notices::MentionsAndReplies, Notices::Nothing] {
        let world = world();
        call_channel(&world, ADA, GENERAL, notices, bobs_call());
        assert_eq!(calls(&world), [], "{notices:?}");
    }
}

#[test]
fn a_channel_of_a_group_heard_for_everything_tells() {
    let world = world();
    call_channel(&world, ADA, GENERAL, Notices::Everything, bobs_call());
    world
        .store
        .change_social_place(ADA, GENERAL, |p| p.notices = None)
        .unwrap();
    assert_eq!(calls(&world), [], "the default is mentions and replies");
    let mut group = world.store.social_group(ADA, GROUP).unwrap().unwrap();
    group.notices = Some(Notices::Everything);
    world.store.put_social_group(&group).unwrap();
    assert_eq!(calls(&world).len(), 1);
}

#[test]
fn ones_own_call_an_old_one_and_one_not_seen_begin_are_not_told() {
    let world = world();
    let mut own = bobs_call();
    own["startedBy"] = json!("ADA@groups.example");
    call_channel(&world, ADA, GENERAL, Notices::Everything, own);
    assert_eq!(calls(&world), [], "Ada began it");

    let mut old = bobs_call();
    old["startedAt"] = json!("2025-12-06T05:40:00Z");
    call_channel(&world, ADA, GENERAL, Notices::Everything, old);
    assert_eq!(calls(&world), [], "begun before the window opened");

    let mut read = bobs_call();
    read.as_object_mut().unwrap().remove("startedBy");
    call_channel(&world, ADA, GENERAL, Notices::Everything, read);
    assert_eq!(calls(&world), [], "found on reading the channel");

    call_channel(
        &world,
        ADA,
        GENERAL,
        Notices::Everything,
        json!({"state": "inactive"}),
    );
    assert_eq!(calls(&world), [], "over");
}

#[test]
fn a_call_heard_through_two_accounts_is_told_once() {
    let world = world();
    call_channel(&world, ADA, GENERAL, Notices::Everything, bobs_call());
    let mut twin = channel(CARL, GENERAL, GROUP, "standup", true);
    twin.notices = Some(Notices::Everything);
    world.store.put_social_place(&twin).unwrap();
    call_channel(&world, CARL, GENERAL, Notices::Everything, bobs_call());
    assert_eq!(calls(&world).len(), 1);
}

#[test]
fn a_call_named_by_no_id_is_told_by_when_it_began() {
    let world = world();
    let mut call = bobs_call();
    call.as_object_mut().unwrap().remove("id");
    call_channel(&world, ADA, GENERAL, Notices::Everything, call);
    assert_eq!(calls(&world)[0].call, STARTED);
}
