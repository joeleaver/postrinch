use serde_json::{Value, json};

use super::*;

fn participant(session: &str, user: &str) -> Value {
    json!({"session": session, "user": user, "role": "participant",
           "joinedAt": "2026-12-07T16:00:00Z",
           "muted": false, "deafened": false, "camera": false, "screen": false,
           "serverMuted": false, "serverDeafened": false})
}

fn call(id: &str, participants: Vec<Value>) -> Call {
    serde_json::from_value(json!({
        "id": id, "kind": "channel", "groupId": "g1", "channelId": "c1",
        "state": "active", "topology": "mesh", "startedBy": "bob@b.test",
        "startedAt": "2026-12-07T16:00:00Z",
        "limits": {"maxParticipants": 8, "maxVideoTracks": 4},
        "participants": participants,
    }))
    .unwrap()
}

fn joined(id: &str, session: &str) -> CallSession {
    let call = call(id, vec![participant(session, "ann@a.test")]);
    serde_json::from_value(json!({"call": call, "session": session, "iceServers": []})).unwrap()
}

/// Checks `rule` as Ann holding `cps_ann` in `call_1`, in a channel's call
/// or (`direct`) a direct one.
fn as_ann<T>(direct: bool, rule: impl FnOnce(&Held<'_>) -> T) -> T {
    let call = LocalId::new("call_1").unwrap();
    let session = SessionId::new("cps_ann").unwrap();
    let user: Actor = serde_json::from_value(json!("ann@a.test")).unwrap();
    rule(&Held {
        call: &call,
        session: &session,
        user: &user,
        direct,
    })
}

fn bob() -> Value {
    participant("cps_bob", "bob@b.test")
}

#[test]
fn a_call_that_holds_the_session_is_resumed() {
    let going = call("call_1", vec![participant("cps_ann", "ann@a.test"), bob()]);
    for direct in [false, true] {
        assert_eq!(as_ann(direct, |h| before(Some(&going), h)), Before::Resume);
    }
}

#[test]
fn no_call_or_another_is_the_call_ended() {
    let another = call("call_2", vec![participant("cps_ann", "ann@a.test")]);
    for direct in [false, true] {
        let ended = Before::End(NotBack::CallEnded);
        assert_eq!(as_ann(direct, |h| before(None, h)), ended);
        let ended = Before::End(NotBack::CallEnded);
        assert_eq!(as_ann(direct, |h| before(Some(&another), h)), ended);
    }
}

#[test]
fn the_user_under_another_session_went_on_elsewhere() {
    let going = call(
        "call_1",
        vec![participant("cps_phone", "ann@a.test"), bob()],
    );
    for direct in [false, true] {
        let elsewhere = Before::End(NotBack::Elsewhere);
        assert_eq!(as_ann(direct, |h| before(Some(&going), h)), elsewhere);
    }
}

#[test]
fn a_call_going_on_without_the_user_is_not_rejoined() {
    let going = call("call_1", vec![bob()]);
    assert_eq!(
        as_ann(false, |h| before(Some(&going), h)),
        Before::End(NotBack::Out)
    );
}

#[test]
fn a_join_that_came_to_another_call_is_left() {
    for direct in [false, true] {
        let after = as_ann(direct, |h| after(&joined("call_2", "cps_ann"), h));
        assert_eq!(after, After::Leave(NotBack::CallEnded));
    }
}

#[test]
fn the_held_session_is_back_kept() {
    for direct in [false, true] {
        let after = as_ann(direct, |h| after(&joined("call_1", "cps_ann"), h));
        assert_eq!(after, After::Back { kept: true });
    }
}

#[test]
fn a_new_session_stays_only_in_a_direct_call() {
    let channel = as_ann(false, |h| after(&joined("call_1", "cps_new"), h));
    assert_eq!(channel, After::Leave(NotBack::Out));
    let direct = as_ann(true, |h| after(&joined("call_1", "cps_new"), h));
    assert_eq!(direct, After::Back { kept: false });
}
