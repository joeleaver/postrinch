//! Storing messages by their headers, a chunk at a time.
//!
//! The headers are fetched [`CONCURRENT_FETCHES`] at a time, all the way
//! through, and each chunk of [`BATCH`] of them is stored in one write
//! ([`Store::in_one_write`], headers_store.rs): one sync to disk for the
//! chunk rather than a dozen for each message, and none of it stored if
//! storing any of it fails. Fetching goes on while a chunk is stored, so
//! neither waits for the other: one chunk is stored at a time, and while
//! it is, fetching runs ahead until the next chunk is ready.
//!
//! [`Store::in_one_write`]: postrinch_store::Store::in_one_write

use postrinch_model::EmailAddress;
use std::future::Future;
use std::pin::Pin;
use tokio::task::JoinSet;

use super::headers_store::Stored;
use super::messages::{KnownLabels, note_failure};
use super::{CONCURRENT_FETCHES, GmailSync};
use crate::google::api::MetadataMessage;
use crate::{Phase, Progress, ProgressFn, SyncReport};
use crate::{SyncError, SyncResult};

/// How many messages are stored in one write.
pub(super) const BATCH: usize = 100;

/// What fetching one message's headers came to.
enum Fetched {
    Headers(MetadataMessage),
    /// Gmail no longer has it, or it is a settings message: it was
    /// removed from the store.
    Removed,
}

/// The chunk being stored.
type Storing<'a> = Pin<Box<dyn Future<Output = Stored> + Send + 'a>>;

impl GmailSync {
    /// Fetch the headers of the messages `ids` and store them, to be
    /// downloaded later, reporting progress and tallying them into
    /// `report`.
    ///
    /// The first failure stops the rest: no fetch is started after it,
    /// those under way are seen through, and what was fetched is stored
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
        let mut ids = ids.into_iter().enumerate();
        let mut fetching = JoinSet::new();
        // Headers fetched and not being stored yet, by their place in `ids`.
        let mut ready: Vec<(usize, MetadataMessage)> = Vec::new();
        let mut storing: Option<Storing<'_>> = None;
        let mut failed = None;
        loop {
            // While a chunk is stored, fetch until the next one is ready.
            while failed.is_none()
                && fetching.len() < CONCURRENT_FETCHES
                && !(storing.is_some() && ready.len() >= BATCH)
                && let Some((i, id)) = ids.next()
            {
                let (sync, account) = (self.clone(), account.clone());
                fetching.spawn(async move { (i, sync.fetch_one(&account, &id).await) });
            }
            let fetched_all = fetching.is_empty() && (failed.is_some() || ids.len() == 0);
            if storing.is_none() && (ready.len() >= BATCH || (fetched_all && !ready.is_empty())) {
                ready.sort_unstable_by_key(|(i, _)| *i);
                let chunk = ready.drain(..ready.len().min(BATCH));
                let chunk = chunk.map(|(_, meta)| meta).collect();
                storing = Some(Box::pin(self.store_metadata(account, chunk, labels)));
            }
            if fetched_all && storing.is_none() {
                break;
            }
            tokio::select! {
                Some(joined) = fetching.join_next(), if !fetching.is_empty() => match joined {
                    Ok((i, Ok(Fetched::Headers(meta)))) => ready.push((i, meta)),
                    Ok((_, Ok(Fetched::Removed))) => {
                        report.removed += 1;
                        done += 1;
                        progress(Progress::Working { phase, done, total });
                    }
                    Ok((_, Err(error))) => note_failure(&mut failed, error),
                    Err(e) if e.is_panic() => std::panic::resume_unwind(e.into_panic()),
                    Err(e) => note_failure(&mut failed, SyncError::Io(std::io::Error::other(e))),
                },
                (stored, unread) = async {
                    match storing.as_mut() {
                        Some(chunk) => chunk.await,
                        None => std::future::pending().await,
                    }
                }, if storing.is_some() => {
                    storing = None;
                    report.headers += stored;
                    done += stored;
                    progress(Progress::Working { phase, done, total });
                    if let Some(error) = unread {
                        note_failure(&mut failed, error);
                    }
                }
            }
        }
        match failed {
            Some(error) => Err(error),
            None => Ok(()),
        }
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
}
