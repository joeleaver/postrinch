//! The pictures, videos and files a post or the profile carries, checked
//! before they are queued: each is there to upload, and fits the home
//! provider's limit (§5.8, discovery `capabilities.limits.maxUploadBytes`).
//! Uploading is the engine's.

use postrinch_store::{DraftMedia, KeptHold};

use super::str_at;
use crate::{CommandError, CommandResult, Commands, mime_for};

/// Bytes kept to be sent: the draft media that names them, and the hold
/// that keeps them while nothing stored refers to them yet.
#[derive(Debug, Clone, PartialEq)]
pub struct KeptMedia {
    pub media: DraftMedia,
    /// Keeps the bytes for as long as it, or a clone of it, is alive,
    /// whether or not a draft or a queued change refers to them (an edit
    /// of a sent message has no draft).
    pub hold: KeptHold,
}

impl Commands {
    /// Keep bytes that have no file behind them (a pasted picture, a file
    /// dropped from somewhere with no path) until the post that carries
    /// them is sent, or the [`KeptMedia::hold`] goes with nothing referring
    /// to them.
    pub fn keep_social_bytes(
        &self,
        name: &str,
        mime: Option<&str>,
        bytes: &[u8],
    ) -> CommandResult<KeptMedia> {
        if bytes.is_empty() {
            return Err(CommandError::Invalid(format!("{name} is empty.")));
        }
        let hold = self.store.put_held_social_bytes(bytes)?;
        Ok(KeptMedia {
            media: DraftMedia::Kept {
                blob: hold.blob().to_owned(),
                name: name.to_owned(),
                mime: mime.map(str::to_owned),
            },
            hold,
        })
    }

    /// The bytes `media` was kept with, to show them; `None` when it is not
    /// kept bytes, or they are no longer kept.
    pub fn social_kept_bytes(&self, media: &DraftMedia) -> CommandResult<Option<Vec<u8>>> {
        match media {
            DraftMedia::Kept { blob, .. } => Ok(self.store.social_kept_bytes(blob)?),
            _ => Ok(None),
        }
    }

    /// Hold the kept bytes `media` names, as a draft opened again shows
    /// them, so that they stay while it may have them back (a picture
    /// taken out of an article, then put back by undo). `None` for media
    /// that is not kept bytes.
    pub fn hold_social_kept(&self, media: &DraftMedia) -> Option<KeptHold> {
        match media {
            DraftMedia::Kept { blob, .. } => Some(self.store.hold_social_kept(blob)),
            _ => None,
        }
    }

    /// An error, to say as the file joins a composer, unless `actor`'s
    /// account can send `media`: it is there, and no larger than the home
    /// provider takes.
    pub fn check_social_upload(&self, actor: &str, media: &DraftMedia) -> CommandResult<()> {
        self.check_social(actor)?;
        self.check_upload(actor, media)
    }

    /// Keep a picture made here (a pasted one, or a profile picture
    /// cropped) until it is uploaded: the media a draft or a profile
    /// change names, held until that refers to it.
    pub fn keep_social_picture(&self, bytes: &[u8], name: &str) -> CommandResult<KeptMedia> {
        self.keep_social_bytes(name, Some(mime_for(name)), bytes)
    }

    /// An error unless `media` can be uploaded from `actor`'s account: a
    /// file still on this computer, a kept blob still kept, or an
    /// attachment already uploaded; no larger than the home provider takes.
    pub(crate) fn check_upload(&self, actor: &str, media: &DraftMedia) -> CommandResult<()> {
        self.store
            .check_social_upload(actor, media)?
            .map_err(|why| CommandError::Invalid(why.to_string()))
    }
}

/// Whether `media` is a picture, by its type or else its name.
pub(crate) fn is_picture(media: &DraftMedia) -> bool {
    let mime = match media {
        DraftMedia::File { path, mime } => mime
            .clone()
            .unwrap_or_else(|| mime_for(&path.to_string_lossy()).to_owned()),
        DraftMedia::Kept { name, mime, .. } => {
            mime.clone().unwrap_or_else(|| mime_for(name).to_owned())
        }
        DraftMedia::Uploaded { attachment } => {
            str_at(attachment, "mime").unwrap_or_default().to_owned()
        }
    };
    mime.starts_with("image/")
}
