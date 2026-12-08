//! What a call event does to a channel's record, and what a channel read
//! again keeps of it.

use serde_json::json;

use super::*;

fn actor(s: &str) -> Actor {
    Actor::parse_canonical(s).unwrap()
}

fn id(s: &str) -> LocalId {
    LocalId::new(s).unwrap()
}

const AT: &str = "2026-01-01T12:20:00Z";

fn who(user: &str) -> CallSummaryParticipant {
    CallSummaryParticipant {
        user: actor(user),
        muted: false,
        deafened: false,
        camera: false,
        screen: false,
    }
}

/// A participant as a summary keeps one.
fn kept(user: &str) -> Value {
    json!({"user": user, "muted": false, "deafened": false, "camera": false,
           "screen": false})
}

/// Call `call` starting, by `by` alone, at [`AT`].
fn started(call: &str, by: &str) -> CallChange {
    CallChange::Started {
        id: id(call),
        by: actor(by),
        at: AT.parse().unwrap(),
        participants: vec![who(by)],
    }
}

fn joined(call: &str, user: &str) -> CallChange {
    CallChange::Joined {
        call: id(call),
        who: who(user),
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

/// A call channel whose summary is `call`.
fn given(call: Value) -> Value {
    json!({"id": "chn_voice", "groupId": "grp_1", "type": "call", "tier": "group",
           "call": call, "createdAt": "2026-01-01T12:00:00Z",
           "updatedAt": "2026-01-01T12:00:00Z", "metadata": []})
}

fn quiet() -> Value {
    given(json!({"state": "inactive"}))
}

#[test]
fn a_call_starts_is_joined_left_and_ends() {
    let mut channel = quiet();
    assert!(apply(&mut channel, &started("call_1", "jane@a.com")));
    assert_eq!(
        channel["call"],
        json!({"state": "active", "id": "call_1", "startedAt": AT,
               "startedBy": "jane@a.com", "participants": [kept("jane@a.com")]})
    );
    assert!(apply(&mut channel, &joined("call_1", "ada@a.com")));
    assert_eq!(
        channel["call"]["participants"],
        json!([kept("jane@a.com"), kept("ada@a.com")])
    );
    assert!(apply(&mut channel, &left("call_1", "jane@a.com")));
    assert_eq!(
        channel["call"],
        json!({"state": "active", "id": "call_1", "startedAt": AT,
               "startedBy": "jane@a.com", "participants": [kept("ada@a.com")]})
    );
    assert!(apply(&mut channel, &ended("call_1")));
    assert_eq!(channel, quiet());
}

#[test]
fn a_repeated_event_changes_nothing() {
    let mut channel = quiet();
    for change in [
        started("call_1", "jane@a.com"),
        joined("call_1", "ada@a.com"),
        left("call_1", "ada@a.com"),
        ended("call_1"),
    ] {
        assert!(apply(&mut channel, &change), "{change:?}");
        assert!(!apply(&mut channel, &change), "{change:?} again");
    }
}

#[test]
fn a_start_repeated_after_a_join_keeps_who_joined() {
    let mut channel = quiet();
    apply(&mut channel, &started("call_1", "jane@a.com"));
    apply(&mut channel, &joined("call_1", "ada@a.com"));
    assert!(!apply(&mut channel, &started("call_1", "jane@a.com")));
    assert_eq!(
        channel["call"]["participants"],
        json!([kept("jane@a.com"), kept("ada@a.com")])
    );
    // A start told after the channel was read keeps who the read found.
    let mut read = given(json!({"state": "active", "id": "call_1",
                                "participants": [kept("ada@a.com")]}));
    assert!(apply(&mut read, &started("call_1", "jane@a.com")));
    assert_eq!(
        read["call"],
        json!({"state": "active", "id": "call_1", "startedAt": AT,
               "startedBy": "jane@a.com", "participants": [kept("ada@a.com")]})
    );
}

#[test]
fn a_participants_media_changing_is_kept_in_place() {
    let mut channel = quiet();
    apply(&mut channel, &started("call_1", "jane@a.com"));
    apply(&mut channel, &joined("call_1", "ada@a.com"));
    let mut muted = who("jane@a.com");
    muted.muted = true;
    let change = CallChange::Joined {
        call: id("call_1"),
        who: muted,
    };
    assert!(apply(&mut channel, &change));
    let mut jane = kept("jane@a.com");
    jane["muted"] = json!(true);
    assert_eq!(
        channel["call"]["participants"],
        json!([jane, kept("ada@a.com")])
    );
}

#[test]
fn a_join_whose_start_was_missed_makes_the_call_going() {
    let mut channel = quiet();
    assert!(apply(&mut channel, &joined("call_1", "ada@a.com")));
    assert_eq!(
        channel["call"],
        json!({"state": "active", "id": "call_1", "participants": [kept("ada@a.com")]})
    );
}

#[test]
fn a_join_to_another_call_than_the_one_kept_is_of_a_new_call() {
    let mut channel = quiet();
    apply(&mut channel, &started("call_1", "jane@a.com"));
    // Call 1 ended unseen, and call 2 began.
    assert!(apply(&mut channel, &joined("call_2", "ada@a.com")));
    assert_eq!(
        channel["call"],
        json!({"state": "active", "id": "call_2", "participants": [kept("ada@a.com")]})
    );
}

#[test]
fn late_word_of_a_call_already_over_changes_nothing() {
    let mut channel = quiet();
    apply(&mut channel, &started("call_2", "ada@a.com"));
    assert!(!apply(&mut channel, &left("call_1", "ada@a.com")));
    assert!(!apply(&mut channel, &ended("call_1")));
    assert_eq!(channel["call"]["id"], "call_2");
    assert!(!apply(&mut quiet(), &left("call_1", "ada@a.com")));
    assert!(!apply(&mut quiet(), &ended("call_1")));
}

#[test]
fn a_kept_call_that_names_no_call_is_taken_for_the_one_told_of() {
    let mut channel = given(json!({"state": "active", "participants": [kept("ada@a.com")]}));
    assert!(apply(&mut channel, &joined("call_1", "jane@a.com")));
    assert_eq!(
        channel["call"],
        json!({"state": "active", "id": "call_1",
               "participants": [kept("ada@a.com"), kept("jane@a.com")]})
    );
    let mut channel = given(json!({"state": "active", "participants": [kept("ada@a.com")]}));
    assert!(apply(&mut channel, &ended("call_1")));
    assert_eq!(channel, quiet());
}

#[test]
fn a_summary_of_the_older_protocol_is_no_call_known() {
    let mut channel = given(json!({"active": true, "participants": ["ada@a.com"]}));
    assert!(!apply(&mut channel, &ended("call_1")));
    assert!(apply(&mut channel, &joined("call_1", "jane@a.com")));
    assert_eq!(
        channel["call"],
        json!({"state": "active", "id": "call_1", "participants": [kept("jane@a.com")]})
    );
}

#[test]
fn a_new_call_forgets_the_last() {
    let mut channel = quiet();
    apply(&mut channel, &started("call_1", "jane@a.com"));
    apply(&mut channel, &joined("call_1", "ada@a.com"));
    assert!(apply(&mut channel, &started("call_2", "bob@a.com")));
    assert_eq!(
        channel["call"],
        json!({"state": "active", "id": "call_2", "startedAt": AT,
               "startedBy": "bob@a.com", "participants": [kept("bob@a.com")]})
    );
}

#[test]
fn a_channel_that_is_not_a_call_channel_is_left_alone() {
    let mut text = json!({"id": "chn_general", "type": "text"});
    assert!(!apply(&mut text, &started("call_1", "jane@a.com")));
    assert_eq!(text, json!({"id": "chn_general", "type": "text"}));
}

/// The channel as its provider gives it, with call `call` going.
fn fresh(call: &str) -> Value {
    given(json!({"state": "active", "id": call, "startedAt": AT,
                 "participants": [kept("jane@a.com")]}))
}

#[test]
fn a_fresh_channel_keeps_who_began_the_call_still_going() {
    let mut kept_channel = quiet();
    apply(&mut kept_channel, &started("call_1", "jane@a.com"));
    let carried = carried(&kept_channel, fresh("call_1"));
    assert_eq!(carried["call"]["startedBy"], "jane@a.com");
    assert_eq!(carried["call"]["startedAt"], AT);
}

#[test]
fn a_fresh_channel_with_another_call_says_nothing_of_who_began_it() {
    let mut kept_channel = quiet();
    apply(&mut kept_channel, &started("call_1", "jane@a.com"));
    assert_eq!(carried(&kept_channel, fresh("call_2")), fresh("call_2"));
    assert_eq!(carried(&kept_channel, quiet()), quiet());
}

#[test]
fn a_fresh_channel_with_no_call_or_no_call_channel_is_as_given() {
    let mut kept_channel = quiet();
    apply(&mut kept_channel, &started("call_1", "jane@a.com"));
    let mut no_call = fresh("call_1");
    no_call.as_object_mut().unwrap().remove("call");
    assert_eq!(carried(&kept_channel, no_call.clone()), no_call);
    let text = json!({"id": "chn_voice", "type": "text", "call": fresh("call_1")["call"]});
    assert_eq!(carried(&kept_channel, text.clone()), text);
}
