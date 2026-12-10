use serde_json::{Value, json};

use super::*;

const DM: &str = "dm_0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn party(session: &str, user: &str, role: &str) -> Value {
    json!({"session": session, "user": user, "role": role,
           "joinedAt": "2026-12-07T16:00:00Z", "muted": false, "deafened": false,
           "camera": false, "screen": false, "serverMuted": false,
           "serverDeafened": false})
}

fn ringing() -> Call {
    serde_json::from_value(json!({
        "id": "call_9", "kind": "direct", "dmId": DM,
        "state": "ringing", "topology": "mesh", "video": true,
        "startedBy": "bob@b.test", "startedAt": "2026-12-07T16:00:00Z",
        "limits": {"maxParticipants": 2, "maxVideoTracks": 2},
        "participants": [party("cps_bob", "bob@b.test", "caller")],
    }))
    .unwrap()
}

fn host() -> Authority {
    Authority::canonicalize("a.test").unwrap()
}

fn ann() -> Actor {
    crate::parse_actor("ann@a.test").unwrap()
}

#[test]
fn a_ringing_direct_call_is_a_ring() {
    let ring = IncomingCall::of(&host(), &ringing()).expect("it rings");
    assert_eq!(ring.call, "call_9");
    assert_eq!(ring.caller, "bob@b.test");
    assert_eq!(ring.host, "a.test");
    assert!(ring.video);
    let mut active = ringing();
    active.state = CallState::Active;
    assert_eq!(IncomingCall::of(&host(), &active), None);
}

fn event(kind: &str, data: Value) -> Event {
    <Event as postrinch_ofscp::ofscp_core::ws::Body>::decode(kind, data).unwrap()
}

#[test]
fn the_callee_joining_answers_the_ring() {
    let joined = event(
        "call.participant",
        json!({"callId": "call_9", "dmId": DM,
               "state": "joined", "participant": party("cps_ann", "ann@a.test", "callee")}),
    );
    assert_eq!(
        ring_stopped(&joined, &ann()),
        Some(("call_9".into(), RingEnd::Answered))
    );
    let someone_else = crate::parse_actor("cyd@a.test").unwrap();
    assert_eq!(ring_stopped(&joined, &someone_else), None);
}

#[test]
fn a_ring_ends_as_the_call_ended() {
    for (reason, end) in [
        ("declined", RingEnd::Declined),
        ("cancelled", RingEnd::Cancelled),
        ("missed", RingEnd::Missed),
        ("left", RingEnd::Gone),
    ] {
        let ended = event(
            "call.ended",
            json!({"callId": "call_9", "dmId": DM,
                   "endedAt": "2026-12-07T16:01:00Z", "reason": reason}),
        );
        assert_eq!(
            ring_stopped(&ended, &ann()),
            Some(("call_9".into(), end)),
            "{reason}"
        );
    }
    let channel = event(
        "call.ended",
        json!({"callId": "call_9", "groupId": "g", "channelId": "c",
               "endedAt": "2026-12-07T16:01:00Z", "reason": "empty"}),
    );
    assert_eq!(ring_stopped(&channel, &ann()), None);
}

#[test]
fn the_lower_ref_gives_way() {
    assert!(yields_to_ring("ann@a.test", "bob@b.test"));
    assert!(!yields_to_ring("bob@b.test", "ann@a.test"));
    // Canonical refs: the domain's case does not count.
    assert!(yields_to_ring("ann@A.TEST", "bob@b.test"));
}

#[test]
fn rings_are_held_once_and_stop_once() {
    let rings = Rings::default();
    let ring = IncomingCall::of(&host(), &ringing()).unwrap();
    assert!(rings.rang("ann@a.test", ring.clone()));
    assert!(
        !rings.rang("ann@a.test", ring.clone()),
        "a replayed ring is not new"
    );
    assert_eq!(rings.of("ann@a.test"), std::slice::from_ref(&ring));
    assert_eq!(rings.stopped("ann@a.test", "call_9"), Some(ring.clone()));
    assert_eq!(rings.stopped("ann@a.test", "call_9"), None);
    rings.rang("ann@a.test", ring.clone());
    assert_eq!(rings.forget("ann@a.test"), [ring]);
    assert!(rings.of("ann@a.test").is_empty());
}
