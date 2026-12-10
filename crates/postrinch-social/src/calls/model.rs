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
    /// The line reconnected and is in the call it was in again (§9.3
    /// *Reconnecting*); the call is read again: [`crate::CallHandle::call`].
    ///
    /// `kept` when the host resumed the participation, keeping its session,
    /// state and role: the only way back the line seeks. It joins with
    /// `resume` only after reading the call and finding the session still in
    /// it; anything else ends the participation [`CallEnd::NotBack`].
    ///
    /// `kept: false` comes only in a direct call, from a race: between the
    /// line's read and its join, another device of the user's took the
    /// call, ending this session `switched`, and the join (as a new one,
    /// §9.3) took the call back in one swap that keeps the role and the
    /// mute and deafen state; that other device's participation ended
    /// `switched`. The line stays, as leaving would end the call for the
    /// other person too. Its camera is as joined: the host may admit it
    /// with `camera` off past the call's `maxVideoTracks` (§9.5), and a
    /// screen share is not joined with at all, so the media layer reads
    /// [`crate::CallHandle::me`] again and sends a camera only while
    /// `camera` is set there (a screen only after setting `screen` again
    /// with [`crate::CallHandle::update`]). In a channel's call the same
    /// race is left, and ends [`NotBack::Out`].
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
    /// The line could not come back to this participation after its
    /// connection dropped, and is in no call: the user may join again by
    /// hand. A join that raced a change to the call came to something
    /// else, and was left at once (see the note on the read→join race in
    /// the comeback's module doc: OFSCP §9.3 has no join that only resumes,
    /// proposed in joeleaver/re-ofscp#158).
    NotBack(NotBack),
    /// The connection did not come back within a minute
    /// ([`crate::LiveOptions::call_comeback`]), the host refused the
    /// comeback, or it closed the connection for good: in words.
    Lost(String),
}

impl CallEnd {
    /// Whether the call may well go on without this participation, which
    /// ended only because its connection did: the window may offer to
    /// join it again ([`crate::Social::rejoin_call`]). Not after the call
    /// ended, the user left, was taken out of it in a way the host said,
    /// went on elsewhere, or may no longer see its place.
    ///
    /// [`NotBack::Out`] is: mostly the host's grace ran out, and when it
    /// was a moderator's removal or move instead, which the host does not
    /// tell apart, joining again is still the person's own choice, of the
    /// same call only.
    pub fn rejoinable(&self) -> bool {
        match self {
            CallEnd::Lost(_) | CallEnd::NotBack(NotBack::Out) => true,
            CallEnd::Left { reason, .. } => *reason == ParticipantLeftReason::Disconnected,
            CallEnd::Ended { .. } | CallEnd::NotBack(_) => false,
        }
    }
}

/// Why the line did not come back to a participation after a drop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotBack {
    /// The call ended while the connection was down. Another call may have
    /// begun in its place; it was not joined.
    CallEnded,
    /// The user went on in the call on another device, which took this
    /// participation over (`switched`, §9.3).
    Elsewhere,
    /// The user is no longer in this call, which went on: past the host's
    /// grace (§9.3), by far the most often; or removed by a moderator
    /// (§9.6), moved to another call by one (§9.6), or switched to another
    /// call on another device (§9.3 *One call at a time*). The host does
    /// not tell these apart: the call no longer lists the user, and keeps
    /// no reason. For the window: the call goes on without this device,
    /// and was not joined again; the person may join it again.
    Out,
    /// The user may no longer see the call's place: it is gone, or the
    /// user lost access to it (§10, a read answered `not_found`). Joining
    /// it again cannot work.
    NoAccess,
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
    /// The connection the participation is held on now
    /// ([`postrinch_ofscp::ws::Connection::serial`]).
    pub connection: u64,
    /// Where the answer last applied by [`Model::own`] came in the order
    /// its update was sent on [`Self::connection`].
    pub answered: u64,
}

/// Where an answer's update was sent: on which connection
/// ([`postrinch_ofscp::ws::Connection::serial`]), and where it came in the
/// order sent on it ([`postrinch_ofscp::ws::frame_order`]), if known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sent {
    pub connection: u64,
    pub order: Option<u64>,
}

impl Model {
    /// The participation `session` begins with, held on `connection`.
    pub fn of(session: &CallSession, connection: u64) -> Self {
        Self {
            call: session.call.clone(),
            session: session.session.clone(),
            connection,
            answered: 0,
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

    /// Apply this participant's own state, as `call.updated` gives it:
    /// only what the participant sets itself (§9.5). The answer reaches
    /// the handle by another way than the events, and may be applied
    /// after an event the host sent later, so a moderator's
    /// `serverMuted` and `serverDeafened` are taken from the events alone.
    ///
    /// Two answers may be applied out of the order their updates were
    /// sent, from tasks of their own, and across a comeback: an answer
    /// whose update was `sent` on another connection than the one held
    /// now is stale, and so is one to an update sent before the one
    /// applied last; both are dropped. One whose order is unknown is
    /// applied.
    pub fn own(&mut self, answered: CallParticipant, sent: Sent) {
        if answered.session != self.session || sent.connection != self.connection {
            return;
        }
        if let Some(order) = sent.order {
            if order <= self.answered {
                return;
            }
            self.answered = order;
        }
        let held = self
            .call
            .participants
            .iter_mut()
            .find(|p| p.session == answered.session);
        match held {
            Some(held) => {
                held.muted = answered.muted;
                held.deafened = answered.deafened;
                held.camera = answered.camera;
                held.screen = answered.screen;
            }
            None => {
                self.hold(answered);
            }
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
