//! A draft's files, uploaded as they join the composer's tray, before Send
//! (docs/ofscp.md "Writing": uploads start at once, show their progress,
//! and Send waits for them).
//!
//! [`Social::upload_draft_media`] starts one file's upload in the
//! background ([`upload`], run and stopped by [`running`]), by the
//! outbox's own path: to the home provider, naming the provider that will
//! hold the message as its `target`, telling its progress as
//! [`crate::LiveEvent::Uploading`] (the client id being the draft's id),
//! with the same rules for a file that cannot be read. A file the
//! provider's limit refuses, as the commands check it before Send, is not
//! uploaded at all. What came of it is kept in the store with the draft
//! ([`postrinch_store::SocialDraftUpload`]), so it survives a restart, and
//! told as [`crate::LiveEvent::DraftUpload`]; [`Social::draft_uploads`]
//! says how each of a draft's files stands. An upload is for one account
//! and one place: when the draft leaves either, asking for the file again
//! stops it and starts another.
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
//! upload and forgets what came of it, unless the draft was sent with it:
//! the upload is then its queued change's. Keeping a draft without a file,
//! or removing the draft, forgets its uploads in the store too, so nothing
//! is left there if a stop never comes. Removing the account stops its
//! drafts' uploads.

mod running;
#[cfg(test)]
mod tests;
mod upload;

use std::sync::Arc;

use postrinch_ofscp::ofscp_core::Actor;
use postrinch_store::{DraftMedia, DraftUploadResult, Store, StoreResult, social_account_key};
use tokio::runtime::Handle;

pub(crate) use running::Running;
use running::{Stopped, TrayFile, sent_with};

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

impl Social {
    /// Start uploading `media`, a file `actor`'s draft `draft` carries (it
    /// is saved with the file in it), in the background. Nothing more
    /// starts while one is running for it, and nothing at all for a file
    /// up already for the draft's place, while it is fresh. An upload of
    /// the file running for another place, or as another account, is
    /// stopped: the draft left those.
    pub async fn upload_draft_media(
        &self,
        actor: &str,
        draft: &str,
        media: &DraftMedia,
    ) -> SocialResult<()> {
        let actor = parse_actor(actor)?;
        let account = social_account_key(&actor.to_string());
        let (social, here) = (self.clone(), Handle::current());
        let (draft, media) = (draft.to_owned(), media.clone());
        let changing = self.media.tray.change().await;
        let stopped = self
            .blocking(move |store| {
                // Held to the end even if this call is given up on.
                let _changing = changing;
                social.start_tray_upload(store, &here, actor, account, draft, media)
            })
            .await??;
        all_ended(stopped).await;
        Ok(())
    }

    /// [`Social::upload_draft_media`], run on `here`: `actor`'s store key is
    /// `account`. Returns what was stopped. Called with
    /// [`Running::change`] held.
    fn start_tray_upload(
        &self,
        store: &Store,
        here: &Handle,
        actor: Actor,
        account: String,
        draft: String,
        media: DraftMedia,
    ) -> StoreResult<SocialResult<Vec<Stopped>>> {
        let kept = store.social_draft(&draft)?;
        let Some(kept) = kept.filter(|d| social_account_key(&d.account) == account) else {
            let actor = actor.to_string();
            return Ok(Err(SocialError::NoDraft { actor, draft }));
        };
        if !kept.media().any(|m| *m == media) {
            let file = media.file_name().unwrap_or_default();
            return Ok(Err(SocialError::NotOnDraft { draft, file }));
        }
        if matches!(media, DraftMedia::Uploaded { .. }) {
            return Ok(Ok(Vec::new()));
        }
        // A late save may have kept the draft again after it was sent: the
        // change that carries the file is then what it is for.
        let queued = store
            .social_change(&account, &draft)?
            .filter(|entry| entry.change.media().contains(&&media));
        let file = TrayFile {
            account,
            draft,
            media,
            place: queued.map_or(kept.place, |entry| entry.place),
        };
        let tray = &self.media.tray;
        let stopped = tray.stop_unsent_where(store, |f| {
            f.draft == file.draft && f.media == file.media && f.account != file.account
        })?;
        if tray.place_of(&file.key()).as_ref() != Some(&file.place) {
            let social = self.clone();
            tray.start(here, file.clone(), move |id| async move {
                social.run_tray_upload(&actor, file, id).await;
            });
        }
        Ok(Ok(stopped))
    }

    /// Stop uploading `media` for `actor`'s draft `draft` (it left the
    /// tray), and forget what came of it. Returns whether an upload was
    /// running or kept. Once the draft is sent with the file, its upload
    /// is the queued change's: it is left alone.
    pub async fn cancel_draft_upload(
        &self,
        actor: &str,
        draft: &str,
        media: &DraftMedia,
    ) -> SocialResult<bool> {
        let account = social_account_key(&parse_actor(actor)?.to_string());
        let tray = Arc::clone(&self.media.tray);
        let changing = tray.change().await;
        let (draft, media) = (draft.to_owned(), media.clone());
        let (stopped, removed) = self
            .blocking(move |store| {
                // Held to the end even if this call is given up on.
                let _changing = changing;
                if sent_with(store, &account, &draft, &media)? {
                    return Ok((None, false));
                }
                let stopped = tray.stop(&file_key(&account, &draft, &media));
                let removed = store.remove_social_draft_upload(&account, &draft, &media)?;
                Ok((stopped, removed))
            })
            .await?;
        let running = stopped.is_some();
        all_ended(stopped).await;
        Ok(running || removed)
    }

    /// Stop every upload of `actor`'s draft `draft` (it is discarded), and
    /// forget what came of them. Those of files it was sent with are left
    /// alone, as [`Social::cancel_draft_upload`] leaves them.
    pub async fn cancel_draft_uploads(&self, actor: &str, draft: &str) -> SocialResult<()> {
        let account = social_account_key(&parse_actor(actor)?.to_string());
        let tray = Arc::clone(&self.media.tray);
        let changing = tray.change().await;
        let draft = draft.to_owned();
        let stopped = self
            .blocking(move |store| {
                let _changing = changing;
                let stopped =
                    tray.stop_unsent_where(store, |f| f.account == account && f.draft == draft)?;
                store.remove_social_draft_uploads(&account, &draft)?;
                Ok(stopped)
            })
            .await?;
        all_ended(stopped).await;
        Ok(())
    }

    /// Stop every upload of the drafts of the account whose store key is
    /// `account`, which is going.
    pub(crate) async fn stop_tray_uploads(&self, account: &str) {
        let changing = self.media.tray.change().await;
        let stopped = self.media.tray.stop_where(|f| f.account == account);
        drop(changing);
        all_ended(stopped).await;
    }

    /// How each of `actor`'s draft `draft`'s files stands that has been
    /// uploaded, is going up, or failed, in the order the draft carries
    /// them. A file not listed has not been uploaded (or its upload was
    /// for another place than the draft goes to now).
    pub fn draft_uploads(&self, actor: &str, draft: &str) -> SocialResult<Vec<DraftFileUpload>> {
        let account = social_account_key(&parse_actor(actor)?.to_string());
        // Read before the store, as an upload is kept there before it
        // stops running: one that finishes meanwhile is told after.
        let running = self.media.tray.of_draft(&account, draft);
        let sent: Vec<(u64, u64)> = running
            .iter()
            .map(|(key, _)| self.media.uploads.sent(key).unwrap_or((0, 0)))
            .collect();
        let kept = self.store.social_draft(draft)?;
        let current = |place: &Option<String>| {
            kept.as_ref()
                .is_none_or(|d| social_account_key(&d.account) == account && d.place == *place)
        };
        let mut found: Vec<DraftFileUpload> = self
            .store
            .social_draft_uploads(draft)?
            .into_iter()
            .filter(|u| social_account_key(&u.account) == account)
            .filter(|u| current(&u.place))
            .map(|u| DraftFileUpload {
                account: account.clone(),
                draft: u.draft,
                media: u.media,
                state: state_of(u.result, u.at),
            })
            .collect();
        for ((_, file), (sent, total)) in running.into_iter().zip(sent) {
            if !current(&file.place) {
                continue;
            }
            found.retain(|f| f.media != file.media);
            found.push(DraftFileUpload {
                account: file.account,
                draft: file.draft,
                media: file.media,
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

/// Wait until nothing of `stopped` runs any more.
async fn all_ended(stopped: impl IntoIterator<Item = Stopped>) {
    for upload in stopped {
        upload.ended().await;
    }
}

/// How a file stands whose upload came to `result` at `at`.
fn state_of(result: DraftUploadResult, at: i64) -> DraftUploadState {
    match result {
        DraftUploadResult::Uploaded { .. } => DraftUploadState::Uploaded { at },
        DraftUploadResult::Failed { error, refused } => DraftUploadState::Failed { error, refused },
    }
}
