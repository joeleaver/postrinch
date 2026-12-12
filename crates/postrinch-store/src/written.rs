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
//! Inside [`Store::in_one_write`] a message and its content are one
//! commit with the rest of the batch, so sync's header batches leave no
//! such message; one stored on its own, or by an earlier Postrinch, still
//! can. Once every write of a message is one commit, all of this goes
//! away.

use std::collections::HashSet;

use postrinch_model::{EmailAddress, ProviderMessageId, ProviderThreadId};

use crate::codec::Fields;
use crate::keys::scoped;
use crate::messages::{THREAD, TYPE};
use crate::{Store, StoreResult};

/// How many messages' content links [`Store::written`] reads at once.
const WRITTEN_BATCH: usize = 4_096;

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
    /// content. Batched reads of the content links, not a read per message,
    /// and at most WRITTEN_BATCH at a time, so a whole account's messages
    /// never have their links in memory at once.
    pub(crate) fn written(&self, ids: &[u64]) -> StoreResult<HashSet<u64>> {
        let mut written = HashSet::with_capacity(ids.len());
        if let Some(batch) = &self.batch {
            // With the batch's own writes (staged.rs).
            let contents = self.staged_links_many(batch, TYPE, ids, "content")?;
            written.extend(
                ids.iter()
                    .zip(contents)
                    .filter(|(_, content)| !content.is_empty())
                    .map(|(id, _)| *id),
            );
            return Ok(written);
        }
        for batch in ids.chunks(WRITTEN_BATCH) {
            let contents = self.db.get_links_many(TYPE, batch, "content")?;
            written.extend(
                batch
                    .iter()
                    .zip(contents)
                    .filter(|(_, content)| !content.is_empty())
                    .map(|(id, _)| *id),
            );
        }
        Ok(written)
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
            .account_messages(account, &["key"], |_| Ok(()))?
            .into_iter()
            .map(|(id, ())| id)
            .collect())
    }

    /// How many of an account's messages are stored, and how many of those
    /// are downloaded (not headers alone), counting only written ones.
    pub fn message_counts(&self, account: &EmailAddress) -> StoreResult<MessageCounts> {
        let mut counts = MessageCounts::default();
        let found = self.account_messages(account, &["key", "downloaded"], |fields| {
            fields.bool("downloaded")
        })?;
        for (_, downloaded) in found {
            counts.messages += 1;
            counts.downloaded += usize::from(downloaded);
        }
        Ok(counts)
    }

    /// An account's written messages, by provider id in order, each with
    /// what `keep` takes from its `projected` fields (which must include its
    /// key). Only what `keep` takes is held, never every message's fields.
    fn account_messages<T>(
        &self,
        account: &EmailAddress,
        projected: &[&str],
        mut keep: impl FnMut(&Fields) -> StoreResult<T>,
    ) -> StoreResult<Vec<(ProviderMessageId, T)>> {
        let prefix = scoped(account, "");
        let mut found = Vec::new();
        self.each_projected(TYPE, projected, |fields| {
            if let Some(id) = fields.str("key")?.strip_prefix(&prefix) {
                found.push((
                    fields.id(),
                    ProviderMessageId(id.to_owned()),
                    keep(&fields)?,
                ));
            }
            Ok(true)
        })?;
        let objects: Vec<u64> = found.iter().map(|(object, _, _)| *object).collect();
        let written = self.written(&objects)?;
        let mut found: Vec<(ProviderMessageId, T)> = found
            .into_iter()
            .filter(|(object, _, _)| written.contains(object))
            .map(|(_, id, kept)| (id, kept))
            .collect();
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

#[cfg(test)]
mod tests {
    use postrinch_model::{Account, Message, Provider, ProviderThreadId, Timestamp};

    use super::*;

    #[test]
    fn written_reads_past_one_batch() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        let me = EmailAddress::parse("me@example.org").unwrap();
        store
            .put_account(&Account::new(me.clone(), Provider::Google))
            .unwrap();
        let mut objects = Vec::new();
        for n in 0..2 {
            let id = ProviderMessageId(format!("m{n}"));
            let m = Message {
                account: me.clone(),
                id: id.clone(),
                thread: ProviderThreadId(format!("t{n}")),
                headers: Default::default(),
                received: Timestamp::from_millis(1_000),
                labels: Vec::new(),
                flags: Default::default(),
                snippet: String::new(),
                body_text: String::new(),
                downloaded: true,
                attachments: Vec::new(),
                size: 1,
            };
            store.put_message(&m, None).unwrap();
            objects.push(store.message_id(&me, &id).unwrap());
        }
        // One message in the first batch, ids of no message between, the
        // other in the third batch.
        let mut ids = vec![objects[0]];
        ids.extend((0..2 * WRITTEN_BATCH as u64).map(|n| u64::MAX - n));
        ids.push(objects[1]);
        let written = store.written(&ids).unwrap();
        assert_eq!(written, objects.iter().copied().collect());
        let counts = store.message_counts(&me).unwrap();
        assert_eq!((counts.messages, counts.downloaded), (2, 2));
        assert_eq!(store.written_message_ids(&me).unwrap().len(), 2);
    }
}
