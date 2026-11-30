//! The pictures, videos and files a post or the profile carries, checked
//! before they are queued: each is there to upload, and fits the home
//! provider's limit (§5.8, discovery `capabilities.limits.maxUploadBytes`).
//! Uploading is the engine's.

use postrinch_store::DraftMedia;

use super::str_at;
use crate::{CommandError, CommandResult, Commands, mime_for};

impl Commands {
    /// Keep a picture made here (a pasted one, or a profile picture
    /// cropped) until it is uploaded: the media a draft or a profile
    /// change names.
    pub fn keep_social_picture(&self, bytes: &[u8], name: &str) -> CommandResult<DraftMedia> {
        let blob = self.store.put_social_kept_bytes(bytes)?;
        Ok(DraftMedia::Kept {
            blob,
            name: name.to_owned(),
            mime: Some(mime_for(name).to_owned()),
        })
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
