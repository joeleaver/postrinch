//! Signals between the sessions of a `mesh` call (§9.4), as the host
//! relays them: watched by a test, or held back as a slow network would,
//! so that what two sessions send each other crosses.

use std::sync::{MutexGuard, PoisonError};

use ofscp_core::wire::{SessionId, Signal, SignalPeer};
use ofscp_core::ws::{CallSignalEvent, Event};
use ofscp_core::{Actor, LocalId};
use tokio::sync::mpsc;

use super::book::{self, call_at};
use crate::FakeProvider;
use crate::inner::Inner;
use crate::state::State;
use crate::ws::hub::Outgoing;

/// A signal from one session of a call to another, as the host relays it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MeshSignal {
    /// The call.
    pub call: LocalId,
    /// The sender's session.
    pub from: SessionId,
    /// Who sent it.
    pub from_user: Actor,
    /// The session it is for.
    pub to: SessionId,
    /// What it carries.
    pub signal: Signal,
}

/// What a test asked of the relay.
#[derive(Default)]
pub(crate) struct Relay {
    /// Where a copy of each signal goes.
    watch: Option<mpsc::UnboundedSender<MeshSignal>>,
    /// Signals held, in the order they came, while holding.
    held: Option<Vec<MeshSignal>>,
}

impl FakeProvider {
    /// A copy of every signal between sessions from now on, as the host
    /// takes it to relay, until the next call: whether it is then
    /// delivered, held ([`Self::hold_mesh_signals`]), or dropped because
    /// its addressee is suspended.
    pub fn mesh_signals(&self) -> mpsc::UnboundedReceiver<MeshSignal> {
        let (tx, rx) = mpsc::unbounded_channel();
        relay_of(&self.inner).watch = Some(tx);
        rx
    }

    /// Hold the signals between sessions rather than relay them, until
    /// [`Self::release_mesh_signals`].
    pub fn hold_mesh_signals(&self) {
        let mut relay = relay_of(&self.inner);
        relay.held.get_or_insert_with(Vec::new);
    }

    /// Relay the signals held, in the order they came, and later ones at
    /// once again. Each goes as if sent now: not to a session that is
    /// suspended, or has left the call.
    pub fn release_mesh_signals(&self) {
        let held = relay_of(&self.inner).held.take();
        let state = self.inner.state.lock().unwrap();
        for signal in held.unwrap_or_default() {
            deliver(&self.inner, &state, signal);
        }
    }
}

/// What a test asked of the relay. A panic elsewhere while it was held
/// leaves nothing half-done in it (a sender, and a list pushed to whole),
/// so a poisoned lock is taken as it is rather than failing every later
/// signal of every call.
fn relay_of(inner: &Inner) -> MutexGuard<'_, Relay> {
    inner.relay.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Relay `signal`, its addressee checked to be in the call: to its
/// session's one connection, unless a test holds signals.
pub(crate) fn relay(inner: &Inner, state: &State, signal: MeshSignal) {
    let mut relay = relay_of(inner);
    if let Some(watch) = relay.watch.as_ref() {
        // A test that stopped watching drops it.
        let _ = watch.send(signal.clone());
    }
    if let Some(held) = relay.held.as_mut() {
        held.push(signal);
        return;
    }
    drop(relay);
    deliver(inner, state, signal);
}

/// Deliver `signal` now, if its addressee is still in the call and bound
/// to a connection (a suspended one's signals are dropped, §9.3).
fn deliver(inner: &Inner, state: &State, signal: MeshSignal) {
    let in_call = book::place_of(state, &signal.call)
        .and_then(|place| call_at(state, &place))
        .is_some_and(|c| c.participants.iter().any(|p| p.session == signal.to));
    let conn = state.calls.seats.get(&signal.to).and_then(|s| s.conn);
    let (true, Some(conn)) = (in_call, conn) else {
        return;
    };
    let event = Event::CallSignal(CallSignalEvent {
        call: signal.call,
        from: SignalPeer::Session(signal.from),
        from_user: Some(signal.from_user),
        signal: signal.signal,
    });
    inner.hub.send(conn, Outgoing::event(event, None));
}
