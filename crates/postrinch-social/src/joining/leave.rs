//! Leaving a group, and removing one from the person's list (§5.7;
//! docs/ofscp.md, "Leaving and removing").
//!
//! Leaving is said to the group's provider, as the person, and its members
//! see it. Removing tells no one: it is for a group whose membership a
//! sync could not confirm ([`postrinch_store::SocialGroup::unconfirmed`]),
//! whose provider is not answering for it. Either way the group goes from
//! the person's list: its pointer at home is dropped, for a group on
//! another provider, so their other devices stop listing it, and what is
//! kept of it here is forgotten, as a sync forgets a group gone. Its
//! channels go from the person's views too; a view left empty stays.
//!
//! A pointer home will not drop leaves the group listed, and kept here,
//! for the next sync would bring it back: the person is told, and leaving
//! again finishes it (a provider answers a leave of a group the person is
//! no longer in `404` `not_found`, which is having left).

use std::sync::Arc;

use postrinch_ofscp::ofscp_core::ObjectUri;
use postrinch_ofscp::{Error, Identity};
use postrinch_store::KeptPlace;

use crate::sync::forget_group;
use crate::uris::{group_uri, parse_group_uri};
use crate::{Social, SocialError, SocialResult, parse_actor};

impl Social {
    /// Leave the group at `group` (its URI) as `actor`, and forget it. The
    /// owner may not leave (§5.7 `409`): that is
    /// [`SocialError::OwnerCannotLeave`], and nothing changes. Left, but
    /// not forgotten here, is [`SocialError::LeftButKept`].
    pub async fn leave_group(&self, actor: &str, group: &str) -> SocialResult<()> {
        let actor = parse_actor(actor)?;
        let (authority, group_id) =
            parse_group_uri(group).ok_or_else(|| SocialError::NotAGroup(group.to_owned()))?;
        let uri = group_uri(&authority, &group_id);
        let held = self.hold(&actor).await;
        let account = self.account(&actor).await?;
        let identity = self.identity(&account).await?;
        let client = self.client(&identity, &authority);
        match client.leave(&group_id).await {
            Err(error) if super::status(&error) == Some(409) => {
                return Err(SocialError::OwnerCannotLeave {
                    group: uri,
                    provider: authority.to_string(),
                    detail: words(&error),
                });
            }
            result => self.checked(&identity, &client, result).await?,
        }
        // Left: only home still listing it keeps it listed.
        let listed = self.drop_pointer(&identity, &uri).await;
        let off = match listed {
            Ok(()) => self
                .forget_here(&account.actor, &uri)
                .await
                .map_err(|error| SocialError::LeftButKept {
                    group: uri.clone(),
                    source: Box::new(error),
                }),
            Err(error) => Err(SocialError::LeftButListed {
                group: uri,
                home: identity.actor().domain().to_string(),
                source: Box::new(error),
            }),
        };
        drop(held);
        self.groups_changed(&account.actor);
        off
    }

    /// Remove the group at `group` (its URI) from `actor`'s list, telling
    /// no one: home stops listing it and it is forgotten here. If the
    /// person is still in it, they stay in. Home refusing to drop its
    /// pointer is the error, and nothing is forgotten.
    pub async fn remove_group(&self, actor: &str, group: &str) -> SocialResult<()> {
        let actor = parse_actor(actor)?;
        let (authority, group_id) =
            parse_group_uri(group).ok_or_else(|| SocialError::NotAGroup(group.to_owned()))?;
        let uri = group_uri(&authority, &group_id);
        let held = self.hold(&actor).await;
        let account = self.account(&actor).await?;
        let identity = self.identity(&account).await?;
        self.drop_pointer(&identity, &uri).await?;
        let off = self.forget_here(&account.actor, &uri).await;
        drop(held);
        self.groups_changed(&account.actor);
        off
    }

    /// Drop group `uri`'s pointer at home, if it is on another provider
    /// (home lists its own groups by membership), so the person's devices
    /// stop listing it.
    async fn drop_pointer(&self, identity: &Arc<Identity>, uri: &str) -> SocialResult<()> {
        let object = ObjectUri::parse(uri).map_err(|_| SocialError::NotAGroup(uri.to_owned()))?;
        let home = identity.actor().domain();
        if object.authority() != home {
            let client = self.client(identity, home);
            let dropped = client.delete_group_pointer(&object).await;
            self.checked(identity, &client, dropped).await?;
        }
        Ok(())
    }

    /// Forget group `uri` here, all but its channels followed, which are
    /// kept apart from it as a sync keeps them, and take what was
    /// forgotten out of the views.
    async fn forget_here(&self, account: &str, uri: &str) -> SocialResult<()> {
        let (account, uri) = (account.to_owned(), uri.to_owned());
        self.blocking(move |store| {
            // Those whose record does not read among them, as they go too.
            let (followed, forgotten): (Vec<_>, Vec<_>) = store
                .social_kept_places_of_group(&account, &uri)?
                .into_iter()
                .partition(|p| p.followed());
            let id = |p: KeptPlace| p.id().to_owned();
            let followed = followed.into_iter().map(id).collect();
            let forgotten: Vec<String> = forgotten.into_iter().map(id).collect();
            forget_group(store, &account, &uri, &followed)?;
            store.forget_social_group_in_views(&account, &uri, &forgotten)
        })
        .await
    }
}

/// A refusal's own words, if it gave any.
fn words(error: &Error) -> Option<String> {
    error.problem()?.words()
}
