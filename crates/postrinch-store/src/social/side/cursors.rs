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

    /// Each side's run, where it has one, is not to be trusted (store
    /// format 8): [`Side::run_forgotten`]. Whether either had one.
    pub fn runs_forgotten(&mut self) -> bool {
        let host = self.host.run_forgotten(Stamp::fresh());
        let sent = self.sent.run_forgotten(Stamp::fresh());
        host || sent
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

#[cfg(test)]
mod tests {
    use super::super::{Mark, NewestPage, State};
    use super::*;

    fn read(marks: &[Mark], next: Option<&str>) -> Side {
        let mut side = Side::default();
        let asked = side.clone();
        let page = NewestPage {
            marks: marks.to_vec(),
            resume: Some("live".into()),
            next: next.map(str::to_owned),
        };
        assert!(side.begin(&asked, page, Stamp::fresh()));
        side
    }

    #[test]
    fn runs_forgotten_take_only_runs() {
        let mark = Mark {
            at: 10,
            id: "m1".into(),
        };
        let mut not_there = Side::default();
        let asked = not_there.clone();
        assert!(not_there.not_there(&asked, false));
        let mut named = Side::default();
        named.named(Stamp::fresh());
        let sides = [
            (read(std::slice::from_ref(&mark), Some("o1")), true),
            (read(std::slice::from_ref(&mark), None), true),
            (read(&[], Some("o1")), false),
            (read(&[], None), false),
            (not_there, false),
            (named, false),
            (Side::default(), false),
        ];
        for (side, had) in sides {
            let mut cursors = PlaceCursors::of(side.clone(), side.clone());
            assert_eq!(cursors.runs_forgotten(), had, "{side:?}");
            for sent in [false, true] {
                let now = cursors.side(sent);
                if had {
                    assert_eq!(now.state, State::Unknown);
                    assert_ne!(now.stamp, side.stamp);
                } else {
                    assert_eq!(now, &side);
                }
            }
            // Again, it changes nothing.
            let was = cursors.clone();
            assert!(!cursors.runs_forgotten());
            assert_eq!(cursors, was);
        }
    }
}
