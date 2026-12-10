//! Calls someone else started in a channel whose notices are on
//! everything, for the window to tell of (the calls mockup's "Call
//! started"): a card at the sidebar's foot, and a desktop notice with the
//! window behind. A channel heard only for mentions and replies, or not
//! at all, tells of none: its tab's ● says a call is on.
//!
//! Only a call whose start the engine saw is told: its record then says
//! who began it and when (`postrinch_social`'s call record keeps
//! `startedBy` from `call.started`). One found on reading the channel, or
//! begun before the moment asked about, is not news.

use std::collections::HashSet;

use postrinch_store::{PlaceKind, PlaceRef, social_account_key};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::notices::{Heard, Hearing};
use super::places::place_name;
use super::told::view_opened;
use crate::{CommandResult, Commands};

/// A call someone started in a channel heard for everything.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CallStarted {
    /// The channel, through the first of the person's accounts that hears
    /// it.
    pub place: PlaceRef,
    /// The channel's name.
    pub place_name: String,
    /// Its group's name.
    pub group_name: Option<String>,
    /// The call's id, as the provider names it; when it names none, when
    /// the call began.
    pub call: String,
    /// Who began it, by actor.
    pub started_by: String,
    /// When it began, in milliseconds since the epoch.
    pub started_at: i64,
    /// The view the channel opens in: as for a new message there.
    pub view: String,
    /// Whether one of the person's own accounts is in the call, on this
    /// device or another, as the channel's call summary lists who is in
    /// it: a call one is in is no news.
    pub with_me: bool,
}

impl CallStarted {
    /// What the call is told by, once whichever account heard it: the
    /// channel and the call.
    pub fn key(&self) -> String {
        format!("{}|{}", self.place.id, self.call)
    }
}

/// A call's start, as a channel's record keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Begun {
    pub(super) call: String,
    by: String,
    pub(super) at: i64,
    with_me: bool,
}

/// The call begun in `hearing`'s channel, if it is one to tell of: the
/// channel is a call channel heard for everything, a call is going there,
/// someone other than the person began it, and it began at or after
/// `since`. `mine` are the person's accounts, as the store keys them;
/// whether one of them is in the call is kept with it.
pub(super) fn begun(hearing: &Hearing, since: i64, mine: &HashSet<String>) -> Option<Begun> {
    let place = &hearing.place;
    if place.kind != PlaceKind::Channel || hearing.heard != Heard::Every {
        return None;
    }
    let object = &place.object;
    if object.get("type").and_then(Value::as_str) != Some("call") {
        return None;
    }
    let call = object.get("call")?;
    if call.get("state").and_then(Value::as_str) != Some("active") {
        return None;
    }
    let by = call.get("startedBy").and_then(Value::as_str)?;
    if by.is_empty() || mine.contains(&social_account_key(by)) {
        return None;
    }
    let started = call.get("startedAt").and_then(Value::as_str)?;
    let at = started.parse::<jiff::Timestamp>().ok()?.as_millisecond();
    if at < since {
        return None;
    }
    let id = call
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty());
    Some(Begun {
        call: id.unwrap_or(started).to_owned(),
        by: by.to_owned(),
        at,
        with_me: has_one_of(call, mine),
    })
}

/// Whether the participants a call summary lists (`{user, ...}` each)
/// include one of `mine`.
fn has_one_of(call: &Value, mine: &HashSet<String>) -> bool {
    (call.get("participants").and_then(Value::as_array))
        .into_iter()
        .flatten()
        .filter_map(|p| p.get("user").and_then(Value::as_str))
        .any(|user| mine.contains(&social_account_key(user)))
}

impl Commands {
    /// What the window tells of `begun`, the call of `hearing`'s channel.
    pub(super) fn call_started(
        &self,
        hearing: &Hearing,
        begun: Begun,
        views: &[(String, Vec<PlaceRef>)],
    ) -> CommandResult<CallStarted> {
        let place = &hearing.place;
        let r = PlaceRef {
            account: place.account.clone(),
            id: place.id.clone(),
        };
        Ok(CallStarted {
            place_name: place_name(place),
            group_name: self.group_name(place)?,
            call: begun.call,
            started_by: begun.by,
            started_at: begun.at,
            view: view_opened(place, &r, false, views),
            with_me: begun.with_me,
            place: r,
        })
    }
}
