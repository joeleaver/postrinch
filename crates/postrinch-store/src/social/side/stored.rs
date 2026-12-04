//! What store format 4 (Postrinch 0.1.39) kept of a place's sides.

use serde::Deserialize;

use super::{Mark, PlaceCursors, Side, Stamp, State};
use crate::social::PlaceKind;

/// A place's cursors as format 4 kept them: each side's parts apart.
#[derive(Debug, Deserialize)]
pub(crate) struct FlatCursors {
    live: Option<String>,
    older: Option<String>,
    complete: bool,
    #[serde(default)]
    sent: Option<String>,
    #[serde(default)]
    older_sent: Option<String>,
    #[serde(default)]
    sent_complete: bool,
    #[serde(default)]
    reach: Option<FlatReach>,
    #[serde(default)]
    reach_sent: Option<FlatReach>,
}

#[derive(Debug, Deserialize)]
struct FlatReach {
    top: Option<Mark>,
    bottom: Option<Mark>,
}

impl FlatCursors {
    /// What they say for certain of a place of `kind`; `here` is whether
    /// any of the place's messages are here, of either side.
    ///
    /// No run is kept. 0.1.39 could begin one from a page read while
    /// messages were being missed above it, or take an edit for a sign that
    /// all was here, and such a run reads as a whole one does: the side is
    /// read from its newest page again, what is here of it stays, and what
    /// is below is fetched again on scrolling. Only a side read and found
    /// empty, or that the provider knew nothing of, is kept, and only where
    /// nothing says otherwise.
    pub(crate) fn sides(self, kind: PlaceKind, here: bool) -> PlaceCursors {
        let host = state(kind, here, self.reach, self.older, self.complete, self.live);
        let sent = state(
            kind,
            here,
            self.reach_sent,
            self.older_sent,
            self.sent_complete,
            self.sent,
        );
        let side = |state| Side {
            stamp: Stamp::fresh(),
            state,
        };
        PlaceCursors::of(side(host), side(sent))
    }
}

fn state(
    kind: PlaceKind,
    here: bool,
    reach: Option<FlatReach>,
    older: Option<String>,
    complete: bool,
    resume: Option<String>,
) -> State {
    match reach {
        // That it is empty is certain only where no event may have moved
        // where it resumes from past messages missed, and no message is
        // here that it may hold: one of the person's own kept from its
        // answer, or one an event brought that began no run. Which side a
        // message is of is its provider's to say, so any of the place's
        // counts for both.
        Some(FlatReach {
            top: None,
            bottom: None,
        }) if resume.is_none() && !here => match (complete, older) {
            // From a `404` or from a page, which nothing tells apart.
            (true, _) if kind == PlaceKind::Conversation => State::NotThere,
            (true, _) => State::Empty {
                older: None,
                resume: None,
            },
            (false, Some(older)) => State::Empty {
                older: Some(older),
                resume: None,
            },
            (false, None) => State::Unknown,
        },
        _ => State::Unknown,
    }
}
