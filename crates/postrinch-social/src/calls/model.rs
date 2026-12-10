//! The call a participant is in, as its events change it (§9.8): pure, so
//! the call line's reading of each event is tested without a socket.
//!
//! The call line holds the snapshot its `call.joined` carried and applies
//! each `call.participant` and `call.ended` of that call to it, as §9.8
//! says a client must: an event for a participant it does not hold is
//! taken as it stands, and an event of another call is not this one's.

use postrinch_ofscp::ofscp_core::Actor;
use postrinch_ofscp::ofscp_core::wire::{
    Call, CallParticipant, CallSession, CallState, SessionId, Signal, SignalPeer,
};
use postrinch_ofscp::ofscp_core::ws::{
    CallEndReason, CallEnded, CallParticipantEvent, ParticipantChange, ParticipantLeftReason,
};

/// What happened in a call, as its [`crate::CallEvents`] tells it.
#[derive(Debug, Clone, PartialEq)]
pub enum CallNews {
    /// Someone else joined (§9.3), or the callee answered a direct call,
    /// which is now `active` (§9.7).
    Joined(CallParticipant),
    /// A participant's state changed: by itself, by a moderator (`by`,
    /// §9.6), or because it came back after a drop (`resumed`, §9.3). The
    /// participant may be this one: a moderator muting you is told so.
    Updated {
        participant: CallParticipant,
        by: Option<Actor>,
        resumed: bool,
    },
    /// Someone else left (§9.8), and why; `moved_to` is the call channel
    /// a moderator moved them to.
    Left {
        participant: CallParticipant,
        reason: ParticipantLeftReason,
        by: Option<Actor>,
        moved_to: Option<String>,
    },
    /// A signal for this participant (§9.4), from a session of the call
    /// or from the host's forwarding unit (`from` is `sfu`, `from_user`
    /// absent).
    Signal {
        from: SignalPeer,
        from_user: Option<Actor>,
        signal: Signal,
    },
    /// The host refused a signal this participant sent, which no answer
    /// acknowledges on success (§9.4, §9.9): in words, as [`crate::said`]
    /// tells it.
    SignalRefused(String),
    /// A moderator moved this participant to another call channel (§9.6):
    /// it is in that call now, with a new session.
    Moved(Box<CallSession>),
    /// The connection to the host dropped. The participation is suspended
    /// there for its grace (§9.3) while the line reconnects.
    Dropped { reason: String },
    /// The line reconnected and joined again (§9.3 *Reconnecting*). `kept`
    /// when the host resumed the participation, keeping its session and
    /// state; otherwise it had ended, and this is a new one in `session`.
    /// Either way the call is read again: [`crate::CallHandle::call`].
    ///
    /// Only a channel's call is joined anew (`kept: false`), and only the
    /// call the line was in: the session ran past its grace, or a
    /// moderator removed it while the line was away (§9.6), which this
    /// does not tell apart. A direct call, or a call that ended
    /// meanwhile, is not come back to: the participation ends
    /// [`CallEnd::Lost`].
    ///
    /// After `kept: false`, the new participation joined with the state
    /// held before (muted, deafened, camera), but the host may have taken
    /// less: a join past the call's `maxVideoTracks` is admitted with
    /// `camera` off (§9.5), and a screen share is not joined with at all.
    /// The media layer reads [`crate::CallHandle::me`] again, and sends a
    /// camera track only while `camera` is set there (a screen only after
    /// `screen` is set again with [`crate::CallHandle::update`]).
    Resumed { session: SessionId, kept: bool },
    /// This participation is over; nothing follows.
    Ended(CallEnd),
}

/// How a participation ended.
#[derive(Debug, Clone, PartialEq)]
pub enum CallEnd {
    /// The call itself ended (§9.8): `by` who, for `left`, `declined` and
    /// a moderator's `ended`; `duration` in seconds it was active.
    Ended {
        reason: CallEndReason,
        by: Option<Actor>,
        duration: Option<u64>,
    },
    /// This participant's part ended while the call goes on: it left, was
    /// removed by `by`, joined another call (`switched`), lost access, or
    /// did not come back in time (`disconnected`).
    Left {
        reason: ParticipantLeftReason,
        by: Option<Actor>,
    },
    /// The connection did not come back, or the host would not take this
    /// participant back: in words.
    Lost(String),
}

/// What an event means for the line.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Step {
    /// Nothing to tell: an echo of this participant's own join, or an
    /// event of another call.
    Nothing,
    /// News; the participation goes on.
    Tell(CallNews),
    /// This participant was moved away: its `call.moved` follows (§9.6).
    Moving,
    /// The participation is over.
    Over(CallEnd),
}

/// The call a participant is in, and its session there.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Model {
    pub call: Call,
    pub session: SessionId,
}

impl Model {
    /// The participation `session` begins with.
    pub fn of(session: &CallSession) -> Self {
        Self {
            call: session.call.clone(),
            session: session.session.clone(),
        }
    }

    /// This participant, as the call holds it.
    pub fn me(&self) -> Option<&CallParticipant> {
        self.call
            .participants
            .iter()
            .find(|p| p.session == self.session)
    }

    /// Apply a `call.participant` (§9.8).
    pub fn participant(&mut self, event: CallParticipantEvent) -> Step {
        if event.call_id != self.call.id {
            return Step::Nothing;
        }
        let mine = event.participant.session == self.session;
        match event.state {
            ParticipantChange::Joined => {
                // An answer makes a ringing direct call active (§9.7).
                self.call.state = CallState::Active;
                let known = self.hold(event.participant.clone());
                if mine && known {
                    Step::Nothing
                } else {
                    Step::Tell(CallNews::Joined(event.participant))
                }
            }
            ParticipantChange::Updated => {
                self.hold(event.participant.clone());
                Step::Tell(CallNews::Updated {
                    participant: event.participant,
                    by: event.by,
                    resumed: event.resumed,
                })
            }
            ParticipantChange::Left => {
                let reason = event.reason.clone().unwrap_or(ParticipantLeftReason::Left);
                if mine {
                    return match reason {
                        ParticipantLeftReason::Moved => Step::Moving,
                        // The call's own `call.ended` follows, saying why
                        // and who ended it (§9.8).
                        ParticipantLeftReason::Ended => Step::Nothing,
                        reason => Step::Over(CallEnd::Left {
                            reason,
                            by: event.by,
                        }),
                    };
                }
                let held = self.call.participants.len();
                self.call
                    .participants
                    .retain(|p| p.session != event.participant.session);
                if self.call.participants.len() == held {
                    return Step::Nothing;
                }
                Step::Tell(CallNews::Left {
                    participant: event.participant,
                    reason,
                    by: event.by,
                    moved_to: event.moved_to.map(|id| id.to_string()),
                })
            }
            // A change this version does not know: the snapshot is read
            // again on the next join.
            _ => Step::Nothing,
        }
    }

    /// Apply this participant's own state, as `call.updated` gives it.
    pub fn own(&mut self, participant: CallParticipant) {
        if participant.session == self.session {
            self.hold(participant);
        }
    }

    /// Apply a `call.ended` (§9.8).
    pub fn ended(&self, event: CallEnded) -> Step {
        if event.call_id != self.call.id {
            return Step::Nothing;
        }
        Step::Over(CallEnd::Ended {
            reason: event.reason,
            by: event.ended_by,
            duration: event.duration,
        })
    }

    /// Hold `participant` as it now stands, in `joinedAt` order; whether
    /// it was held already.
    fn hold(&mut self, participant: CallParticipant) -> bool {
        let found = self
            .call
            .participants
            .iter_mut()
            .find(|p| p.session == participant.session);
        if let Some(held) = found {
            *held = participant;
            return true;
        }
        let at = self
            .call
            .participants
            .partition_point(|p| p.joined_at <= participant.joined_at);
        self.call.participants.insert(at, participant);
        false
    }
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
