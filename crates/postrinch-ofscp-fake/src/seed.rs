//! Seeding what people do about joining (§5.6, §5.7) and following (§7.6),
//! for a test or a trial that has no client of theirs to do it with.

use ofscp_core::wire::{Follow, Invite, JoinRequest, JoinRequestState};
use ofscp_core::{Actor, LocalId, ObjectRef, ObjectUri};

use crate::provider::FakeProvider;
use crate::random;
use crate::state::invites::{InviteRec, digest};

impl FakeProvider {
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
