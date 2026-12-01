//! What store format 4 (Postrinch 0.1.39) kept of a place's sides.

use serde::Deserialize;

use super::{Below, Mark, PlaceCursors, Run, Side, Stamp, State};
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
    /// What they say for certain of a place of `kind`. A run is kept, with
    /// all that goes with it. What does not say where a gap is, as a cursor
    /// to resume from with no run, is not gone on from: the side is read
    /// from its newest page again, and what is here of it stays.
    pub(crate) fn sides(self, kind: PlaceKind) -> PlaceCursors {
        let host = state(kind, self.reach, self.older, self.complete, self.live);
        let sent = state(
            kind,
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
    reach: Option<FlatReach>,
    older: Option<String>,
    complete: bool,
    resume: Option<String>,
) -> State {
    let Some(reach) = reach else {
        return State::Unknown;
    };
    match (reach.top, reach.bottom) {
        (Some(top), Some(bottom)) => State::Run {
            run: Run::new(top, bottom),
            below: match older {
                _ if complete => Below::End,
                Some(at) => Below::At(at),
                None => Below::Lost,
            },
            resume,
        },
        // An event may have moved where it resumes from past messages
        // missed: that it is empty is certain only where none did.
        (None, None) if resume.is_none() => match (complete, older) {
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
