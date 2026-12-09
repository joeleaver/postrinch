//! Seeding a fake provider's groups and channels, and reading back what
//! they hold: members, roles, join requests and invites.

use std::collections::BTreeMap;

use jiff::Timestamp;
use ofscp_core::wire::{
    Channel, ChannelType, Group, Invite, JoinPolicy, JoinRequest, JoinRequestState, Member, Tier,
};
use ofscp_core::{Actor, LocalId};

use super::FakeProvider;
use crate::state::groups::{ChannelRec, GroupRec, OWNER, effective_permissions};
use crate::state::timeline::Timeline;

impl FakeProvider {
    /// Create a group owned by `owner` (who may be a foreign actor): tier
    /// `group`, join policy `open`. [`configure_group`](Self::configure_group)
    /// changes either.
    pub fn create_group(&self, owner: &Actor, name: &str) -> LocalId {
        let now = self.inner.now();
        let mut state = self.inner.state.lock().unwrap();
        let id = state.ids.next("grp_");
        let group = Group {
            id: id.clone(),
            name: name.to_owned(),
            description: None,
            avatar: None,
            owner: owner.clone(),
            join_policy: JoinPolicy::Open,
            tier: Tier::Group,
            permissions: effective_permissions(None),
            roles: None,
            membership: None,
            created_at: now,
            updated_at: now,
            metadata: Vec::new(),
        };
        let mut members = BTreeMap::new();
        members.insert(owner.clone(), member(owner, OWNER, now));
        state.groups.insert(
            id.clone(),
            GroupRec {
                group,
                members,
                requests: Vec::new(),
            },
        );
        id
    }

    /// Change a seeded group as served (tier, join policy, permissions…).
    ///
    /// # Panics
    /// If there is no such group.
    pub fn configure_group(&self, group: &LocalId, change: impl FnOnce(&mut Group)) {
        let mut state = self.inner.state.lock().unwrap();
        let g = state.groups.get_mut(group).expect("no such group");
        change(&mut g.group);
        let given = std::mem::take(&mut g.group.permissions);
        g.group.permissions = effective_permissions(Some(given));
    }

    /// Delete a seeded group and its channels, as its owner deleting it
    /// would: afterwards it answers `404`.
    ///
    /// # Panics
    /// If there is no such group.
    pub fn remove_group(&self, group: &LocalId) {
        let mut state = self.inner.state.lock().unwrap();
        state.groups.remove(group).expect("no such group");
        state.channels.retain(|_, c| &c.channel.group_id != group);
    }

    /// Create a text channel, tier `group`, in `group`.
    ///
    /// # Panics
    /// If there is no such group.
    pub fn create_channel(&self, group: &LocalId, name: &str) -> LocalId {
        let now = self.inner.now();
        let mut state = self.inner.state.lock().unwrap();
        assert!(state.groups.contains_key(group), "no such group");
        let id = state.ids.next("chn_");
        let channel = Channel {
            id: id.clone(),
            group_id: group.clone(),
            name: Some(name.to_owned()),
            kind: ChannelType::Text,
            tier: Tier::Group,
            topic: None,
            tags: None,
            permissions: None,
            call: None,
            call_limit: None,
            created_at: now,
            updated_at: now,
            metadata: Vec::new(),
        };
        let timeline = Timeline::new(id.as_str());
        state.channels.insert(
            id.clone(),
            ChannelRec {
                channel,
                timeline,
                going: None,
            },
        );
        id
    }

    /// Change a seeded channel as served (tier, permissions…).
    ///
    /// # Panics
    /// If there is no such channel.
    pub fn configure_channel(&self, channel: &LocalId, change: impl FnOnce(&mut Channel)) {
        let mut state = self.inner.state.lock().unwrap();
        change(
            &mut state
                .channels
                .get_mut(channel)
                .expect("no such channel")
                .channel,
        );
    }

    /// Make `actor` (local or foreign) a member of `group` with `role`.
    /// Their pending join requests count as approved.
    ///
    /// # Panics
    /// If there is no such group.
    pub fn add_member(&self, group: &LocalId, actor: &Actor, role: &str) {
        let now = self.inner.now();
        let mut state = self.inner.state.lock().unwrap();
        let g = state.groups.get_mut(group).expect("no such group");
        g.members.insert(actor.clone(), member(actor, role, now));
        for request in g.requests.iter_mut().filter(|r| r.user == *actor) {
            if request.state == JoinRequestState::Pending {
                request.state = JoinRequestState::Approved;
            }
        }
    }

    /// `group`'s members' roles, by actor: what the provider holds.
    ///
    /// # Panics
    /// If there is no such group.
    pub fn roles(&self, group: &LocalId) -> BTreeMap<Actor, String> {
        let state = self.inner.state.lock().unwrap();
        let g = state.groups.get(group).expect("no such group");
        g.members
            .iter()
            .map(|(actor, m)| (actor.clone(), m.role.clone()))
            .collect()
    }

    /// Every join request `group` has had, in the order made, with its
    /// state.
    ///
    /// # Panics
    /// If there is no such group.
    pub fn join_requests(&self, group: &LocalId) -> Vec<JoinRequest> {
        let state = self.inner.state.lock().unwrap();
        state
            .groups
            .get(group)
            .expect("no such group")
            .requests
            .clone()
    }

    /// The invites the provider holds for `group`, as it lists them (no
    /// tokens), with their uses.
    pub fn invites(&self, group: &LocalId) -> Vec<Invite> {
        let state = self.inner.state.lock().unwrap();
        state
            .invites
            .values()
            .filter(|r| r.invite.group_id == *group)
            .map(|r| r.invite.clone())
            .collect()
    }
}

fn member(actor: &Actor, role: &str, now: Timestamp) -> Member {
    Member {
        user: actor.clone(),
        role: role.to_owned(),
        display_name_override: None,
        joined_at: now,
    }
}
