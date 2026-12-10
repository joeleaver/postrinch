//! Taking a seat in a call (§9.3): a newcomer added, a participant
//! swapped for its new session, or a call started with its first
//! participant. Each returns the events it makes, for the caller to tell
//! after it has answered the joiner.

use std::sync::Arc;

use ofscp_core::Actor;
use ofscp_core::wire::{
    Call, CallParticipant, CallRole, CallScope, CallSession, CallState, SessionId,
};
use ofscp_core::ws::{CallEvent, Event, ParticipantChange, ParticipantLeftReason};

use super::CallHosting;
use super::book::{self, Audience, DirectRec, Left, Place, Seat, call_at, call_at_mut};
use super::direct;
use crate::inner::Inner;
use crate::state::State;
use crate::ws::hub::ConnId;

/// The events a change makes, each with who hears it.
pub(super) type Told = Vec<(Audience, Event)>;

/// What a direct call rings with (§9.7).
pub(super) struct Ring {
    pub(super) callee: Actor,
    /// The `video` hint.
    pub(super) video: bool,
}

/// The number of video tracks being sent in `call` (§9.5).
pub(super) fn video_tracks(call: &Call) -> u32 {
    let flags = call
        .participants
        .iter()
        .map(|p| u32::from(p.camera) + u32::from(p.screen));
    flags.sum()
}

/// Add `joiner` to `call`, with its `camera` and `screen` cleared if they
/// would take the call past its `maxVideoTracks` (§9.5, *Video caps*).
fn seat_in(call: &mut Call, mut joiner: CallParticipant) -> CallParticipant {
    let asks = u32::from(joiner.camera) + u32::from(joiner.screen);
    if video_tracks(call) + asks > call.limits.max_video_tracks {
        joiner.camera = false;
        joiner.screen = false;
    }
    call.participants.push(joiner.clone());
    joiner
}

/// Swap `old` for `joiner` in one step (§9.3, *The same call*).
pub(super) fn swap(
    inner: &Inner,
    state: &mut State,
    place: &Place,
    old: CallParticipant,
    mut joiner: CallParticipant,
) -> Told {
    let before = book::audience(state, place);
    state.calls.seats.remove(&old.session);
    joiner.role = old.role.clone();
    joiner.muted = old.muted;
    joiner.deafened = old.deafened;
    joiner.server_muted = old.server_muted;
    joiner.server_deafened = old.server_deafened;
    let call = call_at_mut(state, place).expect("the call is going");
    call.participants.retain(|p| p.session != old.session);
    let left = Left::because(ParticipantLeftReason::Switched);
    let gone = book::participant_event(call, ParticipantChange::Left, old, Some(left));
    let joined = seat_in(call, joiner);
    let came = book::participant_event(call, ParticipantChange::Joined, joined, None);
    book::summarize(inner, state, place);
    vec![(before, gone), (book::audience(state, place), came)]
}

/// Add `joiner` to the call going at `place`: a channel call's newcomer,
/// or a direct call's callee answering (§9.7, *Answering*).
pub(super) fn add(
    inner: &Inner,
    state: &mut State,
    place: &Place,
    mut joiner: CallParticipant,
) -> Told {
    let now = inner.now();
    if let Place::Direct(dm) = place {
        let rec = state.calls.direct.get_mut(dm).expect("the call is going");
        let answering = rec.call.state == CallState::Ringing && rec.callee == joiner.user;
        joiner.role = if rec.caller == joiner.user {
            CallRole::Caller
        } else {
            CallRole::Callee
        };
        if answering {
            rec.call.state = CallState::Active;
            rec.answered_at = Some(now);
        }
    }
    let call = call_at_mut(state, place).expect("the call is going");
    let joined = seat_in(call, joiner);
    let event = book::participant_event(call, ParticipantChange::Joined, joined, None);
    book::summarize(inner, state, place);
    vec![(book::audience(state, place), event)]
}

/// Start a call at `place` with `joiner` its first participant: a
/// channel's, `active`, or a direct one, ringing (§9.3, §9.7).
pub(super) fn start(
    inner: &Arc<Inner>,
    hosting: &CallHosting,
    state: &mut State,
    place: &Place,
    ring: Option<Ring>,
    mut joiner: CallParticipant,
) -> Told {
    let now = inner.now();
    let id = state.ids.next("call_");
    let (scope, call_state, video) = match place {
        Place::Channel { group, channel } => (
            CallScope::Channel {
                group_id: group.clone(),
                channel_id: channel.clone(),
            },
            CallState::Active,
            None,
        ),
        Place::Direct(dm) => (
            CallScope::Direct { dm_id: dm.clone() },
            CallState::Ringing,
            ring.as_ref().map(|r| r.video),
        ),
    };
    let mut limits = hosting.limits;
    match place {
        Place::Direct(_) => joiner.role = CallRole::Caller,
        Place::Channel { channel, .. } => {
            let call_limit = state.channels[channel].channel.call_limit;
            if let Some(l) = call_limit {
                limits.max_participants = limits.max_participants.min(l.get());
            }
        }
    }
    let mut call = Call {
        id,
        scope,
        state: call_state,
        topology: hosting.topology.clone(),
        video,
        started_by: joiner.user.clone(),
        started_at: now,
        limits,
        participants: Vec::new(),
        metadata: Vec::new(),
    };
    seat_in(&mut call, joiner);
    match place {
        Place::Channel { channel, .. } => {
            state.channels.get_mut(channel).expect("checked").going = Some(call.clone());
            book::summarize(inner, state, place);
        }
        Place::Direct(dm) => {
            let callee = ring.expect("a direct call starts ringing").callee;
            let caller = call.started_by.clone();
            let ring = state.calls.next_generation();
            state.calls.direct.insert(
                dm.clone(),
                DirectRec {
                    call: call.clone(),
                    caller,
                    callee,
                    ring,
                    answered_at: None,
                },
            );
            direct::ring_later(inner, hosting, dm.clone(), ring);
        }
    }
    let started = Event::CallStarted(CallEvent { call });
    vec![(book::audience(state, place), started)]
}

/// The call session (§9.3) of `session`, in the call at `place`.
pub(super) fn session_of(
    hosting: &CallHosting,
    state: &State,
    place: &Place,
    session: SessionId,
) -> CallSession {
    CallSession {
        call: call_at(state, place).expect("the call is going").clone(),
        session,
        ice_servers: hosting.ice_servers.clone(),
    }
}

/// Bind new participation `session` of `actor` in the call at `place` to
/// `conn`.
pub(super) fn bind(
    state: &mut State,
    session: &SessionId,
    actor: &Actor,
    conn: ConnId,
    place: &Place,
) {
    let generation = state.calls.next_generation();
    let seat = Seat {
        actor: actor.clone(),
        conn: Some(conn),
        place: place.clone(),
        generation,
    };
    state.calls.seats.insert(session.clone(), seat);
}
