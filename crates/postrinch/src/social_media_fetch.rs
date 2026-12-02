//! A message's file read: from this computer or the cache, and only where
//! it may be, from its provider (§5.3, §5.8).

use std::path::Path;

use postrinch_ofscp::Error;
use postrinch_social::{MediaRef, Social, SocialError};
use postrinch_store::DraftMedia;

use crate::social_media::{From, Media, Posted};

/// The largest file read to show it as a picture: what is read is in
/// memory, several at a time.
pub const SHOWN: u64 = 128 * 1024 * 1024;

/// Why a file is not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// No provider could be reached.
    Unreachable,
    /// Its provider no longer has it.
    Gone,
    /// It is not what the message said, or no picture.
    Bad,
    /// It is larger than what was asked for, or than the cache.
    TooLarge,
    /// Anything else.
    Failed,
}

/// `media`'s bytes, if they are at most `limit`. `told` hears how many have
/// come.
pub async fn read(
    social: &Social,
    media: &Media,
    limit: u64,
    told: &(dyn Fn(u64) + Send + Sync),
) -> Result<Vec<u8>, Trouble> {
    match &media.from {
        From::Posted(posted) => read_posted(social, &media.account, posted, limit, told).await,
        From::Draft { media, .. } => read_draft(social, media).await,
    }
}

async fn read_posted(
    social: &Social,
    account: &str,
    posted: &Posted,
    limit: u64,
    told: &(dyn Fn(u64) + Send + Sync),
) -> Result<Vec<u8>, Trouble> {
    let cached = social.cached_media(account, &posted.media).await;
    if let Some(cached) = cached.map_err(|e| trouble(&e))? {
        return Ok(cached.bytes);
    }
    if posted.media.size.is_some_and(|size| size > limit) {
        return Err(Trouble::TooLarge);
    }
    let fetch = async |media: &MediaRef| {
        social
            .fetch_media_within(account, media, limit, told)
            .await
            .map(|fetched| fetched.bytes)
            .map_err(|e| trouble(&e))
    };
    let now = jiff::Timestamp::now().as_millisecond();
    if posted.expires.is_none_or(|expires| now < expires) {
        match fetch(&posted.media).await {
            Err(Trouble::Gone) => {}
            answer => return answer,
        }
    }
    // Its address may only be an old one (§5.8 *Revocation*): the message
    // says what it is now, once.
    let again = social
        .attachments_again(account, &posted.place, &posted.message, posted.created)
        .await
        .map_err(|e| trouble(&e))?;
    // A video's poster is its attachment's thumbnail.
    let id = posted.media.id.as_str();
    let url = again
        .into_iter()
        .flatten()
        .find_map(|a| match a.thumbnail {
            _ if a.id.as_str() == id => Some(a.url),
            Some(t) if t.id.as_str() == id => Some(t.url),
            _ => None,
        })
        .ok_or(Trouble::Gone)?;
    let fresh = MediaRef {
        url,
        ..posted.media.clone()
    };
    fetch(&fresh).await
}

async fn read_draft(social: &Social, media: &DraftMedia) -> Result<Vec<u8>, Trouble> {
    match media {
        DraftMedia::File { path, .. } => read_own(path).await,
        DraftMedia::Kept { blob, .. } => {
            let (store, blob) = (social.store().clone(), blob.clone());
            tokio::task::spawn_blocking(move || store.social_kept_bytes(&blob))
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .ok_or(Trouble::Failed)
        }
        // Shown as what the message carries.
        DraftMedia::Uploaded { .. } => Err(Trouble::Failed),
    }
}

async fn read_own(path: &Path) -> Result<Vec<u8>, Trouble> {
    let about = tokio::fs::metadata(path).await;
    let about = about.map_err(|_| Trouble::Failed)?;
    if !about.is_file() || about.len() > SHOWN {
        return Err(Trouble::Failed);
    }
    tokio::fs::read(path).await.map_err(|_| Trouble::Failed)
}

fn trouble(error: &SocialError) -> Trouble {
    match error {
        SocialError::MediaDamaged { .. } => Trouble::Bad,
        SocialError::MediaTooLarge { .. } | SocialError::Transport(Error::TooLarge { .. }) => {
            Trouble::TooLarge
        }
        SocialError::Transport(Error::Network { .. } | Error::Stalled { .. }) => {
            Trouble::Unreachable
        }
        SocialError::Transport(Error::Problem(p)) if matches!(p.status, 403 | 404 | 410) => {
            Trouble::Gone
        }
        _ => Trouble::Failed,
    }
}
