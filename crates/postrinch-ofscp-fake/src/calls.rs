//! Calls (§9), as far as the fake covers them.
//!
//! Like re-ofscp v31, the fake advertises no `capabilities.calls` and hosts
//! no calls over the protocol (§9.1): a call channel is only ever seeded,
//! its `call` summary `{"state":"inactive"}` (§9.6); the call commands are
//! answered `bad_request` (`ws::commands`), and the call REST routes are
//! not served (`404`).
//!
//! A test can still seed a call going in a call channel, as a provider that
//! hosts calls would: started, joined, left and ended. Each change is kept
//! in the channel's record, the call as its host holds it (§9.2) and the
//! channel's summary of it (§9.6), and told to the channel's subscribers as
//! §9.8 says: `call.started`, `call.participant`, and `call.ended`, also
//! when the last participant leaves.

use jiff::Timestamp;
use ofscp_core::wire::{
    Call, CallLimits, CallParticipant, CallRole, CallScope, CallScopeIds, CallState, CallSummary,
    CallSummaryParticipant, CallTopology, ChannelType, SessionId,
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

/// The limits of every seeded call: the fake's own, as a host's topology
/// caps would be (§9.2).
const LIMITS: CallLimits = CallLimits {
    max_participants: 25,
    max_video_tracks: 9,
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
    /// there already.
    pub fn start_call(&self, by: &Actor, group: &LocalId, channel: &LocalId) {
        let event = self.change_call(group, channel, |going, ids, now| {
            assert!(going.is_none(), "a call is going already");
            let call = Call {
                id: ids.next("call_"),
                scope: CallScope::Channel {
                    group_id: group.clone(),
                    channel_id: channel.clone(),
                },
                state: CallState::Active,
                topology: CallTopology::Sfu,
                video: None,
                started_by: by.clone(),
                started_at: now,
                limits: LIMITS,
                participants: vec![participant(ids, by, now)],
                metadata: Vec::new(),
            };
            *going = Some(call.clone());
            Event::CallStarted(CallEvent { call })
        });
        self.tell_call(channel, &event);
    }

    /// `user` joins the call going in `channel`; one already in it is told
    /// joined again, as it stands.
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, or no call is going.
    pub fn join_call(&self, user: &Actor, group: &LocalId, channel: &LocalId) {
        let event = self.change_call(group, channel, |going, ids, now| {
            let call = going.as_mut().expect("no call is going");
            let joined = match call.participants.iter().find(|p| &p.user == user) {
                Some(already) => already.clone(),
                None => {
                    let joined = participant(ids, user, now);
                    call.participants.push(joined.clone());
                    joined
                }
            };
            Event::CallParticipant(participant_event(
                call,
                ParticipantChange::Joined,
                joined,
                None,
            ))
        });
        self.tell_call(channel, &event);
    }

    /// `user` leaves the call going in `channel`. The last to leave ends
    /// it (§9.8, reason `empty`).
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, no call is going, or
    /// `user` is not in it.
    pub fn leave_call(&self, user: &Actor, group: &LocalId, channel: &LocalId) {
        let mut empty = false;
        let event = self.change_call(group, channel, |going, _, _| {
            let call = going.as_mut().expect("no call is going");
            let at = call
                .participants
                .iter()
                .position(|p| &p.user == user)
                .expect("not in the call");
            let left = call.participants.remove(at);
            empty = call.participants.is_empty();
            Event::CallParticipant(participant_event(
                call,
                ParticipantChange::Left,
                left,
                Some(ParticipantLeftReason::Left),
            ))
        });
        self.tell_call(channel, &event);
        if empty {
            self.finish_call(group, channel, CallEndReason::Empty);
        }
    }

    /// End the call going in `channel`, as a moderator would (§9.8, reason
    /// `ended`).
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, or no call is going.
    pub fn end_call(&self, group: &LocalId, channel: &LocalId) {
        self.finish_call(group, channel, CallEndReason::Ended);
    }

    fn finish_call(&self, group: &LocalId, channel: &LocalId, reason: CallEndReason) {
        let event = self.change_call(group, channel, |going, _, now| {
            let call = going.take().expect("no call is going");
            let lasted = now.as_second() - call.started_at.as_second();
            Event::CallEnded(CallEnded {
                call_id: call.id,
                scope: CallScopeIds::from(&call.scope),
                ended_at: now,
                reason,
                ended_by: None,
                duration: u64::try_from(lasted).ok(),
            })
        });
        self.tell_call(channel, &event);
    }

    /// Change the call going in `channel` (`None` when none is), and keep
    /// the channel's summary of it as the change leaves it. What `change`
    /// answers is the event telling of it.
    fn change_call(
        &self,
        group: &LocalId,
        channel: &LocalId,
        change: impl FnOnce(&mut Option<Call>, &mut Ids, Timestamp) -> Event,
    ) -> Event {
        let now = self.inner.now();
        let mut guard = self.inner.state.lock().unwrap();
        let state = &mut *guard;
        let rec = state.channels.get_mut(channel).expect("no such channel");
        assert_eq!(
            &rec.channel.group_id, group,
            "the channel is of another group"
        );
        assert_eq!(rec.channel.kind, ChannelType::Call, "not a call channel");
        let event = change(&mut rec.call, &mut state.ids, now);
        summarize(rec);
        rec.channel.updated_at = now;
        event
    }

    /// Tell `channel`'s subscribers of a change to its call.
    fn tell_call(&self, channel: &LocalId, event: &Event) {
        let copies = self.inner.event_copies();
        self.inner
            .hub
            .publish(To::Scope(channel.as_str()), event, None, copies);
    }
}

/// A new participant in a channel call: `user`, joining at `now` with
/// nothing muted or shared.
fn participant(ids: &mut Ids, user: &Actor, now: Timestamp) -> CallParticipant {
    let session = ids.next("cps_");
    CallParticipant {
        session: SessionId::new(session.as_str()).expect("a local id is a session id"),
        user: user.clone(),
        role: CallRole::Participant,
        joined_at: now,
        muted: false,
        deafened: false,
        camera: false,
        screen: false,
        server_muted: false,
        server_deafened: false,
    }
}

fn participant_event(
    call: &Call,
    state: ParticipantChange,
    participant: CallParticipant,
    reason: Option<ParticipantLeftReason>,
) -> CallParticipantEvent {
    CallParticipantEvent {
        call_id: call.id.clone(),
        scope: CallScopeIds::from(&call.scope),
        state,
        participant,
        reason,
        moved_to: None,
        by: None,
    }
}

/// Keep `rec`'s channel summary of its call as the call stands (§9.6).
fn summarize(rec: &mut ChannelRec) {
    let summary = match &rec.call {
        None => CallSummary::inactive(),
        Some(call) => CallSummary {
            state: CallState::Active,
            id: Some(call.id.clone()),
            started_at: Some(call.started_at),
            participants: Some(
                call.participants
                    .iter()
                    .map(|p| CallSummaryParticipant {
                        user: p.user.clone(),
                        muted: p.muted,
                        deafened: p.deafened,
                        camera: p.camera,
                        screen: p.screen,
                    })
                    .collect(),
            ),
        },
    };
    rec.channel.call = Some(summary);
}
