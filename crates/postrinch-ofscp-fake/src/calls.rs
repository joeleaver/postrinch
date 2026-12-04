//! Calls (§9), as seeded: a call channel, and its call starting, being
//! joined and left, and ending. Each change is kept in the channel's
//! `call` (§9.1) and told to the channel's subscribers as §9.3 says:
//! `call.started`, `call.participant`, and `call.ended`, also when the
//! last participant leaves. The REST lifecycle and the signalling (§9.2,
//! §9.3) are not served.
//!
//! The protocol core has no types for these events yet (calls are not
//! among its kinds), so they go as `Event::Other`, their data as the
//! spec's schemas `ws/call-*.json` have it.

use ofscp_core::wire::{CallSummary, ChannelType};
use ofscp_core::ws::Event;
use ofscp_core::{Actor, LocalId};
use serde_json::{Value, json};

use crate::provider::FakeProvider;
use crate::ws::hub::To;

impl FakeProvider {
    /// Create a call channel, tier `group`, in `group`, with no call going.
    ///
    /// # Panics
    /// If there is no such group.
    pub fn create_call_channel(&self, group: &LocalId, name: &str) -> LocalId {
        let id = self.create_channel(group, name);
        self.configure_channel(&id, |c| {
            c.kind = ChannelType::Call;
            c.call = Some(CallSummary {
                active: false,
                participants: Some(Vec::new()),
            });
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
        self.change_call(group, channel, |call| {
            assert!(!call.active, "a call is going already");
            *call = CallSummary {
                active: true,
                participants: Some(vec![by.clone()]),
            };
        });
        let data =
            json!({"groupId": group, "channelId": channel, "startedBy": by, "startedAt": now});
        self.tell_call(channel, "call.started", data);
    }

    /// `user` joins the call going in `channel`.
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, or no call is going.
    pub fn join_call(&self, user: &Actor, group: &LocalId, channel: &LocalId) {
        self.change_call(group, channel, |call| {
            assert!(call.active, "no call is going");
            let participants = call.participants.get_or_insert_with(Vec::new);
            if !participants.contains(user) {
                participants.push(user.clone());
            }
        });
        let data = json!({"groupId": group, "channelId": channel, "user": user, "state": "joined"});
        self.tell_call(channel, "call.participant", data);
    }

    /// `user` leaves the call going in `channel`. The last to leave ends
    /// it (§9.3, *Disconnect cleanup*).
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, or no call is going.
    pub fn leave_call(&self, user: &Actor, group: &LocalId, channel: &LocalId) {
        let mut empty = false;
        self.change_call(group, channel, |call| {
            assert!(call.active, "no call is going");
            let participants = call.participants.get_or_insert_with(Vec::new);
            participants.retain(|p| p != user);
            empty = participants.is_empty();
        });
        let data = json!({"groupId": group, "channelId": channel, "user": user, "state": "left"});
        self.tell_call(channel, "call.participant", data);
        if empty {
            self.end_call(group, channel);
        }
    }

    /// End the call going in `channel`, as its host would.
    ///
    /// # Panics
    /// If `channel` is not a call channel of `group`, or no call is going.
    pub fn end_call(&self, group: &LocalId, channel: &LocalId) {
        let now = self.inner.now();
        self.change_call(group, channel, |call| {
            assert!(call.active, "no call is going");
            *call = CallSummary {
                active: false,
                participants: Some(Vec::new()),
            };
        });
        let data = json!({"groupId": group, "channelId": channel, "endedAt": now});
        self.tell_call(channel, "call.ended", data);
    }

    fn change_call(
        &self,
        group: &LocalId,
        channel: &LocalId,
        change: impl FnOnce(&mut CallSummary),
    ) {
        let now = self.inner.now();
        let mut state = self.inner.state.lock().unwrap();
        let rec = state.channels.get_mut(channel).expect("no such channel");
        let served = &mut rec.channel;
        assert_eq!(&served.group_id, group, "the channel is of another group");
        assert_eq!(served.kind, ChannelType::Call, "not a call channel");
        change(served.call.get_or_insert(CallSummary {
            active: false,
            participants: None,
        }));
        served.updated_at = now;
    }

    /// Tell `channel`'s subscribers of a change to its call.
    fn tell_call(&self, channel: &LocalId, kind: &str, data: Value) {
        let event = Event::Other {
            kind: kind.to_owned(),
            data,
        };
        let copies = self.inner.event_copies();
        self.inner
            .hub
            .publish(To::Scope(channel.as_str()), &event, None, copies);
    }
}
