use postrinch_commands::SocialPending;
use postrinch_store::{ContentKind, DraftMedia, SocialContent, SocialDraft};
use serde_json::{Value, json};

use super::*;
use crate::social_test_world::{ADA, GENERAL};

fn uploaded(id: &str, mime: &str) -> DraftMedia {
    DraftMedia::Uploaded {
        attachment: json!({ "id": id, "mime": mime, "url": format!("https://cdn.example/{id}"),
                            "size": 1024, "filename": format!("{id}.file") }),
    }
}

fn here(path: &str, mime: &str) -> DraftMedia {
    DraftMedia::File {
        path: path.into(),
        mime: Some(mime.into()),
    }
}

fn content(cover: Option<DraftMedia>) -> SocialContent {
    SocialContent {
        body: "![up](attachment:draft.0) and [here](attachment:draft.1), \
               ![theirs](attachment:att_9)"
            .into(),
        title: Some("Ladder filters".into()),
        tags: vec!["synths".into()],
        cover,
        attachments: vec![
            uploaded("att_1", "image/png"),
            here("/home/ada/notes.pdf", "application/pdf"),
        ],
    }
}

fn ids(object: &Value) -> Vec<&str> {
    let listed = object["attachments"].as_array().unwrap();
    listed.iter().map(|a| a["id"].as_str().unwrap()).collect()
}

#[test]
fn an_article_is_written_as_the_outbox_sends_it() {
    let mut object = json!({ "id": "d1", "title": "old", "tags": ["old"], "cover": "old" });
    write_content(
        &mut object,
        &content(Some(uploaded("cov", "image/jpeg"))),
        true,
    );
    // References to uploaded files name them; one still here keeps its
    // draft id; one not the draft's is left as it is.
    assert_eq!(
        object["content"],
        json!({ "mime": "text/markdown",
                "text": "![up](attachment:att_1) and [here](attachment:draft.1), \
                         ![theirs](attachment:att_9)" })
    );
    // The cover first.
    assert_eq!(ids(&object), ["cov", "att_1", "draft.1"]);
    assert_eq!(
        object["attachments"][2],
        json!({ "id": "draft.1", "mime": "application/pdf", "filename": "notes.pdf" })
    );
    assert_eq!(object["cover"], "cov");
    assert_eq!(object["title"], "Ladder filters");
    assert_eq!(object["tags"], json!(["synths"]));
}

#[test]
fn a_cover_still_here_or_also_attached_is_listed_once() {
    let mut object = json!({ "id": "d1" });
    write_content(
        &mut object,
        &content(Some(here("/home/ada/c.jpg", "image/jpeg"))),
        true,
    );
    assert_eq!(object["cover"], DRAFT_COVER);
    assert_eq!(ids(&object), [DRAFT_COVER, "att_1", "draft.1"]);

    let mut object = json!({ "id": "d1" });
    write_content(
        &mut object,
        &content(Some(uploaded("att_1", "image/png"))),
        true,
    );
    assert_eq!(ids(&object), ["att_1", "draft.1"]);
}

#[test]
fn a_memo_has_no_title_tags_or_cover() {
    let mut object = json!({ "id": "d1", "title": "old", "cover": "old" });
    write_content(
        &mut object,
        &content(Some(uploaded("cov", "image/jpeg"))),
        false,
    );
    assert_eq!(ids(&object), ["att_1", "draft.1"]);
    for name in ["title", "tags", "cover"] {
        assert!(object.get(name).is_none(), "{name}");
    }
}

#[test]
fn a_draft_is_its_message_unsent_with_its_files_still_here() {
    let c = content(Some(here("/home/ada/c.jpg", "image/jpeg")));
    let draft = SocialDraft {
        id: "d1".into(),
        account: ADA.into(),
        place: Some(GENERAL.into()),
        reply_to: None,
        updated: 1_700_000_000_000,
        kind: ContentKind::Article,
        title: c.title.clone(),
        body: c.body.clone(),
        tags: c.tags.clone(),
        cover: c.cover.clone(),
        attachments: c.attachments.clone(),
        edits: None,
        proposal: None,
    };
    let (item, files) = draft_item(&draft);
    let m = &item.message;
    assert!(!item.posted);
    assert_eq!(
        (m.kind.as_str(), m.place.as_str(), m.author.as_str()),
        ("article", GENERAL, ADA)
    );
    assert_eq!(m.created, 1_700_000_000_000);
    assert_eq!(m.message["title"], "Ladder filters");
    let here: Vec<(&str, &str)> = files
        .iter()
        .map(|(id, f)| (id.as_str(), f.name.as_str()))
        .collect();
    assert_eq!(here, [(DRAFT_COVER, "c.jpg"), ("draft.1", "notes.pdf")]);
}

#[test]
fn a_post_being_sent_says_what_its_change_does() {
    let mut message = crate::social_test_world::message(GENERAL, "m1", ADA, 1);
    message.kind = "memo".into();
    let mut item = SocialItem {
        message,
        posted: false,
        replies: 0,
        pending: None,
        apart: false,
        newest_unread_reply: None,
        quote: None,
    };
    // Its provider's, it is as it is.
    assert_eq!(as_sent(&item).0, item);
    item.pending = Some(SocialPending {
        client_id: "c1".into(),
        attempts: 0,
        error: None,
        refused: false,
        content: Some(content(None)),
    });
    let (sent, files) = as_sent(&item);
    assert_eq!(sent.message.message["content"]["mime"], "text/markdown");
    assert_eq!(ids(&sent.message.message), ["att_1", "draft.1"]);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].0, "draft.1");
}
