//! Storing messages by their headers, a batch at a time.
//!
//! The headers are fetched [`CONCURRENT_FETCHES`] at a time, and each
//! batch of them is stored in one write ([`Store::in_one_write`]): one
//! sync to disk for the batch rather than a dozen for each message, and
//! none of the batch stored if storing any of it fails.
//!
//! [`Store::in_one_write`]: postrinch_store::Store::in_one_write

use postrinch_model::{EmailAddress, Message, ProviderMessageId, ProviderThreadId};
use postrinch_store::StoreError;
use std::collections::HashSet;
use std::sync::Arc;
use tokio::task::JoinSet;

use super::messages::{KnownLabels, note_failure, received};
use super::{CONCURRENT_FETCHES, GmailSync};
use crate::google::api::MetadataMessage;
use crate::google::labels::split_label_ids;
use crate::{Envelope, SyncError, SyncResult, parse_headers};
use crate::{Phase, Progress, ProgressFn, SyncReport};

/// How many messages are stored in one write.
const BATCH: usize = 100;

/// What fetching one message's headers came to.
enum Fetched {
    Headers(MetadataMessage),
    /// Gmail no longer has it, or it is a settings message: it was
    /// removed from the store.
    Removed,
}

/// What storing a batch came to: how many were stored, and the first
/// message whose headers did not read, if any (the rest were stored).
type Stored = (usize, Option<SyncError>);

impl GmailSync {
    /// Fetch the headers of the messages `ids` and store them, to be
    /// downloaded later, reporting progress and tallying them into
    /// `report`.
    ///
    /// The first failure stops the rest: no fetch is started after it,
    /// those under way are seen through, and what they fetched is stored
    /// and counted before the failure is returned.
    pub(super) async fn fetch_headers(
        &self,
        account: &EmailAddress,
        ids: Vec<String>,
        labels: &KnownLabels,
        phase: Phase,
        progress: &ProgressFn,
        report: &mut SyncReport,
    ) -> SyncResult<()> {
        let total = ids.len();
        let mut done = 0;
        progress(Progress::Working { phase, done, total });
        for batch in ids.chunks(BATCH) {
            let (fetched, mut failed) = self.fetch_metadata(account, batch).await;
            let mut metas = Vec::new();
            for f in fetched {
                match f {
                    Fetched::Headers(meta) => metas.push(meta),
                    Fetched::Removed => {
                        report.removed += 1;
                        done += 1;
                    }
                }
            }
            let (stored, unread) = self.store_metadata(account, metas, labels).await;
            report.headers += stored;
            done += stored;
            progress(Progress::Working { phase, done, total });
            if let Some(error) = unread {
                note_failure(&mut failed, error);
            }
            if let Some(error) = failed {
                return Err(error);
            }
        }
        Ok(())
    }

    /// Fetch the headers of the messages `ids`, [`CONCURRENT_FETCHES`] at
    /// a time, in the order of `ids`, with the failure that stopped it.
    async fn fetch_metadata(
        &self,
        account: &EmailAddress,
        ids: &[String],
    ) -> (Vec<Fetched>, Option<SyncError>) {
        let mut tasks = JoinSet::new();
        let mut ids = ids.iter().cloned().enumerate();
        let mut fetched = Vec::new();
        let mut failed = None;
        loop {
            while failed.is_none()
                && tasks.len() < CONCURRENT_FETCHES
                && let Some((i, id)) = ids.next()
            {
                let (sync, account) = (self.clone(), account.clone());
                tasks.spawn(async move { (i, sync.fetch_one(&account, &id).await) });
            }
            let Some(joined) = tasks.join_next().await else {
                break;
            };
            match joined {
                Ok((i, Ok(f))) => fetched.push((i, f)),
                Ok((_, Err(error))) => note_failure(&mut failed, error),
                Err(e) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
                Err(e) => note_failure(&mut failed, SyncError::Io(std::io::Error::other(e))),
            }
        }
        fetched.sort_by_key(|(i, _)| *i);
        (fetched.into_iter().map(|(_, f)| f).collect(), failed)
    }

    /// Fetch one message's headers, or remove it from the store if Gmail
    /// no longer has it or it is a settings message.
    async fn fetch_one(&self, account: &EmailAddress, id: &str) -> SyncResult<Fetched> {
        let meta = match self.api.metadata_message(account, id).await {
            Ok(meta) => meta,
            Err(e) if e.is_not_found() => {
                self.remove(account, id).await?;
                return Ok(Fetched::Removed);
            }
            Err(e) => return Err(e),
        };
        if self.is_settings(account, &meta.label_ids) {
            self.remove(account, id).await?;
            return Ok(Fetched::Removed);
        }
        Ok(Fetched::Headers(meta))
    }

    /// Store a batch of messages by their headers in one write, again
    /// with the labels reloaded if one carries a label created since they
    /// were read.
    async fn store_metadata(
        &self,
        account: &EmailAddress,
        metas: Vec<MetadataMessage>,
        labels: &KnownLabels,
    ) -> Stored {
        if metas.is_empty() {
            return (0, None);
        }
        let metas = Arc::new(metas);
        let mut result = self.store_batch(account, &metas, labels).await;
        if matches!(
            result,
            Err(SyncError::Store(StoreError::UnknownLabel { .. }))
        ) {
            if let Err(error) = self.reload_labels(account, labels).await {
                return (0, Some(error));
            }
            result = self.store_batch(account, &metas, labels).await;
        }
        result.unwrap_or_else(|error| (0, Some(error)))
    }

    async fn store_batch(
        &self,
        account: &EmailAddress,
        metas: &Arc<Vec<MetadataMessage>>,
        labels: &KnownLabels,
    ) -> SyncResult<Stored> {
        let known = labels.read().await.clone();
        let (account, metas) = (account.clone(), Arc::clone(metas));
        self.blocking(move |s| {
            let mut unread = None;
            let mut messages = Vec::with_capacity(metas.len());
            for meta in metas.iter() {
                match by_headers(&account, meta, &known) {
                    Ok(message) => messages.push(message),
                    Err(error) => {
                        unread.get_or_insert(error);
                    }
                }
            }
            s.in_one_write(|s| {
                for message in &messages {
                    s.put_message(message, None)?;
                }
                Ok::<_, StoreError>(())
            })?;
            Ok((messages.len(), unread))
        })
        .await
    }
}

/// The message `meta` describes, from its headers alone.
fn by_headers(
    account: &EmailAddress,
    meta: &MetadataMessage,
    known: &HashSet<String>,
) -> SyncResult<Message> {
    let (labels, flags) = split_label_ids(&meta.label_ids, known);
    let envelope = Envelope {
        account: account.clone(),
        id: ProviderMessageId(meta.id.clone()),
        thread: ProviderThreadId(meta.thread_id.clone()),
        received: received(&meta.id, &meta.internal_date)?,
        labels,
        flags,
        snippet: Some(meta.snippet.clone()),
    };
    parse_headers(envelope, &meta.header_block(), meta.size_estimate)
}
