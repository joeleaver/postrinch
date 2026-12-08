//! Calls (§9) as re-ofscp (v31 and v32) answers them while it hosts none: a call
//! channel's summary is inactive, the call commands are refused
//! `bad_request` and the call routes are not found. And a call a test seeds,
//! told as §9.8 says.

use crate::common::{Ws, anonymous, user};
use ofscp_core::wire::CallState;
use ofscp_core::ws::{CallEndReason, Command, Event, ParticipantChange, Subscribe};
use postrinch_ofscp_fake::FakeProvider;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

fn command(make: fn(ofscp_core::ws::CallRef) -> Command) -> Command {
    make(serde_json::from_value(json!({"call": "call_1"})).unwrap())
}

#[tokio::test]
async fn a_call_channel_is_served_with_its_call_inactive() {
    let p = FakeProvider::start().await.unwrap();
    let alice = user(&p, "alice");
    let group = p.create_group(&alice.actor, "Team");
    let general = p.create_channel(&group, "general");
    let voice = p.create_call_channel(&group, "voice");
    let path = format!("/api/groups/{group}/channels");
    let r = alice.send(&p, Method::GET, &path, None).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.json);
    let listed = |id: &str| -> Value {
        let items = r.json["items"].as_array().unwrap();
        items.iter().find(|c| c["id"] == id).unwrap().clone()
    };
    assert_eq!(listed(voice.as_str())["type"], "call");
    assert_eq!(listed(voice.as_str())["call"], json!({"state": "inactive"}));
    assert!(listed(general.as_str()).get("call").is_none());
    assert!(listed(general.as_str()).get("callLimit").is_none());
    let r = alice
        .send(&p, Method::GET, &format!("{path}/{voice}"), None)
        .await;
    assert_eq!(r.json["call"], json!({"state": "inactive"}));
}

#[tokio::test]
async fn every_call_command_is_refused_as_a_bad_request() {
    let p = FakeProvider::start().await.unwrap();
    let alice = user(&p, "alice");
    let group = p.create_group(&alice.actor, "Team");
    let voice = p.create_call_channel(&group, "voice");
    let mut ws = Ws::signed_in(&p, &alice).await;
    let join = json!({"groupId": group, "channelId": voice, "muted": false});
    let update = json!({"call": "call_1", "muted": true});
    let signal = json!({"call": "call_1", "to": "cps_1", "kind": "ice",
                        "candidate": {"candidate": ""}});
    let commands = [
        Command::CallJoin(serde_json::from_value(join).unwrap()),
        command(Command::CallLeave),
        Command::CallUpdate(serde_json::from_value(update).unwrap()),
        Command::CallSignal(serde_json::from_value(signal).unwrap()),
        command(Command::CallDecline),
    ];
    for cmd in commands {
        let what = format!("{cmd:?}");
        let id = ws.send(cmd).await;
        let answer = ws.event().await;
        assert_eq!(
            answer.correlation_id.as_deref(),
            Some(id.as_str()),
            "{what}"
        );
        match answer.body {
            Event::Error(e) => {
                assert_eq!((e.code.as_str(), e.status), ("bad_request", 400), "{what}");
            }
            other => panic!("{what}: expected an error, got {other:?}"),
        }
    }
    // The connection is still usable.
    let ping = ws.send(Command::Ping(Default::default())).await;
    let pong = ws.event().await;
    assert_eq!(pong.correlation_id.as_deref(), Some(ping.as_str()));
    assert!(matches!(pong.body, Event::Pong(_)));
}

#[tokio::test]
async fn every_call_route_is_not_found() {
    let p = FakeProvider::start().await.unwrap();
    let alice = user(&p, "alice");
    let group = p.create_group(&alice.actor, "Team");
    let voice = p.create_call_channel(&group, "voice");
    let call = format!("/api/groups/{group}/channels/{voice}/call");
    let who = alice.actor.to_string();
    let routes = [
        (Method::GET, call.clone(), None),
        (
            Method::GET,
            "/api/dms/dm_0123456789abcdef/call".to_owned(),
            None,
        ),
        (
            Method::PATCH,
            format!("{call}/participants/{who}"),
            Some(json!({"serverMuted": true})),
        ),
        (Method::DELETE, format!("{call}/participants/{who}"), None),
        (
            Method::POST,
            format!("{call}/participants/{who}/move"),
            Some(json!({"channelId": voice})),
        ),
        (Method::POST, format!("{call}/end"), None),
    ];
    for (method, path, body) in routes {
        let signed = alice.send(&p, method.clone(), &path, body.as_ref()).await;
        assert_eq!(
            signed.status,
            StatusCode::NOT_FOUND,
            "{method} {path} signed"
        );
        let unsigned = anonymous(&p, method.clone(), &path, body.as_ref()).await;
        assert_eq!(unsigned.status, StatusCode::NOT_FOUND, "{method} {path}");
    }
}

#[tokio::test]
async fn a_seeded_call_is_summarized_and_told() {
    let p = FakeProvider::start().await.unwrap();
    let alice = user(&p, "alice");
    let bob = p.add_user("bob", "a-password-for-bob");
    let group = p.create_group(&alice.actor, "Team");
    p.add_member(&group, &bob, "member");
    let voice = p.create_call_channel(&group, "voice");
    let mut ws = Ws::signed_in(&p, &alice).await;
    ws.send(Command::Subscribe(Subscribe {
        channels: vec![voice.clone()],
        include: None,
        since: None,
    }))
    .await;
    assert!(matches!(ws.event().await.body, Event::Subscribed(_)));
    let path = format!("/api/groups/{group}/channels/{voice}");

    p.start_call(&alice.actor, &group, &voice);
    let Event::CallStarted(started) = ws.event().await.body else {
        panic!("call.started");
    };
    assert_eq!(started.call.started_by, alice.actor);
    assert_eq!(started.call.participants.len(), 1);
    let summary = alice.send(&p, Method::GET, &path, None).await.json["call"].clone();
    assert_eq!(summary["state"], "active");
    assert_eq!(summary["id"], started.call.id.as_str());
    assert_eq!(summary["participants"][0]["user"], alice.actor.to_string());

    p.join_call(&bob, &group, &voice);
    let Event::CallParticipant(joined) = ws.event().await.body else {
        panic!("call.participant");
    };
    assert_eq!(
        (joined.state, joined.participant.user),
        (ParticipantChange::Joined, bob.clone())
    );
    // One already in it is told as it stands.
    p.join_call(&bob, &group, &voice);
    let Event::CallParticipant(again) = ws.event().await.body else {
        panic!("call.participant");
    };
    assert_eq!(again.state, ParticipantChange::Updated);
    p.leave_call(&bob, &group, &voice);
    let Event::CallParticipant(left) = ws.event().await.body else {
        panic!("call.participant");
    };
    assert_eq!(left.state, ParticipantChange::Left);
    p.leave_call(&alice.actor, &group, &voice);
    assert!(matches!(ws.event().await.body, Event::CallParticipant(_)));
    let Event::CallEnded(ended) = ws.event().await.body else {
        panic!("call.ended");
    };
    assert_eq!(
        (ended.call_id, ended.reason),
        (started.call.id, CallEndReason::Empty)
    );
    let summary = alice.send(&p, Method::GET, &path, None).await.json["call"].clone();
    assert_eq!(summary, json!({"state": "inactive"}));
    assert_eq!(started.call.state, CallState::Active);
}
