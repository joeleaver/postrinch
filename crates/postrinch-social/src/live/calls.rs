//! A call channel's call, kept live (§9.3): `call.started`,
//! `call.participant` and `call.ended` change the `call` of the channel's
//! kept record, `{active, participants}` (§5.2, §9.1), which the window
//! reads. A call begun while a session listens also keeps who began it and
//! when, `startedBy` and `startedAt` (from `call.started`; a channel's own
//! call summary has neither), until it ends.
//!
//! The protocol core decodes these events as `Event::Other`: calls are not
//! among its kinds yet (re-ofscp `ws/mod.rs`). Their data is read here, by
//! the spec's schemas `ws/call-started.json`, `ws/call-participant.json`
//! and `ws/call-ended.json`.
//!
//! Call events carry no cursor, so none missed while a socket was down is
//! replayed. Home's session reads every place again on connecting (its
//! refresh); any other provider's session reads its call channels again
//! (`Live::reread_calls`) once it has subscribed them.

use postrinch_ofscp::ofscp_core::{Actor, LocalId};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

use postrinch_ofscp::http::Client;
use postrinch_store::PlaceKind;

use super::LiveEvent;
use super::session::{Live, ends_session};
use crate::uris::{ChannelAt, parse_channel_uri};
use crate::{SocialError, SocialResult};

/// What a call event says happened to a channel's call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum CallChange {
    /// A call began, at `at` (as the event gives it, when it does);
    /// whoever began it is in it.
    Started { by: Actor, at: Option<String> },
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

/// `call.started`'s data: who began it, and when.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Started {
    group_id: LocalId,
    channel_id: LocalId,
    started_by: Actor,
    /// Required by the schema; a start without it is still a start.
    started_at: Option<String>,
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
                change: CallChange::Started {
                    by: s.started_by,
                    at: s.started_at,
                },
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
/// least once, §7.1). Anything else in its `call` is kept, but for who
/// began a call that ended, and when.
pub(crate) fn apply(object: &mut Value, change: &CallChange) -> bool {
    if !is_call_channel(object) {
        return false;
    }
    let Some(channel) = object.as_object_mut() else {
        return false;
    };
    let kept = channel.get("call").and_then(Value::as_object);
    let was_active = kept.is_some_and(is_going);
    let was_in: Vec<String> = kept
        .and_then(|c| c.get("participants"))
        .and_then(Value::as_array)
        .map(|all| {
            all.iter()
                .filter_map(|p| p.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let (active, participants) = after(was_active, was_in, change);
    let mut call = kept.cloned().unwrap_or_default();
    call.insert("active".to_owned(), Value::Bool(active));
    call.insert(
        "participants".to_owned(),
        Value::Array(participants.into_iter().map(Value::String).collect()),
    );
    match change {
        CallChange::Started { by, at } => {
            call.insert(STARTED_BY.to_owned(), Value::String(by.to_string()));
            match at {
                Some(at) => call.insert(STARTED_AT.to_owned(), Value::String(at.clone())),
                None => call.remove(STARTED_AT),
            };
        }
        CallChange::Ended => {
            call.remove(STARTED_BY);
            call.remove(STARTED_AT);
        }
        CallChange::Joined(_) | CallChange::Left(_) => {}
    }
    if kept == Some(&call) {
        return false;
    }
    channel.insert("call".to_owned(), Value::Object(call));
    true
}

/// Who began a call, and when: kept from `call.started`, as no call
/// summary a provider gives says (§5.2).
const STARTED_BY: &str = "startedBy";
const STARTED_AT: &str = "startedAt";

/// Whether a kept call says one is going.
fn is_going(call: &Map<String, Value>) -> bool {
    call.get("active").and_then(Value::as_bool).unwrap_or(false)
}

/// `fresh`, a channel as its provider gives it now, with who began its call
/// and when, as `kept` keeps them, where both say a call is going and its
/// starter is still in it. A call summary says neither (§5.2), nor which
/// call it is of: one that ended while no socket listened, and another
/// begun, reads as the same call going on, so a starter no longer in it
/// is taken for one of another call, and not kept. A `fresh` with no call
/// summary says nothing of a call, and is kept as it is.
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
    let starter = kept_call
        .get(STARTED_BY)
        .and_then(Value::as_str)
        .and_then(|by| Actor::parse_canonical(by).ok());
    let still_in = starter.is_some_and(|by| {
        call.get("participants")
            .and_then(Value::as_array)
            .is_some_and(|all| all.iter().filter_map(participant).any(|p| same(p, &by)))
    });
    if is_going(call) && is_going(kept_call) && still_in {
        for key in [STARTED_BY, STARTED_AT] {
            if let (false, Some(was)) = (call.contains_key(key), kept_call.get(key)) {
                call.insert(key.to_owned(), was.clone());
            }
        }
    }
    fresh
}

/// A participant as a call summary gives one: an address, or a UserRef
/// object's `user`.
fn participant(p: &Value) -> Option<&str> {
    p.as_str().or_else(|| p.get("user").and_then(Value::as_str))
}

/// Whether a call is going, and who is in it, after `change`.
fn after(
    was_active: bool,
    mut participants: Vec<String>,
    change: &CallChange,
) -> (bool, Vec<String>) {
    let active = match change {
        // A call that begins has no one in it yet but whoever began it,
        // whatever an earlier one left behind: also where the record still
        // says one is going, its end having been missed.
        CallChange::Started { by, .. } => {
            participants.clear();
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
    ///
    /// Done holding the account, as a sync is: a sync keeps each channel
    /// whole as it read it, so an event kept while one runs could be
    /// written over with what the channel was before it. Held, the event
    /// waits for the sync to end and lands on what it kept.
    pub(super) async fn call(&self, event: CallEvent) -> SocialResult<()> {
        let place = self.channel(&event.group, &event.channel);
        let _held = self.cx.social.hold(self.cx.identity.actor()).await;
        let (account, id) = (self.cx.actor(), place.clone());
        let change = event.change;
        let changed = self
            .cx
            .social
            .blocking(move |store| {
                // Only what changes something is written (docs/ofscp.md,
                // "Duplicates").
                store.change_social_place_if(&account, &id, |p| apply(&mut p.object, &change))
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

    /// Read again the call of every call channel of this session's
    /// provider kept here. Call events carry no cursor, so nothing replays
    /// those missed while the socket was down; only home's sessions read
    /// every place again on connecting (its refresh). Called once the
    /// places are subscribed, so what changes after the read arrives as
    /// events, kept after it.
    ///
    /// A channel that cannot be read is left as it is kept: the next
    /// connect or sync reads it again. An error only when the session must
    /// end.
    pub(super) async fn reread_calls(&self) -> SocialResult<()> {
        let account = self.cx.actor();
        let places = self
            .cx
            .social
            .blocking(move |store| store.social_places(&account))
            .await?;
        let client = self.cx.client();
        for place in places {
            if place.kind != PlaceKind::Channel || !is_call_channel(&place.object) {
                continue;
            }
            let Some(at) = parse_channel_uri(&place.id) else {
                continue;
            };
            if at.authority != self.cx.authority {
                continue;
            }
            match self.reread_call(&client, &place.id, &at).await {
                Err(error) if ends_session(&error) => return Err(error),
                Err(error) => {
                    tracing::warn!(provider = %self.cx.authority, place = %place.id, %error, "a call channel was not read again");
                }
                Ok(()) => {}
            }
        }
        Ok(())
    }

    /// Read channel `at` (kept as `id`) again and keep its call, holding
    /// the account as a sync does, so neither writes over the other with
    /// what it read before.
    async fn reread_call(&self, client: &Client, id: &str, at: &ChannelAt) -> SocialResult<()> {
        let _held = self.cx.social.hold(self.cx.identity.actor()).await;
        let read = client.channel(&at.group, &at.channel).await;
        let channel = self.cx.checked(client, read).await?;
        let Some(call) = channel.call else {
            return Ok(());
        };
        let call = serde_json::to_value(call).expect("a call always serializes");
        let (account, place) = (self.cx.actor(), id.to_owned());
        let changed = self
            .cx
            .social
            .blocking(move |store| {
                store.change_social_place_if(&account, &place, |p| {
                    let mut fresh = p.object.clone();
                    let Some(object) = fresh.as_object_mut() else {
                        return false;
                    };
                    object.insert("call".to_owned(), call);
                    let fresh = carried(&p.object, fresh);
                    if fresh == p.object {
                        return false;
                    }
                    p.object = fresh;
                    true
                })
            })
            .await?;
        if changed {
            self.cx.tell(LiveEvent::Place {
                account: self.cx.actor(),
                place: id.to_owned(),
            });
        }
        Ok(())
    }
}

/// Whether a kept Channel object is a call channel's.
fn is_call_channel(object: &Value) -> bool {
    object.get("type").and_then(Value::as_str) == Some("call")
}

#[cfg(test)]
#[path = "calls_tests.rs"]
mod tests;
