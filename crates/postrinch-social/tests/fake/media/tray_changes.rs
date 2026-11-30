//! A draft that changes while its files are uploaded: its place or account,
//! a file taken off and added again, Send, the account removed; and a file
//! its provider would not take.

use std::time::Duration;

use postrinch_ofscp::ofscp_core::LocalId;
use postrinch_ofscp_fake::FakeProvider;

use postrinch_social::{DraftUploadState, LiveEvent};
use postrinch_store::{DraftMedia, DraftUploadResult};
use tempfile::TempDir;
use tokio::time::timeout;

use super::tray::{draft_upload, going_up, keep_draft, send_draft, taken};
use super::{attached, bytes, file, uploads};
use crate::common::{Home, PASSWORD, channel_uri, home};
use crate::live::Told;

/// Ada's account, a channel `place` she writes in, and a picture of 256 KB.
struct World {
    h: Home,
    group: LocalId,
    channel: LocalId,
    place: String,
    picture: DraftMedia,
    _dir: TempDir,
}

async fn world() -> World {
    let h = home().await;
    let (_bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.add().await;
    let dir = tempfile::tempdir().unwrap();
    let path = file(dir.path(), "p.png", &bytes(7, 256 * 1024));
    World {
        h,
        group,
        channel,
        place,
        picture: attached(&path, "image/png"),
        _dir: dir,
    }
}

impl World {
    fn provider(&self) -> &FakeProvider {
        &self.h.provider
    }

    async fn upload(&self) {
        self.h
            .social
            .upload_draft_media(&self.h.account(), "d1", &self.picture)
            .await
            .unwrap();
    }

    /// Take the picture off, failing if that waits for its upload.
    async fn cancel_at_once(&self) -> bool {
        let account = self.h.account();
        let cancelling = self
            .h
            .social
            .cancel_draft_upload(&account, "d1", &self.picture);
        timeout(Duration::from_secs(1), cancelling)
            .await
            .expect("taking a file off does not wait for an upload")
            .unwrap()
    }
}

#[tokio::test]
async fn a_draft_moved_mid_upload_has_its_file_uploaded_for_the_new_place() {
    let w = world().await;
    let other = w.provider().create_channel(&w.group, "other");
    let other = channel_uri(w.provider(), &w.group, &other);
    w.h.social.sync(&w.h.account()).await.unwrap();
    keep_draft(&w.h, &w.place, "", vec![w.picture.clone()]);
    let mut told = Told::new(&w.h.social);
    w.provider().faults().slow_uploads(Some(64 * 1024));
    w.upload().await;
    going_up(&mut told).await;

    keep_draft(&w.h, &other, "", vec![w.picture.clone()]);
    // What goes up for the place it left is not how the draft's file stands.
    assert!(
        w.h.social
            .draft_uploads(&w.h.account(), "d1")
            .unwrap()
            .is_empty()
    );
    w.provider().faults().slow_uploads(None);
    w.upload().await;
    let state = draft_upload(&mut told).await;
    assert!(
        matches!(state, DraftUploadState::Uploaded { .. }),
        "{state:?}"
    );
    let kept = w.h.social.store().social_draft_uploads("d1").unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].place.as_ref(), Some(&other));
    assert_eq!(taken(w.provider()), 1);
}

#[tokio::test]
async fn a_draft_given_another_account_mid_upload_has_its_file_uploaded_as_that_one() {
    let w = world().await;
    let store = w.h.social.store();
    let bob = format!("bob@{}", w.provider().authority());
    let found = w.h.social.look_up(&bob).await.unwrap();
    w.h.social.add(&found, PASSWORD).await.unwrap();
    let mut draft = keep_draft(&w.h, &w.place, "", vec![w.picture.clone()]);
    let mut told = Told::new(&w.h.social);
    w.provider().faults().slow_uploads(Some(64 * 1024));
    w.upload().await;
    going_up(&mut told).await;

    draft.account = bob.clone();
    store.put_social_draft(&draft).unwrap();
    w.provider().faults().slow_uploads(None);
    w.h.social
        .upload_draft_media(&bob, "d1", &w.picture)
        .await
        .unwrap();
    draft_upload(&mut told).await;
    assert!(w.h.social.uploads(&w.h.account()).unwrap().is_empty());
    let kept = store.social_draft_uploads("d1").unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].account, bob);
    assert_eq!(taken(w.provider()), 1);
    // Ada's composer taking it off leaves Bob's.
    assert!(!w.cancel_at_once().await);
    assert_eq!(store.social_draft_uploads("d1").unwrap().len(), 1);
}

#[tokio::test]
async fn a_file_taken_off_and_added_again_at_once_is_uploaded_again() {
    let w = world().await;
    let account = w.h.account();
    keep_draft(&w.h, &w.place, "", vec![w.picture.clone()]);
    let mut told = Told::new(&w.h.social);
    w.upload().await;
    draft_upload(&mut told).await;
    // With its upload kept, and (the odd rounds) still going up.
    for round in 1..=20 {
        if round % 2 == 1 {
            w.provider().faults().slow_uploads(Some(64 * 1024));
            assert!(w.cancel_at_once().await);
            w.upload().await;
            going_up(&mut told).await;
            w.provider().faults().slow_uploads(None);
        }
        // Asked for in this order, neither waiting for the other.
        let (off, on) = tokio::join!(
            w.h.social.cancel_draft_upload(&account, "d1", &w.picture),
            w.h.social.upload_draft_media(&account, "d1", &w.picture),
        );
        assert!(off.unwrap());
        on.unwrap();
        let state = draft_upload(&mut told).await;
        assert!(
            matches!(state, DraftUploadState::Uploaded { .. }),
            "{state:?}"
        );
        let kept = w.h.social.store().social_draft_uploads("d1").unwrap();
        assert_eq!(kept.len(), 1, "round {round}");
        assert_eq!(taken(w.provider()), round + 1);
    }
}

#[tokio::test]
async fn taking_a_file_off_after_send_leaves_the_upload_the_post_waits_for() {
    let w = world().await;
    let draft = keep_draft(&w.h, &w.place, "a picture", vec![w.picture.clone()]);
    let mut told = Told::new(&w.h.social);
    w.provider().faults().slow_uploads(Some(128 * 1024));
    w.upload().await;
    going_up(&mut told).await;
    send_draft(&w.h, &draft);
    assert!(!w.cancel_at_once().await);
    w.h.social
        .cancel_draft_uploads(&w.h.account(), "d1")
        .await
        .unwrap();
    assert_eq!(w.h.social.uploads(&w.h.account()).unwrap().len(), 1);
    assert_eq!(
        w.h.social.send_outbox(&w.h.account()).await.unwrap().sent,
        1
    );
    assert_eq!(uploads(w.provider()), 1);
    let sent = &w.provider().messages(&w.group, &w.channel)[0];
    assert_eq!(sent.attachments.len(), 1);
}

#[tokio::test]
async fn taking_a_file_off_while_the_outbox_uploads_it_does_not_wait() {
    let w = world().await;
    let draft = keep_draft(&w.h, &w.place, "a picture", vec![w.picture.clone()]);
    let mut told = Told::new(&w.h.social);
    w.provider().faults().slow_uploads(Some(128 * 1024));
    send_draft(&w.h, &draft);
    let sending = tokio::spawn({
        let (social, account) = (w.h.social.clone(), w.h.account());
        async move { social.send_outbox(&account).await }
    });
    going_up(&mut told).await;
    assert!(!w.cancel_at_once().await);
    assert_eq!(sending.await.unwrap().unwrap().sent, 1);
    assert_eq!(uploads(w.provider()), 1);
}

#[tokio::test]
async fn a_file_over_the_providers_limit_is_refused_without_uploading_it() {
    let h = home().await;
    let (_bob, group, channel) = h.bob_with_group();
    let place = channel_uri(&h.provider, &group, &channel);
    h.provider.set_max_upload_bytes(1_000);
    h.add().await;
    let dir = tempfile::tempdir().unwrap();
    let picture = attached(&file(dir.path(), "p.png", &bytes(8, 1_001)), "image/png");
    keep_draft(&h, &place, "", vec![picture.clone()]);
    let mut told = Told::new(&h.social);
    h.social
        .upload_draft_media(&h.account(), "d1", &picture)
        .await
        .unwrap();
    let state = draft_upload(&mut told).await;
    let DraftUploadState::Failed { error, refused } = state else {
        panic!("{state:?}");
    };
    assert!(refused);
    assert!(error.contains("p.png is 1001 bytes, more than"), "{error}");
    assert_eq!(uploads(&h.provider), 0);
    let kept = h.social.store().social_draft_uploads("d1").unwrap();
    assert!(matches!(
        kept[0].result,
        DraftUploadResult::Failed { refused: true, .. }
    ));
}

#[tokio::test]
async fn removing_the_account_stops_its_drafts_uploads() {
    let w = world().await;
    keep_draft(&w.h, &w.place, "", vec![w.picture.clone()]);
    let mut told = Told::new(&w.h.social);
    w.provider().faults().slow_uploads(Some(64 * 1024));
    w.upload().await;
    going_up(&mut told).await;
    w.h.social.remove(&w.h.account()).await.unwrap();
    assert!(w.h.social.uploads(&w.h.account()).unwrap().is_empty());
    told.settle(Duration::from_millis(200)).await;
    assert!(
        !told
            .seen
            .iter()
            .any(|e| matches!(e, LiveEvent::DraftUpload(_)))
    );
    assert_eq!(taken(w.provider()), 0);
}
