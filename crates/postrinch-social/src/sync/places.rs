//! The places a sync keeps: the channels of the person's groups, channels
//! followed without joining, and private conversations; and the groups.

use std::collections::HashSet;

use postrinch_ofscp::http::{Client, PageRequest};
use postrinch_ofscp::ofscp_core::wire::{Channel, DmConversation, Group, GroupPointer};
use postrinch_ofscp::ofscp_core::{Authority, DmId, LocalId};
use postrinch_store::{GroupFound, PlaceKind, PlaceWas, SocialGroup, SocialPlace, StoreError};
use serde_json::Value;

use super::{Reach, Run};
use crate::uris::{channel_uri, group_uri, parse_channel, parse_group};
use crate::{SocialError, SocialResult, refused};

/// A place whose newest page a sync fetches.
pub(crate) struct Target {
    /// The place's id: a channel URI, or a dmId.
    pub place: String,
    /// The provider hosting it.
    pub host: Authority,
    pub source: Source,
    pub marker: Marker,
}

/// Where a place's messages are read from.
pub(crate) enum Source {
    /// A channel, from the provider hosting it.
    Channel {
        client: Client,
        group: LocalId,
        channel: LocalId,
    },
    /// A private conversation: from the home provider, and from the other
    /// person's when it is another, as each holds what was sent to it
    /// (§7.4, docs/ofscp.md "Private messages").
    Conversation { dm: DmId, other: Option<Client> },
}

/// What keeping a place does where its record here does not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum IfUnreadable {
    /// Leave it as it is, with its messages: a sync passes it over.
    Leave,
    /// Write the provider's record in its place
    /// ([`postrinch_store::Store::keep_or_repair_social_place`]): the
    /// person started the conversation again, or something new came to it.
    Repair,
}

/// What says which of a place's messages are read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Marker {
    /// The home provider's read marker: the newest message read, `None`
    /// when nothing is (§7.7).
    Provider(Option<String>),
    /// None from the provider: the place keeps its own, and where it has
    /// none, nothing of it was read. So a place known to be empty, or kept
    /// before its messages could be read, shows what comes as unread.
    Own,
    /// None from the provider, for a channel elsewhere: it has no read
    /// state but what is kept here (§7.7). Where nothing of it was seen
    /// yet, its messages there when its newest page is first reached
    /// count as read, whenever it was kept; it then keeps its own. One
    /// seen before reads as [`Self::Own`] (`Run::page`).
    FirstSight,
    /// As [`Self::FirstSight`], for a place of a home provider that gave
    /// no markers in the account's first sync: a guess, which home's
    /// markers correct once it gives them (`Run::correct`).
    Guess,
}

impl Run<'_> {
    /// Keep the groups and places, and give the places to fetch pages for.
    pub(super) async fn places(&mut self) -> SocialResult<Vec<Target>> {
        let home = self.home.clone();
        let follows = self
            .offered("the list of channels you follow", home.follows().await)
            .await?;
        let home_authority = self.identity.actor().domain().clone();
        let mut followed: Vec<(String, crate::uris::ChannelAt)> = follows
            .follows
            .iter()
            .filter_map(|f| parse_channel(&f.channel, f.group_id.as_ref(), &home_authority))
            .map(|at| (channel_uri(&at.authority, &at.group, &at.channel), at))
            .collect();
        let followed_uris: HashSet<String> = followed.iter().map(|(uri, _)| uri.clone()).collect();

        let pointers = self
            .offered("the list of your groups", home.my_groups().await)
            .await?;
        let mut targets = Vec::new();
        let mut groups = HashSet::new();
        for pointer in &pointers.groups {
            if let Some(uri) = self.group(pointer, &followed_uris, &mut targets).await? {
                groups.insert(uri);
            }
        }
        // Groups kept here that home leaves out: joined elsewhere, or asked.
        let outside = self.outside(&groups, &followed_uris).await?;
        groups.extend(outside.spared);
        for pointer in &outside.pointers {
            if let Some(uri) = self.group(pointer, &followed_uris, &mut targets).await? {
                groups.insert(uri);
            }
        }
        self.forget_groups(&groups, &followed_uris).await?;
        // Channels followed in groups the person is not in, and their groups.
        // One of the person's groups whose record here does not read was
        // left already.
        followed.retain(|(uri, _)| {
            !targets.iter().any(|t: &Target| &t.place == uri) && !self.unreadable.contains(uri)
        });
        let mut followed_groups = HashSet::new();
        for (uri, at) in followed {
            let client = self.client_for(&at.authority);
            let found = client.channel(&at.group, &at.channel).await;
            let gone = found.as_ref().is_err_and(refused::says_not_found);
            match self.reachable_unless(&client, found, gone).await? {
                Reach::Got(channel) => {
                    let group = group_uri(&at.authority, &at.group);
                    self.followed_group(&client, &at.group, &mut followed_groups)
                        .await?;
                    let kept = self.channel(client, &group, &channel, true).await?;
                    targets.extend(kept);
                }
                Reach::Refused => {
                    // Kept as it is, and so is the group it is kept under.
                    self.spared.insert(uri);
                    self.spared.insert(group_uri(&at.authority, &at.group));
                }
                Reach::Gone => {}
            }
        }
        self.forget_followed_groups(&followed_groups).await?;
        let channels = targets.iter().map(|t| t.place.clone()).collect();
        self.forget_places(&channels).await?;
        let conversations = self
            .offered(
                "the list of your private conversations",
                home.conversations(&PageRequest::newest()).await,
            )
            .await?;
        for conversation in &conversations.items {
            let kept = self.conversation(conversation, IfUnreadable::Leave).await?;
            targets.extend(kept);
        }
        Ok(targets)
    }

    /// Keep a group the home provider lists the person in, with its
    /// channels; its URI, or `None` when it is gone or not a group. A
    /// group refused in a way that does not say it is gone (`gone`) is
    /// left as it is kept.
    pub(super) async fn group(
        &mut self,
        pointer: &GroupPointer,
        followed: &HashSet<String>,
        targets: &mut Vec<Target>,
    ) -> SocialResult<Option<String>> {
        let Some((authority, id)) = parse_group(&pointer.group) else {
            tracing::info!(group = %pointer.group, "not a group URI; left out");
            self.synced.skipped += 1;
            return Ok(None);
        };
        let uri = group_uri(&authority, &id);
        let client = self.client_for(&authority);
        let found = client.group(&id).await;
        let gone = match &found {
            Err(error) => self.is_removal(&client, error).await?,
            Ok(_) => false,
        };
        let group = match self.reachable_unless(&client, found, gone).await? {
            Reach::Got(group) => group,
            Reach::Gone => {
                self.group_gone(pointer, &uri, followed).await?;
                return Ok(None);
            }
            // Home lists its own groups by membership, which says the person
            // is in them; a pointer to another provider's says nothing that
            // provider does not confirm ([`super::unconfirmed`]).
            Reach::Refused if self.is_home(&client) => {
                self.spared.insert(uri.clone());
                self.confirmed(&uri).await?;
                return Ok(Some(uri));
            }
            Reach::Refused => {
                self.unconfirmed(&uri).await?;
                return Ok(Some(uri));
            }
        };
        self.keep_group(&uri, &authority, &group, pointer).await?;
        // Only the group's own answer says it is gone (docs/ofscp.md,
        // "Groups on other providers"): a channel list out of reach leaves
        // its channels as they are kept.
        let found = client.channels(&id).await;
        let channels = match self.reachable(&client, found).await? {
            Reach::Got(channels) => channels,
            Reach::Gone | Reach::Refused => {
                self.spared.insert(uri.clone());
                Vec::new()
            }
        };
        for channel in &channels {
            let place = channel_uri(&authority, &channel.group_id, &channel.id);
            let is_followed = followed.contains(&place);
            let kept = self
                .channel(client.clone(), &uri, channel, is_followed)
                .await?;
            targets.extend(kept);
        }
        Ok(Some(uri))
    }

    async fn keep_group(
        &mut self,
        uri: &str,
        authority: &Authority,
        group: &Group,
        pointer: &GroupPointer,
    ) -> SocialResult<()> {
        let role = group
            .membership
            .as_ref()
            .map(|m| m.role.as_str().to_owned())
            .or_else(|| pointer.role.as_ref().map(|r| r.as_str().to_owned()));
        let (account, key) = (self.actor(), uri.to_owned());
        let kept = self
            .social
            .blocking(move |store| store.social_group(&account, &key))
            .await?;
        let record = SocialGroup {
            account: self.actor(),
            uri: uri.to_owned(),
            provider: authority.to_string(),
            group: to_json(group),
            role,
            found: GroupFound::Member,
            notices: kept.and_then(|g| g.notices),
            asked_page: None,
            unconfirmed: false,
        };
        self.social
            .blocking(move |store| store.put_social_group(&record))
            .await?;
        self.synced.groups += 1;
        Ok(())
    }

    /// Keep a channel as a place, and give it to fetch; `None` when what is
    /// here of it does not read.
    async fn channel(
        &mut self,
        client: Client,
        group: &str,
        channel: &Channel,
        followed: bool,
    ) -> SocialResult<Option<Target>> {
        let host = client.provider().endpoint().authority().clone();
        let place = channel_uri(&host, &channel.group_id, &channel.id);
        let at_home = host == *self.identity.actor().domain();
        let fresh = SocialPlace {
            account: self.actor(),
            id: place.clone(),
            kind: PlaceKind::Channel,
            group: Some(group.to_owned()),
            followed,
            last_activity: None,
            object: to_json(channel),
            cursors: Default::default(),
            read_marker: None,
            notices: None,
            muted: false,
        };
        let Some(new) = self.keep_place(fresh, IfUnreadable::Leave).await? else {
            return Ok(None);
        };
        // Elsewhere, whether this is first sight is known only once the
        // page is reached: a place kept while out of reach is not yet seen.
        let marker = if at_home {
            self.marker(channel.id.as_str(), new)
        } else {
            Marker::FirstSight
        };
        Ok(Some(Target {
            place,
            host,
            source: Source::Channel {
                client,
                group: channel.group_id.clone(),
                channel: channel.id.clone(),
            },
            marker,
        }))
    }

    /// Keep a private conversation as a place, and give it to fetch;
    /// `None` when what is here of it does not read and is left.
    pub(crate) async fn conversation(
        &mut self,
        conversation: &DmConversation,
        unreadable: IfUnreadable,
    ) -> SocialResult<Option<Target>> {
        let place = conversation.id.to_string();
        let fresh = SocialPlace {
            account: self.actor(),
            id: place.clone(),
            kind: PlaceKind::Conversation,
            group: None,
            followed: false,
            last_activity: Some(conversation.updated_at.as_millisecond()),
            object: to_json(conversation),
            cursors: Default::default(),
            read_marker: None,
            notices: None,
            muted: false,
        };
        let Some(new) = self.keep_place(fresh, unreadable).await? else {
            return Ok(None);
        };
        let home = self.identity.actor().domain().clone();
        let other = conversation
            .participants
            .iter()
            .map(|p| p.domain())
            .find(|domain| **domain != home)
            .cloned()
            .map(|domain| self.client_for(&domain));
        Ok(Some(Target {
            marker: self.marker(&place, new),
            place,
            host: home,
            source: Source::Conversation {
                dm: conversation.id.clone(),
                other,
            },
        }))
    }

    /// The marker for a scope of the home provider's, of a place `new`
    /// here. One home lists no marker for, it keeps no markers at all, or
    /// the place is newer than the list: what is there is unread, unless
    /// this is the account's first sync and home keeps none.
    fn marker(&self, scope: &str, new: bool) -> Marker {
        match self.markers.get(scope) {
            Some(read) => Marker::Provider(read.clone()),
            None if new && self.guess_reads => Marker::Guess,
            None => Marker::Own,
        }
    }

    /// Keep `fresh`, keeping what a place already here holds of its own:
    /// its cursors, read marker, notices, muting and latest activity. The
    /// store merges under its lock, so a change the window makes meanwhile
    /// is kept. Whether the place is new here (one repaired is not: it
    /// reads by what its messages say), or `None` when it was left: one
    /// here whose record does not read is left as it is, with its
    /// messages, unless `unreadable` says to repair it, and the sync goes
    /// on without it and does not take it for gone; only the group it is
    /// kept under follows `fresh`. A repair that fails
    /// is an error.
    async fn keep_place(
        &mut self,
        fresh: SocialPlace,
        unreadable: IfUnreadable,
    ) -> SocialResult<Option<bool>> {
        let id = fresh.id.clone();
        let group = fresh.group.clone();
        let kept = self
            .social
            .blocking(move |store| {
                let keep = |kept: SocialPlace, fresh: SocialPlace| SocialPlace {
                    object: crate::live::call_record::carried(&kept.object, fresh.object),
                    last_activity: kept.last_activity.max(fresh.last_activity),
                    cursors: kept.cursors,
                    read_marker: kept.read_marker,
                    notices: kept.notices,
                    muted: kept.muted,
                    ..fresh
                };
                match unreadable {
                    IfUnreadable::Leave => {
                        let mut new = true;
                        store.keep_social_place(fresh, |kept, fresh| {
                            new = false;
                            keep(kept, fresh)
                        })?;
                        Ok(new)
                    }
                    IfUnreadable::Repair => {
                        let (_, was) = store.keep_or_repair_social_place(fresh, keep)?;
                        Ok(was == PlaceWas::NotHere)
                    }
                }
            })
            .await;
        match kept {
            Ok(new) => {
                self.synced.places += 1;
                Ok(Some(new))
            }
            Err(SocialError::Store(error @ StoreError::Corrupt { .. }))
                if unreadable == IfUnreadable::Leave =>
            {
                tracing::warn!(%error, place = %id, "a place that does not read is left out of the sync");
                // Under its group all the same, as one that reads is kept.
                let account = self.actor();
                let place = id.clone();
                self.social
                    .blocking(move |store| {
                        store.group_social_place(&account, &place, group.as_deref())
                    })
                    .await?;
                self.unreadable.insert(id);
                self.synced.skipped += 1;
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
}

/// A wire object whole, as the store keeps it.
pub(super) fn to_json<T: serde::Serialize>(object: &T) -> Value {
    serde_json::to_value(object).expect("a wire object always serializes")
}
