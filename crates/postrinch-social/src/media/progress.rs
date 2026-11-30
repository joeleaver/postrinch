//! How far each upload has got, for the window to show: told live
//! ([`LiveEvent::Uploading`]) as each whole percent goes, and kept in
//! memory while it runs ([`Social::uploads`]), so a window opened in the
//! middle of one sees it too. A queued change's files and a draft's
//! (uploaded as they join its tray) are told alike: a draft's client id is
//! its id, the one it is queued under when sent.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use postrinch_ofscp::http::{Progress, ProgressFn};
use postrinch_store::{DraftMedia, social_account_key};

use crate::live::{LiveEvent, Registry};
use crate::{Social, SocialResult, parse_actor};

/// One file of a queued change, or of a draft, on its way to the home
/// provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UploadProgress {
    /// The account's actor.
    pub account: String,
    /// The queued change the file is for, or the draft (by its id).
    pub client_id: String,
    /// The place the change goes to.
    pub place: Option<String>,
    /// Which of the change's files still to upload this is, from 0; for a
    /// draft's file, which of the draft's files it is.
    pub file: usize,
    /// How many of the change's files were still to upload; for a draft's
    /// file, how many files the draft carries.
    pub files: usize,
    /// The file's name.
    pub name: String,
    /// The file, as the change or the draft carries it.
    pub media: DraftMedia,
    /// Bytes of the upload sent so far. A retry starts again from 0.
    pub sent: u64,
    /// The whole upload's length: the file, and the form around it.
    pub total: u64,
}

/// No percent told yet.
const NONE: u64 = u64::MAX;

/// The uploads running now, by [`file_key`].
#[derive(Default)]
pub(crate) struct Uploads {
    running: Mutex<HashMap<String, UploadProgress>>,
}

impl Uploads {
    fn running(&self) -> MutexGuard<'_, HashMap<String, UploadProgress>> {
        self.running.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// How far the upload of the file `key` names has got, as bytes sent
    /// of the whole, while it runs.
    pub(crate) fn sent(&self, key: &str) -> Option<(u64, u64)> {
        self.running().get(key).map(|p| (p.sent, p.total))
    }
}

/// The key of `media`, a file of the change (or the draft) `client_id` of
/// the account whose actor is `account`: what its upload is known by
/// while it runs, and locked by so it runs once at a time.
pub(crate) fn file_key(account: &str, client_id: &str, media: &DraftMedia) -> String {
    // A draft's files serialize: the store keeps them so.
    let media = serde_json::to_string(media).expect("a draft's files serialize to JSON");
    format!(
        "{}\u{1f}{client_id}\u{1f}{media}",
        social_account_key(account)
    )
}

/// Watches one file's upload while it lives: keeps and tells its progress,
/// and forgets it when dropped, however the upload ended.
pub(crate) struct Watching {
    uploads: Arc<Uploads>,
    key: String,
    callback: ProgressFn,
}

impl Watching {
    /// Watch the upload `start` describes (its `sent` and `total` are 0).
    pub(crate) fn start(
        uploads: &Arc<Uploads>,
        live: &Arc<Registry>,
        start: UploadProgress,
    ) -> Self {
        let key = file_key(&start.account, &start.client_id, &start.media);
        uploads.running().insert(key.clone(), start.clone());
        // The last whole percent told; NONE before any is. Told again each
        // time it changes, so at most about a hundred times a file (and
        // again from 0 when the transport retries).
        let told = Arc::new(AtomicU64::new(NONE));
        let callback: ProgressFn = {
            let (uploads, live, key) = (Arc::clone(uploads), Arc::clone(live), key.clone());
            Arc::new(move |progress: Progress| {
                let percent = (progress.sent.saturating_mul(100))
                    .checked_div(progress.total)
                    .unwrap_or(100);
                let mut running = uploads.running();
                let Some(now) = running.get_mut(&key) else {
                    return;
                };
                now.sent = progress.sent;
                now.total = progress.total;
                if told.swap(percent, Ordering::Relaxed) != percent {
                    live.tell(LiveEvent::Uploading(now.clone()));
                }
            })
        };
        Self {
            uploads: Arc::clone(uploads),
            key,
            callback,
        }
    }

    /// What the transport tells of the upload's progress.
    pub(crate) fn callback(&self) -> ProgressFn {
        Arc::clone(&self.callback)
    }
}

impl Drop for Watching {
    fn drop(&mut self) {
        self.uploads.running().remove(&self.key);
    }
}

impl Social {
    /// The uploads `actor`'s outbox and drafts are making now, as far as
    /// each has got.
    pub fn uploads(&self, actor: &str) -> SocialResult<Vec<UploadProgress>> {
        let key = social_account_key(&parse_actor(actor)?.to_string());
        let mut found: Vec<UploadProgress> = self
            .media
            .uploads
            .running()
            .values()
            .filter(|progress| social_account_key(&progress.account) == key)
            .cloned()
            .collect();
        found.sort_by(|a, b| (&a.client_id, a.file).cmp(&(&b.client_id, b.file)));
        Ok(found)
    }
}
