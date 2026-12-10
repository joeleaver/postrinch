//! Moderating a channel's call (§9.6): over REST at the channel's
//! provider, with the call permissions of the moderator's role.

use postrinch_ofscp::ofscp_core::LocalId;
use postrinch_ofscp::ofscp_core::wire::CallParticipantUpdate;

use crate::uris::parse_channel_uri;
use crate::{Social, SocialError, SocialResult, parse_actor};

/// What a moderator does to a participant of a channel's call (§9.6).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moderation {
    /// Mute them for everyone, or lift it (`call:mute`).
    ServerMute(bool),
    /// Deafen them, or lift it (`call:deafen`).
    ServerDeafen(bool),
    /// Take them out of the call (`call:remove`).
    Remove,
    /// Move them to another call channel of the group, by its id
    /// (`call:move`).
    Move { to: String },
}

impl Social {
    /// As `actor`'s account, do `what` to `user` in the call of the call
    /// channel `place` (its URI). The participant hears of it as a
    /// [`crate::CallNews`] on their own line. Refusals come back in words
    /// through [`crate::said`]: `forbidden` without the permission, or for
    /// the group's owner, `not_found` when they are not in the call.
    pub async fn moderate_call(
        &self,
        actor: &str,
        place: &str,
        user: &str,
        what: Moderation,
    ) -> SocialResult<()> {
        let actor = parse_actor(actor)?;
        let user = parse_actor(user)?;
        let at = parse_channel_uri(place).ok_or_else(|| SocialError::NotAChannel(place.into()))?;
        let account = self.account(&actor).await?;
        let identity = self.identity(&account).await?;
        let client = self.client(&identity, &at.authority);
        let (group, channel) = (&at.group, &at.channel);
        let done = match what {
            Moderation::ServerMute(on) => {
                let update = CallParticipantUpdate {
                    server_muted: Some(on),
                    server_deafened: None,
                };
                client
                    .set_call_participant(group, channel, &user, &update)
                    .await
                    .map(drop)
            }
            Moderation::ServerDeafen(on) => {
                let update = CallParticipantUpdate {
                    server_muted: None,
                    server_deafened: Some(on),
                };
                client
                    .set_call_participant(group, channel, &user, &update)
                    .await
                    .map(drop)
            }
            Moderation::Remove => client.remove_call_participant(group, channel, &user).await,
            Moderation::Move { to } => {
                let to = LocalId::new(&to).map_err(|_| SocialError::NotAnId(to.clone()))?;
                client
                    .move_call_participant(group, channel, &user, &to)
                    .await
                    .map(drop)
            }
        };
        self.checked(&identity, &client, done).await
    }

    /// As `actor`'s account, end the call of the call channel `place` for
    /// everyone (§9.6, `call:end`).
    pub async fn end_call(&self, actor: &str, place: &str) -> SocialResult<()> {
        let actor = parse_actor(actor)?;
        let at = parse_channel_uri(place).ok_or_else(|| SocialError::NotAChannel(place.into()))?;
        let account = self.account(&actor).await?;
        let identity = self.identity(&account).await?;
        let client = self.client(&identity, &at.authority);
        let done = client.end_channel_call(&at.group, &at.channel).await;
        self.checked(&identity, &client, done).await
    }
}
