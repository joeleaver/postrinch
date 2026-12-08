//! A call channel's call as its record keeps it, and what a call event does
//! to it.
//!
//! The record keeps the Channel object as its provider gave it, so its
//! `call` is the channel's call summary (§9.1): `{state, id?, startedAt?,
//! participants?}`, each participant `{user, muted, deafened, camera,
//! screen}`. The summary does not say who began the call; the engine adds
//! that as `startedBy`, from `call.started`, while that call goes on.
//!
//! A summary of an older protocol (`{active, participants}`) has no
//! `state`, and is taken for no call known: the next read of the channel
//! (home's refresh on connecting, or `Live::reread_calls`) replaces it.

use postrinch_ofscp::ofscp_core::wire::{CallSummaryParticipant, Timestamp};
use postrinch_ofscp::ofscp_core::{Actor, LocalId};
use serde_json::{Map, Value, json};

/// What a call event says happened to a channel's call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CallChange {
    /// Call `id` began, by `by` at `at`, with `participants` in it.
    Started {
        id: LocalId,
        by: Actor,
        at: Timestamp,
        participants: Vec<CallSummaryParticipant>,
    },
    /// Someone joined call `call`, or changed what they send in it.
    Joined {
        call: LocalId,
        who: CallSummaryParticipant,
    },
    /// Someone left call `call`.
    Left { call: LocalId, user: Actor },
    /// Call `call` ended.
    Ended { call: LocalId },
}

/// Who began a call: kept from `call.started`, as no call summary a
/// provider gives says it (§9.1).
const STARTED_BY: &str = "startedBy";

/// Whether a kept Channel object is a call channel's.
pub(crate) fn is_call_channel(object: &Value) -> bool {
    object.get("type").and_then(Value::as_str) == Some("call")
}

/// The id of the call a kept summary says is going; `None` when none is,
/// and `Some(None)` when one is but the summary does not name it.
fn going(call: &Map<String, Value>) -> Option<Option<&str>> {
    (call.get("state").and_then(Value::as_str) == Some("active"))
        .then(|| call.get("id").and_then(Value::as_str))
}

/// Whether call `id` is the one `call` keeps going. A summary that names
/// no call is taken for it: there is one call at a time in a channel.
fn is_kept(call: &Map<String, Value>, id: &LocalId) -> bool {
    going(call).is_some_and(|kept| kept.is_none_or(|kept| kept == id.as_str()))
}

fn participant(p: &CallSummaryParticipant) -> Value {
    serde_json::to_value(p).expect("a participant always serializes")
}

/// The `user` of a participant as kept.
fn user_of(p: &Value) -> Option<Actor> {
    p.get("user")
        .and_then(Value::as_str)
        .and_then(|u| Actor::canonicalize(u).ok())
}

/// The summary of call `id`, going with only `who` known to be in it.
fn going_with(id: &LocalId, who: Vec<Value>) -> Map<String, Value> {
    let call = json!({"state": "active", "id": id, "participants": who});
    let Value::Object(call) = call else {
        unreachable!("an object literal")
    };
    call
}

/// Apply `change` to a channel's record, the Channel object as kept.
/// Whether it changed: a record that is not a call channel's is left as it
/// is, and so is one that already says what `change` does (delivery is at
/// least once, §7.1). A participant leaving, or a call ending, that is not
/// of the call kept going changes nothing: it is a late word of a call
/// already over.
pub(crate) fn apply(object: &mut Value, change: &CallChange) -> bool {
    if !is_call_channel(object) {
        return false;
    }
    let Some(channel) = object.as_object_mut() else {
        return false;
    };
    let kept = channel
        .get("call")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let call = match change {
        CallChange::Started {
            id,
            by,
            at,
            participants,
        } => {
            // Word of the start of the call kept (repeated, or after a read
            // of the channel) says nothing newer of who is in it.
            let mut call = match going(&kept) {
                Some(Some(kept_id)) if kept_id == id.as_str() => kept.clone(),
                _ => going_with(id, participants.iter().map(participant).collect()),
            };
            call.insert("startedAt".to_owned(), json!(at));
            call.insert(STARTED_BY.to_owned(), json!(by));
            call
        }
        // Only a call going can be joined (§9.3), so one joined is going
        // even where its start was missed.
        CallChange::Joined { call: id, who } if !is_kept(&kept, id) => {
            going_with(id, vec![participant(who)])
        }
        CallChange::Joined { call: id, who } => {
            let mut call = kept.clone();
            call.insert("id".to_owned(), json!(id));
            let mut all = in_call(&call);
            match all
                .iter()
                .position(|p| user_of(p).as_ref() == Some(&who.user))
            {
                Some(at) => all[at] = participant(who),
                None => all.push(participant(who)),
            }
            call.insert("participants".to_owned(), Value::Array(all));
            call
        }
        CallChange::Left { call: id, user } if is_kept(&kept, id) => {
            let mut call = kept.clone();
            let mut all = in_call(&call);
            all.retain(|p| user_of(p).as_ref() != Some(user));
            call.insert("participants".to_owned(), Value::Array(all));
            call
        }
        CallChange::Ended { call: id } if is_kept(&kept, id) => {
            let Value::Object(call) = json!({"state": "inactive"}) else {
                unreachable!("an object literal")
            };
            call
        }
        CallChange::Left { .. } | CallChange::Ended { .. } => return false,
    };
    if channel.get("call").and_then(Value::as_object) == Some(&call) {
        return false;
    }
    channel.insert("call".to_owned(), Value::Object(call));
    true
}

/// Who a kept call has in it.
fn in_call(call: &Map<String, Value>) -> Vec<Value> {
    call.get("participants")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// `fresh`, a channel as its provider gives it now, with who began its call
/// as `kept` keeps it, where both name the same call going. A `fresh` with
/// no call summary says nothing of a call, and is kept as it is.
pub(crate) fn carried(kept: &Value, mut fresh: Value) -> Value {
    if !is_call_channel(&fresh) {
        return fresh;
    }
    let Some(kept_call) = kept.get("call").and_then(Value::as_object) else {
        return fresh;
    };
    let Some(Value::Object(call)) = fresh.get_mut("call") else {
        return fresh;
    };
    let same = match (going(call), going(kept_call)) {
        (Some(Some(now)), Some(Some(was))) => now == was,
        _ => false,
    };
    if let (true, false, Some(by)) = (
        same,
        call.contains_key(STARTED_BY),
        kept_call.get(STARTED_BY),
    ) {
        call.insert(STARTED_BY.to_owned(), by.clone());
    }
    fresh
}

#[cfg(test)]
#[path = "call_record_tests.rs"]
mod tests;
