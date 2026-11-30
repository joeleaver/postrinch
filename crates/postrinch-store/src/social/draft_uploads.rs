//! A draft's files uploaded as they join its tray, before Send
//! (docs/ofscp.md "Writing": uploads start at once). Each is kept by
//! draft and file, so it survives a restart, while the draft carries the
//! file: keeping a draft that no longer carries one forgets its upload,
//! and removing the draft forgets them all. Sending the draft hands its
//! uploads to the queued change ([`Store::queue_social_draft`]), which
//! sends them in the files' place while they are fresh.
//!
//! Every write here is under the social lock, as the drafts' and the
//! outbox's are, so an upload that finishes while its draft is being sent
//! lands either on the draft (and is handed over) or on the queued change,
//! never in between.

use super::{
    DraftMedia, DraftUploadResult, KEY, RECORD, SocialDraft, SocialDraftUpload, SocialOutboxEntry,
    UploadedFile, social_account_key,
};
use crate::codec::FieldsBuilder;
use crate::keys::SEP;
use crate::{Store, StoreResult};

pub(super) const UPLOAD: &str = "SocialDraftUpload";

/// Where an upload of a draft's file was kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftUploadKept {
    /// With the draft, which carries the file.
    Draft,
    /// With the change the draft was sent as, which carries the file.
    Change,
    /// Nowhere: the draft no longer carries the file, goes to another
    /// place now, or was discarded (or, for a failure, was sent).
    Nowhere,
}

/// The key of `draft`'s upload of `media`.
fn upload_key(draft: &str, media: &DraftMedia) -> String {
    // As the draft's record is (codec.rs): its files serialize.
    let media = serde_json::to_string(media).expect("model types serialize to JSON");
    format!("{draft}{SEP}{media}")
}

impl Store {
    /// Keep what came of uploading `upload.media` for its draft: with the
    /// draft while it is that account's, goes to the place the file was
    /// uploaded for and carries it, replacing what was kept for the file.
    /// Once the draft is sent, a file that is up is kept with the change
    /// (its client id is the draft's id) when that goes to the place the
    /// file was uploaded for and carries it ([`SocialOutboxEntry::uploads`]);
    /// the change comes first, as a late save may have kept the draft again.
    pub fn social_draft_uploaded(
        &self,
        upload: &SocialDraftUpload,
    ) -> StoreResult<DraftUploadKept> {
        self.social_locked(|| {
            let account = social_account_key(&upload.account);
            let queued = self.social_change(&account, &upload.draft)?;
            let Some(mut entry) = queued else {
                let Some(draft) = self.social_draft(&upload.draft)? else {
                    return Ok(DraftUploadKept::Nowhere);
                };
                if social_account_key(&draft.account) != account
                    || draft.place != upload.place
                    || !draft.media().any(|m| *m == upload.media)
                {
                    return Ok(DraftUploadKept::Nowhere);
                }
                self.write_social_draft_upload(upload)?;
                return Ok(DraftUploadKept::Draft);
            };
            let DraftUploadResult::Uploaded { attachment } = &upload.result else {
                return Ok(DraftUploadKept::Nowhere);
            };
            if entry.place != upload.place || !entry.change.media().contains(&&upload.media) {
                return Ok(DraftUploadKept::Nowhere);
            }
            entry.uploads.retain(|u| u.media != upload.media);
            entry.uploads.push(UploadedFile {
                media: upload.media.clone(),
                attachment: attachment.clone(),
                at: upload.at,
            });
            self.rewrite_social_change(&entry)?;
            Ok(DraftUploadKept::Change)
        })
    }

    fn write_social_draft_upload(&self, upload: &SocialDraftUpload) -> StoreResult<()> {
        let fields = FieldsBuilder::new()
            .str("account", social_account_key(&upload.account))
            .str("draft", upload.draft.clone())
            .json(RECORD, upload);
        self.social_put(
            UPLOAD,
            KEY,
            &upload_key(&upload.draft, &upload.media),
            fields,
        )?;
        Ok(())
    }

    /// What came of uploading each of `draft`'s files so far, oldest
    /// first. A file being uploaded now, or never yet, has none.
    pub fn social_draft_uploads(&self, draft: &str) -> StoreResult<Vec<SocialDraftUpload>> {
        let mut uploads: Vec<SocialDraftUpload> =
            self.social_records_where(UPLOAD, "draft", draft)?;
        uploads.sort_by_key(|u| u.at);
        Ok(uploads)
    }

    /// Forget what came of uploading `draft`'s file `media` as `account`
    /// (it left the tray). Returns whether anything was kept.
    pub fn remove_social_draft_upload(
        &self,
        account: &str,
        draft: &str,
        media: &DraftMedia,
    ) -> StoreResult<bool> {
        Ok(self.remove_uploads_where(account, draft, |u| u.media == *media)? > 0)
    }

    /// Forget every upload of `draft`'s files as `account`. Returns how
    /// many went.
    pub fn remove_social_draft_uploads(&self, account: &str, draft: &str) -> StoreResult<usize> {
        self.remove_uploads_where(account, draft, |_| true)
    }

    fn remove_uploads_where(
        &self,
        account: &str,
        draft: &str,
        goes: impl Fn(&SocialDraftUpload) -> bool,
    ) -> StoreResult<usize> {
        let account = social_account_key(account);
        self.social_locked(|| {
            let mut gone = 0;
            for upload in self.social_draft_uploads(draft)? {
                if social_account_key(&upload.account) == account && goes(&upload) {
                    self.social_remove(UPLOAD, KEY, &upload_key(draft, &upload.media))?;
                    gone += 1;
                }
            }
            Ok(gone)
        })
    }

    /// Forget every upload of `account`'s drafts' files. Called with the
    /// social lock held.
    pub(super) fn remove_social_draft_uploads_of(&self, account: &str) -> StoreResult<usize> {
        self.social_remove_where(UPLOAD, "account", &social_account_key(account))
    }

    /// Forget the uploads of files `draft` no longer carries, and those
    /// made as another account than it goes from now. Called with the
    /// social lock held.
    pub(super) fn prune_social_draft_uploads(&self, draft: &SocialDraft) -> StoreResult<()> {
        let account = social_account_key(&draft.account);
        for upload in self.social_draft_uploads(&draft.id)? {
            let its_own = social_account_key(&upload.account) == account;
            if !its_own || !draft.media().any(|m| *m == upload.media) {
                self.social_remove(UPLOAD, KEY, &upload_key(&draft.id, &upload.media))?;
            }
        }
        Ok(())
    }

    /// Hand the uploads of the draft `entry` was sent from (its client id)
    /// to it: each file up as its account for the place it goes to, and
    /// carried by its change, unless the entry has a later upload of it. Writes nothing:
    /// the caller writes the entry, then removes the draft and its
    /// uploads. Called with the social lock held.
    pub(super) fn hand_over_social_draft_uploads(
        &self,
        entry: &mut SocialOutboxEntry,
    ) -> StoreResult<()> {
        for upload in self.social_draft_uploads(&entry.client_id)? {
            let DraftUploadResult::Uploaded { attachment } = upload.result else {
                continue;
            };
            let its_own = social_account_key(&upload.account) == social_account_key(&entry.account);
            let carried = entry.change.media().contains(&&upload.media);
            let later = entry
                .uploads
                .iter()
                .any(|u| u.media == upload.media && u.at >= upload.at);
            if !its_own || upload.place != entry.place || !carried || later {
                continue;
            }
            entry.uploads.retain(|u| u.media != upload.media);
            entry.uploads.push(UploadedFile {
                media: upload.media,
                attachment,
                at: upload.at,
            });
        }
        Ok(())
    }
}
