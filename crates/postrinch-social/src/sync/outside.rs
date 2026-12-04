//! Groups the home provider's list leaves out (§5.7 *My groups*): ones
//! joined on another provider whose pointer did not reach home, ones the
//! person asked to join and may since have been let into, and the groups
//! of channels followed without joining.
//!
//! The group's own provider is the authority on membership (§5.7), so a
//! group kept here and missing from home's list is asked there, by its
//! `membership` or else its member list (§5.5): a member still gets the
//! pointer written again and is synced as listed; anyone else is left to
//! be forgotten (a group joined) or kept as asked. An answer that says
//! neither (`gone`) leaves the group as it is kept, its channels and
//! messages with it, and so does a member list without an end: one whose
//! cursors come back round, or that goes on past the most pages a walk
//! follows (`LiveOptions::walk_pages`) or for longer than it may take
//! (`LiveOptions::member_walk_time`), as the walk holds the account's
//! sync. Such a group is not walked again for a while ([`super::walks`]).
//! An asked group is dropped only when it is not there (`404`
//! `not_found`), and the channels of it followed are kept apart from it.
//!
//! A request can wait for long, on a group whose list is long, so a sync
//! reads no more than one page of that list for it, and keeps with the
//! group where the next goes on (`SocialGroup::asked_page`). Where
//! `membership` is sent, someone let in is found at once; where it is not,
//! when the reading comes to their page, so within about as many syncs as
//! the list has pages. A group home holds needs no list at all: home lists
//! every member it has.

use std::collections::HashSet;

use postrinch_ofscp::http::{Client, Direction, PageRequest};
use postrinch_ofscp::ofscp_core::wire::{
    Group, GroupPointer, GroupPointerRequest, Membership, Tier,
};
use postrinch_ofscp::ofscp_core::{Authority, LocalId, ObjectUri};
use postrinch_store::{GroupFound, SocialGroup};

use super::gone::forget_group;
use super::places::to_json;
use super::{Reach, Run};
use crate::paging::{Walked, next_page};
use crate::uris::{group_uri, parse_group_uri};
use crate::{SocialResult, refused};

/// What became of the groups home leaves out.
#[derive(Default)]
pub(super) struct Outside {
    /// Groups the person is in after all, to sync as if home listed them.
    pub pointers: Vec<GroupPointer>,
    /// Groups whose provider did not say: kept as they are.
    pub spared: HashSet<String>,
}

impl Run<'_> {
    /// Ask about each group kept as joined or asked that home's list
    /// (`listed`, by URI) leaves out. A group gone keeps the channels of it
    /// in `followed`, as [`forget_group`] does.
    pub(super) async fn outside(
        &mut self,
        listed: &HashSet<String>,
        followed: &HashSet<String>,
    ) -> SocialResult<Outside> {
        let account = self.actor();
        let kept = self
            .social
            .blocking(move |store| store.social_groups(&account))
            .await?;
        let mut outside = Outside::default();
        for group in kept {
            let ours = matches!(group.found, GroupFound::Member | GroupFound::Asked);
            if !ours || listed.contains(&group.uri) {
                continue;
            }
            let Some((authority, id)) = parse_group_uri(&group.uri) else {
                continue;
            };
            let asked = group.found == GroupFound::Asked;
            let client = self.client_for(&authority);
            let found = client.group(&id).await;
            if asked && found.as_ref().is_err_and(refused::is_forbidden) {
                // A group gone closed to outsiders while the request waits
                // still keeps it (§5.7): it stays asked.
                continue;
            }
            let gone = match &found {
                Ok(_) => false,
                Err(error) if asked => refused::says_not_found(error),
                Err(error) => self.is_removal_unlisted(&client, error).await?,
            };
            match self.reachable_unless(&client, found, gone).await? {
                Reach::Got(found) => match self.membership(&client, &group, &id, &found).await? {
                    Reach::Got(Some(membership)) => {
                        let pointer = self.member_after_all(&group, &membership).await?;
                        outside.pointers.push(pointer);
                    }
                    Reach::Got(None) | Reach::Gone if asked => {
                        self.keep_outside(&group.uri, &authority, &found, GroupFound::Asked)
                            .await?;
                    }
                    // Not a member: forgotten with the groups home leaves out.
                    Reach::Got(None) | Reach::Gone => {}
                    Reach::Refused => {
                        self.unconfirmed(&group.uri).await?;
                        outside.spared.insert(group.uri.clone());
                    }
                },
                Reach::Gone if asked => {
                    // Not there for anyone: the group is gone, but for the
                    // channels of it followed, which go on their own answer.
                    let (account, uri) = (self.actor(), group.uri.clone());
                    let followed = followed.clone();
                    self.social
                        .blocking(move |store| forget_group(store, &account, &uri, &followed))
                        .await?;
                }
                Reach::Gone => {}
                Reach::Refused => {
                    self.unconfirmed(&group.uri).await?;
                    outside.spared.insert(group.uri.clone());
                }
            }
        }
        Ok(outside)
    }

    /// The person's membership of `found` (group `id` at `client`'s
    /// provider): its `membership` (§5.5) or, as a provider need not send
    /// that and its absence proves nothing, their entry in the member list
    /// (§5.7). `Got(None)` when the list does not have them, or not in the
    /// page an asked group's is read by.
    async fn membership(
        &mut self,
        client: &Client,
        kept: &SocialGroup,
        id: &LocalId,
        found: &Group,
    ) -> SocialResult<Reach<Option<Membership>>> {
        if let Some(membership) = &found.membership {
            return Ok(Reach::Got(Some(membership.clone())));
        }
        let me = self.identity.actor().clone();
        let asked = kept.found == GroupFound::Asked;
        if asked && client.provider().endpoint().authority() == me.domain() {
            return Ok(Reach::Got(None));
        }
        // Only members can read any other group (§11), so the person is
        // one, and reading the list to its end settles it.
        let by_page = asked && matches!(found.tier, Tier::Public | Tier::Discoverable);
        let mut page = match &kept.asked_page {
            Some(cursor) if by_page => PageRequest::after(cursor.clone(), Direction::Backward),
            _ => PageRequest::newest(),
        };
        let account = self.actor();
        let options = &self.social.live.options;
        let (backoff, time) = (options.walk_backoff, options.member_walk_time);
        if !by_page && self.social.walks.lately(&account, &kept.uri, backoff) {
            tracing::info!(actor = %account, group = %kept.uri, "member list not walked again yet");
            return Ok(Reach::Refused);
        }
        let provider = client.provider().endpoint().authority().to_string();
        let most = options.walk_pages;
        let mut walk = Walked::new(&provider, &kept.uri, most).within(time);
        loop {
            let listed = match client.members(id, &page).await {
                // A list closed to the person does not say they are not in
                // the group (§5.7), but to agree with home's own list. One
                // who asked is still only that.
                Err(error) if refused::is_out_of_reach(&error) => {
                    self.ask_from(kept, None).await?;
                    let agrees = refused::says_not_found(&error) || refused::says_forbidden(&error);
                    return Ok(if asked || (self.is_home(client) && agrees) {
                        Reach::Got(None)
                    } else {
                        Reach::Refused
                    });
                }
                // A cursor kept since an earlier sync, refused now: the
                // next one starts over.
                Err(error) if by_page && page.cursor.is_some() && is_bad_request(&error) => {
                    self.ask_from(kept, None).await?;
                    return Ok(Reach::Got(None));
                }
                listed => self.reachable(client, listed).await?,
            };
            let listed = match listed {
                Reach::Got(listed) => listed,
                Reach::Gone => return Ok(Reach::Gone),
                Reach::Refused => return Ok(Reach::Refused),
            };
            if let Some(member) = listed.items.iter().find(|m| m.user == me) {
                self.social.walks.ended(&account, &kept.uri);
                return Ok(Reach::Got(Some(Membership {
                    role: member.role.clone(),
                    joined_at: member.joined_at,
                    display_name_override: member.display_name_override.clone(),
                })));
            }
            match next_page(&listed, &page) {
                Some((cursor, _)) if by_page => {
                    self.ask_from(kept, Some(cursor)).await?;
                    return Ok(Reach::Got(None));
                }
                // Back where it was, or on past the most pages or the
                // longest time a walk takes: the list has no end that could
                // say the person is not in it. The walk holds the account's
                // sync, so it stops there, and is not tried again for a
                // while.
                Some((cursor, after)) => {
                    if let Err(error) = walk.follow(&cursor) {
                        tracing::info!(actor = %account, %error, "member list left as kept");
                        self.social.walks.failed(&account, &kept.uri);
                        return Ok(Reach::Refused);
                    }
                    page = after;
                }
                None if !by_page && listed.page.next_cursor.is_some() => {
                    tracing::info!(actor = %account, group = %kept.uri, "member list gives its cursor back; left as kept");
                    self.social.walks.failed(&account, &kept.uri);
                    return Ok(Reach::Refused);
                }
                None => {
                    self.social.walks.ended(&account, &kept.uri);
                    self.ask_from(kept, None).await?;
                    return Ok(Reach::Got(None));
                }
            }
        }
    }

    /// Keep `page` as where the next sync goes on reading the member list
    /// of `group`, for a request to join it (`None`: from the start).
    async fn ask_from(&self, group: &SocialGroup, page: Option<String>) -> SocialResult<()> {
        if group.asked_page == page {
            return Ok(());
        }
        let group = SocialGroup {
            asked_page: page,
            ..group.clone()
        };
        self.social
            .blocking(move |store| store.put_social_group(&group))
            .await
    }

    /// The pointer to sync `group` by, the person being a member as
    /// `membership` says. A group elsewhere gets its pointer at home
    /// written again; if home will not take it now, a later sync tries
    /// again.
    async fn member_after_all(
        &mut self,
        group: &SocialGroup,
        membership: &Membership,
    ) -> SocialResult<GroupPointer> {
        let uri = ObjectUri::parse(&group.uri).expect("a kept group's URI parses");
        let pointer = GroupPointer {
            group: uri.clone(),
            role: Some(membership.role.clone()),
            updated_at: membership.joined_at,
        };
        if uri.authority() == self.identity.actor().domain() {
            return Ok(pointer);
        }
        let home = self.home.clone();
        let request = GroupPointerRequest {
            role: Some(membership.role.clone()),
        };
        match home.put_group_pointer(&uri, &request).await {
            Ok(_) => {}
            Err(error) if refused::account_state(&home, &error).is_none() => {
                tracing::warn!(group = %group.uri, %error, "group pointer not written; tried again on the next sync");
            }
            Err(error) => return self.checked(&home, Err(error)).await,
        }
        Ok(pointer)
    }

    /// Keep the group of a channel followed without joining, unless the
    /// person is in it or asked to be. Each group is read once a sync;
    /// `seen` holds those read, by URI.
    pub(super) async fn followed_group(
        &mut self,
        client: &Client,
        group: &LocalId,
        seen: &mut HashSet<String>,
    ) -> SocialResult<()> {
        let authority = client.provider().endpoint().authority().clone();
        let uri = group_uri(&authority, group);
        if !seen.insert(uri.clone()) {
            return Ok(());
        }
        let (account, key) = (self.actor(), uri.clone());
        let kept = self
            .social
            .blocking(move |store| store.social_group(&account, &key))
            .await?;
        if kept.is_some_and(|g| matches!(g.found, GroupFound::Member | GroupFound::Asked)) {
            return Ok(());
        }
        let found = client.group(group).await;
        match self.reachable(client, found).await? {
            Reach::Got(found) => {
                self.keep_outside(&uri, &authority, &found, GroupFound::Followed)
                    .await
            }
            // Kept as it is, for a channel of it is followed (`seen`).
            Reach::Gone | Reach::Refused => Ok(()),
        }
    }

    /// Forget the groups kept for a followed channel that no channel
    /// followed now names (`seen`), but those spared.
    pub(super) async fn forget_followed_groups(
        &mut self,
        seen: &HashSet<String>,
    ) -> SocialResult<()> {
        let (account, seen, spared) = (self.actor(), seen.clone(), self.spared.clone());
        self.social
            .blocking(move |store| {
                for group in store.social_groups(&account)? {
                    let stale = group.found == GroupFound::Followed
                        && !seen.contains(&group.uri)
                        && !spared.contains(&group.uri);
                    if stale {
                        store.remove_social_group(&account, &group.uri)?;
                    }
                }
                Ok(())
            })
            .await
    }

    /// Keep a group the person is not in, as `found` says they know it,
    /// keeping its notices.
    async fn keep_outside(
        &mut self,
        uri: &str,
        authority: &Authority,
        group: &Group,
        found: GroupFound,
    ) -> SocialResult<()> {
        let record = SocialGroup {
            account: self.actor(),
            uri: uri.to_owned(),
            provider: authority.to_string(),
            group: to_json(group),
            role: None,
            found,
            notices: None,
            asked_page: None,
            unconfirmed: false,
        };
        self.social
            .blocking(move |store| {
                let kept = store.social_group(&record.account, &record.uri)?;
                let notices = kept.as_ref().and_then(|g| g.notices);
                let asked_page = kept
                    .filter(|_| record.found == GroupFound::Asked)
                    .and_then(|g| g.asked_page);
                store.put_social_group(&SocialGroup {
                    notices,
                    asked_page,
                    ..record
                })
            })
            .await
    }
}

/// Whether `error` is a `400`: the provider will not take the request.
fn is_bad_request(error: &postrinch_ofscp::Error) -> bool {
    error.problem().is_some_and(|p| p.status == 400)
}
