//! What a call change does to a call channel's kept record: its `call`,
//! the channel's call summary (§9.6), `{state, id?, startedAt?,
//! participants?}`, which the window reads. Who began a call is kept too,
//! as `startedBy`, from `call.started` (a summary does not say it), until
//! the call ends.
//!
//! A record kept before re-ofscp v31 may still say `{active, participants}`
//! with each participant an address (§9.1 then): it is read as well, and
//! written in the v31 shape when it next changes.

use postrinch_ofscp::ofscp_core::wire::CallSummaryParticipant;
use postrinch_ofscp::ofscp_core::{Actor, LocalId};
use serde_json::{Map, Value};

/// What a call event says happened to a channel's call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CallChange {
    /// Call `id` began, by `by`, at `at` (as the summary writes it), with
    /// these in it.
    Started {
        id: LocalId,
        by: Actor,
        at: Value,
        participants: Vec<CallSummaryParticipant>,
    },
    /// Someone joined call `call`, or their state in it changed: as they
    /// now stand.
    Joined {
        call: LocalId,
        participant: CallSummaryParticipant,
    },
    /// `user` left call `call`.
    Left { call: LocalId, user: Actor },
    /// Call `call` ended: no call is going there any longer.
    Ended { call: LocalId },
}

/// The kept call's keys: the summary's own, who began it, and the summary
/// of an earlier version (`active`).
const STATE: &str = "state";
const ID: &str = "id";
const STARTED_AT: &str = "startedAt";
const PARTICIPANTS: &str = "participants";
const STARTED_BY: &str = "startedBy";
const LEGACY_ACTIVE: &str = "active";

/// Apply `change` to a channel's record, the Channel object as kept.
/// Whether it changed: a record that is not a call channel's is left as it
/// is, and so is one that already says what `change` does (delivery is at
/// least once, §7.1). Any other member of its `call` is kept.
pub(crate) fn apply(object: &mut Value, change: &CallChange) -> bool {
    if !is_call_channel(object) {
        return false;
    }
    let Some(channel) = object.as_object_mut() else {
        return false;
    };
    let kept = channel.get("call").and_then(Value::as_object);
    let mut call = kept.cloned().unwrap_or_default();
    if !changed(&mut call, change) {
        return false;
    }
    // `state` says it now.
    call.remove(LEGACY_ACTIVE);
    if kept == Some(&call) {
        return false;
    }
    channel.insert("call".to_owned(), Value::Object(call));
    true
}

/// Make `call` say what `change` does; `false` when the change is not of
/// the call kept, and so says nothing of it.
fn changed(call: &mut Map<String, Value>, change: &CallChange) -> bool {
    match change {
        CallChange::Started {
            id,
            by,
            at,
            participants,
        } => {
            // Whatever an earlier call left behind is forgotten: also where
            // the record still says one is going, its end having been
            // missed.
            go(call, id);
            call.insert(STARTED_AT.to_owned(), at.clone());
            call.insert(STARTED_BY.to_owned(), Value::String(by.to_string()));
            let all = participants.iter().map(summary_participant).collect();
            call.insert(PARTICIPANTS.to_owned(), Value::Array(all));
        }
        CallChange::Joined {
            call: id,
            participant,
        } => {
            // Only an active call can be joined (§9.3), so one joined is
            // going even where its start was missed; another call than the
            // one kept began unheard, the one kept having ended unheard.
            let another = !is_of(call, id) || !is_going(call);
            go(call, id);
            if another {
                call.insert(PARTICIPANTS.to_owned(), Value::Array(Vec::new()));
            }
            let all = participants_mut(call);
            let fresh = summary_participant(participant);
            match all.iter_mut().find(|p| is(p, &participant.user)) {
                Some(kept) => *kept = fresh,
                None => all.push(fresh),
            }
        }
        CallChange::Left { call: id, user } => {
            // The last to leave ends the call, and `call.ended` says so.
            if !is_of(call, id) || !is_going(call) {
                return false;
            }
            participants_mut(call).retain(|p| !is(p, user));
        }
        // The end of another call than the one kept (one redelivered after
        // the next began) says nothing of it.
        CallChange::Ended { call: id } => {
            if !is_of(call, id) {
                return false;
            }
            for key in [ID, STARTED_AT, PARTICIPANTS, STARTED_BY, LEGACY_ACTIVE] {
                call.remove(key);
            }
            call.insert(STATE.to_owned(), Value::String("inactive".to_owned()));
        }
    }
    true
}

/// Make `call` say that call `id` is going, forgetting what it said of
/// another.
fn go(call: &mut Map<String, Value>, id: &LocalId) {
    if !is_of(call, id) {
        for key in [STARTED_AT, PARTICIPANTS, STARTED_BY] {
            call.remove(key);
        }
    }
    call.insert(STATE.to_owned(), Value::String("active".to_owned()));
    call.insert(ID.to_owned(), Value::String(id.to_string()));
}

/// Whether a kept call is call `id`, or does not say which it is.
fn is_of(call: &Map<String, Value>, id: &LocalId) -> bool {
    call.get(ID)
        .and_then(Value::as_str)
        .is_none_or(|kept| kept == id.as_str())
}

/// Whether a kept call says one is going: `state` `active`, or, as a
/// record kept before v31 says it, `active` true.
fn is_going(call: &Map<String, Value>) -> bool {
    match call.get(STATE).and_then(Value::as_str) {
        Some(state) => state == "active",
        None => call
            .get(LEGACY_ACTIVE)
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

/// The kept call's participants, an empty list where it has none.
fn participants_mut(call: &mut Map<String, Value>) -> &mut Vec<Value> {
    let entry = call
        .entry(PARTICIPANTS)
        .or_insert_with(|| Value::Array(Vec::new()));
    if !entry.is_array() {
        *entry = Value::Array(Vec::new());
    }
    entry.as_array_mut().expect("just made an array")
}

fn summary_participant(p: &CallSummaryParticipant) -> Value {
    serde_json::to_value(p).expect("a call participant always serializes")
}

/// A participant as a call summary gives one: a CallSummaryParticipant's
/// `user`, or an address, as a record kept before v31 has it.
fn participant(p: &Value) -> Option<&str> {
    p.as_str().or_else(|| p.get("user").and_then(Value::as_str))
}

/// Whether a kept participant is `user`, however it is spelled (§2.2).
fn is(kept: &Value, user: &Actor) -> bool {
    participant(kept).is_some_and(|kept| Actor::canonicalize(kept).is_ok_and(|k| &k == user))
}

/// `fresh`, a channel as its provider gives it now, with who began its call
/// (and when, where `fresh` does not say) as `kept` keeps them, where both
/// say the same call is going. A summary names its call by `id`; one that
/// does not (or a record kept before v31) is taken for the same call while
/// its starter is still in it, so a call that ended unheard, and another
/// begun, is not taken for the first. A `fresh` with no call summary says
/// nothing of a call, and is kept as it is.
pub(crate) fn carried(kept: &Value, mut fresh: Value) -> Value {
    if !is_call_channel(&fresh) {
        return fresh;
    }
    let Some(kept_call) = kept.get("call").and_then(Value::as_object) else {
        return fresh;
    };
    let Some(channel) = fresh.as_object_mut() else {
        return fresh;
    };
    let Some(Value::Object(call)) = channel.get_mut("call") else {
        return fresh;
    };
    if !(is_going(call) && is_going(kept_call) && same_call(kept_call, call)) {
        return fresh;
    }
    for key in [STARTED_BY, STARTED_AT] {
        if let (false, Some(was)) = (call.contains_key(key), kept_call.get(key)) {
            call.insert(key.to_owned(), was.clone());
        }
    }
    fresh
}

/// Whether two summaries, both going, are of the same call: by their ids
/// where both say one, otherwise by the kept starter being still in it.
fn same_call(kept: &Map<String, Value>, fresh: &Map<String, Value>) -> bool {
    if let (Some(kept), Some(fresh)) = (
        kept.get(ID).and_then(Value::as_str),
        fresh.get(ID).and_then(Value::as_str),
    ) {
        return kept == fresh;
    }
    let starter = kept
        .get(STARTED_BY)
        .and_then(Value::as_str)
        .and_then(|by| Actor::parse_canonical(by).ok());
    starter.is_some_and(|by| {
        fresh
            .get(PARTICIPANTS)
            .and_then(Value::as_array)
            .is_some_and(|all| all.iter().any(|p| is(p, &by)))
    })
}

/// Whether a kept Channel object is a call channel's.
pub(crate) fn is_call_channel(object: &Value) -> bool {
    object.get("type").and_then(Value::as_str) == Some("call")
}

#[cfg(test)]
#[path = "call_record_tests.rs"]
mod tests;
