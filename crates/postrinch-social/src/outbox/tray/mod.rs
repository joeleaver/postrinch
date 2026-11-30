//! A draft's files, uploaded as they join the composer's tray, before Send
//! (docs/ofscp.md "Writing": uploads start at once, show their progress,
//! and Send waits for them).
//!
//! [`Social::upload_draft_media`] starts one file's upload in the
//! background ([`upload`]), by the outbox's own path: to the
//! home provider, naming the provider that will hold the message as its
//! `target`, telling its progress as [`crate::LiveEvent::Uploading`] (the client
//! id being the draft's id), with the same rules for a file that cannot be
//! read. What came of it is kept in the store with the draft
//! ([`postrinch_store::SocialDraftUpload`]), so it survives a restart, and
//! told as [`crate::LiveEvent::DraftUpload`]; [`Social::draft_uploads`] says how
//! each of a draft's files stands.
//!
//! Sending the draft hands what is up to the queued change
//! ([`postrinch_store::Store::queue_social_draft`]). A file still going up
//! goes on: its result lands on the change, and the outbox, which uploads
//! each file of a change under the same lock ([`file_key`]), waits for it
//! instead of uploading it again. An upload older than
//! [`crate::MediaOptions::upload_fresh`] is made again at send, as the
//! outbox's own are.
//!
//! Taking a file off the tray ([`Social::cancel_draft_upload`]) or
//! discarding the draft ([`Social::cancel_draft_uploads`]) stops its
//! upload and forgets what came of it. Keeping a draft without a file, or
//! removing the draft, forgets its uploads in the store too, so nothing is
//! left there if a stop never comes.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

mod upload;

use postrinch_store::{DraftMedia, DraftUploadResult, social_account_key};
use tokio::task::AbortHandle;

use crate::live::LiveEvent;
use crate::media::progress::file_key;
use crate::{Social, SocialError, SocialResult, parse_actor};

/// How one of a draft's files stands.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftFileUpload {
    /// The account's actor, by its store key.
    pub account: String,
    /// The draft's id.
    pub draft: String,
    /// The file, as the draft carries it.
    pub media: DraftMedia,
    pub state: DraftUploadState,
}

/// Where a draft's file is on its way up.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DraftUploadState {
    /// Going up now: bytes of the upload sent so far, of the whole (both 0
    /// until it starts).
    Uploading { sent: u64, total: u64 },
    /// Up, since `at` (milliseconds since the epoch).
    Uploaded { at: i64 },
    /// It could not be uploaded, and why; `refused` when it never will be
    /// as it is (the file is gone, or the provider refused it). Send
    /// uploads it again.
    Failed { error: String, refused: bool },
}

/// The drafts' uploads running now, by [`file_key`].
#[derive(Default)]
pub(crate) struct Running {
    tasks: Mutex<HashMap<String, Task>>,
    next: AtomicU64,
}

/// One running upload of a draft's file.
struct Task {
    /// Tells this task from a later one of the same file.
    id: u64,
    account: String,
    draft: String,
    media: DraftMedia,
    abort: AbortHandle,
}

impl Running {
    fn tasks(&self) -> MutexGuard<'_, HashMap<String, Task>> {
        self.tasks.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// Forgets a task once it ends, however it ends (done, failed, stopped).
struct Ended {
    running: Arc<Running>,
    file: String,
    id: u64,
}

impl Drop for Ended {
    fn drop(&mut self) {
        let mut tasks = self.running.tasks();
        if tasks.get(&self.file).is_some_and(|t| t.id == self.id) {
            tasks.remove(&self.file);
        }
    }
}

impl Social {
    /// Start uploading `media`, a file `actor`'s draft `draft` carries (it
    /// is saved with the file in it), in the background. Nothing more
    /// starts while one is running for it, and nothing at all for a file
    /// up already for the draft's place, while it is fresh.
    pub async fn upload_draft_media(
        &self,
        actor: &str,
        draft: &str,
        media: &DraftMedia,
    ) -> SocialResult<()> {
        let actor = parse_actor(actor)?;
        let account = social_account_key(&actor.to_string());
        let id = draft.to_owned();
        let kept = self.blocking(move |store| store.social_draft(&id)).await?;
        let Some(kept) = kept.filter(|d| social_account_key(&d.account) == account) else {
            return Err(SocialError::NoDraft {
                actor: actor.to_string(),
                draft: draft.to_owned(),
            });
        };
        if !kept.media().any(|m| m == media) {
            return Err(SocialError::NotOnDraft {
                draft: draft.to_owned(),
                file: media.file_name().unwrap_or_default(),
            });
        }
        if matches!(media, DraftMedia::Uploaded { .. }) {
            return Ok(());
        }
        let file = file_key(&account, draft, media);
        let mut tasks = self.media.tray.tasks();
        if tasks.contains_key(&file) {
            return Ok(());
        }
        let id = self.media.tray.next.fetch_add(1, Ordering::Relaxed);
        let ended = Ended {
            running: Arc::clone(&self.media.tray),
            file: file.clone(),
            id,
        };
        let task = {
            let (social, draft, media) = (self.clone(), draft.to_owned(), media.clone());
            tokio::spawn(async move {
                let ended = ended;
                let came_to = social.upload_tray_file(&actor, &draft, &media).await;
                // Ended before it is told: whoever is told finds the file
                // up or failed, and may start it again.
                drop(ended);
                match came_to {
                    Ok(Some(upload)) => social.live.tell(LiveEvent::DraftUpload(upload)),
                    Ok(None) => {}
                    Err(error) => {
                        tracing::warn!(%actor, %draft, %error, "a draft's file was not uploaded");
                    }
                }
            })
        };
        // Held while spawning: the task forgets itself only after this.
        tasks.insert(
            file,
            Task {
                id,
                account,
                draft: draft.to_owned(),
                media: media.clone(),
                abort: task.abort_handle(),
            },
        );
        Ok(())
    }

    /// Stop uploading `media` for `actor`'s draft `draft` (it left the
    /// tray), and forget what came of it. Returns whether an upload was
    /// running or kept.
    pub async fn cancel_draft_upload(
        &self,
        actor: &str,
        draft: &str,
        media: &DraftMedia,
    ) -> SocialResult<bool> {
        let account = social_account_key(&parse_actor(actor)?.to_string());
        let file = file_key(&account, draft, media);
        let task = self.media.tray.tasks().remove(&file);
        let running = task.is_some();
        if let Some(task) = task {
            task.abort.abort();
            // A result being written as it stopped is written before the
            // lock goes: then it is forgotten.
            drop(self.media.files.hold(file).await);
        }
        let (id, media) = (draft.to_owned(), media.clone());
        let removed = self
            .blocking(move |store| store.remove_social_draft_upload(&id, &media))
            .await?;
        Ok(running || removed)
    }

    /// Stop every upload of `actor`'s draft `draft` (it is discarded), and
    /// forget what came of them.
    pub async fn cancel_draft_uploads(&self, actor: &str, draft: &str) -> SocialResult<()> {
        let account = social_account_key(&parse_actor(actor)?.to_string());
        let stopped: Vec<(String, Task)> = {
            let mut tasks = self.media.tray.tasks();
            let files: Vec<String> = tasks
                .iter()
                .filter(|(_, t)| t.account == account && t.draft == draft)
                .map(|(file, _)| file.clone())
                .collect();
            files
                .into_iter()
                .filter_map(|file| tasks.remove(&file).map(|t| (file, t)))
                .collect()
        };
        for (_, task) in &stopped {
            task.abort.abort();
        }
        for (file, _) in stopped {
            drop(self.media.files.hold(file).await);
        }
        let id = draft.to_owned();
        self.blocking(move |store| store.remove_social_draft_uploads(&id))
            .await?;
        Ok(())
    }

    /// How each of `actor`'s draft `draft`'s files stands that has been
    /// uploaded, is going up, or failed, in the order the draft carries
    /// them. A file not listed has not been uploaded (or its upload was
    /// for another place than the draft goes to now).
    pub fn draft_uploads(&self, actor: &str, draft: &str) -> SocialResult<Vec<DraftFileUpload>> {
        let account = social_account_key(&parse_actor(actor)?.to_string());
        // Read before the store, as an upload is kept there before it
        // stops running: one that finishes meanwhile is told after.
        let running: Vec<(DraftMedia, (u64, u64))> = self
            .media
            .tray
            .tasks()
            .iter()
            .filter(|(_, t)| t.account == account && t.draft == draft)
            .map(|(file, t)| {
                let sent = self.media.uploads.sent(file).unwrap_or((0, 0));
                (t.media.clone(), sent)
            })
            .collect();
        let kept = self.store.social_draft(draft)?;
        let mut found: Vec<DraftFileUpload> = self
            .store
            .social_draft_uploads(draft)?
            .into_iter()
            .filter(|u| social_account_key(&u.account) == account)
            .filter(|u| kept.as_ref().is_none_or(|d| d.place == u.place))
            .map(|u| DraftFileUpload {
                account: account.clone(),
                draft: u.draft,
                media: u.media,
                state: state_of(u.result, u.at),
            })
            .collect();
        for (media, (sent, total)) in running {
            found.retain(|f| f.media != media);
            found.push(DraftFileUpload {
                account: account.clone(),
                draft: draft.to_owned(),
                media,
                state: DraftUploadState::Uploading { sent, total },
            });
        }
        if let Some(kept) = kept {
            let order: Vec<&DraftMedia> = kept.media().collect();
            found.sort_by_key(|f| order.iter().position(|m| **m == f.media));
        }
        Ok(found)
    }
}

/// How a file stands whose upload came to `result` at `at`.
fn state_of(result: DraftUploadResult, at: i64) -> DraftUploadState {
    match result {
        DraftUploadResult::Uploaded { .. } => DraftUploadState::Uploaded { at },
        DraftUploadResult::Failed { error, refused } => DraftUploadState::Failed { error, refused },
    }
}
