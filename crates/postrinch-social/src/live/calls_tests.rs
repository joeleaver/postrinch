//! Reading call events, and what they do to a channel's record.

use serde_json::json;

use super::*;

fn actor(s: &str) -> Actor {
    Actor::parse_canonical(s).unwrap()
}

const AT: &str = "2026-01-01T12:20:00Z";

/// `call.started` by `by`, at [`AT`].
fn started(by: &str) -> CallChange {
    CallChange::Started {
        by: actor(by),
        at: Some(AT.to_owned()),
    }
}

fn call_channel() -> Value {
    json!({"id": "chn_voice", "groupId": "grp_1", "type": "call", "tier": "group",
           "call": {"active": false}, "createdAt": "2026-01-01T12:00:00Z",
           "updatedAt": "2026-01-01T12:00:00Z", "metadata": []})
}

#[test]
fn the_spec_samples_read() {
    let started_data = json!({"groupId": "grp_1", "channelId": "chn_voice",
                         "startedBy": "jane@a.com", "startedAt": "2026-01-01T12:20:00Z"});
    let event = CallEvent::of("call.started", started_data)
        .unwrap()
        .unwrap();
    assert_eq!(event.group.as_str(), "grp_1");
    assert_eq!(event.channel.as_str(), "chn_voice");
    assert_eq!(event.change, started("jane@a.com"));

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
    assert!(apply(&mut channel, &started("jane@a.com")));
    assert_eq!(
        channel["call"],
        json!({"active": true, "participants": ["jane@a.com"],
               "startedBy": "jane@a.com", "startedAt": AT})
    );
    assert!(apply(&mut channel, &CallChange::Joined(actor("bob@b.com"))));
    assert_eq!(
        channel["call"]["participants"],
        json!(["jane@a.com", "bob@b.com"])
    );
    assert!(apply(&mut channel, &CallChange::Left(actor("jane@a.com"))));
    assert_eq!(
        channel["call"],
        json!({"active": true, "participants": ["bob@b.com"],
               "startedBy": "jane@a.com", "startedAt": AT})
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
    let jane = started("jane@a.com");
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
    assert!(apply(&mut channel, &started("jane@a.com")));
    assert_eq!(
        channel["call"],
        json!({"active": true, "participants": ["jane@a.com"], "x": 1,
               "startedBy": "jane@a.com", "startedAt": AT})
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
    assert!(!apply(&mut channel, &started("jane@a.com")));
    assert_eq!(channel, before);
}

#[test]
fn a_start_while_a_call_is_kept_going_takes_the_new_starter_alone() {
    let mut channel = call_channel();
    channel["call"] = json!({"active": true, "participants": ["old@a.com", "jane@a.com"],
                             "startedBy": "old@a.com", "startedAt": "2026-01-01T09:00:00Z"});
    assert!(apply(&mut channel, &started("jane@a.com")));
    assert_eq!(
        channel["call"],
        json!({"active": true, "participants": ["jane@a.com"],
               "startedBy": "jane@a.com", "startedAt": AT})
    );
}

#[test]
fn an_ended_call_forgets_who_began_it_and_when() {
    let mut channel = call_channel();
    assert!(apply(&mut channel, &started("jane@a.com")));
    assert!(apply(&mut channel, &CallChange::Ended));
    assert_eq!(
        channel["call"],
        json!({"active": false, "participants": []})
    );
}

/// The channel as its provider gives it, with `call`.
fn given(call: Value) -> Value {
    let mut channel = call_channel();
    channel["call"] = call;
    channel
}

#[test]
fn a_fresh_channel_keeps_who_began_a_call_still_going() {
    let mut kept = call_channel();
    apply(&mut kept, &started("jane@a.com"));
    let fresh = given(json!({"active": true, "participants": ["jane@a.com", "bob@b.com"]}));
    assert_eq!(
        carried(&kept, fresh)["call"],
        json!({"active": true, "participants": ["jane@a.com", "bob@b.com"],
               "startedBy": "jane@a.com", "startedAt": AT})
    );
}

#[test]
fn a_fresh_channel_whose_call_ended_says_nothing_of_who_began_it() {
    let mut kept = call_channel();
    apply(&mut kept, &started("jane@a.com"));
    let fresh = given(json!({"active": false, "participants": []}));
    assert_eq!(carried(&kept, fresh.clone()), fresh);
}

#[test]
fn a_fresh_channel_with_no_call_is_as_given() {
    let mut kept = call_channel();
    apply(&mut kept, &started("jane@a.com"));
    let mut fresh = call_channel();
    fresh.as_object_mut().unwrap().remove("call");
    assert_eq!(carried(&kept, fresh.clone()), fresh);
}

#[test]
fn a_call_going_whose_starter_is_gone_from_it_is_taken_for_another() {
    // Jane's call ended unheard, and Bob began another.
    let mut kept = call_channel();
    apply(&mut kept, &started("jane@a.com"));
    let fresh = given(json!({"active": true, "participants": ["bob@b.com"]}));
    assert_eq!(carried(&kept, fresh.clone()), fresh);
}

#[test]
fn a_starter_given_as_a_user_ref_is_still_in_the_call() {
    let mut kept = call_channel();
    apply(&mut kept, &started("jane@a.com"));
    let fresh = given(json!({"active": true, "participants": [{"user": "jane@A.com"}]}));
    assert_eq!(
        carried(&kept, fresh)["call"]["startedBy"],
        json!("jane@a.com")
    );
}

#[test]
fn a_start_that_does_not_say_when_is_still_a_start() {
    let data = json!({"groupId": "grp_1", "channelId": "chn_voice", "startedBy": "jane@a.com"});
    let event = CallEvent::of("call.started", data).unwrap().unwrap();
    let mut channel = call_channel();
    assert!(apply(&mut channel, &event.change));
    assert_eq!(
        channel["call"],
        json!({"active": true, "participants": ["jane@a.com"], "startedBy": "jane@a.com"})
    );
}

#[test]
fn a_fresh_channel_that_is_not_a_call_channel_is_as_given() {
    let mut kept = call_channel();
    apply(&mut kept, &started("jane@a.com"));
    let mut fresh = call_channel();
    fresh["type"] = json!("text");
    fresh.as_object_mut().unwrap().remove("call");
    assert_eq!(carried(&kept, fresh.clone()), fresh);
}

#[test]
fn a_start_that_does_not_say_when_forgets_when_the_last_began() {
    let mut channel = call_channel();
    assert!(apply(&mut channel, &started("jane@a.com")));
    let bob = CallChange::Started {
        by: actor("bob@b.com"),
        at: None,
    };
    assert!(apply(&mut channel, &bob));
    assert_eq!(
        channel["call"],
        json!({"active": true, "participants": ["bob@b.com"], "startedBy": "bob@b.com"})
    );
}
