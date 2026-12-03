//! Reading a place's messages: pages of it, a message's replies, what is
//! unread, mentions of the person, and search. The writes are in
//! `messages.rs`.

use std::cmp::Reverse;

use rhypedb_engine::CompareOp;

use super::messages::{CONTENT, MESSAGE, message_key, order_of};
use super::{SocialMessage, scoped};
use crate::codec::Fields;
use crate::{Store, StoreResult};

impl Store {
    /// Up to `limit` of a place's messages that answer none, newest first,
    /// from just before `before` (the `created` and `seq` of the oldest one
    /// shown) or from the newest.
    pub fn social_messages(
        &self,
        account: &str,
        place: &str,
        before: Option<(i64, i64)>,
        limit: usize,
    ) -> StoreResult<Vec<SocialMessage>> {
        self.newest_social_messages(account, place, before)?
            .take(limit)
            .collect()
    }

    /// The messages that answer `parent` in a place, oldest first.
    pub fn social_replies(
        &self,
        account: &str,
        place: &str,
        parent: &str,
    ) -> StoreResult<Vec<SocialMessage>> {
        let mut found = self.social_replies_scalars(account, place, parent)?;
        found.sort_by_key(|f| f.0);
        self.decode_social_messages(found.into_iter().map(|(_, s)| s), usize::MAX)
    }

    /// How many messages answer `parent` in a place.
    pub fn social_reply_count(
        &self,
        account: &str,
        place: &str,
        parent: &str,
    ) -> StoreResult<usize> {
        Ok(self.social_replies_scalars(account, place, parent)?.len())
    }

    fn social_replies_scalars(
        &self,
        account: &str,
        place: &str,
        parent: &str,
    ) -> StoreResult<Vec<((i64, i64), Fields)>> {
        let parent = message_key(account, place, parent);
        self.social_where(MESSAGE, "parent", &parent)?
            .into_iter()
            .map(|s| Ok((order_of(&s)?, s)))
            .collect()
    }

    /// A place's newest message, replies among them.
    pub fn social_last_message(
        &self,
        account: &str,
        place: &str,
    ) -> StoreResult<Option<SocialMessage>> {
        let mut last = None;
        for scalars in self.social_where(MESSAGE, "place", &scoped(account, place))? {
            let at = order_of(&scalars)?;
            if last.as_ref().is_none_or(|(newest, _)| *newest < at) {
                last = Some((at, scalars));
            }
        }
        let found = self.decode_social_messages(last.into_iter().map(|(_, s)| s), 1)?;
        Ok(found.into_iter().next())
    }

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

    /// Every message of a place, replies among them, newest first.
    pub fn social_place_messages(
        &self,
        account: &str,
        place: &str,
    ) -> StoreResult<Vec<SocialMessage>> {
        self.social_place_messages_where(account, place, false)
    }

    fn social_place_messages_where(
        &self,
        account: &str,
        place: &str,
        unread_only: bool,
    ) -> StoreResult<Vec<SocialMessage>> {
        let mut found = Vec::new();
        for scalars in self.social_where(MESSAGE, "place", &scoped(account, place))? {
            if !unread_only || scalars.bool("unread")? {
                found.push((order_of(&scalars)?, scalars));
            }
        }
        found.sort_by_key(|f| Reverse(f.0));
        self.decode_social_messages(found.into_iter().map(|(_, s)| s), usize::MAX)
    }

    /// Up to `limit` messages of every account that mention the person,
    /// newest first.
    pub fn social_mentions(&self, limit: usize) -> StoreResult<Vec<SocialMessage>> {
        let found = self
            .db
            .filter_scan_bool(MESSAGE, "mentions_me", CompareOp::Eq, true, None)?;
        let mut found = found
            .into_iter()
            .map(|o| {
                // Of several places: those of one instant by their place.
                let s = Fields::new(MESSAGE, o);
                let (created, seq) = order_of(&s)?;
                Ok(((created, s.str("place")?, seq), s))
            })
            .collect::<StoreResult<Vec<_>>>()?;
        found.sort_by(|a, b| b.0.cmp(&a.0));
        self.decode_social_messages(found.into_iter().map(|(_, s)| s), limit)
    }

    /// The best `limit` full-text matches for `text` among every account's
    /// messages, best first. `text` is in rhypedb's `.matches` language.
    pub fn search_social_messages(
        &self,
        text: &str,
        limit: usize,
    ) -> StoreResult<Vec<SocialMessage>> {
        let result = self
            .db
            .fulltext_search(CONTENT, "search_text", text, limit, None, None)?;
        let mut found = Vec::with_capacity(result.hits.len());
        for hit in &result.hits {
            if let Some(id) = self.link(CONTENT, hit.object_id, "message")?
                && let Some(message) = self.decode_social_message(&self.get(MESSAGE, id)?)?
            {
                found.push(message);
            }
        }
        Ok(found)
    }
}
