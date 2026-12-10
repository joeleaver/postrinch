//! A call's REST surface (§9.2, §9.6), at the call's host: the snapshot
//! reads, and a channel call's moderation. Joining, leaving and
//! signalling are WebSocket commands (§9.3, `crate::ws`).

use ofscp_core::wire::{
    Call, CallMoveRequest, CallParticipant, CallParticipantUpdate, CallSnapshot,
};
use ofscp_core::{Actor, DmId, LocalId};
use reqwest::Method;

use super::Client;
use super::path::{Query, path};
use crate::Result;

/// `/api/groups/{g}/channels/{c}/call`, and what follows it.
fn channel_call(
    group_id: &LocalId,
    channel_id: &LocalId,
    rest: &str,
    user: Option<&Actor>,
) -> String {
    let user = user.map(Actor::to_string);
    let mut segments = vec![group_id.as_str(), channel_id.as_str()];
    let mut template = "/api/groups/{}/channels/{}/call".to_owned();
    if let Some(user) = &user {
        template.push_str("/participants/{}");
        segments.push(user);
    }
    template.push_str(rest);
    path(&template, &segments)
}

impl Client {
    /// The call going in a `call` channel, or [`CallSnapshot::Inactive`]
    /// (§9.2). `404` for a channel this account cannot read, or one that
    /// is not a `call` channel.
    pub async fn channel_call(
        &self,
        group_id: &LocalId,
        channel_id: &LocalId,
    ) -> Result<CallSnapshot> {
        let path = channel_call(group_id, channel_id, "", None);
        self.get(path, Query::new()).await
    }

    /// The direct call in a conversation, at the callee's home provider
    /// (§9.2, §9.7). Its two parties only: `404` for anyone else, and when
    /// the conversation has no call there.
    pub async fn direct_call(&self, dm_id: &DmId) -> Result<Call> {
        let path = path("/api/dms/{}/call", &[dm_id.as_str()]);
        self.get(path, Query::new()).await
    }

    /// Mute or deafen a participant for everyone, or lift it (§9.6).
    /// `serverMuted` needs `call:mute`, `serverDeafened` `call:deafen`;
    /// the participant as it now stands.
    pub async fn set_call_participant(
        &self,
        group_id: &LocalId,
        channel_id: &LocalId,
        user: &Actor,
        update: &CallParticipantUpdate,
    ) -> Result<CallParticipant> {
        let path = channel_call(group_id, channel_id, "", Some(user));
        self.send_json(Method::PATCH, path, update).await
    }

    /// Remove a participant from the call (§9.6, `call:remove`). Not a
    /// ban: it may join again.
    pub async fn remove_call_participant(
        &self,
        group_id: &LocalId,
        channel_id: &LocalId,
        user: &Actor,
    ) -> Result<()> {
        let path = channel_call(group_id, channel_id, "", Some(user));
        self.send_no_content(Method::DELETE, path, Query::new())
            .await
    }

    /// Move a participant to another `call` channel of the group (§9.6,
    /// `call:move` in both); the participant as it is there. A suspended
    /// participant is `409` `conflict`.
    pub async fn move_call_participant(
        &self,
        group_id: &LocalId,
        channel_id: &LocalId,
        user: &Actor,
        to: &LocalId,
    ) -> Result<CallParticipant> {
        let path = channel_call(group_id, channel_id, "/move", Some(user));
        let body = CallMoveRequest {
            channel_id: to.clone(),
        };
        self.send_json(Method::POST, path, &body).await
    }

    /// End the channel's call for everyone (§9.6: `moderate`, or the
    /// channel's `call:end`).
    pub async fn end_channel_call(&self, group_id: &LocalId, channel_id: &LocalId) -> Result<()> {
        let path = channel_call(group_id, channel_id, "/end", None);
        self.send_no_content(Method::POST, path, Query::new()).await
    }
}
