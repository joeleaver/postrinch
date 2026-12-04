use postrinch_store::{ContentKind, DraftMedia, SocialContent};
use serde_json::json;

use super::*;
use crate::social_test_world::{ADA, GENERAL, HELP, World, message, to, world};

const BODY: &str = "Intro.\n\n![The sweep](attachment:p1)\n\nMore.";

/// Ada's article in #general, with a cover, a picture its body places and
/// a file after it.
fn article(w: &World) -> SocialItem {
    let mut m = message(GENERAL, "a1", ADA, 1_000);
    m.kind = "article".into();
    let file = |id: &str, mime: &str| json!({ "id": id, "mime": mime, "filename": format!("{id}.bin"), "size": 10 });
    m.message = json!({
        "id": "a1",
        "type": "article",
        "title": "Ladders",
        "tags": ["dsp"],
        "cover": "c1",
        "attachments": [file("c1", "image/png"), file("p1", "image/png"), file("f1", "audio/flac")],
        "content": { "mime": "text/markdown", "text": BODY },
    });
    w.store.put_social_message(&m, "Ladders").unwrap();
    item(w, "a1")
}

/// Message `id` of #general, as the stream has it.
fn item(w: &World, id: &str) -> SocialItem {
    let page = w
        .commands
        .social_place_page(ADA, GENERAL, None, 10)
        .unwrap();
    page.items.into_iter().find(|i| i.message.id == id).unwrap()
}

/// The ids of uploaded files, in order.
fn ids(media: &[DraftMedia]) -> Vec<String> {
    media
        .iter()
        .map(|m| match m {
            DraftMedia::Uploaded { attachment } => attachment["id"].as_str().unwrap().to_owned(),
            other => panic!("not up already: {other:?}"),
        })
        .collect()
}

#[test]
fn a_post_opens_to_edit_with_its_files_named_by_place_and_its_cover_apart() {
    let w = world();
    let (kind, content) = edit_content(&article(&w)).unwrap();
    assert_eq!(kind, ContentKind::Article);
    assert_eq!(content.title.as_deref(), Some("Ladders"));
    assert_eq!(content.tags, vec!["dsp".to_owned()]);
    assert_eq!(ids(content.cover.as_slice()), vec!["c1"]);
    assert_eq!(ids(&content.attachments), vec!["p1", "f1"]);
    assert_eq!(
        content.body,
        "Intro.\n\n![The sweep](attachment:draft.0)\n\nMore."
    );
    // A chat message is no post to open so.
    let chat = item(&w, &w.put("m1", ADA, 2_000).id);
    assert_eq!(edit_content(&chat), None);
}

#[test]
fn editing_a_post_keeps_its_kind_and_place_and_its_changes_apart_from_drafts() {
    let w = world();
    let state = w.window();
    let post = article(&w);
    state.edit_social(w.c, &post);
    let writer = state.social.writer;
    assert!(writer.open.get() && writer.is_editing());
    assert_eq!(writer.kind.get(), ContentKind::Article);
    assert_eq!(writer.to.get(), Some(to(GENERAL).place));
    assert_eq!(writer.title.get(), "Ladders");
    // Kind and place are fixed.
    writer.set_kind(ContentKind::Memo);
    writer.choose(to(HELP).place);
    assert_eq!(writer.kind.get(), ContentKind::Article);
    assert_eq!(writer.to.get(), Some(to(GENERAL).place));
    // Changes are kept in the store, as the post's, not as a new post.
    writer.typed_title("Ladders, again".into());
    writer.save();
    let kept = w.drafts();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].edits.as_deref(), Some("a1"));
    assert_eq!(kept[0].title.as_deref(), Some("Ladders, again"));
    assert!(!crate::social_drafts::is_listed(&kept[0]));
    assert!(writer.saved.get().is_some());
}

#[test]
fn save_sends_the_changes_as_an_edit_of_the_post() {
    let w = world();
    let state = w.window();
    state.edit_social(w.c, &article(&w));
    let writer = state.social.writer;
    writer.typed_title("Ladders, again".into());
    writer.add_tag("rust");
    state.publish_post();
    assert_eq!(writer.error.get(), None);
    assert!(!writer.open.get());
    let page = w
        .commands
        .social_place_page(ADA, GENERAL, None, 10)
        .unwrap();
    assert_eq!(page.items.len(), 1, "an edit, not a new post");
    let pending = page.items[0].pending.clone().expect("the edit is queued");
    let content: SocialContent = pending.content.expect("it changes the content");
    assert_eq!(content.title.as_deref(), Some("Ladders, again"));
    assert_eq!(content.tags, vec!["dsp".to_owned(), "rust".to_owned()]);
    assert_eq!(
        content.body,
        "Intro.\n\n![The sweep](attachment:draft.0)\n\nMore."
    );
    assert_eq!(ids(content.cover.as_slice()), vec!["c1"]);
    assert_eq!(ids(&content.attachments), vec!["p1", "f1"]);
    assert!(w.drafts().is_empty());
}

#[test]
fn changes_kept_come_back_until_discarded() {
    let w = world();
    let state = w.window();
    let post = article(&w);
    state.edit_social(w.c, &post);
    let writer = state.social.writer;
    writer.typed_title("Half changed".into());
    writer.close();
    assert!(!writer.open.get());
    state.edit_social(w.c, &post);
    assert_eq!(writer.title.get(), "Half changed");
    assert!(writer.saved.get().is_some());
    // Discard changes: it is as published again, and nothing was sent.
    writer.discarding.set(true);
    writer.discard();
    assert!(!writer.open.get());
    assert!(item(&w, "a1").pending.is_none());
    assert!(w.drafts().is_empty(), "the changes went");
    state.edit_social(w.c, &post);
    assert_eq!(writer.title.get(), "Ladders");
    assert_eq!(writer.saved.get(), None);
}

#[test]
fn changes_kept_survive_the_window_and_save_sends_one_edit() {
    let w = world();
    let post = article(&w);
    {
        let state = w.window();
        state.edit_social(w.c, &post);
        let writer = state.social.writer;
        writer.typed_title("Kept over a restart".into());
        writer.close();
    }
    // A window anew, over the same store.
    let state = w.window();
    let writer = state.social.writer;
    state.edit_social(w.c, &post);
    assert!(writer.open.get() && writer.is_editing());
    assert_eq!(writer.title.get(), "Kept over a restart");
    assert!(
        writer.saved.get().is_some(),
        "the bar says when they were kept"
    );
    state.publish_post();
    assert_eq!(writer.error.get(), None);
    let page = w
        .commands
        .social_place_page(ADA, GENERAL, None, 10)
        .unwrap();
    assert_eq!(page.items.len(), 1, "an edit, not a new post");
    let pending = page.items[0].pending.clone().expect("one edit queued");
    let content = pending.content.expect("it changes the content");
    assert_eq!(content.title.as_deref(), Some("Kept over a restart"));
    assert_eq!(w.store.social_outbox(ADA).unwrap().len(), 1);
    assert!(w.drafts().is_empty());
}

#[test]
fn a_memo_is_edited_as_plain_text_with_its_pictures() {
    let w = world();
    let mut m = message(GENERAL, "m2", ADA, 1_000);
    m.kind = "memo".into();
    m.message = json!({
        "id": "m2",
        "type": "memo",
        "attachments": [{ "id": "p1", "mime": "image/png" }],
        "content": { "mime": "text/plain", "text": "Meetup ![not a ref](attachment:p1)" },
    });
    w.store.put_social_message(&m, "Meetup").unwrap();
    let (kind, content) = edit_content(&item(&w, "m2")).unwrap();
    assert_eq!(kind, ContentKind::Memo);
    // A memo's text is not Markdown: nothing in it is renamed.
    assert_eq!(content.body, "Meetup ![not a ref](attachment:p1)");
    assert_eq!(ids(&content.attachments), vec!["p1"]);
    assert_eq!(content.cover, None);
    assert_eq!(content.title, None);
}

#[test]
fn edit_again_on_the_post_being_edited_brings_back_the_latest_changes_once() {
    let w = world();
    let state = w.window();
    let post = article(&w);
    state.edit_social(w.c, &post);
    let writer = state.social.writer;
    writer.typed_title("Kept".into());
    writer.save();
    // Typed since, not kept yet.
    writer.typed_title("Kept, and more".into());
    state.edit_social(w.c, &post);
    assert!(writer.open.get() && writer.is_editing());
    assert_eq!(writer.title.get(), "Kept, and more");
    let kept = w.drafts();
    assert_eq!(kept.len(), 1, "one draft of changes, not two: {kept:?}");
    assert_eq!(kept[0].title.as_deref(), Some("Kept, and more"));
}

/// Ada's article `a1`, deleted as sync hears of it: the changes kept for
/// it go.
fn delete_article(w: &World) {
    let mut m = w.store.social_message(ADA, GENERAL, "a1").unwrap().unwrap();
    m.deleted = true;
    w.store.put_social_message(&m, "").unwrap();
}

#[test]
fn a_post_deleted_while_edited_leaves_no_changes_behind_and_says_so() {
    // Kept as the person types, then deleted: the next keeping finds it
    // gone.
    let w = world();
    let state = w.window();
    state.edit_social(w.c, &article(&w));
    let writer = state.social.writer;
    writer.typed_title("Ladders, again".into());
    writer.save();
    assert_eq!(w.drafts().len(), 1);
    delete_article(&w);
    assert!(w.drafts().is_empty(), "sync takes the changes kept");
    writer.typed_title("Ladders, once more".into());
    writer.save();
    assert!(w.drafts().is_empty(), "{:?}", w.drafts());
    assert!(!writer.open.get(), "the editor closes");
    assert_eq!(writer.error.get(), None);
    let said = format!("{:?}", state.error.shown());
    assert!(said.contains("can no longer be edited"), "{said}");
}

#[test]
fn a_post_deleted_while_edited_is_not_brought_back_by_closing() {
    let w = world();
    let state = w.window();
    state.edit_social(w.c, &article(&w));
    let writer = state.social.writer;
    writer.typed_title("Typed, not kept yet".into());
    delete_article(&w);
    writer.close();
    assert!(w.drafts().is_empty(), "{:?}", w.drafts());
    assert!(!writer.open.get());
}

#[test]
fn a_post_whose_time_for_edits_ends_while_edited_keeps_what_was_typed_on_screen() {
    let w = world();
    let state = w.window();
    state.edit_social(w.c, &article(&w));
    let writer = state.social.writer;
    writer.typed_title("Ladders, again".into());
    writer.save();
    assert_eq!(w.drafts().len(), 1);
    // Its time for edits ends, by this computer's clock.
    let mut m = w.store.social_message(ADA, GENERAL, "a1").unwrap().unwrap();
    m.message["permissions"] = json!({ "editUntil": "2001-01-01T00:00:00Z" });
    w.store.put_social_message(&m, "Ladders").unwrap();
    writer.typed_body("Typed after.".into());
    writer.save();
    // The editor stays, with what was typed, and says why.
    assert!(writer.open.get(), "the editor stays open");
    assert_eq!(writer.title.get(), "Ladders, again");
    assert_eq!(writer.body.get(), "Typed after.");
    let ended = writer.ended.get().expect("it says so");
    assert!(ended.contains("time for edits is over"), "{ended}");
    assert!(ended.contains("can no longer be saved"), "{ended}");
    assert_eq!(writer.saved.get(), None);
    assert!(w.drafts().is_empty(), "the changes are kept no more");
    // Typing on keeps nothing, and Save sends nothing.
    writer.typed_body("Typed later still.".into());
    writer.save();
    state.publish_post();
    assert!(writer.open.get());
    assert!(w.drafts().is_empty(), "{:?}", w.drafts());
    assert!(
        w.store.social_outbox(ADA).unwrap().is_empty(),
        "no edit queued"
    );
    // Closing lets the changes go, and nothing comes back.
    writer.close();
    assert!(!writer.open.get());
    assert_eq!(writer.ended.get(), None);
    assert!(w.drafts().is_empty(), "{:?}", w.drafts());
}

#[test]
fn a_post_whose_time_for_edits_ends_stops_its_files_going_up() {
    use postrinch_social::{DraftFileUpload, DraftUploadState};
    let w = world();
    let state = w.window();
    state.edit_social(w.c, &article(&w));
    let writer = state.social.writer;
    writer.typed_title("Ladders, again".into());
    writer.save();
    let id = w.drafts()[0].id.clone();
    let upload = |draft: &str| DraftFileUpload {
        account: ADA.into(),
        draft: draft.into(),
        media: crate::social_test_world::file("a").media,
        state: DraftUploadState::Uploading { sent: 0, total: 0 },
    };
    writer.uploads.set(vec![upload(&id), upload("another")]);
    let mut m = w.store.social_message(ADA, GENERAL, "a1").unwrap().unwrap();
    m.message["permissions"] = json!({ "editUntil": "2001-01-01T00:00:00Z" });
    w.store.put_social_message(&m, "Ladders").unwrap();
    writer.typed_body("Typed after.".into());
    writer.save();
    assert!(writer.ended.get().is_some());
    let going: Vec<String> = writer.uploads.get().into_iter().map(|u| u.draft).collect();
    assert_eq!(going, ["another"], "only the edited post's files stop");
}
