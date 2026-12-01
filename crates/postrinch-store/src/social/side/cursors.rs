//! How far a place has been read: each of its providers' sides.

use serde::{Deserialize, Serialize};

use super::{Side, Stamp};

/// How far a place has been read, on each side of it. A channel has one,
/// its host's. A conversation has home's, and, with someone on another
/// provider, that provider's, which holds the messages the person sent
/// (§7.4). Cursors are opaque, and valid only with the provider and the
/// place that gave them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlaceCursors {
    host: Side,
    sent: Side,
}

impl PlaceCursors {
    /// The side of the place's host, or, where `sent`, of the provider
    /// holding what the person sent in a conversation.
    pub fn side(&self, sent: bool) -> &Side {
        if sent { &self.sent } else { &self.host }
    }

    /// The same, for something that happened to it.
    pub fn side_mut(&mut self, sent: bool) -> &mut Side {
        if sent { &mut self.sent } else { &mut self.host }
    }

    /// The place's messages are no longer here.
    pub(crate) fn forgotten(&mut self) {
        for sent in [false, true] {
            self.side_mut(sent).forgotten(Stamp::fresh());
        }
    }

    /// Nothing is known of either side, though messages may be here.
    pub(crate) fn unread() -> Self {
        let mut cursors = Self::default();
        cursors.forgotten();
        cursors
    }

    pub(super) fn of(host: Side, sent: Side) -> Self {
        Self { host, sent }
    }
}
