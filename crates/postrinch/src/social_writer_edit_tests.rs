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
    let draft = edit_draft(&article(&w)).unwrap();
    assert_eq!(draft.kind, ContentKind::Article);
    assert_eq!(draft.place.as_deref(), Some(GENERAL));
    assert_eq!(draft.title.as_deref(), Some("Ladders"));
    assert_eq!(draft.tags, vec!["dsp".to_owned()]);
    assert_eq!(ids(draft.cover.as_slice()), vec!["c1"]);
    assert_eq!(ids(&draft.attachments), vec!["p1", "f1"]);
    assert_eq!(
        draft.body,
        "Intro.\n\n![The sweep](attachment:draft.0)\n\nMore."
    );
    // A chat message is no post to open so.
    let chat = item(&w, &w.put("m1", ADA, 2_000).id);
    assert_eq!(edit_draft(&chat), None);
}

#[test]
fn editing_a_post_keeps_its_kind_and_place_and_keeps_no_draft() {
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
    // Changes are kept for the window, not as a draft.
    writer.typed_title("Ladders, again".into());
    writer.save();
    assert!(w.drafts().is_empty());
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
    state.edit_social(w.c, &post);
    assert_eq!(writer.title.get(), "Ladders");
    assert_eq!(writer.saved.get(), None);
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
    let draft = edit_draft(&item(&w, "m2")).unwrap();
    assert_eq!(draft.kind, ContentKind::Memo);
    // A memo's text is not Markdown: nothing in it is renamed.
    assert_eq!(draft.body, "Meetup ![not a ref](attachment:p1)");
    assert_eq!(ids(&draft.attachments), vec!["p1"]);
    assert_eq!(draft.cover, None);
    assert_eq!(draft.title, None);
}
