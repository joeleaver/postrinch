//! `call.join` (§9.3): checked in the order §9.3 gives, then a resume, a
//! swap within the same call, or a new participation, which may start a
//! channel's call or ring a direct one (§9.7).

use std::sync::Arc;

use ofscp_core::wire::{CallParticipant, CallRole, ChannelType, ErrorCode, SessionId};
use ofscp_core::ws::{CallJoin, CallTarget, Event, ParticipantChange, ParticipantLeftReason};
use ofscp_core::{Actor, DmId};

use super::CallHosting;
use super::book::{self, Left, Place, call_at};
use super::direct;
use super::enter::{self, Ring};
use crate::inner::Inner;
use crate::problem::{Outcome, Problem};
use crate::state::State;
use crate::ws::hub::{ConnId, Outgoing};

/// Answer a `call.join` from `actor` on `conn`: `call.joined` with the
/// command's id, then the events §9.8 gives, all under the state lock so
/// no later change is told between them.
pub(super) fn join(
    inner: &Arc<Inner>,
    hosting: &CallHosting,
    conn: ConnId,
    actor: &Actor,
    corr: &str,
    cmd: CallJoin,
) -> Outcome<()> {
    // Step 1: ofscp-core refuses a malformed join, `deafened` without
    // `muted` included, before it gets here.
    let mut state = inner.state.lock().unwrap();
    let place = checked_target(inner, hosting, &state, actor, &cmd.target)?;
    if let Some(session) = cmd
        .resume
        .as_ref()
        .filter(|s| resumable(&state, s, actor, &place))
    {
        resume(
            inner,
            hosting,
            &mut state,
            conn,
            corr,
            &place,
            session.clone(),
        );
        return Ok(());
    }
    check_room(hosting, &state, actor, &place)?;
    // One call at a time (§9.3): the same call swaps in place; another
    // ends first, as a `call.leave` would.
    let mine = participation_of(&state, actor);
    if let Some((old_place, old)) = mine.clone().filter(|(p, _)| *p != place) {
        let left = Left::because(ParticipantLeftReason::Switched);
        book::remove(inner, &mut state, &old_place, &old.session, left);
    }
    let kept = mine.filter(|(p, _)| *p == place).map(|(_, old)| old);
    let session = book::new_session(&mut state);
    let mut joiner = book::participant(session.clone(), actor, CallRole::Participant, inner.now());
    joiner.muted = cmd.muted.unwrap_or(false);
    joiner.deafened = cmd.deafened.unwrap_or(false);
    joiner.camera = cmd.camera.unwrap_or(false);
    enter::bind(&mut state, &session, actor, conn, &place);
    let starts = call_at(&state, &place).is_none();
    let told = match (kept, &cmd.target) {
        (Some(old), _) => enter::swap(inner, &mut state, &place, old, joiner),
        (None, _) if !starts => enter::add(inner, &mut state, &place, joiner),
        (None, CallTarget::Direct { dm_id, to }) => {
            let callee = direct::callee(inner, &state, actor, dm_id, to.as_ref())?;
            let video = cmd.video.unwrap_or(false);
            let ring = Some(Ring { callee, video });
            enter::start(inner, hosting, &mut state, &place, ring, joiner)
        }
        (None, CallTarget::Channel { .. }) => {
            enter::start(inner, hosting, &mut state, &place, None, joiner)
        }
    };
    // The answer first, then what the others are told (§9.3).
    let ack = Event::CallJoined(enter::session_of(hosting, &state, &place, session));
    inner
        .hub
        .send(conn, Outgoing::event(ack, Some(corr.to_owned())));
    for (audience, event) in &told {
        book::tell(inner, audience, event);
    }
    if let (Place::Direct(dm), true) = (&place, starts) {
        direct::ring(inner, &state, dm);
    }
    Ok(())
}

/// Steps 2 and 3 of §9.3: the place the target names, if `actor` may join
/// a call there.
fn checked_target(
    inner: &Inner,
    hosting: &CallHosting,
    state: &State,
    actor: &Actor,
    target: &CallTarget,
) -> Outcome<Place> {
    match target {
        CallTarget::Channel {
            group_id,
            channel_id,
        } => {
            let (g, c) = state
                .channel(group_id, channel_id)
                .filter(|(g, c)| g.can_read(&c.channel, Some(actor)))
                .ok_or_else(|| Problem::not_found("no such channel"))?;
            if c.channel.kind != ChannelType::Call {
                return Err(Problem::bad_request("not a call channel"));
            }
            if !g.may_call(&c.channel, actor, "call:join") {
                return Err(Problem::forbidden(
                    "joining this channel's call needs call:join",
                ));
            }
            Ok(Place::Channel {
                group: group_id.clone(),
                channel: channel_id.clone(),
            })
        }
        CallTarget::Direct { dm_id, to } => {
            // §9.1: a host without `directCalls` answers as for a DM it
            // does not hold.
            if !hosting.direct_calls {
                return Err(Problem::not_found("this provider hosts no direct calls"));
            }
            match state.calls.direct.get(dm_id) {
                // §9.7 *Who is a participant*: the call's two parties.
                Some(d) if d.caller == *actor || d.callee == *actor => Ok(()),
                Some(_) => Err(Problem::not_found("no such conversation")),
                None => direct::callee(inner, state, actor, dm_id, to.as_ref()).map(|_| ()),
            }?;
            Ok(Place::Direct(dm_id.clone()))
        }
    }
}

/// Step 4 of §9.3: room for `actor`, leaving its own participation out of
/// the count.
fn check_room(hosting: &CallHosting, state: &State, actor: &Actor, place: &Place) -> Outcome<()> {
    let Some(call) = call_at(state, place) else {
        return Ok(());
    };
    let others = call
        .participants
        .iter()
        .filter(|p| p.user != *actor)
        .count();
    let others = u32::try_from(others).unwrap_or(u32::MAX);
    // The topology's hard cap; a channel's `callLimit` below it is also
    // in `call.limits`, but actors with `call:move` may exceed that (§9.6).
    if others >= hosting.limits.max_participants {
        return Err(full("the call is full"));
    }
    if let Place::Channel { group, channel } = place {
        let (g, c) = state.channel(group, channel).expect("checked");
        let over = c.channel.call_limit.is_some_and(|l| others >= l.get());
        if over && !g.may_call(&c.channel, actor, "call:move") {
            return Err(full("the channel's call is at its callLimit"));
        }
    }
    Ok(())
}

fn full(detail: &str) -> Problem {
    Problem::new(ErrorCode::CallFull, detail)
}

/// The call `actor` is in on this host, and its participant there.
fn participation_of(state: &State, actor: &Actor) -> Option<(Place, CallParticipant)> {
    let channel_calls = state.channels.values().filter_map(|c| c.going.as_ref());
    let direct_calls = state.calls.direct.values().map(|d| &d.call);
    channel_calls.chain(direct_calls).find_map(|call| {
        let p = call.participants.iter().find(|p| p.user == *actor)?;
        Some((Place::of(&call.scope), p.clone()))
    })
}

/// Whether `session` is a participation of `actor` in the call at `place`
/// that a resume may take over (§9.3, *Reconnecting*).
fn resumable(state: &State, session: &SessionId, actor: &Actor, place: &Place) -> bool {
    state
        .calls
        .seats
        .get(session)
        .is_some_and(|s| s.actor == *actor && s.place == *place)
}

/// Bind `session` to `conn`, keeping all it was, and tell the others.
fn resume(
    inner: &Arc<Inner>,
    hosting: &CallHosting,
    state: &mut State,
    conn: ConnId,
    corr: &str,
    place: &Place,
    session: SessionId,
) {
    let generation = state.calls.next_generation();
    let seat = state.calls.seats.get_mut(&session).expect("resumable");
    seat.conn = Some(conn);
    seat.generation = generation;
    let ack = Event::CallJoined(enter::session_of(hosting, state, place, session.clone()));
    inner
        .hub
        .send(conn, Outgoing::event(ack, Some(corr.to_owned())));
    let call = call_at(state, place).expect("resumable");
    let me = call
        .participants
        .iter()
        .find(|p| p.session == session)
        .cloned()
        .expect("resumable");
    let mut event = book::participant_event(call, ParticipantChange::Updated, me, None);
    if let Event::CallParticipant(e) = &mut event {
        e.resumed = true;
    }
    let audience = book::audience(state, place);
    book::tell(inner, &audience, &event);
}

/// Whether `dm` is between `a` and `b`.
pub(super) fn derives(dm: &DmId, a: &Actor, b: &Actor) -> bool {
    a != b && DmId::derive(a, b) == *dm
}
