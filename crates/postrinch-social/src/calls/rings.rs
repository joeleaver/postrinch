//! Direct calls ringing an account (§9.7), as its live home session hears
//! of them: `call.ring` starts a ring; the callee joining (on any device)
//! or the call ending stops it.
//!
//! What rings is held in memory, per account, so a window opened late
//! still shows it ([`crate::Social::ringing`]). Call events are not
//! replayed (§9.2), so after a reconnect each held ring is read again.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

use postrinch_ofscp::ofscp_core::wire::{Call, CallRole, CallScope, CallState};
use postrinch_ofscp::ofscp_core::ws::{CallEndReason, Event, ParticipantChange};
use postrinch_ofscp::ofscp_core::{Actor, Authority};
use postrinch_store::social_account_key;

use crate::{Social, SocialResult, parse_actor};

/// A direct call ringing the account (§9.7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncomingCall {
    /// The call's host, as a domain: the account's home.
    pub host: String,
    /// The call's id.
    pub call: String,
    /// The private conversation it is in, its `dmId`.
    pub dm: String,
    /// Who calls.
    pub caller: String,
    /// Whether it is offered with video.
    pub video: bool,
    /// When it began ringing, in milliseconds since the epoch.
    pub started_at_ms: i64,
}

impl IncomingCall {
    /// The ring `call`, hosted at `host`, is; `None` for a call that is
    /// not a ringing direct call.
    pub(crate) fn of(host: &Authority, call: &Call) -> Option<Self> {
        let CallScope::Direct { dm_id } = &call.scope else {
            return None;
        };
        if call.state != CallState::Ringing {
            return None;
        }
        let caller = call
            .participants
            .iter()
            .find(|p| p.role == CallRole::Caller)
            .map_or(&call.started_by, |p| &p.user);
        Some(Self {
            host: host.to_string(),
            call: call.id.to_string(),
            dm: dm_id.to_string(),
            caller: caller.to_string(),
            video: call.video == Some(true),
            started_at_ms: call.started_at.as_millisecond(),
        })
    }
}

/// Why a ring stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RingEnd {
    /// The account answered it, on this device or another.
    Answered,
    /// The account declined it, on this device or another.
    Declined,
    /// The caller gave up.
    Cancelled,
    /// Nobody answered in time.
    Missed,
    /// It ended otherwise, or is no longer there to be answered.
    Gone,
}

/// The ring an event stops, for the callee `me`: the call and why.
pub(crate) fn ring_stopped(event: &Event, me: &Actor) -> Option<(String, RingEnd)> {
    match event {
        Event::CallParticipant(change)
            if change.scope.dm_id.is_some()
                && change.state == ParticipantChange::Joined
                && &change.participant.user == me =>
        {
            Some((change.call_id.to_string(), RingEnd::Answered))
        }
        Event::CallEnded(ended) if ended.scope.dm_id.is_some() => {
            let end = match ended.reason {
                CallEndReason::Declined => RingEnd::Declined,
                CallEndReason::Cancelled => RingEnd::Cancelled,
                CallEndReason::Missed => RingEnd::Missed,
                _ => RingEnd::Gone,
            };
            Some((ended.call_id.to_string(), end))
        }
        _ => None,
    }
}

/// Whether `me`, calling `caller` while `caller` calls `me`, gives way:
/// cancels its own outgoing call and answers theirs (§9.7 *Glare*). The
/// one whose canonical ref sorts lower, by bytes, gives way; the other
/// keeps its call and lets the ring go.
pub fn yields_to_ring(me: &str, caller: &str) -> bool {
    match (parse_actor(me), parse_actor(caller)) {
        (Ok(me), Ok(caller)) => me.to_string().as_bytes() < caller.to_string().as_bytes(),
        _ => false,
    }
}

/// The rings held, per account (by its store key), by call id.
#[derive(Default)]
pub(crate) struct Rings {
    held: Mutex<HashMap<String, BTreeMap<String, IncomingCall>>>,
}

impl Rings {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, BTreeMap<String, IncomingCall>>> {
        self.held.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Hold `ring` for `account`; whether it is new.
    pub fn rang(&self, account: &str, ring: IncomingCall) -> bool {
        let mut held = self.lock();
        let rings = held.entry(account.to_owned()).or_default();
        rings.insert(ring.call.clone(), ring).is_none()
    }

    /// Stop holding `call` for `account`; the ring, if it was held.
    pub fn stopped(&self, account: &str, call: &str) -> Option<IncomingCall> {
        let mut held = self.lock();
        let rings = held.get_mut(account)?;
        let ring = rings.remove(call);
        if rings.is_empty() {
            held.remove(account);
        }
        ring
    }

    /// What rings for `account` now, oldest first.
    pub fn of(&self, account: &str) -> Vec<IncomingCall> {
        let mut rings: Vec<_> = self
            .lock()
            .get(account)
            .map(|rings| rings.values().cloned().collect())
            .unwrap_or_default();
        rings.sort_by_key(|ring| ring.started_at_ms);
        rings
    }

    /// Stop holding every ring of `account`; those that were held.
    pub fn forget(&self, account: &str) -> Vec<IncomingCall> {
        self.lock()
            .remove(account)
            .map(|rings| rings.into_values().collect())
            .unwrap_or_default()
    }
}

impl Social {
    /// The direct calls ringing `actor`'s account now (§9.7), oldest
    /// first, as its live home session heard of them.
    pub fn ringing(&self, actor: &str) -> SocialResult<Vec<IncomingCall>> {
        let actor = parse_actor(actor)?;
        Ok(self.rings.of(&social_account_key(&actor.to_string())))
    }
}

#[cfg(test)]
#[path = "rings_tests.rs"]
mod tests;
