//! A call channel's call, as the provider last told of it in the channel's
//! record: `call{state, id?, startedAt?, participants?}` (OFSCP §9.6, its
//! `CallSummary`). Postrinch can't join calls yet; it shows who is in one.
//!
//! The summary names each participant as `{user, muted, …}`. A record kept
//! before re-ofscp v31 says `{active, participants}` instead, each
//! participant an address, and is read too. When the call started
//! (`startedAt`) is the summary's; who started it (`startedBy`) is kept by
//! the engine from `call.started` when it has it. Without them the window
//! says only that a call is on.

use postrinch_commands::SocialPlaceInfo;
use postrinch_model::Timestamp;
use serde_json::Value;

/// A call that is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    /// Who is in it, by address, as the provider listed them.
    pub people: Vec<String>,
    /// Who started it, when known.
    pub started_by: Option<String>,
    /// When it started, when known.
    pub since: Option<Timestamp>,
}

/// Whether a place is a call channel: one that holds calls, not messages.
pub fn is_call_channel(info: &SocialPlaceInfo) -> bool {
    info.place.object.get("type").and_then(Value::as_str) == Some("call")
}

/// The call on in a call channel, from its record; `None` when nobody is
/// in a call there, or the place is no call channel.
pub fn call_on(info: &SocialPlaceInfo) -> Option<Call> {
    if !is_call_channel(info) {
        return None;
    }
    let call = info.place.object.get("call")?;
    let on = match call.get("state").and_then(Value::as_str) {
        Some(state) => state == "active",
        None => call.get("active").and_then(Value::as_bool) == Some(true),
    };
    if !on {
        return None;
    }
    let mut people: Vec<String> = Vec::new();
    for entry in call
        .get("participants")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let user = entry
            .as_str()
            .or_else(|| entry.get("user").and_then(Value::as_str));
        if let Some(user) = user.filter(|u| !u.is_empty())
            && !people.iter().any(|p| p.eq_ignore_ascii_case(user))
        {
            people.push(user.to_owned());
        }
    }
    let started_by = call
        .get("startedBy")
        .and_then(Value::as_str)
        .filter(|u| !u.is_empty())
        .map(str::to_owned);
    let since = call
        .get("startedAt")
        .and_then(Value::as_str)
        .and_then(|at| at.parse::<jiff::Timestamp>().ok())
        .map(|at| Timestamp::from_millis(at.as_millisecond()));
    Some(Call {
        people,
        started_by,
        since,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use postrinch_store::{ContentKind, PlaceCursors, PlaceKind, SocialPlace};
    use serde_json::json;

    fn channel(object: Value) -> SocialPlaceInfo {
        SocialPlaceInfo {
            place: SocialPlace {
                account: "sam@a.example".into(),
                id: "https://a.example/api/groups/g/channels/standup".into(),
                kind: PlaceKind::Channel,
                group: Some("https://a.example/api/groups/g".into()),
                followed: true,
                last_activity: None,
                object,
                cursors: PlaceCursors::default(),
                read_marker: None,
                notices: None,
                muted: false,
            },
            name: "standup".into(),
            group_name: Some("G".into()),
            unread: 0,
            mentions: 0,
            may_post: vec![ContentKind::Chat],
            may_reply: Vec::new(),
            may_reply_to: None,
            may_react: true,
            may_moderate: false,
            pending: None,
        }
    }

    #[test]
    fn a_text_channel_has_no_call() {
        let info = channel(json!({"type": "text", "call": {"state": "active"}}));
        assert!(!is_call_channel(&info));
        assert_eq!(call_on(&info), None);
    }

    #[test]
    fn a_quiet_call_channel_has_none_on() {
        for object in [
            json!({"type": "call"}),
            json!({"type": "call", "call": {"state": "inactive"}}),
            json!({"type": "call", "call": {"state": "ringing", "participants": [{"user": "ann@a.example"}]}}),
            json!({"type": "call", "call": {"state": "inactive", "active": true}}),
            json!({"type": "call", "call": {"active": false, "participants": ["ann@a.example"]}}),
        ] {
            let info = channel(object);
            assert!(is_call_channel(&info));
            assert_eq!(call_on(&info), None);
        }
    }

    #[test]
    fn a_call_on_lists_its_people_once_each_in_either_form() {
        let info = channel(json!({"type": "call", "call": {
            "state": "active",
            "participants": [
                "mira@a.example",
                {"user": "tomas@b.example", "muted": false, "deafened": false,
                 "camera": true, "screen": false},
                "MIRA@a.example",
                "",
                7,
            ],
        }}));
        let call = call_on(&info).unwrap();
        assert_eq!(call.people, ["mira@a.example", "tomas@b.example"]);
        assert_eq!((call.started_by, call.since), (None, None));
    }

    #[test]
    fn a_call_on_says_who_started_it_and_when_if_known() {
        let info = channel(json!({"type": "call", "call": {
            "state": "active",
            "id": "call_1",
            "participants": [{"user": "mira@a.example"}],
            "startedBy": "mira@a.example",
            "startedAt": "2026-12-04T09:58:00Z",
        }}));
        let call = call_on(&info).unwrap();
        assert_eq!(call.started_by.as_deref(), Some("mira@a.example"));
        let at = "2026-12-04T09:58:00Z".parse::<jiff::Timestamp>().unwrap();
        assert_eq!(
            call.since,
            Some(Timestamp::from_millis(at.as_millisecond()))
        );
    }

    #[test]
    fn a_call_kept_before_v31_still_reads() {
        let info = channel(json!({"type": "call", "call": {
            "active": true,
            "participants": ["mira@a.example"],
        }}));
        assert_eq!(call_on(&info).unwrap().people, ["mira@a.example"]);
    }
}
