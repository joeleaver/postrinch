//! Calls (§9), as seeded: a call channel, and its call starting, being
//! joined and left, and ending. The call going in a channel is kept whole
//! in its record (`ChannelRec::going`), and the channel's `call` summary
//! (§9.1) follows it. Each change is told to the channel's subscribers as
//! §9.8 says: `call.started`, `call.participant`, and `call.ended`, also
//! when the last participant leaves.
//!
//! Like the live provider, the fake does not advertise
//! `capabilities.calls`: no client can start, join or signal a call here.
//! It answers every call command as an unsupported standard command, and
//! serves none of the call REST routes (§9.2, §9.3). A quiet call channel's
//! summary is `{"state": "inactive"}`.

use ofscp_core::wire::{
    Call, CallLimits, CallParticipant, CallRole, CallScope, CallScopeIds, CallState, CallSummary,
    CallSummaryParticipant, CallTopology, ChannelType, SessionId, Timestamp,
};
use ofscp_core::ws::{
    CallEndReason, CallEnded, CallEvent, CallParticipantEvent, Event, ParticipantChange,
    ParticipantLeftReason,
};
use ofscp_core::{Actor, LocalId};

use crate::provider::FakeProvider;
use crate::random::Ids;
use crate::state::groups::ChannelRec;
use crate::ws::hub::To;

/// The caps of a seeded call: a mesh call's, as a provider might set them
/// (§9.2, `limits`).
const LIMITS: CallLimits = CallLimits {
    max_participants: 8,
    max_video_tracks: 4,
};

impl FakeProvider {
    /// Create a call channel, tier `group`, in `group`, with no call going.
    ///
    /// # Panics
    /// If there is no such group.
    pub fn create_call_channel(&self, group: &LocalId, name: &str) -> LocalId {
        let id = self.create_channel(group, name);
        self.configure_channel(&id, |c| {
            c.kind = ChannelType::Call;
            c.call = Some(CallSummary::inactive());
        });
        id
    }

    /// `by` starts a call in `channel`, and is its first participant.
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, or a call is going
    /// there already (a provider answers `409`, §9.2).
    pub fn start_call(&self, by: &Actor, group: &LocalId, channel: &LocalId) {
        let now = self.inner.now();
        let event = self.change_call(group, channel, |rec, ids| {
            assert!(rec.going.is_none(), "a call is going already");
            let call = Call {
                id: ids.next("call_"),
                scope: CallScope::Channel {
                    group_id: group.clone(),
                    channel_id: channel.clone(),
                },
                state: CallState::Active,
                topology: CallTopology::Mesh,
                video: None,
                started_by: by.clone(),
                started_at: now,
                limits: LIMITS,
                participants: vec![participant(ids.next("cps_"), by, now)],
                metadata: Vec::new(),
            };
            rec.going = Some(call.clone());
            Event::CallStarted(CallEvent { call })
        });
        self.tell_call(channel, event);
    }

    /// `user` joins the call going in `channel`.
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, no call is going, or
    /// `user` is in it already.
    pub fn join_call(&self, user: &Actor, group: &LocalId, channel: &LocalId) {
        let now = self.inner.now();
        let event = self.change_call(group, channel, |rec, ids| {
            let call = rec.going.as_mut().expect("no call is going");
            assert!(
                !call.participants.iter().any(|p| &p.user == user),
                "already in the call"
            );
            let joined = participant(ids.next("cps_"), user, now);
            call.participants.push(joined.clone());
            told(call, ParticipantChange::Joined, joined, None)
        });
        self.tell_call(channel, event);
    }

    /// `user` leaves the call going in `channel`. The last to leave ends
    /// it (§9.3, *Disconnect cleanup*).
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, no call is going, or
    /// `user` is not in it.
    pub fn leave_call(&self, user: &Actor, group: &LocalId, channel: &LocalId) {
        let mut empty = false;
        let event = self.change_call(group, channel, |rec, _| {
            let call = rec.going.as_mut().expect("no call is going");
            let at = call
                .participants
                .iter()
                .position(|p| &p.user == user)
                .expect("not in the call");
            let left = call.participants.remove(at);
            empty = call.participants.is_empty();
            let reason = Some(ParticipantLeftReason::Left);
            told(call, ParticipantChange::Left, left, reason)
        });
        self.tell_call(channel, event);
        if empty {
            self.finish_call(group, channel, CallEndReason::Empty);
        }
    }

    /// End the call going in `channel`, as its host would.
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, or no call is going.
    pub fn end_call(&self, group: &LocalId, channel: &LocalId) {
        self.finish_call(group, channel, CallEndReason::Ended);
    }

    fn finish_call(&self, group: &LocalId, channel: &LocalId, reason: CallEndReason) {
        let now = self.inner.now();
        let event = self.change_call(group, channel, |rec, _| {
            let call = rec.going.take().expect("no call is going");
            let lasted = now.duration_since(call.started_at).as_secs();
            Event::CallEnded(CallEnded {
                call_id: call.id,
                scope: CallScopeIds::from(&call.scope),
                ended_at: now,
                reason,
                ended_by: None,
                duration: u64::try_from(lasted).ok(),
            })
        });
        self.tell_call(channel, event);
    }

    /// Change the call of call channel `channel`, then its summary to
    /// match; the event `change` makes, to be told.
    fn change_call(
        &self,
        group: &LocalId,
        channel: &LocalId,
        change: impl FnOnce(&mut ChannelRec, &mut Ids) -> Event,
    ) -> Event {
        let now = self.inner.now();
        let mut state = self.inner.state.lock().unwrap();
        let state = &mut *state;
        let rec = state.channels.get_mut(channel).expect("no such channel");
        assert_eq!(
            &rec.channel.group_id, group,
            "the channel is of another group"
        );
        assert_eq!(rec.channel.kind, ChannelType::Call, "not a call channel");
        let event = change(rec, &mut state.ids);
        rec.channel.call = Some(summary(rec.going.as_ref()));
        rec.channel.updated_at = now;
        event
    }

    /// Tell `channel`'s subscribers of a change to its call.
    fn tell_call(&self, channel: &LocalId, event: Event) {
        let copies = self.inner.event_copies();
        self.inner
            .hub
            .publish(To::Scope(channel.as_str()), &event, None, copies);
    }
}

/// `user`, joining a call at `at` as session `session`, with no media on.
fn participant(session: LocalId, user: &Actor, at: Timestamp) -> CallParticipant {
    CallParticipant {
        session: SessionId::new(session.as_str()).expect("a fake id is a session id"),
        user: user.clone(),
        role: CallRole::Participant,
        joined_at: at,
        muted: false,
        deafened: false,
        camera: false,
        screen: false,
        server_muted: false,
        server_deafened: false,
    }
}

/// `call.participant` for `participant`, of `call`.
fn told(
    call: &Call,
    state: ParticipantChange,
    participant: CallParticipant,
    reason: Option<ParticipantLeftReason>,
) -> Event {
    Event::CallParticipant(CallParticipantEvent {
        call_id: call.id.clone(),
        scope: CallScopeIds::from(&call.scope),
        state,
        participant,
        reason,
        moved_to: None,
        by: None,
        resumed: false,
    })
}

/// A call channel's summary (§9.1) of the call going there, if one is.
fn summary(going: Option<&Call>) -> CallSummary {
    let Some(call) = going else {
        return CallSummary::inactive();
    };
    let participants = call
        .participants
        .iter()
        .map(|p| CallSummaryParticipant {
            user: p.user.clone(),
            muted: p.muted,
            deafened: p.deafened,
            camera: p.camera,
            screen: p.screen,
        })
        .collect();
    CallSummary {
        state: CallState::Active,
        id: Some(call.id.clone()),
        started_at: Some(call.started_at),
        participants: Some(participants),
    }
}

#[cfg(test)]
#[path = "calls_tests.rs"]
mod tests;
