//! A message's file read: from this computer or the cache, and only where
//! it may be, from its provider (§5.3, §5.8).

use std::path::Path;

use postrinch_ofscp::Error;
use postrinch_social::{MediaRef, Social, SocialError};
use postrinch_store::DraftMedia;

use crate::social_media::{From, Media, Posted, UNASKED};

/// The largest of the person's own files read to show it: no larger one
/// is a picture the window draws.
const OWN_SHOWN: u64 = 256 * 1024 * 1024;

/// Why a file is not here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// Loading it tells another provider it was looked at, and the person
    /// did not ask to.
    Held,
    /// It is larger than what is loaded unasked.
    Large,
    /// No provider could be reached.
    Unreachable,
    /// Its provider no longer has it.
    Gone,
    /// It is not what the message said, or no picture.
    Bad,
    /// It is larger than the cache.
    TooLarge,
    /// Anything else.
    Failed,
}

/// `media`'s bytes. `asked` when the person asked for this very file: then
/// it is loaded wherever from, and however large. `told` hears how many
/// bytes have come.
pub async fn read(
    social: &Social,
    media: &Media,
    asked: bool,
    told: &(dyn Fn(u64) + Send + Sync),
) -> Result<Vec<u8>, Trouble> {
    match &media.from {
        From::Posted(posted) => read_posted(social, &media.account, posted, asked, told).await,
        From::Draft { media, .. } => read_draft(social, media).await,
    }
}

async fn read_posted(
    social: &Social,
    account: &str,
    posted: &Posted,
    asked: bool,
    told: &(dyn Fn(u64) + Send + Sync),
) -> Result<Vec<u8>, Trouble> {
    let cached = social.cached_media(account, &posted.media).await;
    if let Some(cached) = cached.map_err(|e| trouble(&e))? {
        return Ok(cached.bytes);
    }
    if !asked && posted.tells.is_some() {
        return Err(Trouble::Held);
    }
    if !asked && posted.media.size.is_some_and(|size| size > UNASKED) {
        return Err(Trouble::Large);
    }
    let fetch = async |media: &MediaRef| {
        let limit = if asked { u64::MAX } else { UNASKED };
        social
            .fetch_media_within(account, media, limit, told)
            .await
            .map(|fetched| fetched.bytes)
            .map_err(|e| match trouble(&e) {
                Trouble::TooLarge if !asked => Trouble::Large,
                trouble => trouble,
            })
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
        .map_err(|e| match trouble(&e) {
            Trouble::Unreachable => Trouble::Unreachable,
            _ => Trouble::Gone,
        })?;
    let fresh = again
        .into_iter()
        .flatten()
        .find(|a| a.id.as_str() == posted.media.id)
        .ok_or(Trouble::Gone)?;
    let fresh = MediaRef {
        url: fresh.url,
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
    if !about.is_file() || about.len() > OWN_SHOWN {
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
