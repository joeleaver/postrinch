//! A queued change's files, uploaded before it (§5.8; docs/ofscp.md,
//! "Outbox": media is uploaded before the message that carries it).
//!
//! Every file goes to the home provider, whatever the message is for,
//! naming as its `target` the provider that will hold the message when
//! that is not home: a remote channel's, or a private message
//! recipient's (§5.8 *Where to upload*, *Target*). Each Attachment is kept
//! with the queued change the moment it comes back
//! ([`postrinch_store::Store::social_change_uploaded`]), so a retry, after
//! a broken connection, a stall or a restart, uploads only what is not up
//! yet. The spec's upload is one request, so a file cut off part-way is
//! sent again from its start.
//!
//! A change sent from a draft may find its files up already, or going
//! up: a draft's files are uploaded as they join its tray ([`super::tray`]),
//! and Send hands what is up to the change. Each file of a change is
//! uploaded once at a time, under its own lock ([`file_key`]), so the
//! outbox waits for a draft's upload still running and then sends what it
//! made, rather than uploading the file again.
//!
//! A provider keeps an upload nothing posted for at least 24 hours (§5.8),
//! so one older than [`crate::MediaOptions::upload_fresh`] is not trusted
//! to be there: the change keeps its files as picked, and such a file is
//! uploaded again.
//!
//! Uploading is not sending: the change is not marked tried, so it can
//! still be taken back, and a failed upload is not counted as an attempt.

use postrinch_ofscp::http::{Client, MediaUpload, Source};
use postrinch_ofscp::ofscp_core::Authority;
use postrinch_store::{
    AvatarChange, ContentKind, DraftMedia, ProfileChange, SocialChange, SocialOutboxEntry,
    SocialPlace,
};
use serde_json::Value;

use super::outcome::{Failure, Outcome, failure_of};
use super::send::Sender;
use super::target::Target;
use crate::media::now_ms;
use crate::media::progress::{UploadProgress, Watching, file_key};
use crate::{Social, SocialResult};

/// What uploading a change's files came to.
pub(crate) enum Uploaded {
    /// Every file is up: the change as it is sent, its files replaced by
    /// their Attachments.
    Ready(Box<SocialChange>),
    /// The change was taken back meanwhile.
    TakenBack,
    /// A file could not be uploaded, now or ever.
    Not(Outcome),
}

impl Social {
    /// Upload `entry`'s files not yet up, in order, to go to `place` at
    /// `target`; with neither, a change of no place (the profile's
    /// picture), kept at home.
    pub(crate) async fn upload_files(
        &self,
        sender: &Sender<'_>,
        entry: SocialOutboxEntry,
        place: Option<&SocialPlace>,
        target: Option<&Target>,
    ) -> SocialResult<Uploaded> {
        let since = self.fresh_since();
        let pending = to_upload(sender, place, &entry, since).await?;
        if pending.is_empty() {
            return Ok(Uploaded::Ready(Box::new(
                entry.change_uploaded_since(since),
            )));
        }
        let home = sender.home().clone();
        let holder = target.and_then(|target| target.upload_target(&home));
        let client = sender.client(&home);
        let mut entry = entry;
        for (file, media) in pending.iter().enumerate() {
            // Waits for a draft's upload of the file still running.
            let _file = self
                .media
                .files
                .hold(file_key(&entry.account, &entry.client_id, media))
                .await;
            let (account, client_id) = (entry.account.clone(), entry.client_id.clone());
            let now = self
                .blocking(move |store| store.social_change(&account, &client_id))
                .await?;
            match now {
                Some(now) => entry = now,
                None => return Ok(Uploaded::TakenBack),
            }
            if entry.uploaded_since(media, since).is_some() {
                continue;
            }
            let progress = UploadProgress {
                account: entry.account.clone(),
                client_id: entry.client_id.clone(),
                place: entry.place.clone(),
                file,
                files: pending.len(),
                name: media.file_name().unwrap_or_default(),
                media: media.clone(),
                sent: 0,
                total: 0,
            };
            let uploaded = self
                .upload_one(sender, &client, holder.as_ref(), progress)
                .await?;
            let attachment = match uploaded {
                Ok(attachment) => attachment,
                Err(failure) => return Ok(Uploaded::Not(not_uploaded(failure))),
            };
            let (account, client_id, media) = (
                entry.account.clone(),
                entry.client_id.clone(),
                media.clone(),
            );
            let now = self
                .blocking(move |store| {
                    store.social_change_uploaded(&account, &client_id, &media, attachment, now_ms())
                })
                .await?;
            match now {
                Some(now) => entry = now,
                None => return Ok(Uploaded::TakenBack),
            }
        }
        Ok(Uploaded::Ready(Box::new(
            entry.change_uploaded_since(since),
        )))
    }

    /// The oldest an upload may be and still be posted: one made before
    /// is made again ([`crate::MediaOptions::upload_fresh`]).
    pub(crate) fn fresh_since(&self) -> i64 {
        let fresh = i64::try_from(self.media.options.upload_fresh.as_millis()).unwrap_or(i64::MAX);
        now_ms().saturating_sub(fresh)
    }

    /// Upload the file `progress` names to the home provider `client`
    /// reaches, naming `holder` as its target when given, telling how far
    /// it has got as it goes. The Attachment it gave back, whole; or what
    /// the failure means. An error that is the engine's or the account's
    /// is given back as it is.
    pub(crate) async fn upload_one(
        &self,
        sender: &Sender<'_>,
        client: &Client,
        holder: Option<&Authority>,
        progress: UploadProgress,
    ) -> SocialResult<Result<Value, Failure>> {
        let upload = match self.upload_of(&progress.media).await? {
            Ok(upload) => upload,
            Err(why) => return Ok(Err(Failure::Refused(why))),
        };
        let upload = match holder {
            Some(holder) => upload.target(holder.clone()),
            None => upload,
        };
        let watching = Watching::start(&self.media.uploads, &self.live, progress);
        let uploaded = client.upload(&upload, Some(watching.callback())).await;
        drop(watching);
        let attachment = match sender.checked(client, uploaded).await {
            Ok(attachment) => attachment,
            Err(error) => return Ok(Err(failure_of(error)?)),
        };
        Ok(serde_json::to_value(&attachment).map_err(|e| {
            tracing::warn!(%e, "an uploaded attachment does not encode");
            Failure::Refused("What the provider gave back for the file could not be kept.".into())
        }))
    }

    /// The upload of `media`; why not, when it can never be made (the
    /// file is gone).
    async fn upload_of(&self, media: &DraftMedia) -> SocialResult<Result<MediaUpload, String>> {
        let name = media.file_name().unwrap_or_else(|| "file".to_owned());
        let source = match media {
            DraftMedia::File { path, .. } => Source::File(path.clone()),
            DraftMedia::Kept { blob, .. } => {
                let blob = blob.clone();
                let bytes = self
                    .blocking(move |store| store.social_kept_bytes(&blob))
                    .await?;
                match bytes {
                    Some(bytes) => Source::Bytes(bytes.into()),
                    None => {
                        return Ok(Err(format!("{name} is no longer kept here. Add it again.")));
                    }
                }
            }
            DraftMedia::Uploaded { .. } => {
                return Ok(Err(format!("{name} is uploaded already.")));
            }
        };
        Ok(Ok(MediaUpload::new(source, name, media.mime())))
    }
}

/// The files `entry`'s change carries that are not up since `since`, each
/// once, in the order they go: an article's cover first, then the
/// attachments; or the profile's new picture. Another kind's cover is not
/// sent, so it is not uploaded.
async fn to_upload(
    sender: &Sender<'_>,
    place: Option<&SocialPlace>,
    entry: &SocialOutboxEntry,
    since: i64,
) -> SocialResult<Vec<DraftMedia>> {
    let carried: Vec<&DraftMedia> = match (&entry.change, place) {
        (SocialChange::Post(post), _) => {
            let article = post.kind == ContentKind::Article;
            let cover = post.content.cover.iter().filter(|_| article);
            cover.chain(&post.content.attachments).collect()
        }
        (SocialChange::Edit { message, content }, Some(place)) => {
            let article = sender.is_article(place, message).await?;
            let cover = content.cover.iter().filter(|_| article);
            cover.chain(&content.attachments).collect()
        }
        (
            SocialChange::Profile(ProfileChange {
                avatar: Some(AvatarChange::Set { media }),
                ..
            }),
            _,
        ) => vec![media],
        _ => return Ok(Vec::new()),
    };
    let mut pending: Vec<DraftMedia> = Vec::new();
    for media in carried {
        let up = matches!(media, DraftMedia::Uploaded { .. })
            || entry.uploaded_since(media, since).is_some();
        if !up && !pending.contains(media) {
            pending.push(media.clone());
        }
    }
    Ok(pending)
}

/// What a failed upload means for its change: it is not sent, so a
/// failure for now is not an attempt.
fn not_uploaded(failure: Failure) -> Outcome {
    match failure {
        Failure::Again { error, retry_after } => Outcome::NotUploaded { error, retry_after },
        Failure::Refused(error) => Outcome::Refused(error),
    }
}
