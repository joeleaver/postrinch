//! Seeding what people do about joining (§5.6, §5.7), following (§7.6),
//! their names (§6.2) and private messages (§7.4), for a test or a
//! trial that has no client of theirs to do it with.

use ofscp_core::wire::{
    Availability, Content, DmMessageCreate, Follow, Invite, JoinRequest, JoinRequestState, Message,
    Presence,
};
use ofscp_core::ws::{Event, PresenceChanged};
use ofscp_core::{Actor, DmId, LocalId, ObjectRef, ObjectUri};

use crate::ops::dms;
use crate::provider::FakeProvider;
use crate::random;
use crate::state::invites::{InviteRec, digest};
use crate::ws::hub::To;

impl FakeProvider {
    /// `actor`, a user here, is called `name`.
    ///
    /// # Panics
    /// If there is no such user.
    pub fn name_user(&self, actor: &Actor, name: &str) {
        let mut state = self.inner.state.lock().unwrap();
        state
            .local_user_mut(&self.inner.authority, actor)
            .expect("no such user")
            .display_name = Some(name.to_owned());
    }

    /// Those following `actor`'s presence are told it is this, as if they
    /// were connected and had set it (§7.5).
    pub fn tell_presence(&self, actor: &Actor, availability: Availability) {
        let event = Event::PresenceUpdate(PresenceChanged {
            user: actor.clone(),
            presence: Presence {
                availability,
                status: None,
                last_seen: None,
                metadata: Vec::new(),
            },
        });
        let to = To::PresenceOf(actor);
        self.inner.hub.publish(to, &event, None, 1);
    }

    /// `from`, a user here or elsewhere, sends `to`, a user here, a private
    /// message.
    ///
    /// # Panics
    /// If the message is refused.
    pub fn send_private(&self, from: &Actor, to: &Actor, text: &str) -> Message {
        let body = DmMessageCreate {
            to: Some(to.clone()),
            client_message_id: random::token(12),
            content: Content {
                text: text.to_owned(),
                mime: "text/plain".to_owned(),
            },
            attachments: None,
            mentions: None,
            reference: None,
        };
        dms::send(&self.inner, from, &DmId::derive(from, to), body)
            .unwrap_or_else(|p| panic!("the message was refused: {p:?}"))
            .into_inner()
    }

    /// `actor` (local or foreign) asks to join `group`, saying `message`.
    ///
    /// # Panics
    /// If there is no such group.
    pub fn ask_to_join(&self, group: &LocalId, actor: &Actor, message: Option<&str>) {
        let now = self.inner.now();
        let mut state = self.inner.state.lock().unwrap();
        let id = state.ids.next("jrq_");
        let g = state.groups.get_mut(group).expect("no such group");
        g.requests.push(JoinRequest {
            id,
            group_id: group.clone(),
            user: actor.clone(),
            state: JoinRequestState::Pending,
            message: message.map(str::to_owned),
            requested_at: now,
        });
    }

    /// `by` makes an invite to `group`, landing in `channel` and good for
    /// `max_uses`; the answer is its link.
    pub fn add_invite(
        &self,
        by: &Actor,
        group: &LocalId,
        channel: Option<&LocalId>,
        max_uses: Option<u32>,
    ) -> String {
        let token = random::token(16);
        let created_at = self.inner.now();
        let mut state = self.inner.state.lock().unwrap();
        let invite = Invite {
            id: state.ids.next("inv_"),
            group_id: group.clone(),
            channel_id: channel.cloned(),
            token: None,
            role: None,
            grants_guest: None,
            max_uses,
            uses: 0,
            expires_at: None,
            created_by: by.clone(),
            created_at,
        };
        state.invites.insert(
            invite.id.clone(),
            InviteRec {
                invite,
                digest: digest(&token),
            },
        );
        format!("https://{}/invite/{token}", self.inner.authority)
    }

    /// `actor`, a user here, follows the channel `channel` names by its
    /// URI, here or on another provider.
    ///
    /// # Panics
    /// If there is no such user, or the channel is no URI.
    pub fn follow(&self, actor: &Actor, channel: &str) {
        let created_at = self.inner.now();
        let mut state = self.inner.state.lock().unwrap();
        state
            .local_user_mut(&self.inner.authority, actor)
            .expect("no such user")
            .follows
            .push(Follow {
                channel: ObjectRef::Uri(ObjectUri::parse(channel).expect("a channel URI")),
                group_id: None,
                created_at,
                metadata: Vec::new(),
            });
    }
}
