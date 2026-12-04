//! A call channel's call, kept live (§9.3): `call.started`,
//! `call.participant` and `call.ended` change the `call` of the channel's
//! kept record, `{active, participants}` (§5.2, §9.1), which the window
//! reads.
//!
//! The protocol core decodes these events as `Event::Other`: calls are not
//! among its kinds yet (re-ofscp `ws/mod.rs`). Their data is read here, by
//! the spec's schemas `ws/call-started.json`, `ws/call-participant.json`
//! and `ws/call-ended.json`. A sync reads the channel again whole, so what
//! a session missed while away is put right by the refresh after it
//! reconnects.

use postrinch_ofscp::ofscp_core::{Actor, LocalId};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use super::LiveEvent;
use super::session::Live;
use crate::{SocialError, SocialResult};

/// What a call event says happened to a channel's call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CallChange {
    /// A call began; whoever began it is in it.
    Started(Actor),
    /// Someone joined the call.
    Joined(Actor),
    /// Someone left it.
    Left(Actor),
    /// It ended: no one is in it any longer.
    Ended,
}

/// A call event, and the channel it is of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CallEvent {
    pub group: LocalId,
    pub channel: LocalId,
    pub change: CallChange,
}

/// `call.started`'s data: who began it. Its `startedAt` is not kept.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Started {
    group_id: LocalId,
    channel_id: LocalId,
    started_by: Actor,
}

/// `call.participant`'s data.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Participant {
    group_id: LocalId,
    channel_id: LocalId,
    user: Actor,
    state: Presence,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Presence {
    Joined,
    Left,
}

/// `call.ended`'s data. Its `endedAt` is not kept.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Ended {
    group_id: LocalId,
    channel_id: LocalId,
}

impl CallEvent {
    /// The call event an event of `kind` is; `None` when it is none. An
    /// error when it is one whose data does not read.
    pub(crate) fn of(kind: &str, data: Value) -> Option<SocialResult<Self>> {
        let event = match kind {
            "call.started" => read(kind, data).map(|s: Started| Self {
                group: s.group_id,
                channel: s.channel_id,
                change: CallChange::Started(s.started_by),
            }),
            "call.participant" => read(kind, data).map(|p: Participant| Self {
                group: p.group_id,
                channel: p.channel_id,
                change: match p.state {
                    Presence::Joined => CallChange::Joined(p.user),
                    Presence::Left => CallChange::Left(p.user),
                },
            }),
            "call.ended" => read(kind, data).map(|e: Ended| Self {
                group: e.group_id,
                channel: e.channel_id,
                change: CallChange::Ended,
            }),
            _ => return None,
        };
        Some(event)
    }
}

fn read<T: DeserializeOwned>(kind: &str, data: Value) -> SocialResult<T> {
    serde_json::from_value(data)
        .map_err(|e| SocialError::Task(format!("a {kind} event does not read: {e}")))
}

/// Apply `change` to a channel's record, the Channel object as kept.
/// Whether it changed: a record that is not a call channel's is left as it
/// is, and so is one that already says what `change` does (delivery is at
/// least once, §7.1). Anything else in its `call` is kept.
pub(crate) fn apply(object: &mut Value, change: &CallChange) -> bool {
    let Some(channel) = object.as_object_mut() else {
        return false;
    };
    if channel.get("type").and_then(Value::as_str) != Some("call") {
        return false;
    }
    let kept = channel.get("call").and_then(Value::as_object);
    let was_active = kept
        .and_then(|c| c.get("active"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let was_in: Vec<String> = kept
        .and_then(|c| c.get("participants"))
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter_map(|p| p.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let (active, participants) = after(was_active, was_in.clone(), change);
    if kept.is_some() && (active, &participants) == (was_active, &was_in) {
        return false;
    }
    let mut call = match channel.remove("call") {
        Some(Value::Object(call)) => call,
        _ => Map::new(),
    };
    call.insert("active".to_owned(), Value::Bool(active));
    call.insert(
        "participants".to_owned(),
        Value::Array(participants.into_iter().map(Value::String).collect()),
    );
    channel.insert("call".to_owned(), Value::Object(call));
    true
}

/// Whether a call is going, and who is in it, after `change`.
fn after(
    was_active: bool,
    mut participants: Vec<String>,
    change: &CallChange,
) -> (bool, Vec<String>) {
    let active = match change {
        CallChange::Started(by) => {
            // A call that was not going has no one in it yet but whoever
            // began it, whatever an earlier one left behind.
            if !was_active {
                participants.clear();
            }
            join(&mut participants, by);
            true
        }
        // Only an active call can be joined (§9.3), so one joined is going
        // even where its start was missed.
        CallChange::Joined(user) => {
            join(&mut participants, user);
            true
        }
        // The last to leave ends the call, and `call.ended` says so.
        CallChange::Left(user) => {
            participants.retain(|p| !same(p, user));
            was_active
        }
        CallChange::Ended => {
            participants.clear();
            false
        }
    };
    (active, participants)
}

fn join(participants: &mut Vec<String>, user: &Actor) {
    if !participants.iter().any(|p| same(p, user)) {
        participants.push(user.to_string());
    }
}

/// Whether a participant as kept is `user`, however it is spelled (§2.2).
fn same(kept: &str, user: &Actor) -> bool {
    Actor::canonicalize(kept).is_ok_and(|kept| &kept == user)
}

impl Live<'_> {
    /// Keep what a call event says in its channel's record, and tell the
    /// window the place changed. A channel not kept here is passed over.
    pub(super) async fn call(&self, event: CallEvent) -> SocialResult<()> {
        let place = self.channel(&event.group, &event.channel);
        let (account, id) = (self.cx.actor(), place.clone());
        let change = event.change;
        let changed = self
            .cx
            .social
            .blocking(move |store| {
                // Only what changes something is written (docs/ofscp.md,
                // "Duplicates"). Looked at first, then changed under the
                // store's lock as the place is then.
                let Some(kept) = store.social_place(&account, &id)? else {
                    return Ok(false);
                };
                if !apply(&mut kept.object.clone(), &change) {
                    return Ok(false);
                }
                let mut changed = false;
                store.change_social_place(&account, &id, |p| {
                    changed = apply(&mut p.object, &change);
                })?;
                Ok(changed)
            })
            .await?;
        if changed {
            self.cx.tell(LiveEvent::Place {
                account: self.cx.actor(),
                place,
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "calls_tests.rs"]
mod tests;
