//! When a message is there: once its content is written.
//!
//! A new message is not one write. rhypedb commits one object at a time
//! and a message is two, `Message` and `MessageContent` (rhypedb#75), so
//! [`Store::put_message`] writes the `Message` with its thread, labels and
//! people first and its content last. Between the two, or for good when a
//! write stopped half way, the `Message` is in the store, linked from its
//! thread and its labels, but it is not there yet.
//!
//! The one rule: every reader that reads, lists, counts or threads
//! messages passes by such a message, and asks here which are written.
//! The few that must see it anyway say why: removing what the provider no
//! longer has ([`Store::has_any_of_message`], [`Store::message_ids`]) and
//! threading a reply to a parent still being written
//! ([`Store::message_thread`]).
//!
//! When rhypedb#75 lands, a message and its content are written in one
//! commit and all of this goes away.

use std::collections::HashSet;

use postrinch_model::{EmailAddress, ProviderMessageId, ProviderThreadId};

use crate::codec::Fields;
use crate::keys::scoped;
use crate::messages::{THREAD, TYPE};
use crate::{Store, StoreResult};

/// How much of an account's mail is stored ([`Store::message_counts`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct MessageCounts {
    /// Messages stored, whole or by their headers alone.
    pub messages: usize,
    /// Of those, the ones whose bodies are downloaded.
    pub downloaded: usize,
}

impl Store {
    /// The content of the message `id`. None while [`Store::put_message`]
    /// is still writing a new message, or if it stopped before the end:
    /// that message is not there yet.
    pub(crate) fn content_of(&self, id: u64) -> StoreResult<Option<u64>> {
        Ok(self.links(TYPE, id, "content")?.into_iter().next())
    }

    /// Of the messages `ids`, those that are written: those with their
    /// content. One batched read of the content links, not a read per
    /// message.
    pub(crate) fn written(&self, ids: &[u64]) -> StoreResult<HashSet<u64>> {
        let contents = self.db.get_links_many(TYPE, ids, "content")?;
        Ok(ids
            .iter()
            .zip(contents)
            .filter(|(_, content)| !content.is_empty())
            .map(|(id, _)| *id)
            .collect())
    }

    /// `ids` without the messages that are not written yet, in their order.
    pub(crate) fn only_written(&self, mut ids: Vec<u64>) -> StoreResult<Vec<u64>> {
        let written = self.written(&ids)?;
        ids.retain(|id| written.contains(id));
        Ok(ids)
    }

    /// The provider ids of the messages stored for an account that are
    /// written: those a sync need not fetch again.
    pub fn written_message_ids(
        &self,
        account: &EmailAddress,
    ) -> StoreResult<Vec<ProviderMessageId>> {
        Ok(self
            .account_messages(account, &["key"])?
            .into_iter()
            .map(|(id, _)| id)
            .collect())
    }

    /// How many of an account's messages are stored, and how many of those
    /// are downloaded (not headers alone), counting only written ones.
    pub fn message_counts(&self, account: &EmailAddress) -> StoreResult<MessageCounts> {
        let mut counts = MessageCounts::default();
        for (_, fields) in self.account_messages(account, &["key", "downloaded"])? {
            counts.messages += 1;
            counts.downloaded += usize::from(fields.bool("downloaded")?);
        }
        Ok(counts)
    }

    /// An account's written messages, by provider id in order, each with
    /// `projected` of its fields (which must include its key).
    fn account_messages(
        &self,
        account: &EmailAddress,
        projected: &[&str],
    ) -> StoreResult<Vec<(ProviderMessageId, Fields)>> {
        let prefix = scoped(account, "");
        let mut found = Vec::new();
        for object in self.db.scan_type_projected(TYPE, projected)? {
            let fields = Fields::new(TYPE, object);
            if let Some(id) = fields.str("key")?.strip_prefix(&prefix) {
                found.push((ProviderMessageId(id.to_owned()), fields));
            }
        }
        let objects: Vec<u64> = found.iter().map(|(_, f)| f.id()).collect();
        let written = self.written(&objects)?;
        found.retain(|(_, f)| written.contains(&f.id()));
        found.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(found)
    }

    /// The thread a stored message is in, written or not. A message's
    /// thread is part of its first write, and never waits for its content:
    /// a reply that arrives while its parent is still being written joins
    /// the parent's thread rather than starting its own.
    pub fn message_thread(
        &self,
        account: &EmailAddress,
        id: &ProviderMessageId,
    ) -> StoreResult<Option<ProviderThreadId>> {
        let Some(message) = self.find(TYPE, "key", &scoped(account, &id.0))? else {
            return Ok(None);
        };
        let Some(thread) = self.link(TYPE, message.id(), "thread")? else {
            return Ok(None);
        };
        Ok(Some(ProviderThreadId(
            self.get(THREAD, thread)?.str("provider_id")?,
        )))
    }
}
