//! Whether a picture, video or file can be uploaded (docs/ofscp.md
//! "Writing": checked before uploading): it is there, and fits the home
//! provider's limit (§5.8, discovery `capabilities.limits.maxUploadBytes`).
//! Asked before a change is queued, and before a draft's file goes up.

use std::path::PathBuf;

use postrinch_model::size_text;
use serde_json::Value;

use super::DraftMedia;
use crate::{Store, StoreResult};

/// Why a piece of media cannot be uploaded, in words for the person.
#[derive(Debug, thiserror::Error)]
pub enum NotUploadable {
    /// There is no such file, or it is not one that can be read: `source`
    /// says why when looking for it failed.
    #[error("There is no file {} to send.", path.display())]
    NoFile {
        path: PathBuf,
        source: Option<std::io::Error>,
    },
    #[error("{name} is no longer kept here: add it again.")]
    NotKept { name: String },
    #[error("An uploaded attachment has no id.")]
    NoId,
    #[error("{name} is {}, more than {provider} takes ({}).", size_text(*size), size_text(*limit))]
    TooLarge {
        name: String,
        provider: String,
        size: u64,
        limit: u64,
    },
}

impl Store {
    /// Whether `media` can be uploaded from `actor`'s account, or why not:
    /// a file still on this computer, a kept blob still kept, or an
    /// attachment already uploaded; no larger than the home provider takes.
    pub fn check_social_upload(
        &self,
        actor: &str,
        media: &DraftMedia,
    ) -> StoreResult<Result<(), NotUploadable>> {
        let size = match media {
            DraftMedia::File { path, .. } => match std::fs::metadata(path) {
                Ok(meta) if meta.is_file() => meta.len(),
                found => {
                    return Ok(Err(NotUploadable::NoFile {
                        path: path.clone(),
                        source: found.err(),
                    }));
                }
            },
            DraftMedia::Kept { blob, name, .. } => match self.social_kept_bytes(blob)? {
                Some(bytes) => bytes.len() as u64,
                None => return Ok(Err(NotUploadable::NotKept { name: name.clone() })),
            },
            DraftMedia::Uploaded { attachment } => {
                let id = attachment.get("id").and_then(Value::as_str);
                return Ok(id.map(|_| ()).ok_or(NotUploadable::NoId));
            }
        };
        let provider = actor
            .rsplit_once('@')
            .map_or(actor, |(_, domain)| domain)
            .to_ascii_lowercase();
        if let Some(limit) = self.social_upload_limit(&provider)?
            && size > limit
        {
            return Ok(Err(NotUploadable::TooLarge {
                name: media.file_name().unwrap_or_else(|| "The file".to_owned()),
                provider,
                size,
                limit,
            }));
        }
        Ok(Ok(()))
    }

    /// The most the provider at `domain` takes in one upload, when
    /// discovery said.
    fn social_upload_limit(&self, domain: &str) -> StoreResult<Option<u64>> {
        let Some(provider) = self.social_provider(domain)? else {
            return Ok(None);
        };
        let limit = |doc: &Value| {
            doc.pointer("/limits/maxUploadBytes")
                .or_else(|| doc.pointer("/capabilities/limits/maxUploadBytes"))
                .and_then(Value::as_u64)
        };
        Ok(limit(&provider.capabilities).or_else(|| limit(&provider.discovery)))
    }
}
