//! Reading call events, and what they do to a channel's record.

use serde_json::json;

use super::*;

fn actor(s: &str) -> Actor {
    Actor::parse_canonical(s).unwrap()
}

fn call_channel() -> Value {
    json!({"id": "chn_voice", "groupId": "grp_1", "type": "call", "tier": "group",
           "call": {"active": false}, "createdAt": "2026-01-01T12:00:00Z",
           "updatedAt": "2026-01-01T12:00:00Z", "metadata": []})
}

#[test]
fn the_spec_samples_read() {
    let started = json!({"groupId": "grp_1", "channelId": "chn_voice",
                         "startedBy": "jane@a.com", "startedAt": "2026-01-01T12:20:00Z"});
    let event = CallEvent::of("call.started", started).unwrap().unwrap();
    assert_eq!(event.group.as_str(), "grp_1");
    assert_eq!(event.channel.as_str(), "chn_voice");
    assert_eq!(event.change, CallChange::Started(actor("jane@a.com")));

    let joined = json!({"groupId": "grp_1", "channelId": "chn_voice",
                        "user": "bob@b.com", "state": "joined"});
    let event = CallEvent::of("call.participant", joined).unwrap().unwrap();
    assert_eq!(event.change, CallChange::Joined(actor("bob@b.com")));
    let left = json!({"groupId": "grp_1", "channelId": "chn_voice",
                      "user": "bob@b.com", "state": "left"});
    let event = CallEvent::of("call.participant", left).unwrap().unwrap();
    assert_eq!(event.change, CallChange::Left(actor("bob@b.com")));

    let ended = json!({"groupId": "grp_1", "channelId": "chn_voice",
                       "endedAt": "2026-01-01T12:40:00Z"});
    let event = CallEvent::of("call.ended", ended).unwrap().unwrap();
    assert_eq!(event.change, CallChange::Ended);
}

#[test]
fn other_kinds_are_not_calls_and_bad_data_is_an_error() {
    assert!(CallEvent::of("call.offer", json!({})).is_none());
    let bad = json!({"groupId": "grp_1", "channelId": "chn_voice",
                     "user": "bob@b.com", "state": "dancing"});
    assert!(CallEvent::of("call.participant", bad).unwrap().is_err());
}

#[test]
fn a_call_starts_is_joined_left_and_ends() {
    let mut channel = call_channel();
    assert!(apply(
        &mut channel,
        &CallChange::Started(actor("jane@a.com"))
    ));
    assert_eq!(
        channel["call"],
        json!({"active": true, "participants": ["jane@a.com"]})
    );
    assert!(apply(&mut channel, &CallChange::Joined(actor("bob@b.com"))));
    assert_eq!(
        channel["call"]["participants"],
        json!(["jane@a.com", "bob@b.com"])
    );
    assert!(apply(&mut channel, &CallChange::Left(actor("jane@a.com"))));
    assert_eq!(
        channel["call"],
        json!({"active": true, "participants": ["bob@b.com"]})
    );
    assert!(apply(&mut channel, &CallChange::Ended));
    assert_eq!(
        channel["call"],
        json!({"active": false, "participants": []})
    );
}

#[test]
fn a_repeated_event_changes_nothing() {
    let mut channel = call_channel();
    let jane = CallChange::Started(actor("jane@a.com"));
    assert!(apply(&mut channel, &jane));
    let once = channel.clone();
    assert!(!apply(&mut channel, &jane));
    assert!(!apply(
        &mut channel,
        &CallChange::Joined(actor("jane@a.com"))
    ));
    assert_eq!(channel, once);
    assert!(apply(&mut channel, &CallChange::Ended));
    assert!(!apply(&mut channel, &CallChange::Ended));
}

#[test]
fn a_new_call_forgets_who_was_left_in_the_last() {
    let mut channel = call_channel();
    channel["call"] = json!({"active": false, "participants": ["old@a.com"], "x": 1});
    assert!(apply(
        &mut channel,
        &CallChange::Started(actor("jane@a.com"))
    ));
    assert_eq!(
        channel["call"],
        json!({"active": true, "participants": ["jane@a.com"], "x": 1})
    );
}

#[test]
fn a_join_whose_start_was_missed_makes_the_call_active() {
    let mut channel = call_channel();
    assert!(apply(&mut channel, &CallChange::Joined(actor("bob@b.com"))));
    assert_eq!(
        channel["call"],
        json!({"active": true, "participants": ["bob@b.com"]})
    );
}

#[test]
fn a_channel_that_is_not_a_call_channel_is_left_alone() {
    let mut channel = call_channel();
    channel["type"] = json!("text");
    channel.as_object_mut().unwrap().remove("call");
    let before = channel.clone();
    assert!(!apply(
        &mut channel,
        &CallChange::Started(actor("jane@a.com"))
    ));
    assert_eq!(channel, before);
}

#[test]
fn a_start_while_a_call_is_kept_going_takes_the_new_starter_alone() {
    let mut channel = call_channel();
    channel["call"] = json!({"active": true, "participants": ["old@a.com", "jane@a.com"]});
    assert!(apply(
        &mut channel,
        &CallChange::Started(actor("jane@a.com"))
    ));
    assert_eq!(
        channel["call"],
        json!({"active": true, "participants": ["jane@a.com"]})
    );
}
