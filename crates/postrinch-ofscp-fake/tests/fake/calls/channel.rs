//! A hosted channel call (§9.3–§9.5, §9.8): discovery, join and start,
//! signals relayed to one session, update, leave, the last one out, one
//! call at a time, and a dropped connection's grace and resume.

use std::time::Duration;

use ofscp_core::wire::{CallState, CallTopology, IceUrls, SignalPeer};
use ofscp_core::ws::{CallEndReason, Event, ParticipantChange, ParticipantLeftReason};
use postrinch_ofscp_fake::{CallHosting, SfuSignal};
use reqwest::{Method, StatusCode};
use serde_json::json;

use super::kit::{
    GRACE, ask, cmd, join, joined, left, participant, refused, room, session_of, until,
};
use crate::common::{Ws, anonymous};

fn ice(call: &str, to: &str) -> ofscp_core::ws::Command {
    cmd(
        "call.signal",
        json!({"call": call, "to": to, "kind": "ice",
               "candidate": {"candidate": "candidate:1 1 udp 1 192.0.2.7 5 typ host"}}),
    )
}

#[tokio::test]
async fn discovery_advertises_the_hosting() {
    let r = room(CallHosting::sfu()).await;
    let d = anonymous(&r.p, Method::GET, "/.well-known/ofscp-provider", None).await;
    let calls = &d.json["capabilities"]["calls"];
    assert!(calls.get("mesh").is_none(), "{calls}");
    assert_eq!(
        calls["sfu"],
        json!({"maxParticipants": 50, "maxVideoTracks": 25, "simulcast": true})
    );
    assert_eq!(calls["directCalls"], true);
    assert_eq!(calls["ringSeconds"], 1);
}

#[tokio::test]
async fn the_first_join_starts_the_call_and_the_second_is_told() {
    let r = room(CallHosting::mesh()).await;
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    let first = joined(&mut ann, join(&r.group, &r.voice)).await;
    assert_eq!(first.call.state, CallState::Active);
    assert_eq!(first.call.topology, CallTopology::Mesh);
    assert_eq!(first.call.started_by, r.ann.actor);
    assert_eq!(first.call.participants.len(), 1);
    // A STUN server and a TURN server with its credential (§9.4).
    let urls: Vec<&IceUrls> = first.ice_servers.iter().map(|s| &s.urls).collect();
    assert!(matches!(urls[0], IceUrls::One(u) if u.starts_with("stun:")));
    assert!(first.ice_servers[1].credential.is_some());
    let started = until(&mut ann, |e| match e {
        Event::CallStarted(s) => Some(s.call),
        _ => None,
    })
    .await;
    assert_eq!(started.id, first.call.id);

    let second = joined(&mut bob, join(&r.group, &r.voice)).await;
    assert_eq!(second.call.id, first.call.id);
    assert_eq!(second.call.participants.len(), 2);
    let told = participant(&mut ann, ParticipantChange::Joined).await;
    assert_eq!(told.participant.user, r.bob.actor);
    assert_eq!(told.participant.session, second.session);

    // The summary follows (§9.6), and so does the snapshot read (§9.2).
    let path = format!("/api/groups/{}/channels/{}/call", r.group, r.voice);
    let read = r.ann.send(&r.p, Method::GET, &path, None).await;
    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(read.json["participants"].as_array().unwrap().len(), 2);
    let quiet = format!("/api/groups/{}/channels/{}/call", r.group, r.lounge);
    let read = r.ann.send(&r.p, Method::GET, &quiet, None).await;
    assert_eq!(read.json, json!({"state": "inactive"}));
}

#[tokio::test]
async fn a_signal_reaches_only_the_session_named() {
    let r = room(CallHosting::mesh()).await;
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    let a = joined(&mut ann, join(&r.group, &r.voice)).await;
    let b = joined(&mut bob, join(&r.group, &r.voice)).await;
    let call = a.call.id.as_str();
    participant(&mut ann, ParticipantChange::Joined).await;

    bob.send(ice(call, a.session.as_str())).await;
    let got = until(&mut ann, |e| match e {
        Event::CallSignal(s) => Some(s),
        _ => None,
    })
    .await;
    assert_eq!(got.from, SignalPeer::Session(b.session.clone()));
    assert_eq!(got.from_user.as_ref(), Some(&r.bob.actor));
    // Bob hears of his own arrival, and nothing more: no echo.
    participant(&mut bob, ParticipantChange::Joined).await;
    assert!(bob.quiet(Duration::from_millis(200)).await, "not echoed");

    // To itself, to no one in the call, or to "sfu" in mesh: not found.
    for to in [b.session.as_str(), "cps_999", "sfu"] {
        let (code, _) = refused(&mut bob, ice(call, to)).await;
        assert_eq!(code, "not_found", "to {to}");
    }
}

#[tokio::test]
async fn update_acknowledges_and_tells_and_keeps_the_rules() {
    let mut hosting = CallHosting::mesh();
    hosting.limits.max_video_tracks = 1;
    let r = room(hosting).await;
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    let a = joined(&mut ann, join(&r.group, &r.voice)).await;
    let with_camera = cmd(
        "call.join",
        json!({"groupId": r.group, "channelId": r.voice, "camera": true}),
    );
    let b = joined(&mut bob, with_camera).await;
    let me = b.call.participants.iter().find(|p| p.session == b.session);
    assert!(me.unwrap().camera, "room for one camera");
    let call = a.call.id.as_str();

    let ack = ask(
        &mut ann,
        cmd("call.update", json!({"call": call, "muted": true})),
    )
    .await;
    match ack {
        Ok(Event::CallUpdated(u)) => assert!(u.participant.muted),
        other => panic!("expected call.updated, got {other:?}"),
    }
    let told = participant(&mut bob, ParticipantChange::Updated).await;
    assert_eq!(
        (told.participant.user, told.participant.muted),
        (r.ann.actor.clone(), true)
    );

    let camera = cmd("call.update", json!({"call": call, "camera": true}));
    assert_eq!(
        refused(&mut ann, camera).await,
        ("video_limit".to_owned(), 409)
    );
    let deaf = cmd(
        "call.update",
        json!({"call": call, "muted": true, "deafened": true}),
    );
    assert!(ask(&mut ann, deaf).await.is_ok());
    let unmute = cmd("call.update", json!({"call": call, "muted": false}));
    assert_eq!(refused(&mut ann, unmute).await.0, "bad_request");
}

#[tokio::test]
async fn leaving_tells_the_call_and_the_last_out_ends_it() {
    let r = room(CallHosting::mesh()).await;
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    let a = joined(&mut ann, join(&r.group, &r.voice)).await;
    let b = joined(&mut bob, join(&r.group, &r.voice)).await;
    let call = a.call.id.as_str();
    let leave = || cmd("call.leave", json!({"call": call}));
    assert!(matches!(
        ask(&mut bob, leave()).await,
        Ok(Event::CallLeft(_))
    ));
    assert_eq!(
        left(&mut ann).await,
        (b.session, ParticipantLeftReason::Left)
    );
    assert_eq!(refused(&mut bob, leave()).await.0, "not_found");

    // Bob, out of the call, follows the channel to see it end (§9.8).
    let follow = cmd("subscribe", json!({"channels": [r.voice]}));
    assert!(ask(&mut bob, follow).await.is_ok());
    assert!(ask(&mut ann, leave()).await.is_ok());
    let ended = until(&mut bob, |e| match e {
        Event::CallEnded(e) => Some(e),
        _ => None,
    })
    .await;
    assert_eq!(ended.reason, CallEndReason::Empty);
    assert!(ended.duration.is_some(), "it was active");
}

#[tokio::test]
async fn joining_another_call_switches() {
    let r = room(CallHosting::mesh()).await;
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    let a = joined(&mut ann, join(&r.group, &r.voice)).await;
    joined(&mut bob, join(&r.group, &r.voice)).await;
    participant(&mut ann, ParticipantChange::Joined).await;
    let there = joined(&mut ann, join(&r.group, &r.lounge)).await;
    assert_ne!(there.call.id, a.call.id);
    assert_eq!(
        left(&mut bob).await,
        (a.session, ParticipantLeftReason::Switched)
    );
    // The same call again swaps the session in place.
    let again = joined(&mut ann, join(&r.group, &r.lounge)).await;
    assert_eq!(again.call.id, there.call.id);
    assert_eq!(again.call.participants.len(), 1);
    assert_ne!(again.session, there.session);
}

#[tokio::test]
async fn a_full_call_refuses_a_newcomer() {
    let mut hosting = CallHosting::mesh();
    hosting.limits.max_participants = 1;
    let r = room(hosting).await;
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    joined(&mut ann, join(&r.group, &r.voice)).await;
    assert_eq!(
        refused(&mut bob, join(&r.group, &r.voice)).await,
        ("call_full".to_owned(), 409)
    );
    // Its own participation is left out of the count: a rejoin is fine.
    joined(&mut ann, join(&r.group, &r.voice)).await;
    let text = r.p.create_channel(&r.group, "text");
    assert_eq!(
        refused(&mut bob, join(&r.group, &text)).await.0,
        "bad_request"
    );
}

#[tokio::test]
async fn a_dropped_connection_resumes_within_the_grace() {
    let r = room(CallHosting::mesh()).await;
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    let a = joined(&mut ann, join(&r.group, &r.voice)).await;
    let b = joined(&mut bob, join(&r.group, &r.voice)).await;
    drop(bob);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert!(r.p.is_suspended(&b.session));
    // A signal to a suspended participant is dropped, silently.
    let call = a.call.id.as_str();
    ann.send(ice(call, b.session.as_str())).await;

    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    let resume = cmd(
        "call.join",
        json!({"groupId": r.group, "channelId": r.voice, "resume": b.session}),
    );
    let back = joined(&mut bob, resume).await;
    assert_eq!(back.session, b.session, "the session is kept");
    let told = participant(&mut ann, ParticipantChange::Updated).await;
    assert!(told.resumed);
    assert!(!r.p.is_suspended(&b.session));
    let mine = participant(&mut bob, ParticipantChange::Updated).await;
    assert_eq!(mine.participant.session, b.session);
    tokio::time::sleep(GRACE * 2).await;
    assert_eq!(r.p.call_sessions(&a.call.id).len(), 2, "not ended");
    assert!(
        bob.quiet(Duration::from_millis(100)).await,
        "the lost signal stays lost"
    );
}

#[tokio::test]
async fn a_dropped_connection_ends_disconnected_after_the_grace() {
    let r = room(CallHosting::mesh()).await;
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    joined(&mut ann, join(&r.group, &r.voice)).await;
    let b = joined(&mut bob, join(&r.group, &r.voice)).await;
    drop(bob);
    assert_eq!(
        left(&mut ann).await,
        (b.session.clone(), ParticipantLeftReason::Disconnected)
    );
    // A resume naming the ended session is a new join.
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    let resume = cmd(
        "call.join",
        json!({"groupId": r.group, "channelId": r.voice, "resume": b.session}),
    );
    assert_ne!(joined(&mut bob, resume).await.session, b.session);
}

#[tokio::test]
async fn in_sfu_signals_to_the_unit_go_to_the_test() {
    let r = room(CallHosting::sfu()).await;
    let mut inbox = r.p.sfu_inbox();
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let a = joined(&mut ann, join(&r.group, &r.voice)).await;
    assert_eq!(a.call.topology, CallTopology::Sfu);
    let call = a.call.id.as_str();
    ann.send(ice(call, "sfu")).await;
    let got: SfuSignal = inbox.recv().await.unwrap();
    assert_eq!(
        (got.from, got.from_user),
        (a.session.clone(), r.ann.actor.clone())
    );

    let signal = got.signal.clone();
    assert!(r.p.signal_from_sfu(&a.call.id, &a.session, signal));
    let back = until(&mut ann, |e| match e {
        Event::CallSignal(s) => Some(s),
        _ => None,
    })
    .await;
    assert_eq!((back.from, back.from_user), (SignalPeer::Sfu, None));
    assert_eq!(session_of(&a, &r.ann.actor), a.session);
}
