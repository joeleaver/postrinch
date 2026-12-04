//! Places whose record does not read (docs/ofscp.md, "Storage"). Lists,
//! syncs and events pass them over, with their messages; what their
//! scalar fields still say tells them from places not here, so that they
//! go wherever a place that reads would, and a fresh record from the
//! provider can take the place of one.

use super::messages::{MESSAGE, message_key, order_of};
use super::places::{PLACE, readable};
use super::{KEY, PlaceCursors, PlaceKind, SocialPlace, scoped, social_account_key};
use crate::codec::{Fields, FieldsBuilder};
use crate::{Store, StoreError, StoreResult};

/// A place kept here, whether or not its record reads.
#[derive(Debug, Clone, PartialEq)]
pub enum KeptPlace {
    Reads(Box<SocialPlace>),
    Unreadable(UnreadablePlace),
}

/// What the scalar fields of a place whose record does not read say of it.
/// A field that does not read either says the least: no kind, no group,
/// not followed. So nothing is unfollowed for it, and a leave of a group
/// that names it takes it away with the group.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnreadablePlace {
    /// Its account's key ([`social_account_key`]).
    pub account: String,
    pub id: String,
    pub kind: Option<PlaceKind>,
    pub group: Option<String>,
    pub followed: bool,
}

/// What was here of a place [`Store::keep_or_repair_social_place`] kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceWas {
    /// Nothing: the place is new here.
    NotHere,
    /// A record that reads, merged with the fresh one.
    Read,
    /// A record that did not read, repaired.
    Unreadable,
}

impl KeptPlace {
    pub fn id(&self) -> &str {
        match self {
            Self::Reads(place) => &place.id,
            Self::Unreadable(place) => &place.id,
        }
    }

    pub fn kind(&self) -> Option<PlaceKind> {
        match self {
            Self::Reads(place) => Some(place.kind),
            Self::Unreadable(place) => place.kind,
        }
    }

    /// The channel's group URI.
    pub fn group(&self) -> Option<&str> {
        match self {
            Self::Reads(place) => place.group.as_deref(),
            Self::Unreadable(place) => place.group.as_deref(),
        }
    }

    pub fn followed(&self) -> bool {
        match self {
            Self::Reads(place) => place.followed,
            Self::Unreadable(place) => place.followed,
        }
    }

    /// The place, when its record reads.
    pub fn reads(self) -> Option<SocialPlace> {
        match self {
            Self::Reads(place) => Some(*place),
            Self::Unreadable(_) => None,
        }
    }
}

impl Store {
    /// The place `id`, as `account` keeps it, whether or not its record
    /// reads; `None` when it is not here.
    pub fn social_kept_place(&self, account: &str, id: &str) -> StoreResult<Option<KeptPlace>> {
        self.find(PLACE, KEY, &scoped(account, id))?
            .map(|kept| kept_place(&kept))
            .transpose()
    }

    /// Every place `account` keeps, those that do not read among them, by
    /// id.
    pub fn social_kept_places(&self, account: &str) -> StoreResult<Vec<KeptPlace>> {
        let kept = self.social_where(PLACE, "account", &social_account_key(account))?;
        let mut places = Vec::new();
        for kept in &kept {
            // One whose very key does not read names no place to keep or
            // remove: the others are listed all the same.
            if let Some(place) = readable(kept_place(kept))? {
                places.push(place);
            }
        }
        Ok(by_id(places))
    }

    /// Every channel of the group at `uri` that `account` keeps, those that
    /// do not read among them, by id, but for those whose very key does
    /// not read: they name no place (they go with the group all the same,
    /// [`Store::remove_social_group`]).
    pub fn social_kept_places_of_group(
        &self,
        account: &str,
        uri: &str,
    ) -> StoreResult<Vec<KeptPlace>> {
        let mut places = Vec::new();
        for kept in self.social_place_records_of_group(account, uri)? {
            // As in `social_kept_places`.
            if let Some(place) = readable(kept_place(&kept))? {
                places.push(place);
            }
        }
        Ok(by_id(places))
    }

    /// The place records of `account`, whether or not their key or record
    /// reads: what removing the account takes.
    pub(super) fn social_place_records(&self, account: &str) -> StoreResult<Vec<Fields>> {
        self.social_where(PLACE, "account", &social_account_key(account))
    }

    /// The place records of the channels of the group at `uri` that
    /// `account` keeps, whether or not their key or record reads: what
    /// removing the group takes.
    pub(super) fn social_place_records_of_group(
        &self,
        account: &str,
        uri: &str,
    ) -> StoreResult<Vec<Fields>> {
        let account = social_account_key(account);
        let mut records = Vec::new();
        for kept in self.social_where(PLACE, "group", uri)? {
            if kept.str("account")? == account {
                records.push(kept);
            }
        }
        Ok(records)
    }

    /// The ids of the places of `account`, with those whose record does not
    /// read, but for those whose very key does not read.
    pub(super) fn all_social_place_ids(&self, account: &str) -> StoreResult<Vec<String>> {
        let mut ids = Vec::new();
        for kept in self.social_place_records(account)? {
            ids.extend(readable(place_id(&kept))?);
        }
        Ok(ids)
    }

    /// Keep the channel `id` apart from its group, as one followed without
    /// joining is ([`Store::group_social_place`] with no group).
    pub fn ungroup_social_place(&self, account: &str, id: &str) -> StoreResult<()> {
        self.group_social_place(account, id, None)
    }

    /// Keep the channel `id` under the group at `group`, or apart from any
    /// (`None`). Of one whose record does not read, only the field it is
    /// found by its group with changes: the record is rewritten whole when
    /// the place is repaired ([`Store::keep_or_repair_social_place`]).
    /// Nothing happens when it is not here, or is kept so already.
    pub fn group_social_place(
        &self,
        account: &str,
        id: &str,
        group: Option<&str>,
    ) -> StoreResult<()> {
        self.social_locked(|| {
            let Some(kept) = self.find(PLACE, KEY, &scoped(account, id))? else {
                return Ok(());
            };
            match kept_place(&kept)? {
                KeptPlace::Reads(mut place) => {
                    if place.group.as_deref() == group {
                        return Ok(());
                    }
                    place.group = group.map(str::to_owned);
                    self.write_social_place(&place)
                }
                KeptPlace::Unreadable(place) => {
                    if place.group.as_deref() == group {
                        return Ok(());
                    }
                    let field = match group {
                        Some(group) => FieldsBuilder::new().str("group", group),
                        None => FieldsBuilder::new().null("group"),
                    };
                    self.db_update(PLACE, kept.id(), field.build())
                }
            }
        })
    }

    /// [`Store::keep_social_place`], but a place here whose record does not
    /// read is repaired rather than left: `fresh`, as its provider gives
    /// it, is written in its place. What the old record knew of the place
    /// is lost but for what its messages, which stay, still say. Of its
    /// sides nothing is known, so each begins again from its newest page.
    /// It is read up to the newest of its messages that is read, so that
    /// what comes after counts as new and nothing is taken to be read that
    /// was not; with none read it has no marker, as a place nothing of
    /// which was read (reading it here then moves home's marker, which a
    /// marker naming an unread message would not). Gives the place as
    /// kept, and what was here of it.
    pub fn keep_or_repair_social_place(
        &self,
        fresh: SocialPlace,
        keep: impl FnOnce(SocialPlace, SocialPlace) -> SocialPlace,
    ) -> StoreResult<(SocialPlace, PlaceWas)> {
        self.social_locked(|| {
            let (place, was) = match self.social_kept_place(&fresh.account, &fresh.id)? {
                Some(KeptPlace::Reads(kept)) => (keep(*kept, fresh), PlaceWas::Read),
                Some(KeptPlace::Unreadable(_)) => {
                    tracing::info!(account = %fresh.account, place = %fresh.id, "a place that did not read is repaired");
                    let read_marker = self.read_by_messages(&fresh.account, &fresh.id)?;
                    let place = SocialPlace {
                        cursors: PlaceCursors::unread(),
                        read_marker,
                        ..fresh
                    };
                    (place, PlaceWas::Unreadable)
                }
                None => (fresh, PlaceWas::NotHere),
            };
            self.write_social_place(&place)?;
            Ok((place, was))
        })
    }

    /// The message a place is read up to by what its messages say: the
    /// newest read; `None` with none read.
    fn read_by_messages(&self, account: &str, place: &str) -> StoreResult<Option<String>> {
        let prefix = message_key(account, place, "");
        let mut newest_read = None;
        for scalars in self.social_where(MESSAGE, "place", &scoped(account, place))? {
            let key = scalars.str(KEY)?;
            let Some(id) = key.strip_prefix(&prefix) else {
                return Err(StoreError::corrupt(
                    MESSAGE,
                    scalars.id(),
                    format!("key {key:?}"),
                ));
            };
            // Of one instant, the later by `seq` (social/ties.rs), not id.
            let at = (order_of(&scalars)?, id.to_owned());
            if !scalars.bool("unread")? && newest_read.as_ref().is_none_or(|n| *n < at) {
                newest_read = Some(at);
            }
        }
        Ok(newest_read.map(|(_, id)| id))
    }
}

/// What is kept of the place in `kept`.
fn kept_place(kept: &Fields) -> StoreResult<KeptPlace> {
    match kept.json(super::RECORD) {
        Ok(place) => Ok(KeptPlace::Reads(Box::new(place))),
        Err(StoreError::Corrupt { .. }) => Ok(KeptPlace::Unreadable(UnreadablePlace {
            account: kept.str("account")?,
            id: place_id(kept)?,
            kind: kept
                .opt_str("kind")
                .ok()
                .flatten()
                .and_then(|k| PlaceKind::from_name(&k)),
            group: kept.opt_str("group").ok().flatten(),
            followed: kept.bool("followed").unwrap_or(false),
        })),
        Err(error) => Err(error),
    }
}

/// The id of the place in `kept`, from its key.
fn place_id(kept: &Fields) -> StoreResult<String> {
    let key = kept.str(KEY)?;
    let account = kept.str("account")?;
    key.strip_prefix(&scoped(&account, ""))
        .map(str::to_owned)
        .ok_or_else(|| StoreError::corrupt(PLACE, kept.id(), format!("key {key:?}")))
}

/// Sorted by id (one account's).
fn by_id(mut places: Vec<KeptPlace>) -> Vec<KeptPlace> {
    places.sort_by(|a, b| a.id().cmp(b.id()));
    places
}
