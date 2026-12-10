use serde_json::{Value, json};

use super::*;

fn participant(session: &str, user: &str, at: &str) -> Value {
    json!({"session": session, "user": user, "role": "participant", "joinedAt": at,
           "muted": false, "deafened": false, "camera": false, "screen": false,
           "serverMuted": false, "serverDeafened": false})
}

fn call(participants: Vec<Value>) -> Call {
    serde_json::from_value(json!({
        "id": "call_1", "kind": "channel", "groupId": "g1", "channelId": "c1",
        "state": "active", "topology": "mesh", "startedBy": "ann@a.test",
        "startedAt": "2026-12-07T16:00:00Z",
        "limits": {"maxParticipants": 8, "maxVideoTracks": 4},
        "participants": participants,
    }))
    .unwrap()
}

/// Ann's participation in a call she is in alone.
fn model() -> Model {
    Model {
        call: call(vec![participant(
            "cps_ann",
            "ann@a.test",
            "2026-12-07T16:00:00Z",
        )]),
        session: SessionId::new("cps_ann").unwrap(),
        connection: 1,
        answered: 0,
    }
}

fn event(extra: Value) -> CallParticipantEvent {
    let mut body = json!({"callId": "call_1", "groupId": "g1", "channelId": "c1"});
    body.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    serde_json::from_value(body).unwrap()
}

fn bob() -> Value {
    participant("cps_bob", "bob@a.test", "2026-12-07T16:01:00Z")
}

fn users(model: &Model) -> Vec<String> {
    model
        .call
        .participants
        .iter()
        .map(|p| p.user.to_string())
        .collect()
}

#[test]
fn someone_joining_is_told_and_held() {
    let mut m = model();
    let step = m.participant(event(json!({"state": "joined", "participant": bob()})));
    assert!(matches!(step, Step::Tell(CallNews::Joined(p)) if p.user.to_string() == "bob@a.test"));
    assert_eq!(users(&m), ["ann@a.test", "bob@a.test"]);
}

#[test]
fn the_echo_of_ones_own_join_is_not_news() {
    let mut m = model();
    let me = participant("cps_ann", "ann@a.test", "2026-12-07T16:00:00Z");
    let step = m.participant(event(json!({"state": "joined", "participant": me})));
    assert_eq!(step, Step::Nothing);
    assert_eq!(users(&m), ["ann@a.test"]);
}

#[test]
fn an_answer_makes_a_ringing_call_active() {
    let mut m = model();
    m.call.state = CallState::Ringing;
    m.participant(event(json!({"state": "joined", "participant": bob()})));
    assert_eq!(m.call.state, CallState::Active);
}

#[test]
fn an_update_replaces_the_participant_and_says_who_did_it() {
    let mut m = model();
    let mut me = participant("cps_ann", "ann@a.test", "2026-12-07T16:00:00Z");
    me["muted"] = json!(true);
    me["serverMuted"] = json!(true);
    let step = m.participant(event(
        json!({"state": "updated", "participant": me, "by": "mod@a.test"}),
    ));
    let Step::Tell(CallNews::Updated {
        participant,
        by,
        resumed,
    }) = step
    else {
        panic!("an update is news: {step:?}");
    };
    assert!(participant.server_muted);
    assert_eq!(by.unwrap().to_string(), "mod@a.test");
    assert!(!resumed);
    assert!(m.me().unwrap().muted);
}

#[test]
fn an_update_of_someone_not_held_is_taken_as_it_stands() {
    let mut m = model();
    let step = m.participant(event(json!({"state": "updated", "participant": bob(),
                                          "resumed": true})));
    assert!(matches!(
        step,
        Step::Tell(CallNews::Updated { resumed: true, .. })
    ));
    assert_eq!(users(&m), ["ann@a.test", "bob@a.test"]);
}

#[test]
fn participants_are_held_in_joined_order() {
    let mut m = model();
    let early = participant("cps_cyd", "cyd@a.test", "2026-12-07T15:59:00Z");
    m.participant(event(json!({"state": "joined", "participant": bob()})));
    m.participant(event(json!({"state": "updated", "participant": early})));
    assert_eq!(users(&m), ["cyd@a.test", "ann@a.test", "bob@a.test"]);
}

#[test]
fn someone_leaving_is_told_with_the_reason() {
    let mut m = model();
    m.participant(event(json!({"state": "joined", "participant": bob()})));
    let step = m.participant(event(json!({"state": "left", "participant": bob(),
        "reason": "moved", "by": "mod@a.test", "movedTo": "c2"})));
    let Step::Tell(CallNews::Left {
        reason, moved_to, ..
    }) = step
    else {
        panic!("a leaving is news: {step:?}");
    };
    assert_eq!(reason, ParticipantLeftReason::Moved);
    assert_eq!(moved_to.as_deref(), Some("c2"));
    assert_eq!(users(&m), ["ann@a.test"]);
}

#[test]
fn someone_not_held_leaving_is_not_news() {
    let mut m = model();
    let step = m.participant(event(json!({"state": "left", "participant": bob(),
                                          "reason": "left"})));
    assert_eq!(step, Step::Nothing);
}

#[test]
fn being_removed_ends_the_participation() {
    let mut m = model();
    let me = participant("cps_ann", "ann@a.test", "2026-12-07T16:00:00Z");
    let step = m.participant(event(json!({"state": "left", "participant": me,
        "reason": "removed", "by": "mod@a.test"})));
    let Step::Over(CallEnd::Left { reason, by }) = step else {
        panic!("removal ends it: {step:?}");
    };
    assert_eq!(reason, ParticipantLeftReason::Removed);
    assert_eq!(by.unwrap().to_string(), "mod@a.test");
}

#[test]
fn being_moved_waits_for_the_move() {
    let mut m = model();
    let me = participant("cps_ann", "ann@a.test", "2026-12-07T16:00:00Z");
    let step = m.participant(event(json!({"state": "left", "participant": me,
        "reason": "moved", "movedTo": "c2"})));
    assert_eq!(step, Step::Moving);
}

#[test]
fn the_call_ending_around_one_waits_for_its_end() {
    let mut m = model();
    let me = participant("cps_ann", "ann@a.test", "2026-12-07T16:00:00Z");
    let step = m.participant(event(json!({"state": "left", "participant": me,
        "reason": "ended"})));
    assert_eq!(step, Step::Nothing);
}

#[test]
fn events_of_another_call_are_not_this_ones() {
    let mut m = model();
    let mut other = event(json!({"state": "joined", "participant": bob()}));
    other.call_id = postrinch_ofscp::ofscp_core::LocalId::new("call_2").unwrap();
    assert_eq!(m.participant(other), Step::Nothing);
    assert_eq!(users(&m), ["ann@a.test"]);
}

#[test]
fn the_call_ending_ends_the_participation() {
    let m = model();
    let ended: CallEnded = serde_json::from_value(json!({"callId": "call_1",
        "groupId": "g1", "channelId": "c1", "endedAt": "2026-12-07T16:05:00Z",
        "reason": "ended", "endedBy": "mod@a.test", "duration": 300}))
    .unwrap();
    let step = m.ended(ended.clone());
    assert_eq!(
        step,
        Step::Over(CallEnd::Ended {
            reason: CallEndReason::Ended,
            by: ended.ended_by.clone(),
            duration: Some(300),
        })
    );
    let mut elsewhere = ended;
    elsewhere.call_id = postrinch_ofscp::ofscp_core::LocalId::new("call_2").unwrap();
    assert_eq!(m.ended(elsewhere), Step::Nothing);
}

#[test]
fn ones_own_update_is_kept_and_anothers_is_not_taken_for_it() {
    let mut m = model();
    let mut me: CallParticipant =
        serde_json::from_value(participant("cps_ann", "ann@a.test", "2026-12-07T16:00:00Z"))
            .unwrap();
    me.camera = true;
    m.own(me, on(1, Some(1)));
    assert!(m.me().unwrap().camera);
    let other: CallParticipant = serde_json::from_value(bob()).unwrap();
    m.own(other, on(1, Some(2)));
    assert_eq!(users(&m), ["ann@a.test"]);
}

#[test]
fn a_late_update_answer_keeps_the_moderator_s_mute() {
    let mut m = model();
    let answered: CallParticipant =
        serde_json::from_value(participant("cps_ann", "ann@a.test", "2026-12-07T16:00:00Z"))
            .unwrap();
    // The host answered Ann's update, then a moderator muted her; the
    // event is applied first, the answer (sent before it) after.
    let mut muted = participant("cps_ann", "ann@a.test", "2026-12-07T16:00:00Z");
    muted["serverMuted"] = json!(true);
    muted["serverDeafened"] = json!(true);
    m.participant(event(
        json!({"state": "updated", "participant": muted, "by": "mod@a.test"}),
    ));
    let mut late = answered;
    late.muted = true;
    m.own(late, on(1, Some(1)));
    let me = m.me().unwrap();
    assert!(me.muted, "her own state is the answer's");
    assert!(
        me.server_muted && me.server_deafened,
        "the moderator's stays"
    );
}

#[test]
fn an_answer_to_an_earlier_update_applied_late_is_dropped() {
    let mut m = model();
    let ann = || -> CallParticipant {
        serde_json::from_value(participant("cps_ann", "ann@a.test", "2026-12-07T16:00:00Z"))
            .unwrap()
    };
    // Ann muted (frame c3), then unmuted (c4); the answer to the unmute is
    // applied first.
    let (mut muted, unmuted) = (ann(), ann());
    muted.muted = true;
    m.own(unmuted, on(1, Some(4)));
    m.own(muted, on(1, Some(3)));
    assert!(!m.me().unwrap().muted, "the later update's answer holds");
    // A later one still applies, and so does one of unknown order.
    let mut camera = ann();
    camera.camera = true;
    m.own(camera, on(1, Some(5)));
    assert!(m.me().unwrap().camera);
    m.own(ann(), on(1, None));
    assert!(!m.me().unwrap().camera);
}

/// Sent on connection `connection`, as frame `order` there.
fn on(connection: u64, order: Option<u64>) -> Sent {
    Sent { connection, order }
}

#[test]
fn an_answer_from_a_connection_since_replaced_is_dropped() {
    let mut m = model();
    let ann = || -> CallParticipant {
        serde_json::from_value(participant("cps_ann", "ann@a.test", "2026-12-07T16:00:00Z"))
            .unwrap()
    };
    // Ann's line came back on connection 2; her update sent as c9 on
    // connection 1, before the drop, is answered late.
    m.connection = 2;
    let mut stale = ann();
    stale.camera = true;
    m.own(stale, on(1, Some(9)));
    assert!(!m.me().unwrap().camera, "not from the old connection");
    // The new connection counts from c1 again, and is not taken as stale.
    let mut muted = ann();
    muted.muted = true;
    m.own(muted, on(2, Some(1)));
    assert!(m.me().unwrap().muted, "the live connection's answer holds");
    let mut unknown = ann();
    unknown.camera = true;
    m.own(unknown, on(1, None));
    assert!(!m.me().unwrap().camera, "nor from it in any order");
}

#[test]
fn only_an_end_that_may_leave_the_call_going_can_be_rejoined() {
    assert!(CallEnd::Lost("forumall.app isn't answering.".into()).rejoinable());
    assert!(CallEnd::NotBack(NotBack::Out).rejoinable());
    let disconnected = CallEnd::Left {
        reason: ParticipantLeftReason::Disconnected,
        by: None,
    };
    assert!(disconnected.rejoinable());
    for gone in [NotBack::CallEnded, NotBack::Elsewhere, NotBack::NoAccess] {
        assert!(!CallEnd::NotBack(gone).rejoinable(), "{gone:?}");
    }
    let removed = CallEnd::Left {
        reason: ParticipantLeftReason::Removed,
        by: None,
    };
    assert!(!removed.rejoinable());
}
