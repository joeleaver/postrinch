//! What the host keeps of its calls beside their snapshots (§9.3): each
//! participation's session and the connection it is bound to, and the
//! direct calls by conversation. It lives in the provider's `State`, under
//! its one lock, beside the channel calls (`ChannelRec::going`).
//!
//! Every change here tells its audience (§9.8) while the lock is held, so
//! the events of two changes reach each connection in the order the
//! changes were made.

use std::collections::{BTreeMap, HashMap};

use jiff::Timestamp;
use ofscp_core::wire::{
    Call, CallParticipant, CallRole, CallScope, CallScopeIds, CallState, CallSummary,
    CallSummaryParticipant, SessionId,
};
use ofscp_core::ws::{
    CallEndReason, CallEnded, CallParticipantEvent, Event, ParticipantChange, ParticipantLeftReason,
};
use ofscp_core::{Actor, DmId, LocalId};

use crate::inner::Inner;
use crate::state::State;
use crate::ws::hub::{ConnId, To};

/// The participations and direct calls of one host.
#[derive(Debug, Default)]
pub(crate) struct Book {
    /// Every participation made by a `call.join`, by its session. A seeded
    /// participant (`FakeProvider::join_call`) has none: it is bound to no
    /// connection, so nothing is ever delivered to it.
    pub(crate) seats: HashMap<SessionId, Seat>,
    /// The direct calls (§9.7), by conversation.
    pub(crate) direct: BTreeMap<DmId, DirectRec>,
    /// Counts suspensions and rings, so a timer acts only on the one it was
    /// set for.
    generation: u64,
}

impl Book {
    pub(crate) fn next_generation(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }

    /// The participation bound to `conn` in call `call`, if there is one.
    pub(crate) fn bound(&self, conn: ConnId, call: &Call) -> Option<SessionId> {
        call.participants
            .iter()
            .map(|p| &p.session)
            .find(|s| {
                self.seats
                    .get(*s)
                    .is_some_and(|seat| seat.conn == Some(conn))
            })
            .cloned()
    }
}

/// Where a call is: a channel, or a conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Place {
    Channel { group: LocalId, channel: LocalId },
    Direct(DmId),
}

impl Place {
    pub(crate) fn of(scope: &CallScope) -> Self {
        match scope {
            CallScope::Channel {
                group_id,
                channel_id,
            } => Self::Channel {
                group: group_id.clone(),
                channel: channel_id.clone(),
            },
            CallScope::Direct { dm_id } => Self::Direct(dm_id.clone()),
        }
    }
}

/// One participation (§9.3).
#[derive(Debug, Clone)]
pub(crate) struct Seat {
    pub(crate) actor: Actor,
    /// The connection it is bound to; `None` while it is suspended.
    pub(crate) conn: Option<ConnId>,
    pub(crate) place: Place,
    /// Set when it is suspended: the grace timer ends it only if this
    /// still holds.
    pub(crate) generation: u64,
}

/// A direct call (§9.7) and its two parties.
#[derive(Debug, Clone)]
pub(crate) struct DirectRec {
    pub(crate) call: Call,
    pub(crate) caller: Actor,
    pub(crate) callee: Actor,
    /// The ring's generation: its timer misses the call only if this
    /// still holds and the call still rings.
    pub(crate) ring: u64,
    /// When the callee answered: the call is `active` from then on.
    pub(crate) answered_at: Option<Timestamp>,
}

/// Why a participation ended (§9.8 `call.participant`).
#[derive(Debug, Clone)]
pub(crate) struct Left {
    pub(crate) reason: ParticipantLeftReason,
    pub(crate) by: Option<Actor>,
    pub(crate) moved_to: Option<LocalId>,
}

impl Left {
    pub(crate) fn because(reason: ParticipantLeftReason) -> Self {
        Self {
            reason,
            by: None,
            moved_to: None,
        }
    }
}

/// `user`, joining a call at `at` as `session`, with no media on.
pub(crate) fn participant(
    session: SessionId,
    user: &Actor,
    role: CallRole,
    at: Timestamp,
) -> CallParticipant {
    CallParticipant {
        session,
        user: user.clone(),
        role,
        joined_at: at,
        muted: false,
        deafened: false,
        camera: false,
        screen: false,
        server_muted: false,
        server_deafened: false,
    }
}

/// A new session id.
pub(crate) fn new_session(state: &mut State) -> SessionId {
    let id = state.ids.next("cps_");
    SessionId::new(id.as_str()).expect("a fake id is a session id")
}

/// The call at `place`, if one is going.
pub(crate) fn call_at<'s>(state: &'s State, place: &Place) -> Option<&'s Call> {
    match place {
        Place::Channel { channel, .. } => state.channels.get(channel)?.going.as_ref(),
        Place::Direct(dm) => state.calls.direct.get(dm).map(|d| &d.call),
    }
}

pub(crate) fn call_at_mut<'s>(state: &'s mut State, place: &Place) -> Option<&'s mut Call> {
    match place {
        Place::Channel { channel, .. } => state.channels.get_mut(channel)?.going.as_mut(),
        Place::Direct(dm) => state.calls.direct.get_mut(dm).map(|d| &mut d.call),
    }
}

/// Where call `id` is, if it is going.
pub(crate) fn place_of(state: &State, id: &LocalId) -> Option<Place> {
    let channel = state.channels.values().find_map(|c| {
        c.going
            .as_ref()
            .filter(|call| call.id == *id)
            .map(|call| Place::of(&call.scope))
    });
    channel.or_else(|| {
        state
            .calls
            .direct
            .values()
            .find(|d| d.call.id == *id)
            .map(|d| Place::of(&d.call.scope))
    })
}

/// Who hears of a change to the call at `place` (§9.8).
pub(crate) struct Audience {
    conns: Vec<ConnId>,
    actors: Vec<Actor>,
    scope: Option<String>,
}

/// The audience of the call at `place`: a channel call's subscribers and
/// every participant's connection; a direct call's two parties, on every
/// connection.
pub(crate) fn audience(state: &State, place: &Place) -> Audience {
    let conns = call_at(state, place)
        .into_iter()
        .flat_map(|call| &call.participants)
        .filter_map(|p| state.calls.seats.get(&p.session).and_then(|s| s.conn))
        .collect();
    match place {
        Place::Channel { channel, .. } => Audience {
            conns,
            actors: Vec::new(),
            scope: Some(channel.as_str().to_owned()),
        },
        Place::Direct(dm) => Audience {
            conns,
            actors: state
                .calls
                .direct
                .get(dm)
                .map(|d| vec![d.caller.clone(), d.callee.clone()])
                .unwrap_or_default(),
            scope: None,
        },
    }
}

/// Tell `audience` of `event` (twice under the duplicate-events fault).
pub(crate) fn tell(inner: &Inner, audience: &Audience, event: &Event) {
    let to = To::Call {
        conns: &audience.conns,
        actors: &audience.actors,
        scope: audience.scope.as_deref(),
    };
    inner.hub.publish(to, event, None, inner.event_copies());
}

/// `call.participant` for `participant`, of `call`.
pub(crate) fn participant_event(
    call: &Call,
    state: ParticipantChange,
    participant: CallParticipant,
    left: Option<Left>,
) -> Event {
    let (reason, by, moved_to) = match left {
        Some(l) => (Some(l.reason), l.by, l.moved_to),
        None => (None, None, None),
    };
    Event::CallParticipant(CallParticipantEvent {
        call_id: call.id.clone(),
        scope: CallScopeIds::from(&call.scope),
        state,
        participant,
        reason,
        moved_to,
        by,
        resumed: false,
    })
}

/// End participation `session` of the call at `place`, telling the call
/// (the participant's own connection too, so it learns it is out); then
/// end the call if that leaves it so (§9.3): a channel call with no one
/// left, a direct call that rang (`cancelled`) or one that was active
/// (`left`).
pub(crate) fn remove(
    inner: &Inner,
    state: &mut State,
    place: &Place,
    session: &SessionId,
    left: Left,
) {
    let audience = audience(state, place);
    state.calls.seats.remove(session);
    let Some(call) = call_at_mut(state, place) else {
        return;
    };
    let Some(at) = call.participants.iter().position(|p| &p.session == session) else {
        return;
    };
    let gone = call.participants.remove(at);
    let (empty, ringing) = (
        call.participants.is_empty(),
        call.state == CallState::Ringing,
    );
    let leaver = gone.user.clone();
    tell(
        inner,
        &audience,
        &participant_event(call, ParticipantChange::Left, gone, Some(left)),
    );
    match place {
        Place::Channel { .. } if empty => finish(inner, state, place, CallEndReason::Empty, None),
        Place::Channel { .. } => summarize(inner, state, place),
        Place::Direct(_) if ringing => {
            finish(inner, state, place, CallEndReason::Cancelled, None);
        }
        Place::Direct(_) => finish(inner, state, place, CallEndReason::Left, Some(leaver)),
    }
}

/// End the call at `place`: each participant still in it leaves with
/// `ended`, then `call.ended` (§9.8).
pub(crate) fn finish(
    inner: &Inner,
    state: &mut State,
    place: &Place,
    reason: CallEndReason,
    ended_by: Option<Actor>,
) {
    let now = inner.now();
    let audience = audience(state, place);
    let (call, active_since) = match place {
        Place::Channel { channel, .. } => {
            let call = state.channels.get_mut(channel).and_then(|c| c.going.take());
            let since = call.as_ref().map(|c| c.started_at);
            (call, since)
        }
        Place::Direct(dm) => match state.calls.direct.remove(dm) {
            Some(rec) => (Some(rec.call), rec.answered_at),
            None => (None, None),
        },
    };
    let Some(call) = call else { return };
    for p in &call.participants {
        state.calls.seats.remove(&p.session);
        let left = Left::because(ParticipantLeftReason::Ended);
        let event = participant_event(&call, ParticipantChange::Left, p.clone(), Some(left));
        tell(inner, &audience, &event);
    }
    let duration = active_since.and_then(|at| u64::try_from(now.duration_since(at).as_secs()).ok());
    let event = Event::CallEnded(CallEnded {
        call_id: call.id.clone(),
        scope: CallScopeIds::from(&call.scope),
        ended_at: now,
        reason,
        ended_by,
        duration,
    });
    tell(inner, &audience, &event);
    summarize(inner, state, place);
}

/// Bring a channel's `call` summary (§9.6) up to its call.
pub(crate) fn summarize(inner: &Inner, state: &mut State, place: &Place) {
    let Place::Channel { channel, .. } = place else {
        return;
    };
    if let Some(rec) = state.channels.get_mut(channel) {
        rec.channel.call = Some(summary(rec.going.as_ref()));
        rec.channel.updated_at = inner.now();
    }
}

/// A call channel's summary (§9.6) of the call going there, if one is.
fn summary(going: Option<&Call>) -> CallSummary {
    let Some(call) = going else {
        return CallSummary::inactive();
    };
    let participants = call
        .participants
        .iter()
        .map(|p| CallSummaryParticipant {
            user: p.user.clone(),
            muted: p.muted,
            deafened: p.deafened,
            camera: p.camera,
            screen: p.screen,
        })
        .collect();
    CallSummary {
        state: CallState::Active,
        id: Some(call.id.clone()),
        started_at: Some(call.started_at),
        participants: Some(participants),
    }
}
