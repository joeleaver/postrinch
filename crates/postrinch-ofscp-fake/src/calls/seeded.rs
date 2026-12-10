//! Calls as a test seeds them: a call channel, and its call starting,
//! being joined and left, cameras going on and off, and ending, by participants bound to no
//! connection. The call going in a channel is kept whole in its record
//! (`ChannelRec::going`), and the channel's `call` summary (§9.1) follows
//! it. Each change is told as §9.8 says: `call.started`,
//! `call.participant`, and `call.ended`, also when the last participant
//! leaves.
//!
//! A seeded call is a mesh call. On a fake that hosts calls
//! ([`FakeProvider::host_calls`]) clients may join it too.

use ofscp_core::wire::{
    Call, CallLimits, CallRole, CallScope, CallState, CallSummary, CallTopology, ChannelType,
    SessionId,
};
use ofscp_core::ws::{CallEndReason, CallEvent, Event, ParticipantChange, ParticipantLeftReason};
use ofscp_core::{Actor, LocalId};

use super::book::{self, Left, Place};
use crate::provider::FakeProvider;
use crate::state::State;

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

    /// Whether a call is going in `channel`.
    pub fn call_going(&self, channel: &LocalId) -> bool {
        let state = self.inner.state.lock().unwrap();
        state
            .channels
            .get(channel)
            .is_some_and(|c| c.going.is_some())
    }

    /// `by` starts a call in `channel`, and is its first participant.
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, or a call is going
    /// there already (a provider answers `409`, §9.2).
    pub fn start_call(&self, by: &Actor, group: &LocalId, channel: &LocalId) {
        let now = self.inner.now();
        let mut state = self.inner.state.lock().unwrap();
        let place = call_channel(&state, group, channel);
        let rec = &state.channels[channel];
        assert!(rec.going.is_none(), "a call is going already");
        let id = state.ids.next("call_");
        let session = book::new_session(&mut state);
        let call = Call {
            id,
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
            participants: vec![book::participant(session, by, CallRole::Participant, now)],
            metadata: Vec::new(),
        };
        state.channels.get_mut(channel).expect("checked").going = Some(call.clone());
        book::summarize(&self.inner, &mut state, &place);
        let audience = book::audience(&state, &place);
        book::tell(
            &self.inner,
            &audience,
            &Event::CallStarted(CallEvent { call }),
        );
    }

    /// `user` joins the call going in `channel`.
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, no call is going, or
    /// `user` is in it already.
    pub fn join_call(&self, user: &Actor, group: &LocalId, channel: &LocalId) {
        let now = self.inner.now();
        let mut state = self.inner.state.lock().unwrap();
        let place = call_channel(&state, group, channel);
        let session = book::new_session(&mut state);
        let joined = book::participant(session, user, CallRole::Participant, now);
        let call = book::call_at_mut(&mut state, &place).expect("no call is going");
        assert!(
            !call.participants.iter().any(|p| &p.user == user),
            "already in the call"
        );
        call.participants.push(joined.clone());
        let event = book::participant_event(call, ParticipantChange::Joined, joined, None);
        book::summarize(&self.inner, &mut state, &place);
        let audience = book::audience(&state, &place);
        book::tell(&self.inner, &audience, &event);
    }

    /// `user` leaves the call going in `channel`. The last to leave ends
    /// it (§9.3, *Disconnect cleanup*).
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, no call is going, or
    /// `user` is not in it.
    pub fn leave_call(&self, user: &Actor, group: &LocalId, channel: &LocalId) {
        let mut state = self.inner.state.lock().unwrap();
        let place = call_channel(&state, group, channel);
        let session = book::call_at(&state, &place)
            .expect("no call is going")
            .participants
            .iter()
            .find(|p| &p.user == user)
            .expect("not in the call")
            .session
            .clone();
        let left = Left::because(ParticipantLeftReason::Left);
        book::remove(&self.inner, &mut state, &place, &session, left);
    }

    /// `user`, in the call going in `channel`, turns their camera on or
    /// off, as a `call.update` from them would (§9.5): told as an
    /// `updated` `call.participant`. They send no picture: a client shows
    /// the camera as on, dark until a track that never comes.
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, no call is going, or
    /// `user` is not in it.
    pub fn set_seeded_camera(&self, user: &Actor, group: &LocalId, channel: &LocalId, on: bool) {
        let mut state = self.inner.state.lock().unwrap();
        let place = call_channel(&state, group, channel);
        let call = book::call_at_mut(&mut state, &place).expect("no call is going");
        let at = (call.participants.iter())
            .position(|p| &p.user == user)
            .expect("not in the call");
        if call.participants[at].camera == on {
            return;
        }
        call.participants[at].camera = on;
        let now = call.participants[at].clone();
        let event = book::participant_event(call, ParticipantChange::Updated, now, None);
        book::summarize(&self.inner, &mut state, &place);
        let audience = book::audience(&state, &place);
        book::tell(&self.inner, &audience, &event);
    }

    /// `user`'s session in the call going in `channel`, if they are in
    /// one there: to drop its connection
    /// ([`FakeProvider::close_call_connection`]).
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`.
    pub fn session_in_call(
        &self,
        user: &Actor,
        group: &LocalId,
        channel: &LocalId,
    ) -> Option<SessionId> {
        let state = self.inner.state.lock().unwrap();
        let place = call_channel(&state, group, channel);
        let call = book::call_at(&state, &place)?;
        let mine = call.participants.iter().find(|p| &p.user == user)?;
        Some(mine.session.clone())
    }

    /// End the call going in `channel`, as its host would.
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, or no call is going.
    pub fn end_call(&self, group: &LocalId, channel: &LocalId) {
        let mut state = self.inner.state.lock().unwrap();
        let place = call_channel(&state, group, channel);
        assert!(book::call_at(&state, &place).is_some(), "no call is going");
        book::finish(&self.inner, &mut state, &place, CallEndReason::Ended, None);
    }
}

/// The place of call channel `channel` of `group`.
///
/// # Panics
/// If there is no such channel, or it is not a call channel.
fn call_channel(state: &State, group: &LocalId, channel: &LocalId) -> Place {
    let rec = state.channels.get(channel).expect("no such channel");
    assert_eq!(
        &rec.channel.group_id, group,
        "the channel is of another group"
    );
    assert_eq!(rec.channel.kind, ChannelType::Call, "not a call channel");
    Place::Channel {
        group: group.clone(),
        channel: channel.clone(),
    }
}

#[cfg(test)]
#[path = "seeded_tests.rs"]
mod tests;
