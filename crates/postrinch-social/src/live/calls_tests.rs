//! Reading call events: which channel's call they change, and how.

use postrinch_ofscp::ofscp_core::Actor;
use postrinch_ofscp::ofscp_core::ws::{Body, Event};
use serde_json::{Value, json};

use super::*;

fn actor(s: &str) -> Actor {
    Actor::parse_canonical(s).unwrap()
}

fn id(s: &str) -> LocalId {
    LocalId::new(s).unwrap()
}

fn event(kind: &str, data: Value) -> Event {
    Event::decode(kind, data).expect("the event reads")
}

/// A participant as `call.json` gives one, muted.
fn jane() -> Value {
    json!({"session": "cps_1", "user": "jane@a.com", "role": "participant",
           "joinedAt": "2026-01-01T12:20:00Z", "muted": true, "deafened": false,
           "camera": false, "screen": false, "serverMuted": false,
           "serverDeafened": false})
}

fn jane_summarized() -> CallSummaryParticipant {
    CallSummaryParticipant {
        user: actor("jane@a.com"),
        muted: true,
        deafened: false,
        camera: false,
        screen: false,
    }
}

fn call(scope: Value) -> Value {
    let mut call = json!({"id": "call_1", "state": "active", "topology": "mesh",
        "startedBy": "jane@a.com", "startedAt": "2026-01-01T12:20:00Z",
        "limits": {"maxParticipants": 8, "maxVideoTracks": 4},
        "participants": [jane()], "metadata": []});
    let fields = call.as_object_mut().unwrap();
    for (k, v) in scope.as_object().unwrap() {
        fields.insert(k.clone(), v.clone());
    }
    call
}

const CHANNEL: &str = r#"{"kind": "channel", "groupId": "grp_1", "channelId": "chn_voice"}"#;

fn channel_scope() -> Value {
    serde_json::from_str(CHANNEL).unwrap()
}

fn of_channel(change: CallChange) -> Option<CallEvent> {
    Some(CallEvent {
        group: id("grp_1"),
        channel: id("chn_voice"),
        change,
    })
}

#[test]
fn a_channel_call_starting_names_the_call_its_starter_and_who_is_in_it() {
    let started = event("call.started", json!({"call": call(channel_scope())}));
    assert_eq!(
        CallEvent::of(started),
        of_channel(CallChange::Started {
            id: id("call_1"),
            by: actor("jane@a.com"),
            at: "2026-01-01T12:20:00Z".parse().unwrap(),
            participants: vec![jane_summarized()],
        })
    );
}

#[test]
fn joining_and_changing_media_are_both_joins_and_leaving_is_a_leave() {
    let scope = json!({"callId": "call_1", "groupId": "grp_1", "channelId": "chn_voice"});
    let with = |state: &str| {
        let mut data = scope.clone();
        data["state"] = json!(state);
        data["participant"] = jane();
        event("call.participant", data)
    };
    let joined = of_channel(CallChange::Joined {
        call: id("call_1"),
        who: jane_summarized(),
    });
    assert_eq!(CallEvent::of(with("joined")), joined);
    assert_eq!(CallEvent::of(with("updated")), joined);
    // The `updated` a resume sends (§9.3) restates who is in: a join too,
    // which replaces the participant kept rather than adding another.
    let mut resumed = scope.clone();
    resumed["state"] = json!("updated");
    resumed["participant"] = jane();
    resumed["resumed"] = json!(true);
    let Event::CallParticipant(read) = event("call.participant", resumed) else {
        unreachable!("a participant event")
    };
    assert!(read.resumed);
    assert_eq!(CallEvent::of(Event::CallParticipant(read)), joined);
    assert_eq!(
        CallEvent::of(with("left")),
        of_channel(CallChange::Left {
            call: id("call_1"),
            user: actor("jane@a.com"),
        })
    );
    // A change this version does not know changes nothing it keeps.
    assert_eq!(CallEvent::of(with("teleported")), None);
    // Nor does leaving as the call ends: its `call.ended` follows.
    let mut ending = scope.clone();
    ending["state"] = json!("left");
    ending["reason"] = json!("ended");
    ending["participant"] = jane();
    assert_eq!(CallEvent::of(event("call.participant", ending)), None);
}

#[test]
fn a_channel_call_ending_names_the_call() {
    let ended = event(
        "call.ended",
        json!({"callId": "call_1", "groupId": "grp_1", "channelId": "chn_voice",
               "endedAt": "2026-01-01T12:40:00Z", "reason": "empty"}),
    );
    assert_eq!(
        CallEvent::of(ended),
        of_channel(CallChange::Ended { call: id("call_1") })
    );
}

#[test]
fn a_direct_call_is_no_channels_call() {
    let dm = postrinch_ofscp::ofscp_core::dm_id(&actor("jane@a.com"), &actor("ada@b.com"));
    let direct = json!({"kind": "direct", "dmId": dm});
    let started = event("call.started", json!({"call": call(direct)}));
    assert_eq!(CallEvent::of(started), None);
    let ended = event(
        "call.ended",
        json!({"callId": "call_1", "endedAt": "2026-01-01T12:40:00Z", "reason": "missed"}),
    );
    assert_eq!(CallEvent::of(ended), None, "no channel named");
}

#[test]
fn other_events_are_no_call_events() {
    assert_eq!(CallEvent::of(event("ping", json!({}))), None);
}
