//! Uploads from a composer's tray (docs/ofscp.md "Writing"): the message
//! being written is kept as a draft once a file joins, and each file goes
//! up at once, so Send waits only for those still going. Taking a file out
//! stops its upload.

use postrinch_social::DraftFileUpload;
use postrinch_store::{DraftMedia, PlaceRef};

use crate::social_compose::{Composer, WriteTo};
use crate::social_draft_uploads::{
    cancel_draft_file, discard_draft, forget, stop_draft_uploads, upload_draft_file,
};
use crate::social_edit::same_place;
use crate::social_upload_heard::{TileUpload, tile_upload, uploading};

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
        if let (Some(draft), Some(to)) = (held.draft, held.to) {
            upload_draft_file(self.uploads, &to.place.account, &draft, media);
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
        if held.is_empty() {
            self.forget(|u| u.draft == draft && u.media == *media);
            return;
        }
        let file = media.clone();
        cancel_draft_file(self.uploads, &to.place.account, &draft, media, move || {
            // Added again meanwhile: that upload may have been stopped.
            if self.held_of(message).is_some_and(|h| h.has(&file)) {
                self.upload(message, &file);
            }
        });
    }

    /// Remove the draft `id` of `account`, stopping its uploads.
    pub(crate) fn discard(self, id: &str, account: &str) {
        if let Err(error) = discard_draft(self.uploads, id, account) {
            self.error.set(Some(error));
        }
    }

    /// What the uploads `which` names came to is no longer shown.
    pub fn forget(self, which: impl Fn(&DraftFileUpload) -> bool) {
        forget(self.uploads, which);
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
            stop_draft_uploads(&to.place.account, draft);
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
