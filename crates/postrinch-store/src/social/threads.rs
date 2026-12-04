//! A place's messages as threads: those that begin what is kept of each
//! thread, and the replies under a message. A reply may answer a reply
//! (§7.2 allows any parent), and what a reply answers may be older than
//! what is kept: such a reply begins what is kept of its thread.

use super::messages::{MESSAGE, message_key, order_of};
use super::{KEY, SocialMessage};
use crate::codec::Fields;
use crate::{Store, StoreResult};

/// A reply read without its content, by where it comes in its place
/// (`created`, `seq`) and its key.
type Placed = (((i64, i64), String), Fields);

/// A reply, read without its content: what counting a thread and marking
/// it read need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReplyStamp {
    pub id: String,
    pub created: i64,
    /// Its place among its place's messages of its instant (social/ties.rs).
    pub seq: i64,
    pub unread: bool,
}

impl Store {
    /// Up to `limit` of the messages that begin what a place keeps of its
    /// threads, newest first, from just before `before` (the `created`
    /// and `seq` of the oldest one shown) or from the newest: those that
    /// answer none, those that answer one not here, the oldest of each
    /// circle of replies (social/cycles.rs), and the replies
    /// `apart` names, by id, whatever they answer (a list goes on showing
    /// by themselves those it showed so, once what they answer comes).
    pub fn social_messages(
        &self,
        account: &str,
        place: &str,
        before: Option<(i64, i64)>,
        limit: usize,
        apart: &[&str],
    ) -> StoreResult<Vec<SocialMessage>> {
        self.newest_social_messages(account, place, before, apart)?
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
        let found = self.social_replies_scalars(account, place, parent)?;
        self.decode_social_messages(found.into_iter().map(|(_, s)| s), usize::MAX)
    }

    /// The messages that answer `parent` in a place, oldest first, without
    /// their content.
    pub fn social_reply_stamps(
        &self,
        account: &str,
        place: &str,
        parent: &str,
    ) -> StoreResult<Vec<ReplyStamp>> {
        let found = self.social_replies_scalars(account, place, parent)?;
        let prefix = message_key(account, place, "");
        found
            .into_iter()
            .map(|(((created, seq), key), scalars)| {
                Ok(ReplyStamp {
                    id: key.strip_prefix(&prefix).unwrap_or(&key).to_owned(),
                    created,
                    seq,
                    unread: scalars.bool("unread")?,
                })
            })
            .collect()
    }

    /// The messages that answer `parent`, oldest first: of one instant,
    /// by `seq` (social/ties.rs), each with where it comes and its key.
    fn social_replies_scalars(
        &self,
        account: &str,
        place: &str,
        parent: &str,
    ) -> StoreResult<Vec<Placed>> {
        let parent = message_key(account, place, parent);
        let mut found = self
            .social_where(MESSAGE, "parent", &parent)?
            .into_iter()
            .map(|s| Ok(((order_of(&s)?, s.str(KEY)?), s)))
            .collect::<StoreResult<Vec<_>>>()?;
        found.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(found)
    }
}
