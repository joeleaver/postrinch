//! Moderating a hosted channel call over REST (§9.6): server mute,
//! remove, move and end, and who may.

use ofscp_core::wire::CallState;
use ofscp_core::ws::{CallEndReason, Event, ParticipantChange, ParticipantLeftReason};
use postrinch_ofscp_fake::CallHosting;
use reqwest::{Method, StatusCode};
use serde_json::json;

use super::kit::{join, joined, left, participant, room, until};
use crate::common::{Ws, user};

#[tokio::test]
async fn a_moderator_mutes_removes_moves_and_ends() {
    let r = room(CallHosting::mesh()).await;
    let mut ann = Ws::signed_in(&r.p, &r.ann).await;
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    let a = joined(&mut ann, join(&r.group, &r.voice)).await;
    let b = joined(&mut bob, join(&r.group, &r.voice)).await;
    let call = format!("/api/groups/{}/channels/{}/call", r.group, r.voice);
    let bob_at = format!("{call}/participants/{}", r.bob.actor);

    let mute = json!({"serverMuted": true});
    let done = r.ann.send(&r.p, Method::PATCH, &bob_at, Some(&mute)).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.json);
    assert_eq!(done.json["serverMuted"], true);
    let told = participant(&mut bob, ParticipantChange::Updated).await;
    assert_eq!(told.by.as_ref(), Some(&r.ann.actor));
    assert!(told.participant.server_muted);

    // Bob is a member: no `moderate`, so no muting ann (who is the owner).
    let ann_at = format!("{call}/participants/{}", r.ann.actor);
    let tried = r.bob.send(&r.p, Method::PATCH, &ann_at, Some(&mute)).await;
    assert_eq!(tried.status, StatusCode::FORBIDDEN);

    // Moved: a new session in the lounge's call, on the same connection.
    let to = json!({"channelId": r.lounge});
    let moved = r
        .ann
        .send(&r.p, Method::POST, &format!("{bob_at}/move"), Some(&to))
        .await;
    assert_eq!(moved.status, StatusCode::OK, "{}", moved.json);
    assert_eq!(moved.json["serverMuted"], false, "server flags stay behind");
    let (gone, reason) = left(&mut ann).await;
    assert_eq!(
        (gone, reason),
        (b.session.clone(), ParticipantLeftReason::Moved)
    );
    let session = until(&mut bob, |e| match e {
        Event::CallMoved(s) => Some(s),
        _ => None,
    })
    .await;
    assert_eq!(session.call.state, CallState::Active);
    assert_eq!(session.call.participants[0].user, r.bob.actor);

    // Removed from there; then ann ends her own call.
    let lounge = format!("/api/groups/{}/channels/{}/call", r.group, r.lounge);
    let bob_there = format!("{lounge}/participants/{}", r.bob.actor);
    let out = r.ann.send(&r.p, Method::DELETE, &bob_there, None).await;
    assert_eq!(out.status, StatusCode::NO_CONTENT);
    let (_, reason) = left(&mut bob).await;
    assert_eq!(reason, ParticipantLeftReason::Removed);
    let none = r.ann.send(&r.p, Method::DELETE, &bob_there, None).await;
    assert_eq!(none.status, StatusCode::NOT_FOUND, "no call there now");

    let end = r
        .ann
        .send(&r.p, Method::POST, &format!("{call}/end"), None)
        .await;
    assert_eq!(end.status, StatusCode::NO_CONTENT);
    let (_, reason) = left(&mut ann).await;
    assert_eq!(reason, ParticipantLeftReason::Ended);
    let ended = until(&mut ann, |e| match e {
        Event::CallEnded(e) => Some(e),
        _ => None,
    })
    .await;
    assert_eq!(
        (ended.reason, ended.ended_by),
        (CallEndReason::Ended, Some(r.ann.actor.clone()))
    );
    assert!(r.p.call_sessions(&a.call.id).is_empty());
}

#[tokio::test]
async fn a_call_permission_lets_a_member_moderate_within_the_subset_rule() {
    let r = room(CallHosting::mesh()).await;
    let cy = user(&r.p, "cyd");
    r.p.add_member(&r.group, &cy.actor, "member");
    r.p.configure_group(&r.group, |g| {
        g.permissions
            .other
            .insert("call:mute".to_owned(), vec!["member".to_owned()]);
    });
    let mut bob = Ws::signed_in(&r.p, &r.bob).await;
    let mut cy_ws = Ws::signed_in(&r.p, &cy).await;
    joined(&mut bob, join(&r.group, &r.voice)).await;
    joined(&mut cy_ws, join(&r.group, &r.voice)).await;
    let call = format!("/api/groups/{}/channels/{}/call", r.group, r.voice);
    let cy_at = format!("{call}/participants/{}", cy.actor);
    // A body setting neither flag is malformed (§9.6), never a `200`
    // for one who may not moderate.
    let empty = json!({});
    let tried = r.bob.send(&r.p, Method::PATCH, &cy_at, Some(&empty)).await;
    assert_eq!(tried.status, StatusCode::BAD_REQUEST, "{}", tried.json);
    let mute = json!({"serverMuted": true});
    let done = r.bob.send(&r.p, Method::PATCH, &cy_at, Some(&mute)).await;
    assert_eq!(done.status, StatusCode::OK, "{}", done.json);
    // call:deafen falls back to `moderate`, which a member lacks.
    let deafen = json!({"serverDeafened": true});
    let tried = r.bob.send(&r.p, Method::PATCH, &cy_at, Some(&deafen)).await;
    assert_eq!(tried.status, StatusCode::FORBIDDEN);
    // Ann is not in the call.
    let ann_at = format!("{call}/participants/{}", r.ann.actor);
    let absent = r.bob.send(&r.p, Method::PATCH, &ann_at, Some(&mute)).await;
    assert_eq!(absent.status, StatusCode::NOT_FOUND);
}
