//! Which of a place's messages are read: moved by a read marker, by the
//! person, or set again from the home provider's marker where what was
//! kept was only a guess.

use super::messages::{MESSAGE, message_key};
use super::{KEY, scoped, social_account_key};
use crate::codec::FieldsBuilder;
use crate::{Store, StoreResult};

impl Store {
    /// Mark read every message of a place made at or before `up_to`, as a
    /// read marker moving there does. Returns how many were unread.
    pub fn set_social_messages_read(
        &self,
        account: &str,
        place: &str,
        up_to: i64,
    ) -> StoreResult<usize> {
        let _held = self.social_lock.lock().unwrap_or_else(|e| e.into_inner());
        let mut marked = 0;
        let place = scoped(account, place);
        for scalars in self.social_where(MESSAGE, "place", &place)? {
            if scalars.bool("unread")? && scalars.datetime("created")? <= up_to {
                let read = FieldsBuilder::new().bool("unread", false).build();
                self.db_update(MESSAGE, scalars.id(), read)?;
                self.timelines.unread(&place, &scalars.str(KEY)?, None);
                marked += 1;
            }
        }
        Ok(marked)
    }

    /// Mark one message read or unread. Returns whether it is here.
    pub fn set_social_message_unread(
        &self,
        account: &str,
        place: &str,
        id: &str,
        unread: bool,
    ) -> StoreResult<bool> {
        let _held = self.social_lock.lock().unwrap_or_else(|e| e.into_inner());
        match self.find(MESSAGE, KEY, &message_key(account, place, id))? {
            Some(scalars) => {
                let fields = FieldsBuilder::new().bool("unread", unread).build();
                self.db_update(MESSAGE, scalars.id(), fields)?;
                let mentions = unread.then_some(scalars.bool("mentions_me")?);
                self.timelines
                    .unread(&scoped(account, place), &scalars.str(KEY)?, mentions);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Correct the guessed read state of `place` (one of the account's
    /// [`read_guessed`](super::SocialAccount::read_guessed)) to the home
    /// provider's read marker `read`, whatever was read here since: every
    /// message up to the one it names is read, every later one unread but
    /// the person's own; with no marker, every one but theirs is unread.
    /// The place's own marker becomes `read`, and it is no longer a guess.
    ///
    /// Times are whole seconds on the wire, so another message of the
    /// marker's own second may be on either side of it: it is unread.
    ///
    /// A marker naming a message not kept here is older than all that is,
    /// as kept history runs back from the newest page, if `newest_kept`
    /// says that page was just kept. (Or it is in a gap kept history has
    /// below that page: what is older than it then reads unread, never
    /// read.) Else the marker may be newer than what
    /// is kept, and nothing changes: `None`, still a guess. Otherwise how
    /// many messages changed; `Some(0)` too for a place no longer here or
    /// not a guess.
    pub fn correct_social_read_guess(
        &self,
        account: &str,
        place: &str,
        read: Option<&str>,
        newest_kept: bool,
    ) -> StoreResult<Option<usize>> {
        let me = social_account_key(account);
        self.social_locked(|| {
            let Some(mut guessing) = self.social_account(account)? else {
                return Ok(Some(0));
            };
            if !guessing.read_guessed.contains(place) {
                return Ok(Some(0));
            }
            let marker = read.map(|id| message_key(account, place, id));
            let up_to = match &marker {
                Some(key) => match self.find(MESSAGE, KEY, key)? {
                    Some(scalars) => Some(scalars.datetime("created")?),
                    None if newest_kept => None,
                    None => return Ok(None),
                },
                None => None,
            };
            let mut changed = 0;
            if let Some(mut kept) = self.kept_social_place(account, place)? {
                let scope = scoped(account, place);
                for scalars in self.social_where(MESSAGE, "place", &scope)? {
                    let key = scalars.str(KEY)?;
                    let mine = social_account_key(&scalars.str("author")?) == me;
                    let created = scalars.datetime("created")?;
                    let is_marker = marker.as_deref() == Some(key.as_str());
                    let read = up_to.is_some_and(|at| created < at || (created == at && is_marker));
                    let unread = !mine && !read;
                    if scalars.bool("unread")? != unread {
                        let fields = FieldsBuilder::new().bool("unread", unread).build();
                        self.db_update(MESSAGE, scalars.id(), fields)?;
                        let mentions = unread.then_some(scalars.bool("mentions_me")?);
                        self.timelines.unread(&scope, &key, mentions);
                        changed += 1;
                    }
                }
                kept.read_marker = read.map(str::to_owned);
                self.write_social_place(&kept)?;
            }
            guessing.read_guessed.remove(place);
            self.write_social_account(&guessing)?;
            Ok(Some(changed))
        })
    }
}
