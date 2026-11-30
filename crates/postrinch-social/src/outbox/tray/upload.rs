//! One of a draft's files going up in the background: under the file's
//! lock, by the outbox's path, and what came of it kept (see the module
//! above).

use postrinch_ofscp::ofscp_core::Actor;
use postrinch_store::{
    DraftMedia, DraftUploadKept, DraftUploadResult, SocialDraftUpload, Store, StoreResult,
    social_account_key,
};
use serde_json::Value;

use super::{DraftFileUpload, state_of};
use crate::media::now_ms;
use crate::media::progress::{UploadProgress, file_key};
use crate::outbox::outcome::Failure;
use crate::outbox::send::Sender;
use crate::outbox::target::Target;
use crate::{Social, SocialResult};

/// Where a draft's file goes up for, found under its lock.
struct Going {
    /// The place, which says the upload's `target`.
    place: Option<String>,
    /// Which of the draft's (or, once sent, the change's) files it is, of
    /// how many.
    file: usize,
    files: usize,
}

impl Social {
    /// Upload `media` for `actor`'s draft `draft`, unless it needs it no
    /// longer, and keep what came of it, a failure too. How it stands, to
    /// be told, when that was kept with the draft.
    pub(super) async fn upload_tray_file(
        &self,
        actor: &Actor,
        draft: &str,
        media: &DraftMedia,
    ) -> SocialResult<Option<DraftFileUpload>> {
        let account = social_account_key(&actor.to_string());
        let file = self
            .media
            .files
            .hold(file_key(&account, draft, media))
            .await;
        let since = self.fresh_since();
        let (key, id, wanted) = (account.clone(), draft.to_owned(), media.clone());
        let going = self
            .blocking(move |store| going(store, &key, &id, &wanted, since))
            .await?;
        let Some(going) = going else {
            return Ok(None);
        };
        let progress = UploadProgress {
            account: account.clone(),
            client_id: draft.to_owned(),
            place: going.place.clone(),
            file: going.file,
            files: going.files,
            name: media.file_name().unwrap_or_default(),
            media: media.clone(),
            sent: 0,
            total: 0,
        };
        let result = match self.try_tray_upload(actor, progress).await {
            Ok(Ok(attachment)) => DraftUploadResult::Uploaded { attachment },
            Ok(Err(Failure::Refused(error))) => DraftUploadResult::Failed {
                error,
                refused: true,
            },
            Ok(Err(Failure::Again { error, .. })) => DraftUploadResult::Failed {
                error,
                refused: false,
            },
            // The account's own trouble (it must sign in again) or the
            // engine's: Send tries again.
            Err(error) => DraftUploadResult::Failed {
                error: error.to_string(),
                refused: false,
            },
        };
        let upload = SocialDraftUpload {
            account,
            draft: draft.to_owned(),
            media: media.clone(),
            place: going.place,
            at: now_ms(),
            result,
        };
        let told = upload.clone();
        // Written under the file's lock, which goes with the write even if
        // this task is stopped meanwhile (cancel_draft_upload waits for it).
        let kept = self
            .blocking(move |store| {
                let _file = file;
                store.social_draft_uploaded(&upload)
            })
            .await?;
        Ok((kept == DraftUploadKept::Draft).then(|| DraftFileUpload {
            account: told.account,
            draft: told.draft,
            media: told.media,
            state: state_of(told.result, told.at),
        }))
    }

    /// Upload the file `progress` names as the account `actor`, to the
    /// home provider, naming the provider holding `progress.place` as its
    /// target when that is not home.
    async fn try_tray_upload(
        &self,
        actor: &Actor,
        progress: UploadProgress,
    ) -> SocialResult<Result<Value, Failure>> {
        let found = self.account(actor).await?;
        let identity = self.identity(&found).await?;
        let sender = Sender {
            social: self,
            identity: &identity,
        };
        let home = sender.home().clone();
        let holder = match &progress.place {
            Some(place) => {
                let (key, place) = (progress.account.clone(), place.clone());
                let place = self
                    .blocking(move |store| store.social_place(&key, &place))
                    .await?;
                // Not uploaded without its target: what is up for a place
                // is sent there as it is.
                match place.and_then(|p| Target::of(&p, actor)) {
                    Some(target) => target.upload_target(&home),
                    None => {
                        let error = "its place is not one that can be sent to".to_owned();
                        return Ok(Err(Failure::Again {
                            error,
                            retry_after: None,
                        }));
                    }
                }
            }
            None => None,
        };
        let client = sender.client(&home);
        self.upload_one(&sender, &client, holder.as_ref(), progress)
            .await
    }
}

/// Where `account`'s draft `draft`'s file `media` goes up for: once the
/// draft is sent, its change's place (a late save may have kept the draft
/// again); until then the draft's, while it carries the file. `None` when nothing needs it: the draft and its change no
/// longer carry it, or it is up for that place since `since`.
fn going(
    store: &Store,
    account: &str,
    draft: &str,
    media: &DraftMedia,
    since: i64,
) -> StoreResult<Option<Going>> {
    let at = |all: Vec<&DraftMedia>| {
        all.iter()
            .position(|m| *m == media)
            .map(|file| (file, all.len()))
    };
    // The draft first: Send writes the change before the draft goes, so a
    // draft that is gone was sent or discarded by the time of the second.
    let kept = store.social_draft(draft)?;
    let queued = store.social_change(account, draft)?;
    if let (Some(kept), None) = (kept, &queued) {
        let Some((file, files)) = at(kept.media().collect()) else {
            return Ok(None);
        };
        if social_account_key(&kept.account) != account {
            return Ok(None);
        }
        let up = store.social_draft_uploads(draft)?.into_iter().any(|u| {
            u.media == *media
                && u.place == kept.place
                && u.at >= since
                && matches!(u.result, DraftUploadResult::Uploaded { .. })
        });
        return Ok((!up).then_some(Going {
            place: kept.place,
            file,
            files,
        }));
    }
    let Some(entry) = queued else {
        return Ok(None);
    };
    let Some((file, files)) = at(entry.change.media()) else {
        return Ok(None);
    };
    if entry.uploaded_since(media, since).is_some() {
        return Ok(None);
    }
    Ok(Some(Going {
        place: entry.place,
        file,
        files,
    }))
}
