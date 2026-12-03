//! Channels and private conversations, as each social account knows them.

use rhypedb_engine::CompareOp;

use super::{KEY, RECORD, SocialPlace, scoped, social_account_key};
use crate::codec::{Fields, FieldsBuilder};
use crate::{Store, StoreError, StoreResult};

pub(super) const PLACE: &str = "SocialPlace";

/// A place whose record does not read is left as it is, with its messages:
/// it is not listed, not found, and not written over (that is
/// [`StoreError::Corrupt`]). Only removing it, or its account, takes it.
fn readable<T>(read: StoreResult<T>) -> StoreResult<Option<T>> {
    match read {
        Ok(read) => Ok(Some(read)),
        Err(error @ StoreError::Corrupt { .. }) => {
            tracing::debug!(%error, "a place that does not read is passed over");
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

impl Store {
    /// Keep a place, replacing what its account kept for its id.
    pub fn put_social_place(&self, place: &SocialPlace) -> StoreResult<()> {
        self.social_locked(|| {
            self.kept_social_place(&place.account, &place.id)?;
            self.write_social_place(place)
        })
    }

    /// Keep `fresh`, merged by `keep` with the place already here, if
    /// any, with no other change to a social object in between: a read
    /// marker moved or a conversation muted while sync fetched `fresh`
    /// is not written over. `keep` must not call the store: the social
    /// lock is held while it runs.
    pub fn keep_social_place(
        &self,
        fresh: SocialPlace,
        keep: impl FnOnce(SocialPlace, SocialPlace) -> SocialPlace,
    ) -> StoreResult<SocialPlace> {
        self.social_locked(|| {
            let place = match self.kept_social_place(&fresh.account, &fresh.id)? {
                Some(kept) => keep(kept, fresh),
                None => fresh,
            };
            self.write_social_place(&place)?;
            Ok(place)
        })
    }

    pub(super) fn write_social_place(&self, place: &SocialPlace) -> StoreResult<()> {
        let fields = FieldsBuilder::new()
            .str("account", social_account_key(&place.account))
            .opt_str("group", place.group.clone())
            .str("kind", place.kind.name())
            .bool("followed", place.followed)
            .opt_datetime("last_activity", place.last_activity)
            .json(RECORD, place);
        self.social_put(PLACE, KEY, &scoped(&place.account, &place.id), fields)?;
        Ok(())
    }

    /// The place `id` (a channel URI or a dmId), as `account` knows it.
    pub fn social_place(&self, account: &str, id: &str) -> StoreResult<Option<SocialPlace>> {
        Ok(readable(self.kept_social_place(account, id))?.flatten())
    }

    /// [`Store::social_place`], an error when its record does not read.
    pub(super) fn kept_social_place(
        &self,
        account: &str,
        id: &str,
    ) -> StoreResult<Option<SocialPlace>> {
        self.social_record(PLACE, KEY, &scoped(account, id))
    }

    /// The places of the `kept` rows that read.
    fn read_social_places(kept: Vec<Fields>) -> StoreResult<Vec<SocialPlace>> {
        kept.iter()
            .filter_map(|kept| readable(kept.json(RECORD)).transpose())
            .collect()
    }

    /// Change the place as it is now, with no other change to a social
    /// object in between: sync moving its cursors and the window moving
    /// its read marker lose nothing to each other. `change` must not call
    /// the store: the social lock is held while it runs. Returns it as changed,
    /// or `None` when it is not here.
    pub fn change_social_place(
        &self,
        account: &str,
        id: &str,
        change: impl FnOnce(&mut SocialPlace),
    ) -> StoreResult<Option<SocialPlace>> {
        self.social_locked(|| {
            let Some(mut place) = self.social_place(account, id)? else {
                return Ok(None);
            };
            change(&mut place);
            self.write_social_place(&place)?;
            Ok(Some(place))
        })
    }

    /// The places `account` knows, by id.
    pub fn social_places(&self, account: &str) -> StoreResult<Vec<SocialPlace>> {
        let kept = self.social_where(PLACE, "account", &social_account_key(account))?;
        Ok(by_id(Self::read_social_places(kept)?))
    }

    /// The channels of the group at `uri` that `account` knows, by id.
    pub fn social_places_of_group(
        &self,
        account: &str,
        uri: &str,
    ) -> StoreResult<Vec<SocialPlace>> {
        let account = social_account_key(account);
        let places = Self::read_social_places(self.social_where(PLACE, "group", uri)?)?
            .into_iter()
            .filter(|place| social_account_key(&place.account) == account)
            .collect();
        Ok(by_id(places))
    }

    /// The places every account follows, the most recently active first
    /// (those with no message yet last).
    pub fn social_followed_places(&self) -> StoreResult<Vec<SocialPlace>> {
        let found = self
            .db
            .filter_scan_bool(PLACE, "followed", CompareOp::Eq, true, None)?;
        let found = found.into_iter().map(|o| Fields::new(PLACE, o)).collect();
        let mut places = Self::read_social_places(found)?;
        places.sort_by(|a, b| {
            b.last_activity
                .cmp(&a.last_activity)
                .then_with(|| (&a.account, &a.id).cmp(&(&b.account, &b.id)))
        });
        Ok(places)
    }

    /// Forget a place, with its messages and the changes to it still on
    /// their way out. Drafts written for it stay, with no place, for the
    /// person to send elsewhere or delete.
    ///
    /// Interrupted anywhere, what is left asks for everything again: how
    /// far it was read is forgotten before any message goes, and the place
    /// goes last, so that a repeat finds it and finishes.
    pub fn remove_social_place(&self, account: &str, id: &str) -> StoreResult<()> {
        let key = scoped(account, id);
        // In one step, so a page of older messages is kept either before,
        // and goes with it, or not at all.
        self.social_locked(|| {
            self.forget_how_far_read(account, id)?;
            self.remove_social_outbox_of_place(&key)?;
            self.unplace_social_drafts(&key)?;
            self.remove_social_messages_of_place(&key)?;
            self.social_remove(PLACE, KEY, &key)?;
            Ok(())
        })
    }

    /// Nothing is known any more of how far the place was read: what goes
    /// of its messages next is asked for again. The social lock is the
    /// caller's to hold.
    pub(super) fn forget_how_far_read(&self, account: &str, id: &str) -> StoreResult<()> {
        // Of one that does not read, nothing is taken to be here.
        if let Some(mut place) = self.social_place(account, id)? {
            place.cursors.forgotten();
            self.write_social_place(&place)?;
        }
        Ok(())
    }

    /// The ids of all the places of `account`, with those that do not read.
    pub(super) fn all_social_place_ids(&self, account: &str) -> StoreResult<Vec<String>> {
        let account = social_account_key(account);
        let prefix = scoped(&account, "");
        let kept = self.social_where(PLACE, "account", &account)?;
        kept.iter()
            .map(|kept| {
                let key = kept.str(KEY)?;
                let id = key
                    .strip_prefix(&prefix)
                    .ok_or_else(|| StoreError::corrupt(PLACE, kept.id(), format!("key {key:?}")))?;
                Ok(id.to_owned())
            })
            .collect()
    }
}

/// What tests make of it.
#[cfg(any(test, feature = "faults"))]
impl Store {
    /// Makes the record of a place one that does not read.
    ///
    /// # Panics
    /// If the place is not here.
    pub fn spoil_social_place(&self, account: &str, id: &str) {
        let key = scoped(account, id);
        let kept = self.find(PLACE, KEY, &key).unwrap().expect("a place");
        let spoilt = FieldsBuilder::new().json(RECORD, &"spoilt").build();
        self.db_update(PLACE, kept.id(), spoilt).unwrap();
    }
}

/// Sorted by account, then id.
fn by_id(mut places: Vec<SocialPlace>) -> Vec<SocialPlace> {
    places.sort_by(|a, b| (&a.account, &a.id).cmp(&(&b.account, &b.id)));
    places
}
