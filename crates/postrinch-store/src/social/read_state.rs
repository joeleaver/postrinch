//! Whether the person has read a place's messages: kept per message, and
//! moved by the read marker or the person (docs/ofscp.md "Sync engine",
//! Unread).

use super::messages::{MESSAGE, message_key};
use super::{KEY, SocialMessage, scoped};
use crate::codec::FieldsBuilder;
use crate::{Store, StoreResult};

impl Store {
    /// How many of a place's messages are unread.
    pub fn social_unread_count(&self, account: &str, place: &str) -> StoreResult<usize> {
        Ok(self.social_unread(account, place)?.unread)
    }

    /// A place's unread messages, replies among them, newest first.
    pub fn social_unread_messages(
        &self,
        account: &str,
        place: &str,
    ) -> StoreResult<Vec<SocialMessage>> {
        self.social_place_messages_where(account, place, true)
    }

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
}
