//! A channel's call (§9.3–§9.5): joining, signals, one's own state,
//! leaving, and coming back after a drop.

use postrinch_ofscp::ofscp_core::wire::{
    CallState, CallTopology, Signal, SignalPeer, TrackLabel, TrackSource,
};
use postrinch_ofscp::ofscp_core::ws::ParticipantLeftReason;
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::{CallEnd, CallNews, SelfChange};

use super::{join, news, room, users};
use crate::common::in_time;

#[tokio::test(flavor = "multi_thread")]
async fn the_first_joiner_starts_the_call_and_hears_the_next() {
    let r = room(CallHosting::mesh()).await;
    let place = in_time(r.social.call_place(&r.ada, &r.voice))
        .await
        .unwrap();
    assert!(place.takes_calls() && !place.direct);
    assert!(place.calls.unwrap().mesh.is_some());
    assert_eq!(
        in_time(r.social.read_call(&r.ada, &r.voice)).await.unwrap(),
        None
    );

    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    assert_eq!(users(&ada), ["ada"]);
    assert_eq!(ada.call().topology, CallTopology::Mesh);
    assert_eq!(ada.call().state, CallState::Active);
    let ice = ada.ice_servers();
    assert_eq!(ice.len(), 2, "a STUN server and a TURN one");
    assert!(
        ice.iter().any(|s| s.credential.is_some()),
        "TURN has its credential"
    );

    let (bob, _bob_news) = join(&r.social, &r.bob, &r.voice).await;
    assert_eq!(users(&bob), ["ada", "bob"]);
    let joined = news(&mut ada_news, |n| match n {
        CallNews::Joined(p) => Some(p),
        _ => None,
    })
    .await;
    assert_eq!(joined.session, bob.session());
    assert_eq!(users(&ada), ["ada", "bob"]);
    let read = in_time(r.social.read_call(&r.bob, &r.voice)).await.unwrap();
    assert_eq!(read.map(|c| c.participants.len()), Some(2));
}

fn offer() -> Signal {
    Signal::Offer {
        sdp: "v=0\r\n".into(),
        tracks: vec![TrackLabel {
            mid: "0".into(),
            source: TrackSource::Microphone,
            session: None,
        }],
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_signal_reaches_the_session_it_names() {
    let r = room(CallHosting::mesh()).await;
    let (ada, _ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let (bob, mut bob_news) = join(&r.social, &r.bob, &r.voice).await;
    in_time(ada.signal(SignalPeer::Session(bob.session()), offer()))
        .await
        .unwrap();
    let (from, from_user, signal) = news(&mut bob_news, |n| match n {
        CallNews::Signal {
            from,
            from_user,
            signal,
        } => Some((from, from_user, signal)),
        _ => None,
    })
    .await;
    assert_eq!(from, SignalPeer::Session(ada.session()));
    assert_eq!(from_user.unwrap().to_string(), r.ada);
    assert_eq!(signal, offer());
}

#[tokio::test(flavor = "multi_thread")]
async fn deafening_mutes_and_unmuting_undeafens() {
    let r = room(CallHosting::mesh()).await;
    let (ada, _ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let (_bob, mut bob_news) = join(&r.social, &r.bob, &r.voice).await;
    let deafen = SelfChange {
        deafened: Some(true),
        ..SelfChange::default()
    };
    let me = in_time(ada.update(deafen)).await.unwrap();
    assert!(me.muted && me.deafened);
    assert_eq!(ada.me().unwrap(), me);
    let seen = news(&mut bob_news, |n| match n {
        CallNews::Updated { participant, .. } if participant.deafened => Some(participant),
        _ => None,
    })
    .await;
    assert_eq!(seen.session, ada.session());

    let unmute = SelfChange {
        muted: Some(false),
        ..SelfChange::default()
    };
    let me = in_time(ada.update(unmute)).await.unwrap();
    assert!(!me.muted && !me.deafened);
}

#[tokio::test(flavor = "multi_thread")]
async fn leaving_is_told_and_the_last_out_ends_the_call() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let (bob, mut bob_news) = join(&r.social, &r.bob, &r.voice).await;
    in_time(bob.leave()).await.unwrap();
    let ended = news(&mut bob_news, |n| match n {
        CallNews::Ended(end) => Some(end),
        _ => None,
    })
    .await;
    assert_eq!(
        ended,
        CallEnd::Left {
            reason: ParticipantLeftReason::Left,
            by: None
        }
    );
    assert!(bob.is_over());
    assert!(bob_news.recv().await.is_none(), "nothing follows the end");
    let reason = news(&mut ada_news, |n| match n {
        CallNews::Left { reason, .. } => Some(reason),
        _ => None,
    })
    .await;
    assert_eq!(reason, ParticipantLeftReason::Left);
    assert_eq!(users(&ada), ["ada"]);

    in_time(ada.leave()).await.unwrap();
    news(&mut ada_news, |n| {
        matches!(n, CallNews::Ended(_)).then_some(())
    })
    .await;
    assert_eq!(
        in_time(r.social.read_call(&r.ada, &r.voice)).await.unwrap(),
        None
    );
    let error = in_time(ada.update(SelfChange::default()))
        .await
        .unwrap_err();
    assert_eq!(postrinch_social::said(&error), "This call has ended.");
}

#[tokio::test(flavor = "multi_thread")]
async fn dropping_the_last_handle_leaves() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let (bob, _bob_news) = join(&r.social, &r.bob, &r.voice).await;
    drop(bob);
    let reason = news(&mut ada_news, |n| match n {
        CallNews::Left { reason, .. } => Some(reason),
        _ => None,
    })
    .await;
    assert_eq!(reason, ParticipantLeftReason::Left);
    assert_eq!(users(&ada), ["ada"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_dropped_line_comes_back_to_the_same_participation() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let (bob, mut bob_news) = join(&r.social, &r.bob, &r.voice).await;
    let (ada_session, bob_session) = (ada.session(), bob.session());
    let mute = SelfChange {
        muted: Some(true),
        ..SelfChange::default()
    };
    in_time(ada.update(mute)).await.unwrap();

    r.h.provider.faults().close_sockets(1001);
    news(&mut ada_news, |n| {
        matches!(n, CallNews::Dropped { .. }).then_some(())
    })
    .await;
    let (session, kept) = news(&mut ada_news, |n| match n {
        CallNews::Resumed { session, kept } => Some((session, kept)),
        _ => None,
    })
    .await;
    assert!(kept, "the host resumed the participation");
    assert_eq!(session, ada_session);
    assert!(ada.me().unwrap().muted, "its state was kept");
    news(&mut bob_news, |n| {
        matches!(n, CallNews::Resumed { .. }).then_some(())
    })
    .await;
    assert_eq!(bob.session(), bob_session);
    assert_eq!(users(&ada), ["ada", "bob"]);

    // The line is back: what it sends reaches the call again.
    in_time(ada.signal(SignalPeer::Session(bob_session), offer()))
        .await
        .unwrap();
    news(&mut bob_news, |n| {
        matches!(n, CallNews::Signal { .. }).then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_signal_is_told() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    // A mesh call has no forwarding unit to signal (§9.4).
    in_time(ada.signal(SignalPeer::Sfu, offer())).await.unwrap();
    let refused = news(&mut ada_news, |n| match n {
        CallNews::SignalRefused(said) => Some(said),
        _ => None,
    })
    .await;
    assert!(!refused.is_empty());
}
