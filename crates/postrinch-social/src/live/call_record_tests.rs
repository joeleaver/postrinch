//! What call changes do to a call channel's kept record.

use serde_json::json;

use super::*;

fn actor(s: &str) -> Actor {
    Actor::parse_canonical(s).unwrap()
}

fn id(s: &str) -> LocalId {
    LocalId::new(s).unwrap()
}

const AT: &str = "2026-01-01T12:20:00Z";

fn person(user: &str) -> CallSummaryParticipant {
    CallSummaryParticipant {
        user: actor(user),
        muted: false,
        deafened: false,
        camera: false,
        screen: false,
    }
}

/// `user` as the record keeps a participant.
fn kept(user: &str) -> Value {
    json!({"user": user, "muted": false, "deafened": false, "camera": false, "screen": false})
}

/// Call `call` begun by `by`, at [`AT`].
fn started(call: &str, by: &str) -> CallChange {
    CallChange::Started {
        id: id(call),
        by: actor(by),
        at: json!(AT),
        participants: vec![person(by)],
    }
}

fn joined(call: &str, user: &str) -> CallChange {
    CallChange::Joined {
        call: id(call),
        participant: person(user),
    }
}

fn left(call: &str, user: &str) -> CallChange {
    CallChange::Left {
        call: id(call),
        user: actor(user),
    }
}

fn ended(call: &str) -> CallChange {
    CallChange::Ended { call: id(call) }
}

/// A call channel as a v31 provider gives it, with no call going.
fn call_channel() -> Value {
    json!({"id": "chn_voice", "groupId": "grp_1", "type": "call", "tier": "group",
           "call": {"state": "inactive"}, "createdAt": "2026-01-01T12:00:00Z",
           "updatedAt": "2026-01-01T12:00:00Z", "metadata": []})
}

/// The record of call `call_1` begun by Jane, with these in it.
fn going(people: &[&str]) -> Value {
    let people: Vec<Value> = people.iter().map(|p| kept(p)).collect();
    json!({"state": "active", "id": "call_1", "startedAt": AT,
           "startedBy": "jane@a.com", "participants": people})
}

#[test]
fn a_call_starts_is_joined_left_and_ends() {
    let mut channel = call_channel();
    assert!(apply(&mut channel, &started("call_1", "jane@a.com")));
    assert_eq!(channel["call"], going(&["jane@a.com"]));
    assert!(apply(&mut channel, &joined("call_1", "bob@b.com")));
    assert_eq!(channel["call"], going(&["jane@a.com", "bob@b.com"]));
    assert!(apply(&mut channel, &left("call_1", "jane@a.com")));
    assert_eq!(channel["call"], going(&["bob@b.com"]));
    assert!(apply(&mut channel, &ended("call_1")));
    assert_eq!(channel["call"], json!({"state": "inactive"}));
}

#[test]
fn a_repeated_event_changes_nothing() {
    let mut channel = call_channel();
    let jane = started("call_1", "jane@a.com");
    assert!(apply(&mut channel, &jane));
    let once = channel.clone();
    assert!(!apply(&mut channel, &jane));
    assert!(!apply(&mut channel, &joined("call_1", "jane@a.com")));
    assert_eq!(channel, once);
    assert!(apply(&mut channel, &ended("call_1")));
    assert!(!apply(&mut channel, &ended("call_1")));
    assert!(!apply(&mut channel, &left("call_1", "jane@a.com")));
}

#[test]
fn a_participant_whose_state_changes_is_kept_as_it_now_stands() {
    let mut channel = call_channel();
    apply(&mut channel, &started("call_1", "jane@a.com"));
    let muted = CallSummaryParticipant {
        muted: true,
        ..person("jane@a.com")
    };
    let change = CallChange::Joined {
        call: id("call_1"),
        participant: muted,
    };
    assert!(apply(&mut channel, &change));
    assert_eq!(channel["call"]["participants"].as_array().unwrap().len(), 1);
    assert_eq!(channel["call"]["participants"][0]["muted"], json!(true));
}

#[test]
fn a_new_call_forgets_who_was_left_in_the_last() {
    let mut channel = call_channel();
    channel["call"] = json!({"state": "inactive", "participants": [kept("old@a.com")], "x": 1});
    assert!(apply(&mut channel, &started("call_2", "jane@a.com")));
    let mut want = going(&["jane@a.com"]);
    want["id"] = json!("call_2");
    want["x"] = json!(1);
    assert_eq!(channel["call"], want);
}

#[test]
fn a_join_whose_start_was_missed_makes_the_call_active() {
    let mut channel = call_channel();
    assert!(apply(&mut channel, &joined("call_1", "bob@b.com")));
    assert_eq!(
        channel["call"],
        json!({"state": "active", "id": "call_1", "participants": [kept("bob@b.com")]})
    );
}

#[test]
fn a_join_of_another_call_forgets_the_one_kept() {
    // Jane's call ended unheard, and Bob joined another.
    let mut channel = call_channel();
    channel["call"] = going(&["jane@a.com"]);
    assert!(apply(&mut channel, &joined("call_2", "bob@b.com")));
    assert_eq!(
        channel["call"],
        json!({"state": "active", "id": "call_2", "participants": [kept("bob@b.com")]})
    );
}

#[test]
fn leaving_another_call_than_the_one_kept_changes_nothing() {
    let mut channel = call_channel();
    channel["call"] = going(&["jane@a.com"]);
    assert!(!apply(&mut channel, &left("call_0", "jane@a.com")));
    assert_eq!(channel["call"], going(&["jane@a.com"]));
}

#[test]
fn the_end_of_another_call_than_the_one_kept_changes_nothing() {
    // Call 0's end, redelivered after call 1 began.
    let mut channel = call_channel();
    channel["call"] = going(&["jane@a.com"]);
    assert!(!apply(&mut channel, &ended("call_0")));
    assert_eq!(channel["call"], going(&["jane@a.com"]));
    // A record that does not say which call it is ends with any.
    channel["call"] = json!({"active": true, "participants": ["jane@a.com"]});
    assert!(apply(&mut channel, &ended("call_0")));
    assert_eq!(channel["call"], json!({"state": "inactive"}));
}

#[test]
fn a_channel_that_is_not_a_call_channel_is_left_alone() {
    let mut channel = call_channel();
    channel["type"] = json!("text");
    channel.as_object_mut().unwrap().remove("call");
    let before = channel.clone();
    assert!(!apply(&mut channel, &started("call_1", "jane@a.com")));
    assert_eq!(channel, before);
}

#[test]
fn a_start_while_a_call_is_kept_going_takes_the_new_call_alone() {
    let mut channel = call_channel();
    channel["call"] = json!({"state": "active", "id": "call_0",
        "participants": [kept("old@a.com"), kept("jane@a.com")],
        "startedBy": "old@a.com", "startedAt": "2026-01-01T09:00:00Z"});
    assert!(apply(&mut channel, &started("call_1", "jane@a.com")));
    assert_eq!(channel["call"], going(&["jane@a.com"]));
}

#[test]
fn a_record_kept_before_v31_is_read_and_written_anew() {
    // `{active, participants}`, each participant an address.
    let mut channel = call_channel();
    channel["call"] = json!({"active": true, "participants": ["jane@a.com"],
                             "startedBy": "jane@a.com", "startedAt": AT});
    assert!(apply(&mut channel, &joined("call_1", "bob@b.com")));
    assert_eq!(
        channel["call"],
        json!({"state": "active", "id": "call_1", "startedAt": AT, "startedBy": "jane@a.com",
               "participants": ["jane@a.com", kept("bob@b.com")]})
    );
    assert!(apply(&mut channel, &left("call_1", "jane@a.com")));
    assert_eq!(channel["call"]["participants"], json!([kept("bob@b.com")]));
    assert!(apply(&mut channel, &ended("call_1")));
    assert_eq!(channel["call"], json!({"state": "inactive"}));

    let mut ended_before = call_channel();
    ended_before["call"] = json!({"active": false, "participants": []});
    assert!(!apply(&mut ended_before, &left("call_1", "jane@a.com")));
    assert!(apply(&mut ended_before, &ended("call_1")));
    assert_eq!(ended_before["call"], json!({"state": "inactive"}));
}

/// The channel as its provider gives it, with `call`.
fn given(call: Value) -> Value {
    let mut channel = call_channel();
    channel["call"] = call;
    channel
}

/// Call `call` as a summary gives it, with these in it.
fn summary(call: &str, people: &[Value]) -> Value {
    json!({"state": "active", "id": call, "startedAt": AT, "participants": people})
}

#[test]
fn a_fresh_channel_keeps_who_began_the_same_call() {
    let mut kept_channel = call_channel();
    apply(&mut kept_channel, &started("call_1", "jane@a.com"));
    let people = [kept("jane@a.com"), kept("bob@b.com")];
    let fresh = given(summary("call_1", &people));
    let mut want = summary("call_1", &people);
    want["startedBy"] = json!("jane@a.com");
    assert_eq!(carried(&kept_channel, fresh)["call"], want);
}

#[test]
fn a_fresh_channel_with_another_call_says_nothing_of_who_began_it() {
    // Jane's call ended unheard, and she began another.
    let mut kept_channel = call_channel();
    apply(&mut kept_channel, &started("call_1", "jane@a.com"));
    let fresh = given(summary("call_2", &[kept("jane@a.com")]));
    assert_eq!(carried(&kept_channel, fresh.clone()), fresh);
}

#[test]
fn a_fresh_channel_whose_call_ended_says_nothing_of_who_began_it() {
    let mut kept_channel = call_channel();
    apply(&mut kept_channel, &started("call_1", "jane@a.com"));
    let fresh = given(json!({"state": "inactive"}));
    assert_eq!(carried(&kept_channel, fresh.clone()), fresh);
}

#[test]
fn a_fresh_channel_with_no_call_or_of_another_kind_is_as_given() {
    let mut kept_channel = call_channel();
    apply(&mut kept_channel, &started("call_1", "jane@a.com"));
    let mut fresh = call_channel();
    fresh.as_object_mut().unwrap().remove("call");
    assert_eq!(carried(&kept_channel, fresh.clone()), fresh);
    fresh["type"] = json!("text");
    assert_eq!(carried(&kept_channel, fresh.clone()), fresh);
}

#[test]
fn without_ids_a_call_is_the_same_while_its_starter_is_in_it() {
    let mut kept_channel = call_channel();
    kept_channel["call"] = json!({"active": true, "participants": ["jane@a.com"],
                                  "startedBy": "jane@a.com", "startedAt": AT});
    // Given as a UserRef, spelled otherwise: still Jane.
    let fresh = given(json!({"state": "active", "participants": [kept("jane@A.com")]}));
    let call = &carried(&kept_channel, fresh)["call"];
    assert_eq!(call["startedBy"], json!("jane@a.com"));
    assert_eq!(call["startedAt"], json!(AT));
    // Jane gone from it: taken for another call.
    let fresh = given(json!({"state": "active", "participants": [kept("bob@b.com")]}));
    assert_eq!(carried(&kept_channel, fresh.clone()), fresh);
}
