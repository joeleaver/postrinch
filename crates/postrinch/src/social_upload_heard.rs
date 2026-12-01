//! What the window has heard of the composers' files on their way up
//! (docs/ofscp.md "Writing"): how a tray's tile and its foot show them.

use postrinch_social::{DraftFileUpload, DraftUploadState, LiveEvent, Social};
use postrinch_store::{DraftMedia, social_account_key};
use rinch::prelude::*;

use crate::social_compose::TrayItem;

/// How a tile's file stands.
#[derive(Debug, Clone, PartialEq)]
pub enum TileUpload {
    /// Nothing to say: up, or not started.
    Quiet,
    /// Going up, this percent of it sent.
    Going(u8),
    /// Not up, and why.
    Failed(String),
}

/// How the files of `draft` in `tray` stand, from what was heard.
pub fn tile_upload(heard: &[DraftFileUpload], draft: &str, media: &DraftMedia) -> TileUpload {
    match state_of(heard, draft, media) {
        Some(DraftUploadState::Uploading { sent, total }) => {
            let percent = if *total == 0 { 0 } else { sent * 100 / total };
            TileUpload::Going(u8::try_from(percent.min(100)).unwrap_or(100))
        }
        Some(DraftUploadState::Failed { error, .. }) => TileUpload::Failed(error.clone()),
        Some(DraftUploadState::Uploaded { .. }) | None => TileUpload::Quiet,
    }
}

/// "Uploading 1 of 3…": which of the tray's files is going up, of how
/// many; `None` while none is.
pub fn uploading(
    heard: &[DraftFileUpload],
    draft: &str,
    tray: &[TrayItem],
) -> Option<(usize, usize)> {
    let at = tray.iter().position(|item| {
        matches!(
            state_of(heard, draft, &item.media),
            Some(DraftUploadState::Uploading { .. })
        )
    })?;
    Some((at + 1, tray.len()))
}

fn state_of<'a>(
    heard: &'a [DraftFileUpload],
    draft: &str,
    media: &DraftMedia,
) -> Option<&'a DraftUploadState> {
    heard
        .iter()
        .find(|u| u.draft == draft && u.media == *media)
        .map(|u| &u.state)
}

/// Keep `told` of a file a composer is uploading. What is told of others
/// (a queued post's, or one taken out meanwhile) is not kept, and progress
/// told late doesn't take back that a file is up or failed.
pub fn hear(heard: &mut [DraftFileUpload], told: DraftFileUpload) {
    let going = |s: &DraftUploadState| matches!(s, DraftUploadState::Uploading { .. });
    if let Some(known) = heard
        .iter_mut()
        .find(|u| u.draft == told.draft && u.media == told.media)
        && (going(&known.state) || !going(&told.state))
    {
        known.state = told.state;
    }
}

/// Note an event's upload progress; `None` when some events were missed,
/// and every upload known is asked after.
pub fn note_upload(
    uploads: Signal<Vec<DraftFileUpload>>,
    event: Option<&LiveEvent>,
    social: &Social,
) {
    let told = match event {
        Some(LiveEvent::DraftUpload(upload)) => upload.clone(),
        Some(LiveEvent::Uploading(progress)) => DraftFileUpload {
            account: social_account_key(&progress.account),
            draft: progress.client_id.clone(),
            media: progress.media.clone(),
            state: DraftUploadState::Uploading {
                sent: progress.sent,
                total: progress.total,
            },
        },
        Some(_) => return,
        None => {
            let social = social.clone();
            rinch::run_on_main_thread(move || ask_after(uploads, &social));
            return;
        }
    };
    uploads.update_send(move |heard| hear(heard, told));
}

fn ask_after(uploads: Signal<Vec<DraftFileUpload>>, social: &Social) {
    let mut drafts: Vec<(String, String)> = uploads.with(|heard| {
        heard
            .iter()
            .map(|u| (u.account.clone(), u.draft.clone()))
            .collect()
    });
    drafts.sort();
    drafts.dedup();
    for (account, draft) in drafts {
        match social.draft_uploads(&account, &draft) {
            Ok(told) => uploads.update(|heard| told.into_iter().for_each(|t| hear(heard, t))),
            Err(error) => tracing::warn!(%error, "a draft's uploads could not be read"),
        }
    }
}

#[cfg(test)]
#[path = "social_upload_heard_tests.rs"]
mod tests;
