//! Direct calls (§9.7): a ring at the callee's home, answered, declined,
//! cancelled or missed.

use postrinch_ofscp::ofscp_core::wire::CallState;
use postrinch_ofscp::ofscp_core::ws::CallEndReason;
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::{
    CallEnd, CallEvents, CallHandle, CallNews, IncomingCall, JoinOptions, LiveEvent, RingEnd,
    SocialError, said,
};

use super::{Room, join, news, room, told, users};
use crate::common::in_time;
use crate::live::Told;

/// Bob live, and Ada's conversation with him.
pub(super) async fn calling() -> (Room, Told, String) {
    let r = room(CallHosting::mesh()).await;
    let mut bob_told = told(&r.social);
    in_time(r.social.go_live(&r.bob))
        .await
        .expect("Bob is live");
    bob_told.caught_up(1).await;
    let dm = in_time(r.social.start_conversation(&r.ada, &r.bob))
        .await
        .expect("a conversation");
    (r, bob_told, dm)
}

/// Ada rings Bob; the ring as Bob's engine tells it.
pub(super) async fn ring(
    r: &Room,
    told: &mut Told,
    dm: &str,
) -> (CallHandle, CallEvents, IncomingCall) {
    let video = JoinOptions {
        video: Some(true),
        ..JoinOptions::default()
    };
    let (ada, ada_news) = in_time(r.social.join_call(&r.ada, dm, video))
        .await
        .expect("Ada calls");
    assert_eq!(ada.call().state, CallState::Ringing);
    let rang = told
        .until("the ring", |e| matches!(e, LiveEvent::Ringing { .. }))
        .await;
    let LiveEvent::Ringing { account, call } = rang else {
        unreachable!()
    };
    assert_eq!(account, r.bob);
    assert_eq!(call.caller, r.ada);
    assert_eq!(call.dm, dm);
    assert!(call.video);
    (ada, ada_news, call)
}

/// Wait for Bob's ring to stop; why it did.
async fn stopped(told: &mut Told) -> RingEnd {
    let event = told
        .until("the ring to stop", |e| {
            matches!(e, LiveEvent::RingEnded { .. })
        })
        .await;
    let LiveEvent::RingEnded { end, .. } = event else {
        unreachable!()
    };
    end
}

/// How Ada's participation ended.
async fn ended(events: &mut CallEvents) -> CallEnd {
    news(events, |n| match n {
        CallNews::Ended(end) => Some(end),
        _ => None,
    })
    .await
}

#[tokio::test(flavor = "multi_thread")]
async fn an_answered_ring_becomes_a_call() {
    let (r, mut bob_told, dm) = calling().await;
    let place = in_time(r.social.call_place(&r.ada, &dm)).await.unwrap();
    assert!(place.direct && place.takes_calls());
    let (ada, mut ada_news, ringing) = ring(&r, &mut bob_told, &dm).await;
    assert_eq!(
        r.social.ringing(&r.bob).unwrap(),
        std::slice::from_ref(&ringing)
    );

    let (bob, _bob_news) = in_time(
        r.social
            .answer_call(&r.bob, &ringing, JoinOptions::default()),
    )
    .await
    .expect("Bob answers");
    assert_eq!(bob.call().state, CallState::Active);
    assert_eq!(stopped(&mut bob_told).await, RingEnd::Answered);
    assert!(r.social.ringing(&r.bob).unwrap().is_empty());
    news(&mut ada_news, |n| {
        matches!(n, CallNews::Joined(_)).then_some(())
    })
    .await;
    assert_eq!(ada.call().state, CallState::Active);
    assert_eq!(users(&ada), ["ada", "bob"]);

    // Either leaving an answered call ends it for both (§9.7).
    in_time(bob.leave()).await.unwrap();
    let CallEnd::Ended { reason, by, .. } = ended(&mut ada_news).await else {
        panic!("the call ended");
    };
    assert_eq!(reason, CallEndReason::Left);
    assert_eq!(by.unwrap().to_string(), r.bob);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_declined_ring_ends_the_call() {
    let (r, mut bob_told, dm) = calling().await;
    let (ada, mut ada_news, ringing) = ring(&r, &mut bob_told, &dm).await;
    in_time(r.social.decline_call(&r.bob, &ringing))
        .await
        .expect("Bob declines");
    assert_eq!(stopped(&mut bob_told).await, RingEnd::Declined);
    let CallEnd::Ended { reason, by, .. } = ended(&mut ada_news).await else {
        panic!("the call ended");
    };
    assert_eq!(reason, CallEndReason::Declined);
    assert_eq!(by.unwrap().to_string(), r.bob);
    assert!(ada.is_over());
    // A ring that is over is not answered: no call is joined anew.
    let late = in_time(
        r.social
            .answer_call(&r.bob, &ringing, JoinOptions::default()),
    )
    .await;
    assert!(
        matches!(late, Err(SocialError::CallOver)),
        "{:?}",
        late.err()
    );
    assert_eq!(
        in_time(r.social.read_call(&r.ada, &dm)).await.unwrap(),
        None
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn hanging_up_cancels_the_ring() {
    let (r, mut bob_told, dm) = calling().await;
    let (ada, mut ada_news, _) = ring(&r, &mut bob_told, &dm).await;
    in_time(ada.leave()).await.unwrap();
    assert_eq!(stopped(&mut bob_told).await, RingEnd::Cancelled);
    ended(&mut ada_news).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unanswered_ring_is_missed() {
    let (r, mut bob_told, dm) = calling().await;
    let (_ada, mut ada_news, _) = ring(&r, &mut bob_told, &dm).await;
    assert_eq!(stopped(&mut bob_told).await, RingEnd::Missed);
    let CallEnd::Ended { reason, .. } = ended(&mut ada_news).await else {
        panic!("the call ended");
    };
    assert_eq!(reason, CallEndReason::Missed);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_connects_mid_ring_rings_too() {
    let r = room(CallHosting::mesh()).await;
    let dm = in_time(r.social.start_conversation(&r.ada, &r.bob))
        .await
        .unwrap();
    let ten_seconds = CallHosting {
        ring_seconds: 10,
        ..super::quick(CallHosting::mesh())
    };
    r.h.provider.host_calls(ten_seconds);
    let (_ada, _ada_news) = join(&r.social, &r.ada, &dm).await;
    let mut bob_told = told(&r.social);
    in_time(r.social.go_live(&r.bob))
        .await
        .expect("Bob is live");
    let rang = bob_told
        .until("the ring", |e| matches!(e, LiveEvent::Ringing { .. }))
        .await;
    assert!(matches!(rang, LiveEvent::Ringing { call, .. } if call.caller == r.ada));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_host_without_direct_calls_says_so() {
    let r = room(CallHosting::mesh()).await;
    let no_direct = CallHosting {
        direct_calls: false,
        ..super::quick(CallHosting::mesh())
    };
    r.h.provider.host_calls(no_direct);
    let dm = in_time(r.social.start_conversation(&r.ada, &r.bob))
        .await
        .unwrap();
    let place = in_time(r.social.call_place(&r.ada, &dm)).await.unwrap();
    assert!(!place.takes_calls());
    let refused = in_time(r.social.join_call(&r.ada, &dm, JoinOptions::default())).await;
    let Err(error) = refused else {
        panic!("no direct calls here");
    };
    assert!(
        matches!(error, SocialError::NoCalls { direct: true, .. }),
        "{error:?}"
    );
    assert!(said(&error).contains("can't be called"), "{}", said(&error));
}
