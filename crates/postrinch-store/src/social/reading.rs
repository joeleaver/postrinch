//! Which of a place's messages are read: moved by a read marker, by the
//! person, or set again from the home provider's marker where what was
//! kept was only a guess.

use super::messages::{MESSAGE, message_key, order_of};
use super::{KEY, scoped, social_account_key};
use crate::codec::FieldsBuilder;
use crate::{Store, StoreResult};

impl Store {
    /// Mark read every message of a place up to `up_to`, a `created` and
    /// `seq`: those made before it, and those of its instant that come
    /// before it (social/ties.rs). Returns how many were unread. To mark
    /// read up to a message, name it ([`Store::set_social_messages_read_to`]):
    /// a `seq` read before may be stale, as a page kept since can put the
    /// messages of its instant in another order.
    pub fn set_social_messages_read(
        &self,
        account: &str,
        place: &str,
        up_to: (i64, i64),
    ) -> StoreResult<usize> {
        self.social_locked(|| self.mark_read(&scoped(account, place), up_to))
    }

    /// Mark read every message of a place up to the one kept as `id`, the
    /// one a read marker moves to: those made before it, and those of its
    /// instant that come before it where it is now. Returns how many were
    /// unread: none when it is not here.
    pub fn set_social_messages_read_to(
        &self,
        account: &str,
        place: &str,
        id: &str,
    ) -> StoreResult<usize> {
        self.social_locked(
            || match self.find(MESSAGE, KEY, &message_key(account, place, id))? {
                Some(scalars) => self.mark_read(&scoped(account, place), order_of(&scalars)?),
                None => Ok(0),
            },
        )
    }

    /// [`Store::set_social_messages_read`] of the place whose key is
    /// `place`. The social lock must be held.
    fn mark_read(&self, place: &str, up_to: (i64, i64)) -> StoreResult<usize> {
        let mut marked = 0;
        for scalars in self.social_where(MESSAGE, "place", place)? {
            if scalars.bool("unread")? && order_of(&scalars)? <= up_to {
                let read = FieldsBuilder::new().bool("unread", false).build();
                self.db_update(MESSAGE, scalars.id(), read)?;
                self.timelines.unread(place, &scalars.str(KEY)?, None);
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
                let kept = if unread {
                    Some(self.unread_of(&scalars)?)
                } else {
                    None
                };
                self.timelines
                    .unread(&scoped(account, place), &scalars.str(KEY)?, kept);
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
    /// Of the messages of the marker's own instant (times are whole seconds
    /// on the wire), those that came before it are read, by `seq`.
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
                    Some(scalars) => Some(order_of(&scalars)?),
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
                    let at = order_of(&scalars)?;
                    let read = up_to.is_some_and(|up_to| at <= up_to);
                    let unread = !mine && !read;
                    if scalars.bool("unread")? != unread {
                        let fields = FieldsBuilder::new().bool("unread", unread).build();
                        self.db_update(MESSAGE, scalars.id(), fields)?;
                        let kept = if unread {
                            Some(self.unread_of(&scalars)?)
                        } else {
                            None
                        };
                        self.timelines.unread(&scope, &key, kept);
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
