//! Changes to a post published already, kept as a draft while they are
//! made and sent as its edit, with their files uploaded meanwhile.

use postrinch_store::{
    ContentKind, DraftMedia, DraftUploadResult, SocialChange, SocialContent, SocialDraftUpload,
};

use super::*;
use crate::CommandError;

/// Ada's own article `a1` in #general.
fn article(world: &World) -> SocialMessage {
    let mut m = message(ADA, GENERAL, "a1", 2, ADA, "Intro.");
    m.kind = "article".into();
    m.message["type"] = json!("article");
    world.put(&m);
    m
}

fn content(body: &str) -> SocialContent {
    SocialContent {
        body: body.into(),
        ..SocialContent::default()
    }
}

#[test]
fn changes_to_a_post_are_kept_as_a_draft_found_by_the_post() {
    let world = world();
    article(&world);
    let started = world
        .commands
        .start_social_edit(ADA, GENERAL, "a1", content("Intro."))
        .unwrap();
    assert_eq!(started.edits.as_deref(), Some("a1"));
    assert_eq!(started.kind, ContentKind::Article);
    assert_eq!(started.place.as_deref(), Some(GENERAL));
    assert_ne!(started.id, "a1", "a draft of its own");
    assert_eq!(
        world
            .commands
            .social_edit_draft(ADA, GENERAL, "a1")
            .unwrap(),
        None
    );
    let mut changed = started.clone();
    changed.body = "Intro, changed.".into();
    let kept = world.commands.save_social_draft(&changed).unwrap();
    let found = world
        .commands
        .social_edit_draft(ADA, GENERAL, "a1")
        .unwrap();
    assert_eq!(found, Some(kept));
}

#[test]
fn only_ones_own_article_or_memo_is_changed_in_the_editor() {
    let world = world();
    world.bob(GENERAL, "bobs", 1, "Bob's");
    assert!(
        refused(
            world
                .commands
                .start_social_edit(ADA, GENERAL, "bobs", content("x"))
        )
        .contains("only what you wrote")
    );
    world.put(&message(ADA, GENERAL, "mine", 2, ADA, "chat"));
    assert!(
        refused(
            world
                .commands
                .start_social_edit(ADA, GENERAL, "mine", content("x"))
        )
        .contains("article or a memo")
    );
    // Kept changes answer nothing and stay where the post is.
    article(&world);
    let mut draft = world
        .commands
        .start_social_edit(ADA, GENERAL, "a1", content("x"))
        .unwrap();
    draft.place = None;
    assert!(refused(world.commands.save_social_draft(&draft)).contains("kept where it is"));
    // Nor are they sent as a post of their own.
    draft.place = Some(GENERAL.into());
    assert!(refused(world.commands.send_social(&draft)).contains("save them as its edit"));
}

#[test]
fn saving_sends_the_changes_as_an_edit_with_their_files_up_already() {
    let world = world();
    article(&world);
    let file = DraftMedia::Uploaded {
        attachment: json!({ "id": "p0" }),
    };
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sweep.png");
    std::fs::write(&path, b"png").unwrap();
    let picture = DraftMedia::File {
        path,
        mime: Some("image/png".into()),
    };
    let mut draft = world
        .commands
        .start_social_edit(ADA, GENERAL, "a1", content("Intro, changed."))
        .unwrap();
    draft.attachments = vec![file, picture.clone()];
    let draft = world.commands.save_social_draft(&draft).unwrap();
    world
        .store
        .social_draft_uploaded(&SocialDraftUpload {
            account: ADA.into(),
            draft: draft.id.clone(),
            media: picture.clone(),
            place: Some(GENERAL.into()),
            at: 5,
            result: DraftUploadResult::Uploaded {
                attachment: json!({ "id": "p1" }),
            },
        })
        .unwrap();

    let shown = world.commands.send_social_edit(&draft).unwrap();
    assert_eq!(shown.message.id, "a1");
    // Twice, as a double click would: queued once.
    world.commands.send_social_edit(&draft).unwrap();
    let outbox = world.commands.social_outbox(ADA).unwrap();
    assert_eq!(outbox.len(), 1);
    let entry = &outbox[0];
    assert_eq!(entry.client_id, draft.id);
    let SocialChange::Edit { message, content } = &entry.change else {
        panic!("an edit, not {:?}", entry.change);
    };
    assert_eq!(message, "a1");
    assert_eq!(content.body, "Intro, changed.");
    assert_eq!(entry.uploads.len(), 1, "the file up already goes with it");
    assert_eq!(entry.uploads[0].media, picture);
    assert_eq!(
        world
            .commands
            .social_edit_draft(ADA, GENERAL, "a1")
            .unwrap(),
        None
    );
    // A draft of something new is no edit.
    let new = world.draft(GENERAL, None, ContentKind::Memo, "new");
    assert!(refused(world.commands.send_social_edit(&new)).contains("no change to a post"));
}

#[test]
fn a_message_of_a_place_is_found_as_shown() {
    let world = world();
    world.bob(GENERAL, "bobs", 1, "Bob's");
    let found = world.commands.social_message(ADA, GENERAL, "bobs").unwrap();
    assert_eq!(found.map(|i| i.message.author), Some(BOB.to_owned()));
    assert!(
        world
            .commands
            .social_message(ADA, GENERAL, "none")
            .unwrap()
            .is_none()
    );
}

#[test]
fn changes_to_a_post_deleted_meanwhile_are_not_kept_again() {
    let world = world();
    let mut post = article(&world);
    let started = world
        .commands
        .start_social_edit(ADA, GENERAL, "a1", content("Intro."))
        .unwrap();
    let mut changed = started.clone();
    changed.body = "Intro, changed.".into();
    world.commands.save_social_draft(&changed).unwrap();
    // Deleted elsewhere: sync takes the changes kept for it.
    post.deleted = true;
    world.put(&post);
    assert!(world.commands.social_drafts().unwrap().is_empty());
    // The editor still holds them, and keeps them again: refused.
    changed.body = "Intro, changed more.".into();
    let refused = world.commands.save_social_draft(&changed).unwrap_err();
    assert!(
        matches!(refused, CommandError::NotEditable(_)),
        "{refused:?}"
    );
    assert!(world.commands.social_drafts().unwrap().is_empty());
}

#[test]
fn changes_kept_for_a_post_gone_from_this_computer_go_when_kept_again() {
    let world = world();
    article(&world);
    let started = world
        .commands
        .start_social_edit(ADA, GENERAL, "a1", content("Intro."))
        .unwrap();
    let kept = world.commands.save_social_draft(&started).unwrap();
    // Gone without sync taking the changes: they are dropped as kept again.
    world
        .store
        .remove_social_message(ADA, GENERAL, "a1")
        .unwrap();
    let refused = world.commands.save_social_draft(&kept).unwrap_err();
    assert!(
        matches!(refused, CommandError::NotEditable(_)),
        "{refused:?}"
    );
    assert!(world.commands.social_drafts().unwrap().is_empty());
}

#[test]
fn changes_to_a_post_whose_time_for_edits_is_over_go_and_are_not_kept_again() {
    let world = world();
    let mut post = article(&world);
    let started = world
        .commands
        .start_social_edit(ADA, GENERAL, "a1", content("Intro."))
        .unwrap();
    let mut changed = world.commands.save_social_draft(&started).unwrap();
    // Its time for edits ends while the editor is open.
    post.message["permissions"] = json!({ "editUntil": "2001-01-01T00:00:00Z" });
    world.put(&post);
    changed.body = "Intro, changed.".into();
    let refused = world.commands.save_social_draft(&changed).unwrap_err();
    assert!(matches!(refused, CommandError::EditsOver(_)), "{refused:?}");
    assert!(refused.to_string().contains("time for edits is over"));
    assert!(world.commands.social_drafts().unwrap().is_empty());
    // Nor are they kept on a later try, nor sent.
    assert!(matches!(
        world.commands.save_social_draft(&changed),
        Err(CommandError::EditsOver(_))
    ));
    assert!(world.commands.social_drafts().unwrap().is_empty());
    assert!(matches!(
        world.commands.send_social_edit(&changed),
        Err(CommandError::EditsOver(_))
    ));
}

/// The provider of #general, its clock `ahead_ms` ahead of this one's.
fn provider_ahead(world: &World, ahead_ms: i64) {
    let provider = postrinch_store::SocialProvider {
        domain: "groups.example".into(),
        discovery: serde_json::Value::Null,
        capabilities: serde_json::Value::Null,
        clock_offset_ms: ahead_ms,
    };
    world.store.put_social_provider(&provider).unwrap();
}

#[test]
fn the_time_for_edits_is_judged_by_the_providers_clock() {
    const MINUTE: i64 = 60_000;
    let world = world();
    let mut post = article(&world);
    let stamp = |ms: i64| jiff::Timestamp::from_millisecond(ms).unwrap().to_string();
    let now = jiff::Timestamp::now().as_millisecond();
    // Over five minutes ago here, but this computer's clock is ten minutes
    // fast: the provider still takes edits.
    post.message["permissions"] = json!({ "editUntil": stamp(now - 5 * MINUTE) });
    world.put(&post);
    provider_ahead(&world, -10 * MINUTE);
    assert_eq!(
        world.commands.social_clock_offset_ms(ADA, GENERAL),
        -10 * MINUTE
    );
    world
        .commands
        .start_social_edit(ADA, GENERAL, "a1", content("Intro."))
        .unwrap();
    // Five minutes ahead here, but the provider's clock is ten minutes
    // ahead of this one: its time for edits is over.
    post.message["permissions"] = json!({ "editUntil": stamp(now + 5 * MINUTE) });
    world.put(&post);
    provider_ahead(&world, 10 * MINUTE);
    assert!(matches!(
        world
            .commands
            .start_social_edit(ADA, GENERAL, "a1", content("Intro.")),
        Err(CommandError::EditsOver(_))
    ));
}
