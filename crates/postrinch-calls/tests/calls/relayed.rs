//! The signals the fake host relays between the sessions of a `mesh`
//! call, as a test reads them (`FakeProvider::mesh_signals`).

use postrinch_ofscp::ofscp_core::wire::{SessionId, Signal};
use postrinch_ofscp_fake::MeshSignal;
use tokio::sync::mpsc::UnboundedReceiver;

/// The signals the host relayed between sessions, in order.
pub struct Relayed {
    rx: UnboundedReceiver<MeshSignal>,
    seen: Vec<MeshSignal>,
}

impl Relayed {
    pub fn new(rx: UnboundedReceiver<MeshSignal>) -> Self {
        Self {
            rx,
            seen: Vec::new(),
        }
    }

    fn read(&mut self) {
        while let Ok(s) = self.rx.try_recv() {
            self.seen.push(s);
        }
    }

    pub fn len(&mut self) -> usize {
        self.read();
        self.seen.len()
    }

    fn between(&mut self, from: &SessionId, to: &SessionId) -> Vec<(usize, Signal)> {
        self.read();
        let pair = |s: &&MeshSignal| &s.from == from && &s.to == to;
        let seen = self.seen.iter().enumerate();
        seen.filter(|(_, s)| pair(s))
            .map(|(i, s)| (i, s.signal.clone()))
            .collect()
    }

    /// The SDP of the last offer or answer from `from` to `to`.
    pub fn last_description(&mut self, from: &SessionId, to: &SessionId) -> Option<String> {
        self.between(from, to)
            .into_iter()
            .filter_map(|(_, s)| sdp(&s))
            .next_back()
    }

    pub fn offers_since(&mut self, at: usize, from: &SessionId, to: &SessionId) -> usize {
        let offers = self.between(from, to).into_iter();
        offers
            .filter(|(i, s)| *i >= at && matches!(s, Signal::Offer { .. }))
            .count()
    }

    pub fn first_offer_since(
        &mut self,
        at: usize,
        from: &SessionId,
        to: &SessionId,
    ) -> Option<String> {
        let offers = self.between(from, to).into_iter();
        offers
            .filter(|(i, s)| *i >= at && matches!(s, Signal::Offer { .. }))
            .find_map(|(_, s)| sdp(&s))
    }
}

fn sdp(signal: &Signal) -> Option<String> {
    match signal {
        Signal::Offer { sdp, .. } | Signal::Answer { sdp, .. } => Some(sdp.clone()),
        _ => None,
    }
}

/// The `sess-id` of an SDP's `o=` line: a connection's own (§9.3).
pub fn sess_id(sdp: &str) -> Option<&str> {
    let origin = sdp.lines().find_map(|l| l.strip_prefix("o="))?;
    origin.split_whitespace().nth(1)
}

/// The first ICE username fragment of an SDP: new after an ICE restart.
pub fn ice_ufrag(sdp: &str) -> Option<&str> {
    sdp.lines()
        .find_map(|l| l.trim_end().strip_prefix("a=ice-ufrag:"))
}
