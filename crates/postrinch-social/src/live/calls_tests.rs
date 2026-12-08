//! Reading call events (§9.8) as changes to a call channel's call.

use postrinch_ofscp::ofscp_core::Actor;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::*;

const AT: &str = "2026-01-01T12:20:00Z";

/// A conversation id (§2.2): `dm_` and 64 hex digits.
const DM: &str = "dm_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn read<T: DeserializeOwned>(data: Value) -> T {
    serde_json::from_value(data).expect("the sample reads")
}

fn actor(s: &str) -> Actor {
    Actor::parse_canonical(s).unwrap()
}

/// A CallParticipant (§9.2) of `user`, with its camera on.
fn participant(user: &str) -> Value {
    json!({"session": "cps_1", "user": user, "role": "participant", "joinedAt": AT,
           "muted": false, "deafened": false, "camera": true, "screen": false,
           "serverMuted": false, "serverDeafened": false})
}

fn summary_participant(user: &str) -> CallSummaryParticipant {
    CallSummaryParticipant {
        user: actor(user),
        muted: false,
        deafened: false,
        camera: true,
        screen: false,
    }
}

/// A Call (§9.2) begun by `jane@a.com`: in channel `chn_voice`, or in a
/// conversation.
fn call(direct: bool) -> Value {
    let mut call = json!({"id": "call_1", "kind": "channel", "groupId": "grp_1",
        "channelId": "chn_voice", "state": "active", "topology": "sfu",
        "startedBy": "jane@a.com", "startedAt": AT,
        "limits": {"maxParticipants": 25, "maxVideoTracks": 9},
        "participants": [participant("jane@a.com")]});
    if direct {
        let call = call.as_object_mut().unwrap();
        call.remove("groupId");
        call.remove("channelId");
        call.insert("kind".into(), json!("direct"));
        call.insert("dmId".into(), json!(DM));
        call.insert("state".into(), json!("ringing"));
    }
    call
}

#[test]
fn a_channel_call_starting_reads() {
    let event = CallEvent::started(read(json!({"call": call(false)}))).unwrap();
    assert_eq!(event.group.as_str(), "grp_1");
    assert_eq!(event.channel.as_str(), "chn_voice");
    assert_eq!(
        event.change,
        CallChange::Started {
            id: LocalId::new("call_1").unwrap(),
            by: actor("jane@a.com"),
            at: json!(AT),
            participants: vec![summary_participant("jane@a.com")],
        }
    );
}

#[test]
fn a_participant_joining_changing_and_leaving_reads() {
    let event = |state: &str| {
        let mut data = json!({"callId": "call_1", "groupId": "grp_1",
            "channelId": "chn_voice", "state": state, "participant": participant("bob@b.com")});
        if state == "left" {
            data["reason"] = json!("left");
        }
        CallEvent::participant(read(data)).map(|e| e.change)
    };
    let call = LocalId::new("call_1").unwrap();
    let joined = CallChange::Joined {
        call: call.clone(),
        participant: summary_participant("bob@b.com"),
    };
    assert_eq!(event("joined"), Some(joined.clone()));
    assert_eq!(event("updated"), Some(joined));
    let left = CallChange::Left {
        call,
        user: actor("bob@b.com"),
    };
    assert_eq!(event("left"), Some(left));
    // A change a later version adds says nothing this one keeps.
    assert_eq!(event("dancing"), None);
}

#[test]
fn a_call_ending_reads() {
    let data = json!({"callId": "call_1", "groupId": "grp_1", "channelId": "chn_voice",
                      "endedAt": "2026-01-01T12:40:00Z", "reason": "empty", "duration": 1200});
    let event = CallEvent::ended(read(data)).unwrap();
    assert_eq!(event.channel.as_str(), "chn_voice");
    assert_eq!(
        event.change,
        CallChange::Ended {
            call: LocalId::new("call_1").unwrap()
        }
    );
}

#[test]
fn a_direct_calls_events_are_not_followed() {
    assert_eq!(CallEvent::started(read(json!({"call": call(true)}))), None);
    let dm = DM;
    let joined = json!({"callId": "call_1", "dmId": dm, "state": "joined",
                        "participant": participant("bob@b.com")});
    assert_eq!(CallEvent::participant(read(joined)), None);
    let ended = json!({"callId": "call_1", "dmId": dm, "endedAt": AT, "reason": "missed"});
    assert_eq!(CallEvent::ended(read(ended)), None);
}
