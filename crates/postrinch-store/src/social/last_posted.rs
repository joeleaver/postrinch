//! When each account last posted in each place it keeps: the newest of the
//! messages it wrote there, replies and deleted ones included. It picks
//! which copy of a channel kept by several of the person's accounts is
//! shown (postrinch-commands' `social/twins.rs`), for every such channel
//! each time a view is read, so it is kept rather than found: one object
//! per place, `SocialLastPosted`, read with one lookup by its key.
//!
//! No index of the messages answers it with one seek: rhypedb's indexes
//! are of one field each, and a lookup returns all that match, so the
//! author index gives everything the account wrote, in every place, and the
//! place index everything the place holds.
//!
//! What is kept names the message it was taken from. Whenever that message
//! is kept again, edited or removed, it is checked, and the newest found
//! again from the place's messages if that message no longer is it. So a
//! repeat of a write an interruption cut short also puts it right, even
//! when the message itself is already as the repeat has it: the store
//! checks it on every put, and a caller that skips the put of a message
//! kept as it is checks it with [`Store::check_social_last_post`].

use std::collections::HashMap;

use super::messages::{MESSAGE, message_key};
use super::{KEY, SocialMessage, scoped, social_account_key};
use crate::codec::{Fields, FieldsBuilder};
use crate::keys::SEP;
use crate::{Store, StoreResult};

pub(crate) const LAST_POSTED: &str = "SocialLastPosted";

/// The newest message an account wrote in a place: when it was made, and
/// its key.
type Newest = (i64, String);

impl Store {
    /// When the account last posted in a place, replies included: when
    /// the newest message it wrote there was made. `None` if it wrote
    /// none that is kept.
    pub fn social_last_posted(&self, account: &str, place: &str) -> StoreResult<Option<i64>> {
        Ok(self
            .last_post(&scoped(account, place))?
            .map(|(posted, _)| posted))
    }

    /// Put right when the account last posted in `place`, for its message
    /// `id` as it is kept: for a caller that leaves the message unwritten,
    /// being what is kept already, where a write interrupted after it may
    /// have left this wrong. The message is read again under the lock, so
    /// one removed or changed since the caller read it is weighed as it is
    /// now, and a gone one changes nothing. Two lookups when it is right.
    pub fn check_social_last_post(&self, account: &str, place: &str, id: &str) -> StoreResult<()> {
        self.social_locked(|| match self.social_message(account, place, id)? {
            Some(message) => self.note_social_post(&message),
            None => Ok(()),
        })
    }

    /// Keep when the account of `message` last posted in its place right,
    /// `message` being kept now as it is. A message the account wrote that
    /// is newer than the last it posted is the last now; the last itself,
    /// made earlier now or no longer by the account (as an edit may say),
    /// may not be, and the newest is found again. The social lock must be
    /// held.
    pub(super) fn note_social_post(&self, message: &SocialMessage) -> StoreResult<()> {
        let account = social_account_key(&message.account);
        let place = scoped(&account, &message.place);
        let key = message_key(&account, &message.place, &message.id);
        let own = social_account_key(&message.author) == account;
        match self.last_post(&place)? {
            Some((posted, of)) if of == key && (!own || message.created < posted) => {
                self.find_last_post_again(&account, &place)
            }
            Some((posted, _)) if !own || message.created <= posted => Ok(()),
            _ if own => self.keep_last_post(&place, &(message.created, key)),
            _ => Ok(()),
        }
    }

    /// The message `id` of the account's place `place` is gone: if it was
    /// the last the account posted there, the newest is found again. The
    /// social lock must be held.
    pub(super) fn unnote_social_post(
        &self,
        account: &str,
        place: &str,
        id: &str,
    ) -> StoreResult<()> {
        let key = message_key(account, place, id);
        let place = scoped(account, place);
        match self.last_post(&place)? {
            Some((_, of)) if of == key => {
                self.find_last_post_again(&social_account_key(account), &place)
            }
            _ => Ok(()),
        }
    }

    /// Forget when the account last posted in the place whose key is
    /// `place`: its messages are gone.
    pub(super) fn forget_last_post(&self, place: &str) -> StoreResult<()> {
        self.social_remove(LAST_POSTED, KEY, place).map(drop)
    }

    /// Forget when `account` last posted anywhere: its messages are gone.
    pub(super) fn forget_last_posts_of(&self, account: &str) -> StoreResult<()> {
        let prefix = format!("{}{SEP}", social_account_key(account));
        for object in self.db.scan_type_projected(LAST_POSTED, &[KEY])? {
            let kept = Fields::new(LAST_POSTED, object);
            if kept.str(KEY)?.starts_with(&prefix) {
                self.db_delete(LAST_POSTED, kept.id())?;
            }
        }
        Ok(())
    }

    /// From format 7, which kept no last posts: each place's is found from
    /// its messages, in one pass over them all. Safe to run again: it
    /// finds the same.
    pub(crate) fn keep_last_posts(&self) -> StoreResult<()> {
        let mut newest: HashMap<String, Newest> = HashMap::new();
        for object in self
            .db
            .scan_type_projected(MESSAGE, &[KEY, "place", "author", "created"])?
        {
            let scalars = Fields::new(MESSAGE, object);
            let place = scalars.str("place")?;
            if !written_by_its_account(&place, &scalars.str("author")?) {
                continue;
            }
            let found = (scalars.datetime("created")?, scalars.str(KEY)?);
            let last = newest.entry(place).or_insert_with(|| found.clone());
            *last = found.max(last.clone());
        }
        for (place, last) in &newest {
            self.keep_last_post(place, last)?;
        }
        Ok(())
    }

    /// What is kept of when the account last posted in the place whose key
    /// is `place`.
    fn last_post(&self, place: &str) -> StoreResult<Option<Newest>> {
        match self.find(LAST_POSTED, KEY, place)? {
            Some(kept) => Ok(Some((kept.datetime("posted")?, kept.str("message")?))),
            None => Ok(None),
        }
    }

    /// Find again, from its messages, when `account` (its key) last posted
    /// in the place whose key is `place`, and keep it.
    fn find_last_post_again(&self, account: &str, place: &str) -> StoreResult<()> {
        let mut newest: Option<Newest> = None;
        for scalars in self.social_where(MESSAGE, "place", place)? {
            if social_account_key(&scalars.str("author")?) == account {
                let found = (scalars.datetime("created")?, scalars.str(KEY)?);
                newest = newest.max(Some(found));
            }
        }
        match newest {
            Some(last) => self.keep_last_post(place, &last),
            None => self.forget_last_post(place),
        }
    }

    fn keep_last_post(&self, place: &str, (posted, message): &Newest) -> StoreResult<()> {
        let fields = FieldsBuilder::new()
            .datetime("posted", *posted)
            .str("message", message.clone());
        self.social_put(LAST_POSTED, KEY, place, fields).map(drop)
    }
}

/// Whether a message of the place whose key is `place` was written by the
/// account that keeps it: its author, in any spelling, is that account.
fn written_by_its_account(place: &str, author: &str) -> bool {
    place
        .split_once(SEP)
        .is_some_and(|(account, _)| social_account_key(author) == account)
}
