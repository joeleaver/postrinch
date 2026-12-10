//! Coming back to a direct call (§9.3, §9.7) only while it holds this
//! device's session: a call hung up or timed out meanwhile does not ring
//! the other person again, and a call taken on another device stays there.

use std::time::Duration;

use postrinch_social::{CallHandle, CallNews, JoinOptions, LiveEvent, NotBack};

use super::comeback::{direct, down, ended, gone, not_back, phone, phone_joins, sessions, up};
use super::direct::{calling, ring};
use super::{Room, news};
use crate::common::in_time;
use crate::live::Told;

/// Ada rings Bob and Bob answers: Ada's line and news, Bob's, and what
/// Bob's engine tells.
async fn answered() -> (
    Room,
    Told,
    String,
    (CallHandle, postrinch_social::CallEvents),
    (CallHandle, postrinch_social::CallEvents),
) {
    let (r, mut bob_told, dm) = calling().await;
    let (ada, mut ada_news, ringing) = ring(&r, &mut bob_told, &dm).await;
    let bob = in_time(
        r.social
            .answer_call(&r.bob, &ringing, JoinOptions::default()),
    )
    .await
    .expect("Bob answers");
    news(&mut ada_news, |n| {
        matches!(n, CallNews::Joined(_)).then_some(())
    })
    .await;
    (r, bob_told, dm, (ada, ada_news), bob)
}

/// How many times Bob was rung, after a moment for any ring more.
async fn rings(told: &mut Told) -> usize {
    told.settle(Duration::from_millis(500)).await;
    let seen = told.seen.iter();
    seen.filter(|e| matches!(e, LiveEvent::Ringing { .. }))
        .count()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_direct_call_hung_up_meanwhile_does_not_ring_again() {
    let (r, mut bob_told, dm, (ada, mut ada_news), (bob, _bob_news)) = answered().await;
    down(&r, &ada, &mut ada_news).await;
    in_time(bob.leave()).await.unwrap();
    gone(&r.social, &r.ada, &dm).await;
    up(&r);

    assert_eq!(not_back(&mut ada_news).await, NotBack::CallEnded);
    assert_eq!(
        rings(&mut bob_told).await,
        1,
        "Bob was rung once, not again"
    );
    assert_eq!(
        in_time(r.social.read_call(&r.ada, &dm)).await.unwrap(),
        None
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_direct_call_past_the_hosts_grace_does_not_ring_again() {
    let (r, mut bob_told, dm, (ada, mut ada_news), (_bob, mut bob_news)) = answered().await;
    // The host's grace is shorter than the line's 30 seconds: Ada's
    // participation ends `disconnected`, and the call with it (§9.3).
    down(&r, &ada, &mut ada_news).await;
    news(&mut bob_news, |n| {
        matches!(n, CallNews::Ended(_)).then_some(())
    })
    .await;
    up(&r);

    assert_eq!(not_back(&mut ada_news).await, NotBack::CallEnded);
    assert_eq!(
        rings(&mut bob_told).await,
        1,
        "Bob was rung once, not again"
    );
    assert_eq!(
        in_time(r.social.read_call(&r.ada, &dm)).await.unwrap(),
        None
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_direct_call_taken_on_another_device_stays_there() {
    let (r, mut bob_told, dm, (laptop, mut laptop_news), (bob, _bob_news)) = answered().await;
    let call = laptop.call().id;
    let (phone, _phone_events) = phone(&r).await;

    down(&r, &laptop, &mut laptop_news).await;
    let on_phone = phone_joins(&phone, direct(&dm)).await;
    ended(&r, &call, &laptop.session()).await;
    up(&r);

    assert_eq!(not_back(&mut laptop_news).await, NotBack::Elsewhere);
    assert_eq!(rings(&mut bob_told).await, 1);
    let left = sessions(&r, &call);
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.contains(&on_phone), "the phone keeps the call");
    assert!(left.contains(&bob.session()));
}
