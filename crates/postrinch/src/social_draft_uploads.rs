//! A draft's files going up as they join it (docs/ofscp.md "Writing"), for
//! the composers and the article and memo editor alike: each is uploaded
//! by the engine at once, what came of it heard in the window's `uploads`
//! (social_upload_heard.rs), and taking one out stops its upload.

use postrinch_social::{DraftFileUpload, DraftUploadState};
use postrinch_store::{DraftMedia, social_account_key};
use rinch::prelude::*;

use crate::social_accounts::on_engine;
use crate::social_said::{said, said_command};
use crate::social_upload_heard::hear;

/// Upload `media`, a file of `account`'s draft `draft` kept with it
/// already, heard of in `uploads`. A file up already needs nothing; with
/// sync off it goes up once sent.
pub(crate) fn upload_draft_file(
    uploads: Signal<Vec<DraftFileUpload>>,
    account: &str,
    draft: &str,
    media: &DraftMedia,
) {
    if matches!(media, DraftMedia::Uploaded { .. }) {
        return;
    }
    let account = social_account_key(account);
    let known = DraftFileUpload {
        account: account.clone(),
        draft: draft.to_owned(),
        media: media.clone(),
        state: DraftUploadState::Uploading { sent: 0, total: 0 },
    };
    let mut failed = known.clone();
    let (id, file) = (draft.to_owned(), media.clone());
    let started = on_engine(
        move |social| async move {
            social
                .upload_draft_media(&account, &id, &file)
                .await
                .map_err(|e| said(&e))?;
            // One up already tells nothing.
            social.draft_uploads(&account, &id).map_err(|e| said(&e))
        },
        move |answer: Result<Result<Vec<DraftFileUpload>, String>, String>| match answer
            .and_then(|a| a)
        {
            Ok(told) => uploads.update(|heard| told.into_iter().for_each(|t| hear(heard, t))),
            Err(error) => {
                failed.state = DraftUploadState::Failed {
                    error,
                    refused: false,
                };
                uploads.update(|heard| hear(heard, failed));
            }
        },
    );
    if started {
        uploads.update(|heard| {
            heard.retain(|u| !(u.draft == known.draft && u.media == known.media));
            heard.push(known);
        });
    }
}

/// Stop uploading `media` for `account`'s draft `draft`, and forget what
/// was heard of it; `then` runs once the engine has answered.
pub(crate) fn cancel_draft_file(
    uploads: Signal<Vec<DraftFileUpload>>,
    account: &str,
    draft: &str,
    media: &DraftMedia,
    then: impl FnOnce() + Send + 'static,
) {
    forget(uploads, |u| u.draft == draft && u.media == *media);
    let (account, draft, media) = (account.to_owned(), draft.to_owned(), media.clone());
    on_engine(
        move |social| async move {
            social
                .cancel_draft_upload(&account, &draft, &media)
                .await
                .map_err(|e| e.to_string())
        },
        move |answer: Result<Result<bool, String>, String>| {
            if let Err(error) = answer.and_then(|a| a) {
                tracing::warn!(error, "an upload could not be stopped");
            }
            then();
        },
    );
}

/// Stop every upload of `account`'s draft `id`.
pub(crate) fn stop_draft_uploads(account: &str, id: &str) {
    let (account, id) = (account.to_owned(), id.to_owned());
    on_engine(
        move |social| async move {
            social
                .cancel_draft_uploads(&account, &id)
                .await
                .map_err(|e| e.to_string())
        },
        |answer: Result<Result<(), String>, String>| {
            if let Err(error) = answer.and_then(|a| a) {
                tracing::warn!(error, "a draft's uploads could not be stopped");
            }
        },
    );
}

/// Remove `account`'s draft `id` and stop its uploads; what was heard of
/// them is forgotten. Returns what to tell the person if the draft could
/// not be removed.
pub(crate) fn discard_draft(
    uploads: Signal<Vec<DraftFileUpload>>,
    id: &str,
    account: &str,
) -> Result<(), String> {
    forget(uploads, |u| u.draft == id);
    let removed = match crate::actions::commands() {
        Some(commands) => commands
            .remove_social_draft(id)
            .map(|_| ())
            .map_err(|e| said_command(&e)),
        None => Ok(()),
    };
    stop_draft_uploads(account, id);
    removed
}

/// What the uploads `which` names came to is no longer shown.
pub(crate) fn forget(
    uploads: Signal<Vec<DraftFileUpload>>,
    which: impl Fn(&DraftFileUpload) -> bool,
) {
    uploads.update(|heard| heard.retain(|u| !which(u)));
}
