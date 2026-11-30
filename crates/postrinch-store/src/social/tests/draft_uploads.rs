//! A draft's files uploaded before Send: kept with the draft, handed to
//! its queued change, and forgotten with the file or the draft.

use std::time::Duration;

use serde_json::json;

use super::accounts::draft;
use super::*;

/// The draft `d1`'s one file.
fn picture() -> DraftMedia {
    draft(ADA, "d1", None).attachments[0].clone()
}

fn uploaded(media: &DraftMedia, place: Option<&str>, id: &str, at: i64) -> SocialDraftUpload {
    SocialDraftUpload {
        account: ADA.into(),
        draft: "d1".into(),
        media: media.clone(),
        place: place.map(str::to_owned),
        at,
        result: DraftUploadResult::Uploaded {
            attachment: json!({ "id": id }),
        },
    }
}

/// `d1` as a post of its files.
fn post_of(d: &SocialDraft) -> SocialChange {
    SocialChange::Post(SocialPost {
        kind: ContentKind::Chat,
        reply_to: None,
        content: SocialContent {
            body: d.body.clone(),
            attachments: d.attachments.clone(),
            ..SocialContent::default()
        },
    })
}

#[test]
fn an_upload_is_kept_with_its_draft_while_the_draft_carries_the_file() {
    let (_dir, store) = store();
    let mut d1 = draft(ADA, "d1", Some(GENERAL));
    store.put_social_draft(&d1).unwrap();
    let kept = store
        .social_draft_uploaded(&uploaded(&picture(), Some(GENERAL), "a1", 5))
        .unwrap();
    assert_eq!(kept, DraftUploadKept::Draft);
    let failed = SocialDraftUpload {
        result: DraftUploadResult::Failed {
            error: "no".into(),
            refused: true,
        },
        ..uploaded(&picture(), Some(GENERAL), "a1", 6)
    };
    // A later result replaces the earlier one.
    store.social_draft_uploaded(&failed).unwrap();
    assert_eq!(store.social_draft_uploads("d1").unwrap(), [failed]);

    // A file the draft does not carry is not kept.
    let other = DraftMedia::File {
        path: "/tmp/other.png".into(),
        mime: None,
    };
    let kept = store
        .social_draft_uploaded(&uploaded(&other, Some(GENERAL), "a2", 7))
        .unwrap();
    assert_eq!(kept, DraftUploadKept::Nowhere);
    assert_eq!(store.social_draft_uploads("d1").unwrap().len(), 1);

    // Keeping the draft without the file forgets its upload.
    d1.attachments.clear();
    store.put_social_draft(&d1).unwrap();
    assert!(store.social_draft_uploads("d1").unwrap().is_empty());
}

#[test]
fn an_upload_of_a_draft_that_is_gone_or_another_accounts_is_kept_nowhere() {
    let (_dir, store) = store();
    let kept = store
        .social_draft_uploaded(&uploaded(&picture(), None, "a1", 5))
        .unwrap();
    assert_eq!(kept, DraftUploadKept::Nowhere);
    store.put_social_draft(&draft(BOB, "d1", None)).unwrap();
    let kept = store
        .social_draft_uploaded(&uploaded(&picture(), None, "a1", 5))
        .unwrap();
    assert_eq!(kept, DraftUploadKept::Nowhere);
    assert!(store.social_draft_uploads("d1").unwrap().is_empty());
}

#[test]
fn sending_a_draft_hands_its_uploads_for_that_place_to_the_change() {
    let (_dir, store) = store();
    let mut d1 = draft(ADA, "d1", Some(GENERAL));
    let second = DraftMedia::File {
        path: "/tmp/second.png".into(),
        mime: None,
    };
    let third = DraftMedia::File {
        path: "/tmp/third.png".into(),
        mime: None,
    };
    d1.attachments.extend([second.clone(), third.clone()]);
    // `second` is uploaded while the draft goes elsewhere: its target is
    // wrong for where the draft is sent.
    d1.place = Some("elsewhere".into());
    store.put_social_draft(&d1).unwrap();
    let kept = store
        .social_draft_uploaded(&uploaded(&second, Some("elsewhere"), "a2", 5))
        .unwrap();
    assert_eq!(kept, DraftUploadKept::Draft);
    d1.place = Some(GENERAL.into());
    store.put_social_draft(&d1).unwrap();
    store
        .social_draft_uploaded(&uploaded(&picture(), Some(GENERAL), "a1", 5))
        .unwrap();
    let failed = SocialDraftUpload {
        result: DraftUploadResult::Failed {
            error: "for now".into(),
            refused: false,
        },
        ..uploaded(&third, Some(GENERAL), "a3", 5)
    };
    store.social_draft_uploaded(&failed).unwrap();

    let entry = store
        .queue_social_draft(ADA, "d1", Some(GENERAL), &post_of(&d1), 9)
        .unwrap();
    assert_eq!(entry.client_id, "d1");
    assert_eq!(
        entry.uploads,
        [UploadedFile {
            media: picture(),
            attachment: json!({ "id": "a1" }),
            at: 5,
        }]
    );
    assert_eq!(store.social_outbox(ADA).unwrap(), [entry]);
    assert_eq!(store.social_draft("d1").unwrap(), None);
    assert!(store.social_draft_uploads("d1").unwrap().is_empty());
}

#[test]
fn an_upload_finishing_after_its_draft_was_sent_goes_to_the_change() {
    let (_dir, store) = store();
    let d1 = draft(ADA, "d1", Some(GENERAL));
    store.put_social_draft(&d1).unwrap();
    store
        .queue_social_draft(ADA, "d1", Some(GENERAL), &post_of(&d1), 9)
        .unwrap();
    let kept = store
        .social_draft_uploaded(&uploaded(&picture(), Some(GENERAL), "a1", 12))
        .unwrap();
    assert_eq!(kept, DraftUploadKept::Change);
    let entry = store.social_change(ADA, "d1").unwrap().unwrap();
    assert_eq!(entry.uploaded_since(&picture(), 0).unwrap().at, 12);
    // The window's last save of the draft, late: still the change's.
    store.put_social_draft(&d1).unwrap();
    let late = store
        .social_draft_uploaded(&uploaded(&picture(), Some(GENERAL), "a1", 12))
        .unwrap();
    assert_eq!(late, DraftUploadKept::Change);
    assert!(store.social_draft_uploads("d1").unwrap().is_empty());
    // For another place, or a failure, it is not.
    let away = store
        .social_draft_uploaded(&uploaded(&picture(), Some("elsewhere"), "a2", 13))
        .unwrap();
    assert_eq!(away, DraftUploadKept::Nowhere);
    let failed = SocialDraftUpload {
        result: DraftUploadResult::Failed {
            error: "no".into(),
            refused: false,
        },
        ..uploaded(&picture(), Some(GENERAL), "a3", 14)
    };
    assert_eq!(
        store.social_draft_uploaded(&failed).unwrap(),
        DraftUploadKept::Nowhere
    );
    let entry = store.social_change(ADA, "d1").unwrap().unwrap();
    assert_eq!(entry.uploads.len(), 1);
    assert_eq!(entry.uploads[0].attachment, json!({ "id": "a1" }));
}

#[test]
fn removing_a_file_its_draft_or_its_account_forgets_the_uploads() {
    let (_dir, store) = store();
    store.put_social_account(&account(ADA)).unwrap();
    store
        .put_social_draft(&draft(ADA, "d1", Some(GENERAL)))
        .unwrap();
    let upload = uploaded(&picture(), Some(GENERAL), "a1", 5);
    store.social_draft_uploaded(&upload).unwrap();
    assert!(
        store
            .remove_social_draft_upload(ADA, "d1", &picture())
            .unwrap()
    );
    assert!(
        !store
            .remove_social_draft_upload(ADA, "d1", &picture())
            .unwrap()
    );

    store.social_draft_uploaded(&upload).unwrap();
    assert!(store.remove_social_draft("d1").unwrap());
    assert!(store.social_draft_uploads("d1").unwrap().is_empty());

    store
        .put_social_draft(&draft(ADA, "d1", Some(GENERAL)))
        .unwrap();
    store.social_draft_uploaded(&upload).unwrap();
    assert_eq!(store.remove_social_draft_uploads(ADA, "d1").unwrap(), 1);
    store.social_draft_uploaded(&upload).unwrap();
    store.remove_social_account(ADA).unwrap();
    assert!(store.social_draft_uploads("d1").unwrap().is_empty());
}

#[test]
fn a_drafts_pasted_picture_stays_kept_through_its_upload_and_send() {
    let (_dir, store) = store();
    let blob = store.put_social_kept_bytes(b"pasted").unwrap();
    let pasted = DraftMedia::Kept {
        blob: blob.clone(),
        name: "paste.png".into(),
        mime: Some("image/png".into()),
    };
    let mut d1 = draft(ADA, "d1", Some(GENERAL));
    d1.attachments = vec![pasted.clone()];
    store.put_social_draft(&d1).unwrap();
    store
        .social_draft_uploaded(&uploaded(&pasted, Some(GENERAL), "a1", 5))
        .unwrap();
    assert_eq!(store.collect_garbage(Duration::ZERO).unwrap(), 0);
    store
        .queue_social_draft(ADA, "d1", Some(GENERAL), &post_of(&d1), 9)
        .unwrap();
    assert_eq!(store.collect_garbage(Duration::ZERO).unwrap(), 0);
    assert!(store.social_kept_bytes(&blob).unwrap().is_some());
    store.remove_social_change(ADA, "d1").unwrap();
    assert_eq!(store.collect_garbage(Duration::ZERO).unwrap(), 1);
}

#[test]
fn an_upload_made_as_another_account_is_neither_sent_nor_kept_nor_removed() {
    let (_dir, store) = store();
    let adas = draft(ADA, "d1", Some(GENERAL));
    let upload = uploaded(&picture(), Some(GENERAL), "a1", 5);
    store.put_social_draft(&adas).unwrap();
    store.social_draft_uploaded(&upload).unwrap();
    assert!(
        !store
            .remove_social_draft_upload(BOB, "d1", &picture())
            .unwrap()
    );
    assert_eq!(store.remove_social_draft_uploads(BOB, "d1").unwrap(), 0);
    assert_eq!(store.social_draft_uploads("d1").unwrap().len(), 1);

    // Sent as Bob, it does not carry Ada's upload.
    let entry = store
        .queue_social_draft(BOB, "d1", Some(GENERAL), &post_of(&adas), 9)
        .unwrap();
    assert!(entry.uploads.is_empty());
    store.remove_social_change(BOB, "d1").unwrap();

    // Kept as Bob's, it forgets Ada's.
    store.put_social_draft(&adas).unwrap();
    store.social_draft_uploaded(&upload).unwrap();
    store
        .put_social_draft(&draft(BOB, "d1", Some(GENERAL)))
        .unwrap();
    assert!(store.social_draft_uploads("d1").unwrap().is_empty());
}

#[test]
fn an_upload_for_a_place_its_draft_left_is_kept_nowhere() {
    let (_dir, store) = store();
    store
        .put_social_draft(&draft(ADA, "d1", Some(GENERAL)))
        .unwrap();
    let kept = store
        .social_draft_uploaded(&uploaded(&picture(), Some("elsewhere"), "a1", 5))
        .unwrap();
    assert_eq!(kept, DraftUploadKept::Nowhere);
    assert!(store.social_draft_uploads("d1").unwrap().is_empty());
}
