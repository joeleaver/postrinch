//! The profile (§6.3; docs/ofscp.md, "Accounts and sign-in"): a new name,
//! about line or picture, queued by the commands
//! ([`postrinch_store::SocialChange::Profile`]) and sent home. A new
//! picture is uploaded home first, as a post's files are ([`super::upload`]),
//! and the profile names its Attachment's URL. The profile the provider
//! answers with is kept on the account before the change leaves the
//! outbox, so the account shows it changed throughout; a new picture
//! also drops the old one's cached copy.

use postrinch_ofscp::ofscp_core::wire::{Patch, ProfileUpdate};
use postrinch_store::{AvatarChange, DraftMedia, ProfileChange, SocialChange, SocialOutboxEntry};
use serde_json::Value;

use super::outcome::{Outcome, outcome_of};
use super::send::Sender;
use super::upload::Uploaded;
use crate::{Social, SocialResult};

impl Social {
    /// Send a queued profile change: its picture uploaded, then the
    /// profile changed at home. `None` when it was taken back meanwhile.
    pub(super) async fn send_profile(
        &self,
        sender: &Sender<'_>,
        entry: &SocialOutboxEntry,
    ) -> SocialResult<Option<Outcome>> {
        let change = match self.upload_files(sender, entry.clone(), None, None).await? {
            Uploaded::Ready(change) => *change,
            Uploaded::TakenBack => return Ok(None),
            Uploaded::Not(outcome) => return Ok(Some(outcome)),
        };
        let SocialChange::Profile(asked) = change else {
            return Ok(Some(Outcome::Refused(
                "This is not a profile change.".into(),
            )));
        };
        let update = match update_of(&asked) {
            Ok(update) => update,
            Err(why) => return Ok(Some(Outcome::Refused(why))),
        };
        // Held for the request, as every change is (see `send_entry`).
        let _account = self.hold(sender.actor()).await;
        let (account, client_id) = (entry.account.clone(), entry.client_id.clone());
        let tried = self
            .blocking(move |store| store.social_change_tried(&account, &client_id))
            .await?;
        if tried.is_none() {
            return Ok(None);
        }
        let client = sender.client(sender.home());
        let answered = client.update_profile(&update).await;
        let profile = match sender.checked(&client, answered).await {
            Ok(profile) => profile,
            Err(error) => return outcome_of(error).map(Some),
        };
        if asked.avatar.is_some() {
            // The picture cached for 24 hours is no longer the profile's.
            // Before the profile is kept, so whoever sees the new one
            // cannot be served the old picture for it.
            self.forget_avatar(&entry.account, sender.actor()).await?;
        }
        match serde_json::to_value(&profile) {
            Ok(value) => {
                let actor = entry.account.clone();
                self.blocking(move |store| {
                    store.change_social_account(&actor, |account| account.profile = Some(value))
                })
                .await?;
            }
            // The provider has it, so the change is sent all the same; the
            // next sync reads the profile again.
            Err(error) => {
                tracing::warn!(account = %entry.account, %error, "the changed profile does not encode");
            }
        }
        Ok(Some(Outcome::Done))
    }
}

/// The request that makes `change`, its picture uploaded; why not, when
/// it cannot be made.
pub(super) fn update_of(change: &ProfileChange) -> Result<ProfileUpdate, String> {
    let avatar = match &change.avatar {
        None => Patch::Keep,
        Some(AvatarChange::Remove) => Patch::Clear,
        Some(AvatarChange::Set {
            media: DraftMedia::Uploaded { attachment },
        }) => match attachment.get("url").and_then(Value::as_str) {
            Some(url) => Patch::Set(url.to_owned()),
            None => return Err("The uploaded picture has no address. Choose it again.".into()),
        },
        Some(AvatarChange::Set { .. }) => return Err("The picture is not uploaded yet.".into()),
    };
    Ok(ProfileUpdate {
        display_name: change.display_name.clone(),
        avatar,
        bio: change.bio.clone(),
        ..ProfileUpdate::default()
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_request_names_only_what_changed() {
        let name = ProfileChange {
            display_name: Some("Ada L.".into()),
            ..ProfileChange::default()
        };
        let update = update_of(&name).unwrap();
        assert_eq!(update.display_name.as_deref(), Some("Ada L."));
        assert!(update.avatar.is_keep());
        assert_eq!(update.bio, None);

        let removed = ProfileChange {
            avatar: Some(AvatarChange::Remove),
            ..ProfileChange::default()
        };
        assert_eq!(update_of(&removed).unwrap().avatar, Patch::Clear);

        let uploaded = ProfileChange {
            avatar: Some(AvatarChange::Set {
                media: DraftMedia::Uploaded {
                    attachment: json!({ "id": "a1", "url": "https://home.example/media/a1.png" }),
                },
            }),
            ..ProfileChange::default()
        };
        assert_eq!(
            update_of(&uploaded).unwrap().avatar,
            Patch::Set("https://home.example/media/a1.png".into())
        );

        let not_up = ProfileChange {
            avatar: Some(AvatarChange::Set {
                media: DraftMedia::Kept {
                    blob: "b".into(),
                    name: "me.png".into(),
                    mime: None,
                },
            }),
            ..ProfileChange::default()
        };
        assert!(update_of(&not_up).is_err());
    }
}
