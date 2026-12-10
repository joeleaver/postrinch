//! Coming back after a drop to the same participation, and only that
//! (§9.3 *Reconnecting*), in a channel's call: not to a call that ended,
//! not after a removal, and not over the user's other device.
//!
//! One device's line is dropped at a time (the fake closes the socket its
//! session is bound to), and kept down by refusing every sign-in until the
//! test lets it back.

use std::time::Duration;

use postrinch_ofscp::ofscp_core::wire::SessionId;
use postrinch_ofscp::ofscp_core::ws::{CallJoin, CallTarget, Command, Event, Subscribe};
use postrinch_ofscp::ofscp_core::{DmId, LocalId};
use postrinch_ofscp::ws::{self, Connection, Events, Incoming, WsOptions};
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::{CallEnd, CallEvents, CallHandle, CallNews, Moderation, NotBack, Social};

use super::{Room, join, news, room};
use crate::common::in_time;

/// Wait for `events` to tell the line dropped.
pub(super) async fn dropped(events: &mut CallEvents) {
    news(events, |n| {
        matches!(n, CallNews::Dropped { .. }).then_some(())
    })
    .await;
}

/// Drop `handle`'s line alone, and keep every sign-in refused until
/// [`up`]: the line stays down.
pub(super) async fn down(r: &Room, handle: &CallHandle, events: &mut CallEvents) {
    r.h.provider.faults().refuse_ws_auth(true);
    assert!(r.h.provider.close_call_connection(&handle.session(), 1001));
    dropped(events).await;
}

/// Let lines sign in again.
pub(super) fn up(r: &Room) {
    r.h.provider.faults().refuse_ws_auth(false);
}

/// Wait for the participation to end without coming back; why.
pub(super) async fn not_back(events: &mut CallEvents) -> NotBack {
    news(events, |n| match n {
        CallNews::Ended(CallEnd::NotBack(why)) => Some(why),
        CallNews::Ended(other) => panic!("ended otherwise: {other:?}"),
        CallNews::Resumed { kept, .. } => panic!("came back (kept: {kept})"),
        _ => None,
    })
    .await
}

/// The sessions in `call` as its host has them.
pub(super) fn sessions(r: &Room, call: &LocalId) -> Vec<SessionId> {
    let sessions = r.h.provider.call_sessions(call).into_iter();
    sessions.map(|(session, _)| session).collect()
}

/// Wait until `call` no longer holds `session` at its host.
pub(super) async fn ended(r: &Room, call: &LocalId, session: &SessionId) {
    in_time(async {
        while sessions(r, call).contains(session) {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await;
}

/// Wait until `place` has no call, as `who` reads it.
pub(super) async fn gone(social: &Social, who: &str, place: &str) {
    in_time(async {
        while social.read_call(who, place).await.unwrap().is_some() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
}

/// Ada's phone: a connection of its own, signed in with its own key now,
/// while sign-ins still go through.
pub(super) async fn phone(r: &Room) -> (Connection, Events) {
    in_time(ws::connect(&r.h.phone, WsOptions::default()))
        .await
        .expect("the phone connects")
}

/// The phone joins `target` (without `resume`); its session.
pub(super) async fn phone_joins(phone: &Connection, target: CallTarget) -> SessionId {
    let join = Command::CallJoin(CallJoin {
        target,
        muted: None,
        deafened: None,
        camera: None,
        video: None,
        resume: None,
    });
    let reply = in_time(phone.request(join)).await.expect("the phone joins");
    let Event::CallJoined(session) = reply.body else {
        panic!("not joined: {:?}", reply.body.kind());
    };
    session.session
}

/// The voice channel, as a `call.join` names it.
pub(super) fn voice(r: &Room) -> CallTarget {
    CallTarget::Channel {
        group_id: r.group.clone(),
        channel_id: r.voice_id.clone(),
    }
}

/// A conversation, as a direct `call.join` names it.
pub(super) fn direct(dm: &str) -> CallTarget {
    CallTarget::Direct {
        dm_id: DmId::parse(dm).unwrap(),
        to: None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_call_that_ended_meanwhile_is_not_started_again() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let call = ada.call().id;
    // The phone watches the room, as a sidebar does (§9.6).
    let (phone, mut watching) = phone(&r).await;
    let watch = Command::Subscribe(Subscribe {
        channels: vec![r.voice_id.clone()],
        include: None,
        since: None,
    });
    in_time(phone.request(watch)).await.expect("subscribed");
    // Past the host's grace its only participant is gone, and the call
    // with it.
    down(&r, &ada, &mut ada_news).await;
    ended(&r, &call, &ada.session()).await;
    up(&r);

    assert_eq!(not_back(&mut ada_news).await, NotBack::CallEnded);
    assert!(ada.is_over());
    tokio::time::sleep(Duration::from_millis(500)).await;
    while let Ok(Some(Incoming::Event(envelope))) =
        tokio::time::timeout(Duration::ZERO, watching.recv()).await
    {
        let started = matches!(envelope.body, Event::CallStarted(_));
        assert!(!started, "no call was started in the empty room");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_participant_removed_meanwhile_is_not_put_back() {
    let r = room(CallHosting::mesh()).await;
    let (ada, mut ada_news) = join(&r.social, &r.ada, &r.voice).await;
    let (bob, mut bob_news) = join(&r.social, &r.bob, &r.voice).await;
    news(&mut ada_news, |n| {
        matches!(n, CallNews::Joined(_)).then_some(())
    })
    .await;
    let call = ada.call().id;
    down(&r, &bob, &mut bob_news).await;
    in_time(
        r.social
            .moderate_call(&r.ada, &r.voice, &r.bob, Moderation::Remove),
    )
    .await
    .expect("Ada removes Bob");
    up(&r);

    assert_eq!(not_back(&mut bob_news).await, NotBack::Out);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(sessions(&r, &call), [ada.session()], "Bob was not put back");
    while let Some(n) = ada_news.try_recv() {
        let joined = matches!(n, CallNews::Joined(_));
        assert!(!joined, "Bob did not join again, even for a moment");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_call_taken_on_another_device_stays_there() {
    let r = room(CallHosting::mesh()).await;
    let (laptop, mut laptop_news) = join(&r.social, &r.ada, &r.voice).await;
    let (bob, mut bob_news) = join(&r.social, &r.bob, &r.voice).await;
    let call = laptop.call().id;
    let (phone, _phone_events) = phone(&r).await;

    down(&r, &laptop, &mut laptop_news).await;
    let on_phone = phone_joins(&phone, voice(&r)).await;
    ended(&r, &call, &laptop.session()).await;
    up(&r);

    assert_eq!(not_back(&mut laptop_news).await, NotBack::Elsewhere);
    tokio::time::sleep(Duration::from_millis(500)).await;
    let left = sessions(&r, &call);
    assert_eq!(left.len(), 2, "{left:?}");
    assert!(left.contains(&on_phone), "the phone keeps the call");
    assert!(left.contains(&bob.session()));
    while let Some(n) = bob_news.try_recv() {
        if let CallNews::Left { participant, .. } = n {
            assert_ne!(
                participant.session, on_phone,
                "the phone was not switched out"
            );
        }
    }
}
