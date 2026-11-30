//! A draft's files uploaded as they join the composer's tray, before
//! Send: the post sent from it carries them, waits for one still going
//! up, and leaves out one taken off.

use std::time::Duration;

use postrinch_ofscp_fake::FakeProvider;
use postrinch_social::{DraftUploadState, LiveEvent, MediaOptions, Social};
use postrinch_store::{ContentKind, DraftMedia, SocialDraft};

use super::{attached, bytes, file, uploads, with_files};
use crate::common::{Home, channel_uri, home};
use crate::live::Told;
use crate::outbox::{chat, kept_sent, outbox, queue};

/// Ada's draft `d1` to `place`, saying `body` and carrying `files`, kept.
pub(super) fn keep_draft(h: &Home, place: &str, body: &str, files: Vec<DraftMedia>) -> SocialDraft {
    let draft = SocialDraft {
        id: "d1".into(),
        account: h.account(),
        place: Some(place.into()),
        reply_to: None,
        updated: 1,
        kind: ContentKind::Chat,
        title: None,
        body: body.into(),
        tags: Vec::new(),
        cover: None,
        attachments: files,
    };
    h.social.store().put_social_draft(&draft).unwrap();
    draft
}

/// Send `draft` as the commands do: queued under its id, carrying its
/// uploads, and gone.
pub(super) fn send_draft(h: &Home, draft: &SocialDraft) {
    let change = with_files(&draft.body, draft.attachments.clone());
    h.social
        .store()
        .queue_social_draft(&h.account(), &draft.id, draft.place.as_deref(), &change, 2)
        .unwrap();
}

/// How many uploads `provider` took (answered with success).
pub(super) fn taken(provider: &FakeProvider) -> usize {
    provider
        .requests()
        .iter()
        .filter(|r| r.method == "POST" && r.path == "/api/media" && r.status < 300)
        .count()
}

/// Wait until `told` says the draft's upload of a file went or failed.
pub(super) async fn draft_upload(told: &mut Told) -> DraftUploadState {
    let LiveEvent::DraftUpload(upload) = told
        .until("a draft's upload", |e| {
            matches!(e, LiveEvent::DraftUpload(_))
        })
        .await
    else {
        unreachable!("matched a draft's upload");
    };
    assert_eq!(upload.draft, "d1");
    upload.state
}

/// Wait until `told` says the draft's file is going up.
pub(super) async fn going_up(told: &mut Told) {
    told.until(
        "the draft's file going up",
        |e| matches!(e, LiveEvent::Uploading(p) if p.client_id == "d1"),
    )
    .await;
}

#[tokio::test]
async fn a_file_is_uploaded_as_it_joins_the_tray_and_the_post_carries_it() {
    let h = home().await;
    let (_bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.add().await;
    let dir = tempfile::tempdir().unwrap();
    let picture = attached(&file(dir.path(), "p.png", &bytes(1, 4096)), "image/png");
    let draft = keep_draft(&h, &place, "a picture", vec![picture.clone()]);

    let mut told = Told::new(&h.social);
    h.social
        .upload_draft_media(&h.account(), "d1", &picture)
        .await
        .unwrap();
    let state = draft_upload(&mut told).await;
    assert!(
        matches!(state, DraftUploadState::Uploaded { .. }),
        "{state:?}"
    );
    assert_eq!(uploads(&h.provider), 1);
    let progress: Vec<_> = told
        .seen
        .iter()
        .filter_map(|e| match e {
            LiveEvent::Uploading(p) => Some(p.clone()),
            _ => None,
        })
        .collect();
    assert!(!progress.is_empty());
    assert!(
        progress
            .iter()
            .all(|p| p.media == picture && (p.file, p.files) == (0, 1))
    );
    let standing = h.social.draft_uploads(&h.account(), "d1").unwrap();
    assert_eq!(standing.len(), 1);
    assert_eq!(standing[0].media, picture);
    assert_eq!(standing[0].state, state);
    // Kept in the store, so a restart finds it.
    assert_eq!(
        h.social.store().social_draft_uploads("d1").unwrap().len(),
        1
    );
    // Asked again, it is up already.
    h.social
        .upload_draft_media(&h.account(), "d1", &picture)
        .await
        .unwrap();

    send_draft(&h, &draft);
    assert_eq!(h.social.send_outbox(&h.account()).await.unwrap().sent, 1);
    assert_eq!(uploads(&h.provider), 1);
    let sent = &h.provider.messages(&group, &channel)[0];
    assert_eq!(sent.attachments.len(), 1);
    let kept = kept_sent(&h, &place, "d1");
    assert_eq!(
        kept.message["attachments"][0]["id"],
        sent.attachments[0].id.as_str()
    );
}

#[tokio::test]
async fn a_post_sent_while_its_file_goes_up_waits_for_that_upload() {
    let h = home().await;
    let (_bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.add().await;
    let dir = tempfile::tempdir().unwrap();
    let picture = attached(
        &file(dir.path(), "p.png", &bytes(2, 256 * 1024)),
        "image/png",
    );
    let draft = keep_draft(&h, &place, "a picture", vec![picture.clone()]);

    let mut told = Told::new(&h.social);
    h.provider.faults().slow_uploads(Some(512 * 1024));
    h.social
        .upload_draft_media(&h.account(), "d1", &picture)
        .await
        .unwrap();
    going_up(&mut told).await;
    let standing = h.social.draft_uploads(&h.account(), "d1").unwrap();
    assert!(matches!(
        standing[..],
        [ref f] if matches!(f.state, DraftUploadState::Uploading { .. })
    ));

    send_draft(&h, &draft);
    // Still going up as the post is sent.
    assert_eq!(h.social.uploads(&h.account()).unwrap().len(), 1);
    let sent = h.social.send_outbox(&h.account()).await.unwrap();
    assert_eq!((sent.sent, sent.failed), (1, 0));
    // One upload only: the post waited for the draft's.
    assert_eq!(uploads(&h.provider), 1);
    let at_provider = &h.provider.messages(&group, &channel)[0];
    assert_eq!(at_provider.attachments.len(), 1);
    assert_eq!(at_provider.attachments[0].size, 256 * 1024);
    assert!(outbox(&h).is_empty());
    assert!(
        h.social
            .store()
            .social_draft_uploads("d1")
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn a_file_taken_off_the_tray_mid_upload_is_stopped_and_not_sent() {
    let h = home().await;
    let (_bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.add().await;
    let dir = tempfile::tempdir().unwrap();
    let picture = attached(
        &file(dir.path(), "p.png", &bytes(3, 256 * 1024)),
        "image/png",
    );
    keep_draft(&h, &place, "a picture", vec![picture.clone()]);

    let mut told = Told::new(&h.social);
    h.provider.faults().slow_uploads(Some(64 * 1024));
    h.social
        .upload_draft_media(&h.account(), "d1", &picture)
        .await
        .unwrap();
    going_up(&mut told).await;
    assert!(
        h.social
            .cancel_draft_upload(&h.account(), "d1", &picture)
            .await
            .unwrap()
    );
    assert!(
        h.social
            .draft_uploads(&h.account(), "d1")
            .unwrap()
            .is_empty()
    );
    assert!(h.social.uploads(&h.account()).unwrap().is_empty());
    assert!(
        h.social
            .store()
            .social_draft_uploads("d1")
            .unwrap()
            .is_empty()
    );
    // Longer than the whole upload takes: it was stopped, not just hidden.
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(taken(&h.provider), 0);
    assert!(
        h.social
            .store()
            .social_draft_uploads("d1")
            .unwrap()
            .is_empty()
    );

    // Sent without it.
    h.provider.faults().slow_uploads(None);
    let draft = keep_draft(&h, &place, "no picture after all", Vec::new());
    send_draft(&h, &draft);
    assert_eq!(h.social.send_outbox(&h.account()).await.unwrap().sent, 1);
    let at_provider = &h.provider.messages(&group, &channel)[0];
    assert!(at_provider.attachments.is_empty());
    assert_eq!(taken(&h.provider), 0);
}

#[tokio::test]
async fn a_draft_discarded_mid_upload_leaves_nothing() {
    let h = home().await;
    let (_bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.add().await;
    let dir = tempfile::tempdir().unwrap();
    let slow = attached(
        &file(dir.path(), "slow.png", &bytes(4, 256 * 1024)),
        "image/png",
    );
    keep_draft(&h, &place, "a picture", vec![slow.clone()]);

    let mut told = Told::new(&h.social);
    h.provider.faults().slow_uploads(Some(64 * 1024));
    h.social
        .upload_draft_media(&h.account(), "d1", &slow)
        .await
        .unwrap();
    going_up(&mut told).await;
    h.social.store().remove_social_draft("d1").unwrap();
    h.social
        .cancel_draft_uploads(&h.account(), "d1")
        .await
        .unwrap();
    assert!(
        h.social
            .draft_uploads(&h.account(), "d1")
            .unwrap()
            .is_empty()
    );
    assert!(h.social.uploads(&h.account()).unwrap().is_empty());
    assert!(
        h.social
            .store()
            .social_draft_uploads("d1")
            .unwrap()
            .is_empty()
    );
    assert_eq!(taken(&h.provider), 0);
    assert!(outbox(&h).is_empty());
    // Asking for a draft that is gone is an error, not an upload.
    assert!(
        h.social
            .upload_draft_media(&h.account(), "d1", &slow)
            .await
            .is_err()
    );
    // Nothing of it reaches the provider: a later post goes alone.
    h.provider.faults().slow_uploads(None);
    queue(&h, "c2", &place, &chat("later", None));
    assert_eq!(h.social.send_outbox(&h.account()).await.unwrap().sent, 1);
    assert_eq!(taken(&h.provider), 0);
}

#[tokio::test]
async fn a_failed_tray_upload_says_why_and_can_be_started_again_at_once() {
    let h = home().await;
    let (_bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.add().await;
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "p.png", &bytes(6, 64 * 1024));
    let picture = attached(&path, "image/png");
    let gone = attached(&dir.path().join("gone.png"), "image/png");
    let account = h.account();
    keep_draft(&h, &place, "", vec![picture.clone(), gone.clone()]);

    let mut told = Told::new(&h.social);
    h.provider.faults().cut_uploads_after(Some(1024));
    let start = |media| h.social.upload_draft_media(&account, "d1", media);
    start(&picture).await.unwrap();
    let state = draft_upload(&mut told).await;
    assert!(
        matches!(state, DraftUploadState::Failed { refused: false, .. }),
        "{state:?}"
    );
    let standing = h.social.draft_uploads(&account, "d1").unwrap();
    assert_eq!(standing[0].state, state);

    h.provider.faults().cut_uploads_after(None);
    start(&picture).await.unwrap();
    let state = draft_upload(&mut told).await;
    assert!(
        matches!(state, DraftUploadState::Uploaded { .. }),
        "{state:?}"
    );
    start(&gone).await.unwrap();
    let state = draft_upload(&mut told).await;
    assert!(
        matches!(state, DraftUploadState::Failed { refused: true, .. }),
        "{state:?}"
    );
    let standing = h.social.draft_uploads(&account, "d1").unwrap();
    assert_eq!((&standing[0].media, &standing[1].media), (&picture, &gone));
}

#[tokio::test]
async fn nothing_goes_up_for_a_place_that_cannot_be_sent_to() {
    let h = home().await;
    h.add().await;
    let dir = tempfile::tempdir().unwrap();
    let picture = attached(&file(dir.path(), "p.png", b"png"), "image/png");
    let place = "https://groups.example/api/groups/g1/channels/unknown";
    keep_draft(&h, place, "", vec![picture.clone()]);
    let mut told = Told::new(&h.social);
    h.social
        .upload_draft_media(&h.account(), "d1", &picture)
        .await
        .unwrap();
    let state = draft_upload(&mut told).await;
    assert!(
        matches!(state, DraftUploadState::Failed { refused: false, .. }),
        "{state:?}"
    );
    assert_eq!(uploads(&h.provider), 0);
}

#[tokio::test]
async fn a_tray_upload_too_old_by_send_is_made_again() {
    let h = home().await;
    let (_bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.add().await;
    // Nothing up is trusted to be kept: as if Send came a day on.
    let social: Social = h.social.clone().with_media_options(MediaOptions {
        upload_fresh: Duration::ZERO,
        ..MediaOptions::default()
    });
    let dir = tempfile::tempdir().unwrap();
    let picture = attached(&file(dir.path(), "p.png", &bytes(5, 4096)), "image/png");
    let draft = keep_draft(&h, &place, "a picture", vec![picture.clone()]);

    let mut told = Told::new(&social);
    social
        .upload_draft_media(&h.account(), "d1", &picture)
        .await
        .unwrap();
    assert!(matches!(
        draft_upload(&mut told).await,
        DraftUploadState::Uploaded { .. }
    ));
    let first = h.social.store().social_draft_uploads("d1").unwrap()[0].clone();
    // Times are whole milliseconds: let one go by.
    tokio::time::sleep(Duration::from_millis(5)).await;

    send_draft(&h, &draft);
    // Handed to the change, but too old to post.
    assert_eq!(outbox(&h)[0].uploads.len(), 1);
    assert_eq!(social.send_outbox(&h.account()).await.unwrap().sent, 1);
    assert_eq!(uploads(&h.provider), 2);
    let sent = &h.provider.messages(&group, &channel)[0].attachments;
    assert_eq!(sent.len(), 1);
    let postrinch_store::DraftUploadResult::Uploaded { attachment } = first.result else {
        panic!("{first:?}");
    };
    assert_ne!(serde_json::json!(sent[0].id.as_str()), attachment["id"]);
}
