//! Coming back after a drop only to the call one was in (§9.3, §9.7): a
//! call that ended while the line was away is not joined anew, which
//! would ring the other person of a direct call again, or start a
//! channel's call in an empty room.

use std::time::Duration;

use postrinch_ofscp_fake::CallHosting;
use postrinch_social::{CallEvents, CallNews, LiveEvent, Social};

use super::direct::{calling, ring};
use super::{join, news, room};
use crate::common::in_time;

/// Wait for `events` to tell the line dropped.
async fn dropped(events: &mut CallEvents) {
    news(events, |n| {
        matches!(n, CallNews::Dropped { .. }).then_some(())
    })
    .await;
}

/// Wait for the participation to end `Lost`; why, in words. Coming back
/// to the call meanwhile fails the test.
async fn lost(events: &mut CallEvents) -> String {
    news(events, |n| match n {
        CallNews::Ended(postrinch_social::CallEnd::Lost(why)) => Some(why),
        CallNews::Ended(other) => panic!("ended otherwise: {other:?}"),
        CallNews::Resumed { kept, .. } => panic!("came back (kept: {kept}) to a call that ended"),
        _ => None,
    })
    .await
}

/// Wait until `place` has no call, as `who` reads it.
async fn gone(social: &Social, who: &str, place: &str) {
    in_time(async {
        while social.read_call(who, place).await.unwrap().is_some() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_call_that_ended_meanwhile_is_not_started_again() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    // The line cannot come back until the call is over: past the host's
    // grace, its only participant is gone, and the call with it.
    r.h.provider.faults().refuse_ws_auth(true);
    r.h.provider.faults().close_sockets(1001);
    dropped(&mut ada_news).await;
    gone(&r.social, &r.ada, &r.voice).await;
    r.h.provider.faults().refuse_ws_auth(false);

    let why = lost(&mut ada_news).await;
    assert!(why.contains("ended"), "{why}");
    assert!(ada.is_over());
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(
        in_time(r.social.read_call(&r.ada, &r.voice)).await.unwrap(),
        None,
        "no call was started in the empty room"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_direct_call_hung_up_meanwhile_does_not_ring_again() {
    let (r, mut bob_told, dm) = calling().await;
    let (_ada, mut ada_news, ringing) = ring(&r, &mut bob_told, &dm).await;
    let (bob, mut bob_news) = in_time(r.social.answer_call(
        &r.bob,
        &ringing,
        postrinch_social::JoinOptions::default(),
    ))
    .await
    .expect("Bob answers");

    // Both lines drop; Bob hangs up while they are down, and the call
    // ends when the host's grace for his participation runs out.
    r.h.provider.faults().refuse_ws_auth(true);
    r.h.provider.faults().close_sockets(1001);
    dropped(&mut ada_news).await;
    dropped(&mut bob_news).await;
    in_time(bob.leave()).await.unwrap();
    gone(&r.social, &r.ada, &dm).await;
    r.h.provider.faults().refuse_ws_auth(false);

    let why = lost(&mut ada_news).await;
    assert!(why.contains("ended"), "{why}");
    bob_told.settle(Duration::from_millis(500)).await;
    assert_eq!(
        in_time(r.social.read_call(&r.ada, &dm)).await.unwrap(),
        None,
        "no call was begun anew"
    );
    let rings = bob_told
        .seen
        .iter()
        .filter(|e| matches!(e, LiveEvent::Ringing { .. }))
        .count();
    assert_eq!(rings, 1, "Bob was rung once, not again");
}
