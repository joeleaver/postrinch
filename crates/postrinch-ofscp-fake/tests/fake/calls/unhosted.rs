//! Calls (§9) as re-ofscp (v31 and v32) answers them while it hosts none: a call
//! channel's summary is inactive, the call commands are refused
//! `bad_request` and the call routes are not found. A call a test seeds is
//! covered beside the fake's call code (`src/calls/seeded_tests.rs`).

use crate::common::{Ws, anonymous, user};
use ofscp_core::ws::{Command, Event};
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
