//! The call commands (§9.3–§9.5, §9.7): `call.join`, `call.leave`,
//! `call.update`, `call.signal` and `call.decline`. Each acts only for a
//! participation bound to the connection that sent it.

use std::sync::Arc;

use ofscp_core::wire::{CallParticipant, CallTopology, ErrorCode, SessionId, SignalPeer};
use ofscp_core::ws::{
    CallRef, CallSignal, CallSignalEvent, CallUpdate, CallUpdated, Command, Event,
    ParticipantChange, ParticipantLeftReason,
};
use ofscp_core::{Actor, LocalId};

use super::book::{self, Left, Place, call_at, call_at_mut};
use super::enter::video_tracks;
use super::{SfuSignal, direct, join};
use crate::inner::Inner;
use crate::problem::{Outcome, Problem};
use crate::state::State;
use crate::ws::hub::{ConnId, Outgoing};

/// Answer call command `cmd` from `actor` on `conn`. Acknowledgements go
/// straight to `conn`, so nothing is returned on success.
pub(crate) fn handle(
    inner: &Arc<Inner>,
    conn: ConnId,
    actor: &Actor,
    corr: &str,
    cmd: Command,
) -> Outcome<Option<Event>> {
    let Some(hosting) = inner.settings().calls else {
        // An unsupported standard command (§9.1, §12).
        return Err(Problem::bad_request("this provider hosts no calls"));
    };
    match cmd {
        Command::CallJoin(join) => join::join(inner, &hosting, conn, actor, corr, join),
        Command::CallLeave(r) => leave(inner, conn, corr, r),
        Command::CallUpdate(u) => update(inner, conn, corr, u),
        Command::CallSignal(s) => signal(inner, conn, actor, s),
        Command::CallDecline(r) => direct::decline(inner, conn, actor, corr, r),
        _ => unreachable!("only call commands are routed here"),
    }
    .map(|()| None)
}

/// The place of call `call` and the session bound to `conn` in it; else
/// `not_found` (§9.3, §9.4).
fn mine(state: &State, conn: ConnId, call: &LocalId) -> Outcome<(Place, SessionId)> {
    let not_in = || Problem::not_found("this connection is not in that call");
    let place = book::place_of(state, call).ok_or_else(not_in)?;
    let session = call_at(state, &place)
        .and_then(|c| state.calls.bound(conn, c))
        .ok_or_else(not_in)?;
    Ok((place, session))
}

/// `call.leave` (§9.3): `call.left`, then `left` with `reason: "left"`.
fn leave(inner: &Inner, conn: ConnId, corr: &str, cmd: CallRef) -> Outcome<()> {
    let mut state = inner.state.lock().unwrap();
    let (place, session) = mine(&state, conn, &cmd.call)?;
    let ack = Event::CallLeft(cmd);
    inner
        .hub
        .send(conn, Outgoing::event(ack, Some(corr.to_owned())));
    let left = Left::because(ParticipantLeftReason::Left);
    book::remove(inner, &mut state, &place, &session, left);
    Ok(())
}

/// `call.update` (§9.5): `call.updated` with the participant as it now
/// stands, then `updated` if anything changed.
fn update(inner: &Inner, conn: ConnId, corr: &str, cmd: CallUpdate) -> Outcome<()> {
    let mut state = inner.state.lock().unwrap();
    let (place, session) = mine(&state, conn, &cmd.call)?;
    let call = call_at_mut(&mut state, &place).expect("mine");
    let at = call
        .participants
        .iter()
        .position(|p| p.session == session)
        .expect("mine");
    let was = call.participants[at].clone();
    let now = CallParticipant {
        muted: cmd.muted.unwrap_or(was.muted),
        deafened: cmd.deafened.unwrap_or(was.deafened),
        camera: cmd.camera.unwrap_or(was.camera),
        screen: cmd.screen.unwrap_or(was.screen),
        ..was.clone()
    };
    if now.deafened && !now.muted {
        return Err(Problem::bad_request("a deafened participant is also muted"));
    }
    let others = video_tracks(call) - u32::from(was.camera) - u32::from(was.screen);
    let mine = u32::from(now.camera) + u32::from(now.screen);
    let raising = mine > u32::from(was.camera) + u32::from(was.screen);
    if raising && others + mine > call.limits.max_video_tracks {
        return Err(Problem::new(
            ErrorCode::VideoLimit,
            "the call is at its maxVideoTracks",
        ));
    }
    call.participants[at] = now.clone();
    let ack = Event::CallUpdated(CallUpdated {
        call: cmd.call,
        participant: now.clone(),
    });
    inner
        .hub
        .send(conn, Outgoing::event(ack, Some(corr.to_owned())));
    if now != was {
        let event = book::participant_event(call, ParticipantChange::Updated, now, None);
        book::summarize(inner, &mut state, &place);
        let audience = book::audience(&state, &place);
        book::tell(inner, &audience, &event);
    }
    Ok(())
}

/// `call.signal` (§9.4): to the named session's connection only, with
/// `from` and `fromUser`, or to the forwarding unit in `sfu`. A signal to
/// a suspended participant is dropped; none is acknowledged.
fn signal(inner: &Inner, conn: ConnId, actor: &Actor, cmd: CallSignal) -> Outcome<()> {
    let state = inner.state.lock().unwrap();
    let (place, from) = mine(&state, conn, &cmd.call)?;
    let call = call_at(&state, &place).expect("mine");
    let no_peer = || Problem::not_found("no such peer in this call");
    match cmd.to {
        SignalPeer::Sfu => {
            if call.topology != CallTopology::Sfu {
                return Err(no_peer());
            }
            if let Some(unit) = inner.sfu.lock().unwrap().as_ref() {
                // A unit that stopped listening drops it, as a dead one would.
                let _ = unit.send(SfuSignal {
                    call: cmd.call,
                    from,
                    from_user: actor.clone(),
                    signal: cmd.signal,
                });
            }
        }
        SignalPeer::Session(to) => {
            let peer = call.participants.iter().any(|p| p.session == to);
            if to == from || !peer {
                return Err(no_peer());
            }
            let Some(target) = state.calls.seats.get(&to).and_then(|s| s.conn) else {
                return Ok(());
            };
            let event = Event::CallSignal(CallSignalEvent {
                call: cmd.call,
                from: SignalPeer::Session(from),
                from_user: Some(actor.clone()),
                signal: cmd.signal,
            });
            inner.hub.send(target, Outgoing::event(event, None));
        }
    }
    Ok(())
}
