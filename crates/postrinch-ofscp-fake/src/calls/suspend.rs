//! §9.3 *Disconnects*: when a connection ends, each participation bound
//! to it is suspended, and ended `disconnected` once the grace has passed
//! unless a `resume` took it over first.

use std::sync::Arc;

use ofscp_core::wire::SessionId;
use ofscp_core::ws::ParticipantLeftReason;

use super::book::{self, Left};
use crate::inner::Inner;
use crate::ws::hub::ConnId;

/// Suspend every participation bound to `conn`, which just ended.
pub(crate) fn disconnected(inner: &Arc<Inner>, conn: ConnId) {
    let Some(grace) = inner.settings().calls.map(|c| c.grace) else {
        return;
    };
    let mut state = inner.state.lock().unwrap();
    let bound: Vec<SessionId> = state
        .calls
        .seats
        .iter()
        .filter(|(_, seat)| seat.conn == Some(conn))
        .map(|(session, _)| session.clone())
        .collect();
    for session in bound {
        let generation = state.calls.next_generation();
        let seat = state.calls.seats.get_mut(&session).expect("listed");
        seat.conn = None;
        seat.generation = generation;
        let inner = inner.clone();
        tokio::spawn(async move {
            tokio::time::sleep(grace).await;
            let mut state = inner.state.lock().unwrap();
            let place = match state.calls.seats.get(&session) {
                Some(s) if s.conn.is_none() && s.generation == generation => s.place.clone(),
                _ => return,
            };
            let left = Left::because(ParticipantLeftReason::Disconnected);
            book::remove(&inner, &mut state, &place, &session, left);
        });
    }
}
