//! A draft's files uploaded before Send: the post carries what is up, and
//! a discarded draft leaves nothing behind.

use postrinch_store::{
    ContentKind, DraftMedia, DraftUploadKept, DraftUploadResult, SocialDraftUpload,
};

use super::*;

/// A draft of Ada's to `place` carrying a file at `path`, saved.
fn with_file(world: &World, place: &str, path: &std::path::Path) -> (SocialDraft, DraftMedia) {
    let file = DraftMedia::File {
        path: path.to_owned(),
        mime: Some("image/png".into()),
    };
    let mut draft = world.draft(place, None, ContentKind::Chat, "a picture");
    draft.attachments = vec![file.clone()];
    let draft = world.commands.save_social_draft(&draft).unwrap();
    (draft, file)
}

fn up(draft: &SocialDraft, media: &DraftMedia, place: &str, id: &str) -> SocialDraftUpload {
    SocialDraftUpload {
        account: ADA.into(),
        draft: draft.id.clone(),
        media: media.clone(),
        place: Some(place.into()),
        at: 5,
        result: DraftUploadResult::Uploaded {
            attachment: json!({ "id": id }),
        },
    }
}

#[test]
fn sending_a_draft_carries_its_files_uploaded_for_its_place() {
    let world = world();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("picture.png");
    std::fs::write(&path, b"png").unwrap();
    let (draft, file) = with_file(&world, GENERAL, &path);
    world
        .store
        .social_draft_uploaded(&up(&draft, &file, GENERAL, "a1"))
        .unwrap();

    world.commands.send_social(&draft).unwrap();
    let outbox = world.commands.social_outbox(ADA).unwrap();
    assert_eq!(outbox.len(), 1);
    assert_eq!(outbox[0].client_id, draft.id);
    assert_eq!(outbox[0].uploads.len(), 1);
    assert_eq!(outbox[0].uploads[0].media, file);
    assert_eq!(outbox[0].uploads[0].attachment, json!({ "id": "a1" }));
    assert!(
        world
            .store
            .social_draft_uploads(&draft.id)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn an_upload_for_the_place_the_draft_left_is_not_carried() {
    let world = world();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("picture.png");
    std::fs::write(&path, b"png").unwrap();
    let (mut draft, file) = with_file(&world, NEWS, &path);
    let kept = world
        .store
        .social_draft_uploaded(&up(&draft, &file, NEWS, "a1"))
        .unwrap();
    assert_eq!(kept, DraftUploadKept::Draft);
    draft.place = Some(GENERAL.into());
    let draft = world.commands.save_social_draft(&draft).unwrap();
    world.commands.send_social(&draft).unwrap();
    let outbox = world.commands.social_outbox(ADA).unwrap();
    assert!(outbox[0].uploads.is_empty());
}

#[test]
fn a_file_taken_off_or_a_draft_discarded_leaves_no_upload_behind() {
    let world = world();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("picture.png");
    std::fs::write(&path, b"png").unwrap();
    let (mut draft, file) = with_file(&world, GENERAL, &path);
    let upload = up(&draft, &file, GENERAL, "a1");
    world.store.social_draft_uploaded(&upload).unwrap();

    // Saved without the file: its upload is forgotten.
    draft.attachments.clear();
    let draft = world.commands.save_social_draft(&draft).unwrap();
    assert!(
        world
            .store
            .social_draft_uploads(&draft.id)
            .unwrap()
            .is_empty()
    );

    let mut draft = draft;
    draft.attachments = vec![file];
    let draft = world.commands.save_social_draft(&draft).unwrap();
    world.store.social_draft_uploaded(&upload).unwrap();
    assert_eq!(
        world.store.social_draft_uploads(&draft.id).unwrap().len(),
        1
    );
    assert!(world.commands.remove_social_draft(&draft.id).unwrap());
    assert!(
        world
            .store
            .social_draft_uploads(&draft.id)
            .unwrap()
            .is_empty()
    );
}
