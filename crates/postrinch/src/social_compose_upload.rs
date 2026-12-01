//! Uploads from a composer's tray (docs/ofscp.md "Writing"): the message
//! being written is kept as a draft once a file joins, and each file goes
//! up at once, so Send waits only for those still going. Taking a file out
//! stops its upload.

use postrinch_social::{DraftFileUpload, DraftUploadState};
use postrinch_store::{DraftMedia, PlaceRef, social_account_key};

use crate::social_accounts::on_engine;
use crate::social_compose::{Composer, WriteTo};
use crate::social_edit::same_place;
use crate::social_upload_heard::{TileUpload, hear, tile_upload, uploading};

impl Composer {
    /// Which of the tray's files is going up, of how many.
    pub fn uploading(self) -> Option<(usize, usize)> {
        let draft = self.draft.get()?;
        let tray = self.tray.get();
        self.uploads.with(|heard| uploading(heard, &draft, &tray))
    }

    /// How a tile's file stands.
    pub fn tile_upload(self, media: &DraftMedia) -> TileUpload {
        match self.draft.get() {
            Some(draft) => self.uploads.with(|heard| tile_upload(heard, &draft, media)),
            None => TileUpload::Quiet,
        }
    }

    /// A file joined the message numbered `message`: keep it as a draft
    /// and upload the file. One joining a message being edited uploads
    /// when that is saved.
    pub(crate) fn joined(self, message: u64, media: &DraftMedia) {
        let Some(held) = self.held_of(message) else {
            return;
        };
        if held.editing.is_some() || held.to.is_none() {
            return;
        }
        let Some(commands) = crate::actions::commands() else {
            return;
        };
        if let Err(e) = self.start_draft(&commands, message) {
            self.say(message, e);
            return;
        }
        self.keep_draft(message);
        self.upload(message, media);
    }

    /// Upload `media` for the message numbered `message`. With sync off it
    /// goes up once sent.
    pub(crate) fn upload(self, message: u64, media: &DraftMedia) {
        let Some(held) = self.held_of(message) else {
            return;
        };
        let (Some(draft), Some(to)) = (held.draft, held.to) else {
            return;
        };
        if matches!(media, DraftMedia::Uploaded { .. }) {
            return;
        }
        let account = social_account_key(&to.place.account);
        let known = DraftFileUpload {
            account: account.clone(),
            draft: draft.clone(),
            media: media.clone(),
            state: DraftUploadState::Uploading { sent: 0, total: 0 },
        };
        let (uploads, mut failed) = (self.uploads, known.clone());
        let (id, file) = (draft, media.clone());
        let started = on_engine(
            move |social| async move {
                social
                    .upload_draft_media(&account, &id, &file)
                    .await
                    .map_err(|e| e.to_string())?;
                // One up already tells nothing.
                social
                    .draft_uploads(&account, &id)
                    .map_err(|e| e.to_string())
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
            self.uploads.update(|heard| {
                heard.retain(|u| !(u.draft == known.draft && u.media == known.media));
                heard.push(known);
            });
        }
    }

    /// ✕ took `media` out of the message numbered `message`: save it so,
    /// and stop the upload, unless the file is in the tray twice.
    pub(crate) fn taken_out(self, message: u64, media: &DraftMedia) {
        let Some(held) = self.held_of(message) else {
            return;
        };
        let (Some(draft), Some(to)) = (held.draft.clone(), held.to.clone()) else {
            return;
        };
        if held.has(media) {
            return;
        }
        // With nothing left in it the draft goes, and its uploads too.
        self.keep_draft(message);
        self.forget(|u| u.draft == draft && u.media == *media);
        if held.is_empty() {
            return;
        }
        let file = media.clone();
        let (account, media) = (to.place.account, media.clone());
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
                // Added again meanwhile: that upload may have been stopped.
                if self.held_of(message).is_some_and(|h| h.has(&file)) {
                    self.upload(message, &file);
                }
            },
        );
    }

    /// Remove the draft `id` of `account`, stopping its uploads.
    pub(crate) fn discard(self, id: &str, account: &str) {
        self.forget(|u| u.draft == id);
        if let Some(commands) = crate::actions::commands()
            && let Err(e) = commands.remove_social_draft(id)
        {
            self.error.set(Some(e.to_string()));
        }
        self.stop_uploads(id, account);
    }

    /// Stop every upload of the draft `id` of `account`.
    fn stop_uploads(self, id: &str, account: &str) {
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

    /// What the uploads `which` names came to is no longer shown.
    pub fn forget(self, which: impl Fn(&DraftFileUpload) -> bool) {
        self.uploads.update(|heard| heard.retain(|u| !which(u)));
    }

    /// "Posting to ▾" chose another place: what is being written goes
    /// there, and its files are uploaded for it.
    pub fn move_to(self, place: &PlaceRef) {
        let Some(to) = self.place.get() else {
            return;
        };
        if same_place(&to.place, place) || self.editing.with(Option::is_some) {
            return;
        }
        let message = self.message.get();
        let draft = self.draft.get();
        if let Some(draft) = &draft
            && !to.place.account.eq_ignore_ascii_case(&place.account)
        {
            self.stop_uploads(draft, &to.place.account);
        }
        self.change(message, |h| {
            h.to = Some(WriteTo {
                place: place.clone(),
                reply_to: to.reply_to,
            });
            h.send = false;
        });
        self.keep_draft(message);
        if draft.is_some() {
            for item in self.tray.get() {
                self.upload(message, &item.media);
            }
        }
    }
}
