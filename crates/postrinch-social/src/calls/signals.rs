//! The signals a line sent on its connection, by frame id: no answer
//! acknowledges a signal, so a refusal is told by its `correlationId`
//! (§9.4), and an `error` naming anything else (a late answer to a
//! command that timed out, say) is not one.

use std::collections::{HashSet, VecDeque};

/// The most recent signals kept. A refusal follows its signal at once,
/// as the host checks it on arrival (§9.4, §9.9); a negotiation sends a
/// few dozen at most, so the window is many negotiations deep.
const KEPT: usize = 512;

/// The ids of the signals sent last on a connection.
#[derive(Debug, Default)]
pub(crate) struct SentSignals {
    order: VecDeque<String>,
    ids: HashSet<String>,
}

impl SentSignals {
    /// Keep `id`, a signal's frame id, forgetting the oldest past
    /// [`KEPT`].
    pub fn sent(&mut self, id: String) {
        if !self.ids.insert(id.clone()) {
            return;
        }
        self.order.push_back(id);
        if self.order.len() > KEPT
            && let Some(oldest) = self.order.pop_front()
        {
            self.ids.remove(&oldest);
        }
    }

    /// Whether `id` is a signal sent here, forgetting it: a refusal
    /// answers a signal once.
    pub fn refused(&mut self, id: &str) -> bool {
        if !self.ids.remove(id) {
            return false;
        }
        self.order.retain(|kept| kept != id);
        true
    }

    /// Forget every signal: the connection they were sent on is gone,
    /// and frame ids are only unique within one (§7.1).
    pub fn clear(&mut self) {
        self.order.clear();
        self.ids.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_signal_sent_is_refused_and_only_once() {
        let mut sent = SentSignals::default();
        sent.sent("c7".into());
        assert!(!sent.refused("c6"), "not a signal");
        assert!(sent.refused("c7"));
        assert!(!sent.refused("c7"), "refused already");
    }

    #[test]
    fn the_oldest_are_forgotten_past_the_window() {
        let mut sent = SentSignals::default();
        for n in 0..=KEPT {
            sent.sent(format!("c{n}"));
        }
        assert!(!sent.refused("c0"));
        assert!(sent.refused("c1"));
        assert!(sent.refused(&format!("c{KEPT}")));
        sent.clear();
        assert!(!sent.refused("c2"));
    }
}
