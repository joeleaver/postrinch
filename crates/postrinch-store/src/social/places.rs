//! Channels and private conversations, as each social account knows them.

use rhypedb_engine::CompareOp;

use super::{KEY, RECORD, SocialPlace, scoped, social_account_key};
use crate::codec::{Fields, FieldsBuilder};
use crate::{Store, StoreError, StoreResult};

pub(super) const PLACE: &str = "SocialPlace";

/// A place whose record does not read is left as it is, with its messages:
/// it is not listed, not found, and not written over (that is
/// [`StoreError::Corrupt`]). It is removed by its id as one that reads
/// would be, and repaired only by [`Store::keep_or_repair_social_place`]
/// (see [`super::unreadable`]).
pub(super) fn readable<T>(read: StoreResult<T>) -> StoreResult<Option<T>> {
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
    /// lock is held while it runs. A place here whose record does not
    /// read is [`StoreError::Corrupt`], and left as it is.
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

    /// [`Store::change_social_place`] where `change` says whether it
    /// changed anything: the place is written only if it did. Whether it
    /// was written; `false` also when the place is not here.
    pub fn change_social_place_if(
        &self,
        account: &str,
        id: &str,
        change: impl FnOnce(&mut SocialPlace) -> bool,
    ) -> StoreResult<bool> {
        self.social_locked(|| {
            let Some(mut place) = self.social_place(account, id)? else {
                return Ok(false);
            };
            if !change(&mut place) {
                return Ok(false);
            }
            self.write_social_place(&place)?;
            Ok(true)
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
            let record = self.find(PLACE, KEY, &key)?.map(|kept| kept.id());
            self.remove_social_place_keyed(account, &key, record)
        })
    }

    /// [`Store::remove_social_place`] for the place record `record`, found
    /// by its scalar fields, whether or not its key or record reads: what
    /// is kept under its key goes with it. One whose very key does not
    /// read goes alone; so do its messages' and changes' being kept under
    /// the key it was written with, which nothing names any more (removing
    /// its account takes those). A record gone meanwhile is left gone.
    pub(super) fn remove_kept_social_place(&self, record: u64) -> StoreResult<()> {
        self.social_locked(|| {
            let Some(kept) = self.get_many(PLACE, &[record])?.pop() else {
                return Ok(());
            };
            let account = kept.str("account")?;
            match readable(kept.str(KEY))? {
                Some(key) => self.remove_social_place_keyed(&account, &key, Some(record)),
                None => self.db_delete(PLACE, record),
            }
        })
    }

    /// Forget what `account` keeps under the place key `key`, and the place
    /// record `record` last, when there is one. A key that does not name
    /// one of the account's places names none whose reading to forget.
    /// The social lock is the caller's to hold.
    fn remove_social_place_keyed(
        &self,
        account: &str,
        key: &str,
        record: Option<u64>,
    ) -> StoreResult<()> {
        let id = key.strip_prefix(&scoped(account, ""));
        if let Some(id) = id {
            self.forget_how_far_read(account, id)?;
        }
        self.remove_social_outbox_of_place(key)?;
        self.unplace_social_drafts(key)?;
        self.remove_social_messages_of_place(key)?;
        if let Some(id) = id {
            self.forget_read_guess(account, id)?;
        }
        if let Some(record) = record {
            self.db_delete(PLACE, record)?;
        }
        Ok(())
    }

    /// The place's read state is no longer a guess home's markers are to
    /// correct ([`super::SocialAccount::read_guessed`]): it is going. The
    /// social lock is the caller's to hold.
    fn forget_read_guess(&self, account: &str, id: &str) -> StoreResult<()> {
        if let Some(mut kept) = self.social_account(account)?
            && kept.read_guessed.remove(id)
        {
            self.write_social_account(&kept)?;
        }
        Ok(())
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

    /// Makes the key of a place one that does not name it: not scoped by
    /// its account.
    ///
    /// # Panics
    /// If the place is not here.
    pub fn garble_social_place_key(&self, account: &str, id: &str) {
        let kept = self.find(PLACE, KEY, &scoped(account, id)).unwrap();
        let garbled = FieldsBuilder::new()
            .str(KEY, format!("garbled {id}"))
            .build();
        self.db_update(PLACE, kept.expect("a place").id(), garbled)
            .unwrap();
    }
}

/// Sorted by account, then id.
fn by_id(mut places: Vec<SocialPlace>) -> Vec<SocialPlace> {
    places.sort_by(|a, b| (&a.account, &a.id).cmp(&(&b.account, &b.id)));
    places
}
