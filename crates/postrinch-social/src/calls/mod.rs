//! Calls (§9): taking part in a channel's call or a direct call, without
//! the media, which flows outside OFSCP.
//!
//! - [`crate::Social::call_place`] says where a place's calls are hosted
//!   and what that provider offers (`capabilities.calls`, §9.1).
//! - [`crate::Social::join_call`] joins a call channel's call, or rings
//!   the other person of a private conversation (§9.3, §9.7), on a
//!   socket of its own to the call's host (`line`): it hands back a
//!   [`CallHandle`] to act with and [`CallEvents`] to read what happens.
//!   The line reconnects by itself after a drop and resumes the
//!   participation (§9.3 *Reconnecting*), and nothing else: when it
//!   cannot, it ends [`CallEnd::NotBack`] (`line::comeback`).
//! - Rings come on the account's live home session (§9.7): see
//!   [`crate::LiveEvent::Ringing`] and [`crate::LiveEvent::RingEnded`],
//!   [`crate::Social::ringing`], [`crate::Social::answer_call`] and
//!   [`crate::Social::decline_call`].
//! - Moderation is over REST (§9.6): [`crate::Social::moderate_call`] and
//!   [`crate::Social::end_call`].
//!
//! A channel's call as the window lists it, without taking part, is kept
//! in the channel's record by the live session (`live::calls`). Direct
//! calls are not kept there: they are only this module's.

mod handle;
mod line;
mod model;
mod moderation;
mod place;
pub(crate) mod rings;
mod signals;

use postrinch_ofscp::ws::RequestError;
use postrinch_ofscp::{Error, Problem};

pub use handle::{CallEvents, CallHandle};
pub use model::{CallEnd, CallNews, NotBack};
pub use moderation::Moderation;
pub use place::CallPlace;
pub use rings::{IncomingCall, RingEnd, yields_to_ring};

use crate::SocialError;

/// How to come into a call (§9.3): the state to join with. `None` leaves
/// it to the host (not muted, not deafened, no camera). Deafened joins
/// muted, as a participant always is while deafened (§9.5).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JoinOptions {
    pub muted: Option<bool>,
    pub deafened: Option<bool>,
    pub camera: Option<bool>,
    /// For a ring: whether the call is offered with video (§9.7).
    pub video: Option<bool>,
}

/// A change to one's own state in a call (§9.5 `call.update`); `None`
/// leaves a field as it is.
///
/// The host refuses a change that would leave one deafened but not muted
/// (§9.5), so deafening also mutes, and unmuting while deafened also
/// undeafens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SelfChange {
    pub muted: Option<bool>,
    pub deafened: Option<bool>,
    pub camera: Option<bool>,
    pub screen: Option<bool>,
}

impl SelfChange {
    /// The change as sent, given whether one is deafened now.
    pub(crate) fn as_sent(self, deafened_now: bool) -> Self {
        let mut sent = self;
        if sent.deafened == Some(true) {
            sent.muted = Some(true);
        }
        if sent.muted == Some(false) && sent.deafened.is_none() && deafened_now {
            sent.deafened = Some(false);
        }
        sent
    }
}

impl JoinOptions {
    /// The options as sent: deafened joins muted (§9.3, §9.5).
    pub(crate) fn as_sent(self) -> Self {
        let mut sent = self;
        if sent.deafened == Some(true) {
            sent.muted = Some(true);
        }
        sent
    }
}

/// A command on a call's socket that failed: a refusal reads as the same
/// refusal over REST would (§7.3), so [`crate::said`] tells it by its code
/// (`call_full`, `video_limit`, `dm_refused`, …).
pub(crate) fn socket_error(authority: &str, error: RequestError) -> SocialError {
    match error {
        RequestError::Rejected(refusal) => SocialError::Transport(Error::Problem(Box::new(
            Problem::from_ws(authority, &refusal),
        ))),
        other => SocialError::Socket(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deafening_mutes() {
        let change = SelfChange {
            deafened: Some(true),
            ..SelfChange::default()
        };
        assert_eq!(change.as_sent(false).muted, Some(true));
        let join = JoinOptions {
            deafened: Some(true),
            muted: Some(false),
            ..JoinOptions::default()
        };
        assert_eq!(join.as_sent().muted, Some(true));
    }

    #[test]
    fn unmuting_while_deafened_undeafens() {
        let change = SelfChange {
            muted: Some(false),
            ..SelfChange::default()
        };
        assert_eq!(change.as_sent(true).deafened, Some(false));
        assert_eq!(change.as_sent(false).deafened, None);
        let both = SelfChange {
            muted: Some(false),
            deafened: Some(true),
            ..SelfChange::default()
        };
        assert_eq!(both.as_sent(true).muted, Some(true));
    }
}
