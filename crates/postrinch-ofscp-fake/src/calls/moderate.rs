//! Moderating a channel call (§9.6): server mute and deafen, remove,
//! move, and end. Each answers `404` for a channel the caller cannot read,
//! with no call, or a target who is not a participant; then `403` for a
//! missing permission, the owner as target, or a failed subset rule.

use std::sync::Arc;

use ofscp_core::wire::{
    CallMoveRequest, CallParticipant, CallParticipantUpdate, ChannelType, ErrorCode, SessionId,
};
use ofscp_core::ws::{CallEndReason, Event, ParticipantChange, ParticipantLeftReason};
use ofscp_core::{Actor, LocalId};

use super::CallHosting;
use super::book::{self, Left, Place, call_at, call_at_mut};
use super::enter;
use crate::inner::Inner;
use crate::problem::{Outcome, Problem};
use crate::state::State;
use crate::state::groups::OWNER;
use crate::state::invites::holds_all_of;
use crate::ws::hub::Outgoing;

/// The place of `channel`'s call, if `caller` can read the channel and a
/// call is going there.
fn going(state: &State, group: &LocalId, channel: &LocalId, caller: &Actor) -> Outcome<Place> {
    let readable = state
        .channel(group, channel)
        .is_some_and(|(g, c)| g.can_read(&c.channel, Some(caller)));
    let place = Place::Channel {
        group: group.clone(),
        channel: channel.clone(),
    };
    match call_at(state, &place) {
        Some(_) if readable => Ok(place),
        _ => Err(Problem::not_found("no call is going in that channel")),
    }
}

/// `user`'s participant in the call at `place`.
fn participant(state: &State, place: &Place, user: &Actor) -> Outcome<CallParticipant> {
    call_at(state, place)
        .and_then(|c| c.participants.iter().find(|p| p.user == *user))
        .cloned()
        .ok_or_else(|| Problem::not_found("not a participant of this call"))
}

/// May `caller` take call action `action` in the channel at `place`?
fn may(state: &State, place: &Place, caller: &Actor, action: &str) -> Outcome<()> {
    let Place::Channel { group, channel } = place else {
        unreachable!("only channel calls are moderated")
    };
    let (g, c) = state.channel(group, channel).expect("going");
    if g.may_call(&c.channel, caller, action) {
        Ok(())
    } else {
        Err(Problem::forbidden(format!("this needs {action}")))
    }
}

/// The owner is never a target, and a member target must hold no
/// permission the caller lacks (§5.7, the subset rule).
fn targetable(state: &State, place: &Place, caller: &Actor, target: &Actor) -> Outcome<()> {
    let Place::Channel { group, .. } = place else {
        unreachable!("only channel calls are moderated")
    };
    let g = &state.groups[group];
    let target_role = g.role_of(Some(target));
    if g.group.owner == *target || target_role.is_some_and(|r| r == OWNER) {
        return Err(Problem::forbidden("the owner is never a target"));
    }
    let caller_role = g.role_of(Some(caller)).map(String::as_str).unwrap_or("");
    match target_role {
        Some(role) if !holds_all_of(&g.group, caller_role, role) => Err(Problem::forbidden(
            "the target holds a permission the caller lacks",
        )),
        _ => Ok(()),
    }
}

/// The call at `place`, `user`'s participant in it, after every check
/// for `actions`.
fn checked(
    state: &State,
    group: &LocalId,
    channel: &LocalId,
    caller: &Actor,
    user: &Actor,
    actions: &[&str],
) -> Outcome<(Place, CallParticipant)> {
    let place = going(state, group, channel, caller)?;
    let target = participant(state, &place, user)?;
    for action in actions {
        may(state, &place, caller, action)?;
    }
    targetable(state, &place, caller, user)?;
    Ok((place, target))
}

/// `PATCH …/call/participants/{userRef}`: the participant as it now
/// stands, and `updated` with `by` when anything changed. A body setting
/// neither flag does not match `call-participant-update-request.json`
/// (§9.6, at least one of them): `400`, changing nothing.
pub(crate) fn set_flags(
    inner: &Inner,
    caller: &Actor,
    group: &LocalId,
    channel: &LocalId,
    user: &Actor,
    change: CallParticipantUpdate,
) -> Outcome<CallParticipant> {
    if change.server_muted.is_none() && change.server_deafened.is_none() {
        return Err(Problem::bad_request(
            "set serverMuted or serverDeafened, or both",
        ));
    }
    let mut state = inner.state.lock().unwrap();
    let mut actions = Vec::new();
    if change.server_muted.is_some() {
        actions.push("call:mute");
    }
    if change.server_deafened.is_some() {
        actions.push("call:deafen");
    }
    let (place, was) = checked(&state, group, channel, caller, user, &actions)?;
    let now = CallParticipant {
        server_muted: change.server_muted.unwrap_or(was.server_muted),
        server_deafened: change.server_deafened.unwrap_or(was.server_deafened),
        ..was.clone()
    };
    if now == was {
        return Ok(now);
    }
    let call = call_at_mut(&mut state, &place).expect("going");
    let at = call
        .participants
        .iter()
        .position(|p| p.session == was.session);
    call.participants[at.expect("checked")] = now.clone();
    let mut event = book::participant_event(call, ParticipantChange::Updated, now.clone(), None);
    if let Event::CallParticipant(e) = &mut event {
        e.by = Some(caller.clone());
    }
    let audience = book::audience(&state, &place);
    book::tell(inner, &audience, &event);
    Ok(now)
}

/// `DELETE …/call/participants/{userRef}`: the participation ends
/// `removed`, with `by`.
pub(crate) fn remove(
    inner: &Inner,
    caller: &Actor,
    group: &LocalId,
    channel: &LocalId,
    user: &Actor,
) -> Outcome<()> {
    let mut state = inner.state.lock().unwrap();
    let (place, target) = checked(&state, group, channel, caller, user, &["call:remove"])?;
    let left = Left {
        reason: ParticipantLeftReason::Removed,
        by: Some(caller.clone()),
        moved_to: None,
    };
    book::remove(inner, &mut state, &place, &target.session, left);
    Ok(())
}

/// `POST …/call/participants/{userRef}/move`: the participation ends
/// `moved`, and a new one in `to`'s call, bound to the same connection,
/// is told to it with `call.moved`. The participant as it is there.
pub(crate) fn move_to(
    inner: &Arc<Inner>,
    hosting: &CallHosting,
    caller: &Actor,
    group: &LocalId,
    channel: &LocalId,
    user: &Actor,
    to: CallMoveRequest,
) -> Outcome<CallParticipant> {
    let mut state = inner.state.lock().unwrap();
    let (place, target) = checked(&state, group, channel, caller, user, &["call:move"])?;
    let into = Place::Channel {
        group: group.clone(),
        channel: to.channel_id.clone(),
    };
    let (g, c) = state
        .channel(group, &to.channel_id)
        .filter(|(_, c)| c.channel.kind == ChannelType::Call && to.channel_id != *channel)
        .ok_or_else(|| Problem::bad_request("the target is not another call channel here"))?;
    if !g.may_call(&c.channel, caller, "call:move") {
        return Err(Problem::forbidden("this needs call:move in the target too"));
    }
    if !g.can_read(&c.channel, Some(user)) || !g.may_call(&c.channel, user, "call:join") {
        return Err(Problem::forbidden(
            "the participant may not join the target's call",
        ));
    }
    let Some(conn) = state.calls.seats.get(&target.session).and_then(|s| s.conn) else {
        return Err(Problem::conflict("a suspended participant cannot be moved"));
    };
    let there = call_at(&state, &into).map_or(0, |c| c.participants.len());
    if u32::try_from(there).unwrap_or(u32::MAX) >= hosting.limits.max_participants {
        return Err(Problem::new(
            ErrorCode::CallFull,
            "the target's call is full",
        ));
    }
    let left = Left {
        reason: ParticipantLeftReason::Moved,
        by: Some(caller.clone()),
        moved_to: Some(to.channel_id.clone()),
    };
    book::remove(inner, &mut state, &place, &target.session, left);
    let session: SessionId = book::new_session(&mut state);
    // Its media flags go with it, within the target's cap; the server
    // flags last only for the participation (§9.6).
    let mut moved = book::participant(session.clone(), user, target.role, inner.now());
    moved.muted = target.muted;
    moved.deafened = target.deafened;
    moved.camera = target.camera;
    moved.screen = target.screen;
    enter::bind(&mut state, &session, user, conn, &into);
    let told = if call_at(&state, &into).is_some() {
        enter::add(inner, &mut state, &into, moved)
    } else {
        enter::start(inner, hosting, &mut state, &into, None, moved)
    };
    let call_session = enter::session_of(hosting, &state, &into, session.clone());
    let now = call_session
        .call
        .participants
        .iter()
        .find(|p| p.session == session)
        .cloned()
        .expect("just added");
    let moved_event = Event::CallMoved(call_session);
    inner.hub.send(conn, Outgoing::event(moved_event, None));
    for (audience, event) in &told {
        book::tell(inner, audience, event);
    }
    Ok(now)
}

/// `POST …/call/end`: every participation ends, then the call, `ended`
/// with `endedBy`.
pub(crate) fn end(
    inner: &Inner,
    caller: &Actor,
    group: &LocalId,
    channel: &LocalId,
) -> Outcome<()> {
    let mut state = inner.state.lock().unwrap();
    let place = going(&state, group, channel, caller)?;
    may(&state, &place, caller, "call:end")?;
    let by = Some(caller.clone());
    book::finish(inner, &mut state, &place, CallEndReason::Ended, by);
    Ok(())
}
