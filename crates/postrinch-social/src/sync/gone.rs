//! What a sync finds gone (docs/ofscp.md, "Groups on other providers"),
//! and the only answers that say so (§5.7 *My groups*): a group is no
//! longer the person's when `GET /api/groups/{id}` answers `404`
//! `not_found`, or `403` `forbidden` from a provider known to send
//! `federation_denied` ([`crate::denials`]), or when they are missing from
//! its whole member list (`outside`). Its pointer at home is then dropped
//! and what is kept of it forgotten. The code is the answer's own, never
//! one inferred from the status, and no other route's answer counts, but
//! to agree with home's list that a group at home is not the person's
//! ([`Run::is_removal_unlisted`], and its member list in `outside`).

use std::collections::HashSet;

use postrinch_ofscp::Error;
use postrinch_ofscp::http::Client;
use postrinch_ofscp::ofscp_core::wire::GroupPointer;
use postrinch_store::{GroupFound, PlaceKind, Store, StoreResult};

use super::Run;
use crate::{SocialResult, refused};

impl Run<'_> {
    /// Whether `error`, `client`'s provider's answer to reading a group,
    /// says that the person is not in it, or that it is not there.
    pub(super) async fn is_removal(&self, client: &Client, error: &Error) -> SocialResult<bool> {
        if refused::says_not_found(error) {
            return Ok(true);
        }
        if !refused::says_forbidden(error) {
            return Ok(false);
        }
        let domain = client.provider().endpoint().authority().to_string();
        self.social
            .blocking(move |store| store.sends_federation_denied(&domain))
            .await
    }

    /// The same, of a group home's list leaves out. Home lists every group
    /// it has the person in (§5.7), and its federation policy is never for
    /// its own users (§8): there `forbidden` only agrees with the list.
    pub(super) async fn is_removal_unlisted(
        &self,
        client: &Client,
        error: &Error,
    ) -> SocialResult<bool> {
        if self.is_home(client) && refused::says_forbidden(error) {
            return Ok(true);
        }
        self.is_removal(client, error).await
    }

    /// `pointer`'s group is no longer the person's: drop the pointer, if it
    /// is one to another provider (a group at home is listed by
    /// membership, not by a pointer), and forget the group here, all but
    /// the channels in `followed`.
    pub(super) async fn group_gone(
        &mut self,
        pointer: &GroupPointer,
        uri: &str,
        followed: &HashSet<String>,
    ) -> SocialResult<()> {
        if pointer.group.authority() != self.identity.actor().domain() {
            let home = self.home.clone();
            match home.delete_group_pointer(&pointer.group).await {
                Ok(()) => {}
                // The pointer stays, and goes on a later sync.
                Err(error) if refused::account_state(&home, &error).is_none() => {
                    tracing::warn!(group = %pointer.group, %error, "group pointer not dropped");
                }
                Err(error) => return self.checked(&home, Err(error)).await,
            }
        }
        let (account, uri, followed) = (self.actor(), uri.to_owned(), followed.clone());
        self.social
            .blocking(move |store| forget_group(store, &account, &uri, &followed))
            .await
    }

    /// Forget the groups the person is no longer in (`listed` are those
    /// they are, or may be), all but the channels in `followed`.
    pub(super) async fn forget_groups(
        &mut self,
        listed: &HashSet<String>,
        followed: &HashSet<String>,
    ) -> SocialResult<()> {
        let (account, listed, followed) = (self.actor(), listed.clone(), followed.clone());
        self.social
            .blocking(move |store| {
                for group in store.social_groups(&account)? {
                    if group.found == GroupFound::Member && !listed.contains(&group.uri) {
                        forget_group(store, &account, &group.uri, &followed)?;
                    }
                }
                Ok(())
            })
            .await
    }

    /// Forget the channels kept for being in one of the person's groups or
    /// followed that are not among `places` (no longer listed, followed or
    /// readable), except what is spared. One listed whose record here does
    /// not read is not gone; one that is goes, as one that reads would.
    /// Private conversations stay: a sync reads only the newest of them.
    pub(super) async fn forget_places(&mut self, places: &HashSet<String>) -> SocialResult<()> {
        let (account, spared) = (self.actor(), self.spared.clone());
        let places: HashSet<String> = places.union(&self.unreadable).cloned().collect();
        self.social
            .blocking(move |store| {
                let members: HashSet<String> = store
                    .social_groups(&account)?
                    .into_iter()
                    .filter(|g| g.found == GroupFound::Member)
                    .map(|g| g.uri)
                    .collect();
                for place in store.social_kept_places(&account)? {
                    let (id, group) = (place.id(), place.group());
                    let ours = place.followed() || group.is_some_and(|g| members.contains(g));
                    let spared = spared.contains(id) || group.is_some_and(|g| spared.contains(g));
                    let gone = !places.contains(id);
                    if place.kind() == Some(PlaceKind::Channel) && ours && gone && !spared {
                        store.remove_social_place(&account, id)?;
                    }
                }
                Ok(())
            })
            .await
    }
}

/// Forget group `uri` with its channels, all but those in `followed`: they
/// are kept apart from it, as a channel followed without joining is. A
/// channel whose record here does not read goes, or is kept apart, as one
/// that reads would; one whose very key does not read names no channel to
/// keep apart, and goes.
pub(crate) fn forget_group(
    store: &Store,
    account: &str,
    uri: &str,
    followed: &HashSet<String>,
) -> StoreResult<()> {
    for place in store.social_kept_places_of_group(account, uri)? {
        if followed.contains(place.id()) {
            store.ungroup_social_place(account, place.id())?;
        }
    }
    store.remove_social_group(account, uri)
}
