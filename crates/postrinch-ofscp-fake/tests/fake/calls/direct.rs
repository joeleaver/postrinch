//! Hosted direct calls (§9.7): the ring, answered, declined, cancelled and
//! missed, and the ring again on a connection that signs in mid-ring.

use ofscp_core::DmId;
use ofscp_core::wire::{CallRole, CallState, CallsCapabilities};
use ofscp_core::ws::{CallEndReason, CallEnded, Command, Event, ParticipantChange};
use postrinch_ofscp_fake::CallHosting;
use reqwest::{Method, StatusCode};
use serde_json::json;

use super::kit::{ask, cmd, joined, participant, refused, room, until};
use crate::common::{User, Ws};

fn ring(dm: &DmId, to: &User) -> Command {
    cmd(
        "call.join",
        json!({"dmId": dm, "to": to.actor, "video": true}),
    )
}

async fn rung(ws: &mut Ws) -> ofscp_core::wire::Call {
    until(ws, |e| match e {
        Event::CallRing(r) => Some(r.call),
        _ => None,
    })
    .await
}

async fn ended(ws: &mut Ws) -> CallEnded {
    until(ws, |e| match e {
        Event::CallEnded(e) => Some(e),
        _ => None,
    })
    .await
}

#[tokio::test]
async fn a_ring_answered_becomes_active() {
    let r = room(CallHosting::mesh()).await;
    let dm = DmId::derive(&r.ann.actor, &r.bob.actor);
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    let mine = joined(&mut ann, ring(&dm, &r.bob)).await;
    assert_eq!(mine.call.state, CallState::Ringing);
    assert_eq!(mine.call.video, Some(true));
    assert_eq!(mine.call.participants[0].role, CallRole::Caller);
    let rang = rung(&mut bob).await;
    assert_eq!(rang.id, mine.call.id);
    // A device that signs in while it rings rings too.
    let mut phone = Ws::signed_in(&r.p, &r.bob).await;
    assert_eq!(rung(&mut phone).await.id, mine.call.id);
    // The snapshot is for its two parties only.
    let path = format!("/api/dms/{dm}/call");
    let read = r.bob.send(&r.p, Method::GET, &path, None).await;
    assert_eq!(
        (read.status, &read.json["state"]),
        (StatusCode::OK, &json!("ringing"))
    );

    let answer = cmd("call.join", json!({"dmId": dm}));
    let theirs = joined(&mut bob, answer).await;
    assert_eq!(theirs.call.state, CallState::Active);
    let told = participant(&mut ann, ParticipantChange::Joined).await;
    assert_eq!(told.participant.role, CallRole::Callee);
    // The other device sees the answer, and stops ringing.
    let seen = participant(&mut phone, ParticipantChange::Joined).await;
    assert_eq!(seen.participant.user, r.bob.actor);

    // Either party leaving ends it `left`.
    let leave = cmd("call.leave", json!({"call": mine.call.id}));
    assert!(ask(&mut bob, leave).await.is_ok());
    let end = ended(&mut ann).await;
    assert_eq!(
        (end.reason, end.ended_by),
        (CallEndReason::Left, Some(r.bob.actor.clone()))
    );
    assert!(end.duration.is_some());
}

#[tokio::test]
async fn a_declined_ring_ends_declined() {
    let r = room(CallHosting::mesh()).await;
    let dm = DmId::derive(&r.ann.actor, &r.bob.actor);
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    let mine = joined(&mut ann, ring(&dm, &r.bob)).await;
    rung(&mut bob).await;
    let decline = || cmd("call.decline", json!({"call": mine.call.id}));
    // Only the callee may decline.
    assert_eq!(refused(&mut ann, decline()).await.0, "not_found");
    assert!(matches!(
        ask(&mut bob, decline()).await,
        Ok(Event::CallDeclined(_))
    ));
    let end = ended(&mut ann).await;
    assert_eq!(end.reason, CallEndReason::Declined);
    assert_eq!(end.ended_by.as_ref(), Some(&r.bob.actor));
    assert_eq!(end.duration, None, "never active");
}

#[tokio::test]
async fn a_ring_the_caller_leaves_is_cancelled() {
    let r = room(CallHosting::mesh()).await;
    let dm = DmId::derive(&r.ann.actor, &r.bob.actor);
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    let mine = joined(&mut ann, ring(&dm, &r.bob)).await;
    rung(&mut bob).await;
    let leave = cmd("call.leave", json!({"call": mine.call.id}));
    assert!(ask(&mut ann, leave).await.is_ok());
    assert_eq!(ended(&mut bob).await.reason, CallEndReason::Cancelled);
}

#[tokio::test]
async fn a_ring_no_one_answers_is_missed() {
    let r = room(CallHosting::mesh()).await;
    let dm = DmId::derive(&r.ann.actor, &r.bob.actor);
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    joined(&mut ann, ring(&dm, &r.bob)).await;
    rung(&mut bob).await;
    // Within the one-second ring and the wait.
    assert_eq!(ended(&mut bob).await.reason, CallEndReason::Missed);
    let path = format!("/api/dms/{dm}/call");
    let read = r.bob.send(&r.p, Method::GET, &path, None).await;
    assert_eq!(read.status, StatusCode::NOT_FOUND, "gone");
}

#[tokio::test]
async fn a_ring_for_someone_else_is_not_found() {
    let r = room(CallHosting::mesh()).await;
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    // The dmId does not derive from the caller and `to`.
    let wrong = DmId::derive(&r.bob.actor, &r.p.add_user("cyd", "secret"));
    assert_eq!(refused(&mut ann, ring(&wrong, &r.bob)).await.0, "not_found");
    // A host without direct calls answers as for a DM it does not hold
    // (§9.1).
    let mut hosting = CallHosting::mesh();
    hosting.direct_calls = false;
    r.p.host_calls(hosting);
    let d = r
        .ann
        .send(&r.p, Method::GET, "/.well-known/ofscp-provider", None)
        .await;
    let caps: CallsCapabilities =
        serde_json::from_value(d.json["capabilities"]["calls"].clone()).unwrap();
    assert_eq!((caps.direct_calls, caps.ring_seconds), (Some(false), None));
    let dm = DmId::derive(&r.ann.actor, &r.bob.actor);
    assert_eq!(refused(&mut ann, ring(&dm, &r.bob)).await.0, "not_found");
}
