//! Storing a chunk of messages by their headers in one write
//! ([`Store::in_one_write`]), for headers.rs.
//!
//! [`Store::in_one_write`]: postrinch_store::Store::in_one_write

use postrinch_model::{EmailAddress, Message, ProviderMessageId, ProviderThreadId};
use postrinch_store::StoreError;
use std::collections::HashSet;
use std::sync::Arc;

use super::GmailSync;
use super::messages::{KnownLabels, received};
use crate::google::api::MetadataMessage;
use crate::google::labels::split_label_ids;
use crate::{Envelope, SyncError, SyncResult, parse_headers};

/// What storing a chunk came to: how many were stored, and the first
/// failure, if any: a message whose headers did not read (the rest were
/// stored), or one that stored none of them.
pub(super) type Stored = (usize, Option<SyncError>);

impl GmailSync {
    /// Store a chunk of messages by their headers in one write, again
    /// with the labels reloaded if one carries a label created since they
    /// were read.
    pub(super) async fn store_metadata(
        &self,
        account: &EmailAddress,
        metas: Vec<MetadataMessage>,
        labels: &KnownLabels,
    ) -> Stored {
        if metas.is_empty() {
            return (0, None);
        }
        let metas = Arc::new(metas);
        let mut result = self.store_chunk(account, &metas, labels).await;
        if matches!(
            result,
            Err(SyncError::Store(StoreError::UnknownLabel { .. }))
        ) {
            if let Err(error) = self.reload_labels(account, labels).await {
                return (0, Some(error));
            }
            result = self.store_chunk(account, &metas, labels).await;
        }
        result.unwrap_or_else(|error| (0, Some(error)))
    }

    async fn store_chunk(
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
