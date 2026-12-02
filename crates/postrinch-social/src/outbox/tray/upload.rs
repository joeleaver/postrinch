//! One of a draft's files going up in the background: under the file's
//! lock, by the outbox's path, and what came of it kept (see the module
//! above).

use std::sync::Arc;

use postrinch_ofscp::ofscp_core::Actor;
use postrinch_store::{
    DraftMedia, DraftUploadKept, DraftUploadResult, NotUploadable, SocialDraftUpload, Store,
    StoreResult, social_account_key,
};
use serde_json::Value;

use super::running::TrayFile;
use super::{DraftFileUpload, DraftUploadState, state_of};
use crate::live::LiveEvent;
use crate::media::now_ms;
use crate::media::progress::UploadProgress;
use crate::outbox::outcome::{Failure, is_gone};

use crate::outbox::send::Sender;
use crate::outbox::target::Target;
use crate::{Social, SocialResult};

/// What a file not uploaded for now says of trying again.
const SEND_AGAIN: &str = "Send tries it again.";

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
    /// Upload `file` as `actor`, as the task `id`, and tell how it stands
    /// when its draft has it.
    pub(super) async fn run_tray_upload(&self, actor: &Actor, file: TrayFile, id: u64) {
        let Err(error) = self.upload_tray_file(actor, &file, id).await else {
            return;
        };
        // The store's or the engine's trouble: nothing could be kept, but
        // whoever waits for the file is told, unless it was stopped.
        tracing::warn!(%actor, draft = file.draft, %error, "a draft's file was not uploaded");
        self.tray_upload_failed(file, id, error.to_string()).await;
    }

    /// The upload `id` of `file` came to `error` with nothing kept: forget
    /// it as running, and tell of it unless the draft was sent, as its
    /// change's uploads are the outbox's to tell of.
    pub(super) async fn tray_upload_failed(&self, file: TrayFile, id: u64, error: String) {
        let social = self.clone();
        let changing = self.media.tray.change().await;
        let told = self
            .blocking(move |store| {
                let _changing = changing;
                let (tray, key) = (&social.media.tray, file.key());
                if !tray.is_current(&key, id) {
                    return Ok(());
                }
                tray.forget(&key, id);
                // A store that cannot say whether it was sent does not keep
                // whoever waits for the file waiting.
                if let Ok(Some(_)) = store.social_change(&file.account, &file.draft) {
                    return Ok(());
                }
                social.live.tell(LiveEvent::DraftUpload(DraftFileUpload {
                    account: file.account,
                    draft: file.draft,
                    media: file.media,
                    state: DraftUploadState::Failed {
                        error,
                        refused: false,
                    },
                }));
                Ok(())
            })
            .await;
        if let Err(error) = told {
            tracing::warn!(%error, "a draft's failed upload was not told of");
        }
    }

    /// Upload `wanted` as `actor`, as the task `id`, unless its draft
    /// needs it no longer, and keep what came of it, a failure too; told
    /// when that was kept with the draft.
    async fn upload_tray_file(
        &self,
        actor: &Actor,
        wanted: &TrayFile,
        id: u64,
    ) -> SocialResult<()> {
        let TrayFile {
            account,
            draft,
            media,
            ..
        } = wanted;
        let file = self.media.files.hold(wanted.key()).await;
        let since = self.fresh_since();
        let (it, tray) = (wanted.clone(), Arc::clone(&self.media.tray));
        let changing = tray.change().await;
        // Found and recorded in one step: whoever asks for the file after
        // saving its draft finds the place it goes up for, or, when there
        // is nothing to do, that it is not running.
        let going = self
            .blocking(move |store| {
                let _changing = changing;
                let going = going(store, &it.account, &it.draft, &it.media, since)?;
                match &going {
                    Some(going) => tray.set_place(&it.key(), id, &going.place),
                    None => tray.forget(&it.key(), id),
                }
                Ok(going)
            })
            .await?;
        let Some(going) = going else {
            return Ok(());
        };
        let progress = UploadProgress {
            account: account.clone(),
            client_id: draft.clone(),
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
            // Send tries it again, not the outbox.
            Ok(Err(Failure::Again { error, .. })) => DraftUploadResult::Failed {
                error: format!("{error} {SEND_AGAIN}"),
                refused: false,
            },
            // The account's own trouble (it must sign in again) or the
            // engine's: Send tries again.
            Err(error) => DraftUploadResult::Failed {
                error: format!("{} {SEND_AGAIN}", crate::said_retried(&error)),
                refused: false,
            },
        };
        let upload = SocialDraftUpload {
            account: account.clone(),
            draft: draft.clone(),
            media: media.clone(),
            place: going.place,
            at: now_ms(),
            result,
        };
        let (social, key) = (self.clone(), wanted.key());
        let changing = self.media.tray.change().await;
        // Kept, forgotten as running, and told in one step that nothing
        // stops half-way: whoever is told finds the file up or failed, and
        // may start it again, and once it is stopped nothing more is told.
        // The file's lock goes with it, so an outbox waiting finds it kept.
        self.blocking(move |store| {
            let _held = (file, changing);
            let tray = &social.media.tray;
            if !tray.is_current(&key, id) {
                return Ok(());
            }
            let kept = store.social_draft_uploaded(&upload)?;
            tray.forget(&key, id);
            if kept == DraftUploadKept::Draft {
                social.live.tell(LiveEvent::DraftUpload(DraftFileUpload {
                    account: upload.account,
                    draft: upload.draft,
                    media: upload.media,
                    state: state_of(upload.result, upload.at),
                }));
            }
            Ok(())
        })
        .await
    }

    /// Upload the file `progress` names as the account `actor`, to the
    /// home provider, naming the provider holding `progress.place` as its
    /// target when that is not home.
    async fn try_tray_upload(
        &self,
        actor: &Actor,
        progress: UploadProgress,
    ) -> SocialResult<Result<Value, Failure>> {
        if let Some(failure) = self.not_uploadable(&progress).await? {
            return Ok(Err(failure));
        }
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
                        let error = "Nothing can be sent to this place.".to_owned();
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

    /// Why the file `progress` names cannot go up at all, as the commands
    /// check it before a change is queued: it is not there, or is larger
    /// than the home provider takes.
    async fn not_uploadable(&self, progress: &UploadProgress) -> SocialResult<Option<Failure>> {
        let (account, media) = (progress.account.clone(), progress.media.clone());
        let checked = self
            .blocking(move |store| store.check_social_upload(&account, &media))
            .await?;
        let Err(why) = checked else {
            return Ok(None);
        };
        let error = why.to_string();
        Ok(Some(match why {
            // A file that could not be looked at for now may be there later.
            NotUploadable::NoFile {
                source: Some(source),
                ..
            } if !is_gone(&source) => Failure::Again {
                error,
                retry_after: None,
            },
            _ => Failure::Refused(error),
        }))
    }
}

/// Where `account`'s draft `draft`'s file `media` goes up for: once the
/// draft is sent, its change's place (a late save may have kept the draft
/// again); until then the draft's, while it carries the file. `None` when
/// nothing needs it: the draft and its change no longer carry it, or it is
/// up as that account for that place since `since`.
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
                && social_account_key(&u.account) == account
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
