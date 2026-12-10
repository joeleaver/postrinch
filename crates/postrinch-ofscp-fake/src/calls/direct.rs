//! Direct calls (§9.7): who the callee is, the ring and its replay to a
//! connection that authenticates mid-ring, `call.decline`, and the ring
//! that times out `missed`.

use std::sync::Arc;
use std::time::Duration;

use ofscp_core::wire::CallState;
use ofscp_core::ws::{CallEndReason, CallEvent, CallRef, Event};
use ofscp_core::{Actor, DmId};

use super::CallHosting;
use super::book;
use super::join::derives;
use crate::inner::Inner;
use crate::problem::{Outcome, Problem};
use crate::state::State;
use crate::ws::hub::{ConnId, Outgoing, To};

/// The callee a ring from `caller` in `dm` is for, checked as a DM
/// delivery is (§7.4 *Sending*): `to`, when given, names a local user
/// other than the caller and `dm` derives from the two; without `to`, the
/// local user `dm` derives with. A mismatch is `not_found` (§9.7).
pub(super) fn callee(
    inner: &Inner,
    state: &State,
    caller: &Actor,
    dm: &DmId,
    to: Option<&Actor>,
) -> Outcome<Actor> {
    let found = match to {
        Some(to) => {
            let local = state.local_user(&inner.authority, to).is_some();
            (local && derives(dm, caller, to)).then(|| to.clone())
        }
        None => state.local_participant(&inner.authority, dm, caller),
    };
    found.ok_or_else(|| Problem::not_found("no such conversation"))
}

/// `call.ring` for the call ringing in `dm`, to every authenticated
/// connection of its callee (§9.7).
pub(super) fn ring(inner: &Inner, state: &State, dm: &DmId) {
    let Some(rec) = state.calls.direct.get(dm) else {
        return;
    };
    let event = Event::CallRing(CallEvent {
        call: rec.call.clone(),
    });
    let callee = std::slice::from_ref(&rec.callee);
    inner.hub.publish(To::Actors(callee, None), &event, None, 1);
}

/// Ring `conn` too, for each call ringing for `actor`, which it just
/// authenticated as (§9.7: "a device that reconnects mid-ring rings too").
pub(crate) fn ring_on_authenticate(inner: &Inner, conn: ConnId, actor: &Actor) {
    let state = inner.state.lock().unwrap();
    let ringing = state
        .calls
        .direct
        .values()
        .filter(|d| d.callee == *actor && d.call.state == CallState::Ringing);
    for rec in ringing {
        let event = Event::CallRing(CallEvent {
            call: rec.call.clone(),
        });
        inner.hub.send(conn, Outgoing::event(event, None));
    }
}

/// After `ringSeconds`, end the call in `dm` `missed`, if it is the ring
/// `generation` and still rings.
pub(super) fn ring_later(inner: &Arc<Inner>, hosting: &CallHosting, dm: DmId, generation: u64) {
    let inner = inner.clone();
    let after = Duration::from_secs(u64::from(hosting.ring_seconds));
    tokio::spawn(async move {
        tokio::time::sleep(after).await;
        let mut state = inner.state.lock().unwrap();
        let ringing = state
            .calls
            .direct
            .get(&dm)
            .is_some_and(|d| d.ring == generation && d.call.state == CallState::Ringing);
        if ringing {
            let place = book::Place::Direct(dm);
            book::finish(&inner, &mut state, &place, CallEndReason::Missed, None);
        }
    });
}

/// `call.decline` (§9.7): the callee ends the call ringing for it,
/// `declined`, after a `call.declined` acknowledgement.
pub(super) fn decline(
    inner: &Inner,
    conn: ConnId,
    actor: &Actor,
    corr: &str,
    cmd: CallRef,
) -> Outcome<()> {
    let mut state = inner.state.lock().unwrap();
    let dm = state
        .calls
        .direct
        .iter()
        .find(|(_, d)| {
            d.call.id == cmd.call && d.call.state == CallState::Ringing && d.callee == *actor
        })
        .map(|(dm, _)| dm.clone())
        .ok_or_else(|| Problem::not_found("no call is ringing for you by that id"))?;
    let ack = Event::CallDeclined(cmd);
    inner
        .hub
        .send(conn, Outgoing::event(ack, Some(corr.to_owned())));
    let place = book::Place::Direct(dm);
    book::finish(
        inner,
        &mut state,
        &place,
        CallEndReason::Declined,
        Some(actor.clone()),
    );
    Ok(())
}
