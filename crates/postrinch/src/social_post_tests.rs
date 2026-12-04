use postrinch_render::social::{Piece, Post};
use serde_json::{Value, json};

use super::*;
use crate::social_media::Kind;
use crate::social_test_world::{GENERAL, message};

const BOB: &str = "bob@a.example";

fn attachment(id: &str, mime: &str, name: &str) -> Value {
    json!({ "id": id, "mime": mime, "url": format!("https://cdn.example/{id}"),
            "size": 1024, "filename": name })
}

/// An article by Bob in #general with `fields` added to its object.
fn article(fields: Value) -> SocialItem {
    let mut m = message(GENERAL, "a1", BOB, 1_700_000_000_000);
    m.kind = "article".into();
    m.message["type"] = json!("article");
    for (name, value) in fields.as_object().unwrap() {
        m.message[name] = value.clone();
    }
    SocialItem {
        message: m,
        posted: true,
        replies: 0,
        pending: None,
        apart: false,
        newest_unread_reply: None,
        quote: None,
    }
}

/// `text` as the window shows what someone wrote: isolated.
fn shown_as(text: &str) -> String {
    postrinch_model::name_for_window(text)
}

fn html(s: &str) -> Piece {
    Piece::Html(s.into())
}

fn cut(id: &str, caption: &str) -> Piece {
    Piece::Attachment {
        id: id.into(),
        caption: caption.into(),
    }
}

fn shown(item: &SocialItem, post: Post) -> ShownPost {
    let media = media_by_id(item, &[]);
    ShownPost::of(item, post, "Home group › # general".into(), &media).unwrap()
}

fn names(media: &[Media]) -> Vec<&str> {
    media.iter().map(|m| m.name.as_str()).collect()
}

#[test]
fn an_attachment_the_body_shows_is_its_file_and_an_unknown_one_its_caption() {
    let item = article(json!({
        "title": "Ladder filters",
        "attachments": [attachment("pic", "image/png", "stage.png"),
                        attachment("vid", "video/mp4", "sweep.mp4"),
                        attachment("doc", "application/pdf", "notes.pdf")],
    }));
    let post = Post {
        pieces: vec![
            html("<p>Before.</p>"),
            cut("pic", "The <stage>"),
            cut("vid", ""),
            cut("lost", "Gone & away"),
        ],
        placed: vec!["pic".into(), "vid".into(), "doc".into()],
        words: 1,
        ..Post::default()
    };
    let out = shown(&item, post);
    let [
        PostPiece::Html(before),
        PostPiece::Media {
            media: pic,
            caption,
        },
        PostPiece::Media { media: vid, .. },
        PostPiece::Html(lost),
    ] = &out.body[..]
    else {
        panic!("{:?}", out.body);
    };
    assert_eq!(before, "<p>Before.</p>");
    assert_eq!((pic.kind, pic.name.as_str()), (Kind::Picture, "stage.png"));
    assert_eq!(caption, &shown_as("The <stage>"));
    assert_eq!((vid.kind, vid.name.as_str()), (Kind::Video, "sweep.mp4"));
    // An id it has not: its caption, escaped, and nothing to fetch.
    assert_eq!(lost, "<p>Gone &amp; away</p>");
    // Placed (the notes as a link), nothing is left for after the body.
    assert!(out.after.is_empty());
    // A link in the body opens any of its files.
    assert_eq!(out.file("doc").map(|m| m.name.as_str()), Some("notes.pdf"));
    assert!(out.file("lost").is_none());
    assert_eq!(names(&out.pictures()), ["stage.png"]);
}

#[test]
fn what_the_body_does_not_place_follows_it_in_order_the_cover_apart() {
    let item = article(json!({
        "title": "Ladder filters",
        "cover": "cov",
        "attachments": [attachment("cov", "image/jpeg", "cover.jpg"),
                        attachment("b", "image/png", "b.png"),
                        attachment("pic", "image/png", "stage.png"),
                        attachment("a", "application/pdf", "a.pdf"),
                        attachment("b", "image/png", "again.png")],
    }));
    let post = Post {
        pieces: vec![cut("pic", "")],
        placed: vec!["pic".into()],
        ..Post::default()
    };
    let out = shown(&item, post);
    assert_eq!(
        out.cover.as_ref().map(|c| c.name.as_str()),
        Some("cover.jpg")
    );
    // Each once, in the order of its attachments.
    assert_eq!(names(&out.after), ["b.png", "a.pdf"]);
    assert_eq!(
        names(&out.pictures()),
        ["cover.jpg", "stage.png", "b.png"],
        "full size steps through them as shown"
    );
}

#[test]
fn an_article_without_a_title_takes_its_bodys_heading() {
    let post = |title: Option<&str>| Post {
        title: title.map(Into::into),
        words: 500,
        ..Post::default()
    };
    let untitled = shown(
        &article(json!({ "title": "  " })),
        post(Some("From the body")),
    );
    assert_eq!(untitled.title, Some(shown_as("From the body")));
    assert_eq!(untitled.minutes, 3);
    let titled = shown(&article(json!({ "title": "Its own" })), post(None));
    assert_eq!(titled.title, Some(shown_as("Its own")));
    assert_eq!(shown(&article(json!({})), post(None)).title, None);
}

#[test]
fn an_article_has_its_fields_and_a_memo_none() {
    let fields = json!({
        "title": "Ladder\u{202e} filters",
        "summary": " Part three. ",
        "tags": ["#synths", "Synths", " diy ", "#", 4],
        "cover": "cov",
        "attachments": [attachment("cov", "image/jpeg", "cover.jpg")],
    });
    let out = shown(&article(fields.clone()), Post::default());
    assert_eq!(out.kind, PostKind::Article);
    assert_eq!(out.author, BOB);
    assert_eq!(out.created, Some(1_700_000_000_000));
    assert_eq!(out.place, "Home group › # general");
    // What a stranger wrote is shown as a window shows a name.
    assert_eq!(out.title, Some(shown_as("Ladder\u{202e} filters")));
    assert_eq!(out.summary, Some(shown_as("Part three.")));
    assert_eq!(out.tags, [shown_as("synths"), shown_as("diy")]);
    assert_eq!(out.minutes, 1);

    let mut memo = article(fields);
    memo.message.kind = "memo".into();
    let out = shown(&memo, Post::default());
    assert_eq!(out.kind, PostKind::Memo);
    assert_eq!((out.title, out.summary), (None, None));
    assert!(out.tags.is_empty() && out.cover.is_none());
    // A memo's every file is shown, the one named a cover too.
    assert_eq!(names(&out.after), ["cover.jpg"]);
}

#[test]
fn what_is_not_a_post_or_is_deleted_is_not_shown_and_a_draft_has_no_time() {
    let mut item = article(json!({}));
    item.message.kind = "message".into();
    assert!(ShownPost::of(&item, Post::default(), String::new(), &[]).is_none());
    let mut item = article(json!({}));
    item.message.deleted = true;
    assert!(ShownPost::of(&item, Post::default(), String::new(), &[]).is_none());
    let mut item = article(json!({}));
    item.posted = false;
    assert_eq!(shown(&item, Post::default()).created, None);
}

#[test]
fn a_file_still_here_is_shown_from_this_computer_by_its_id() {
    let item = article(json!({
        "attachments": [attachment("up", "image/png", "up.png"),
                        { "id": "draft.0", "mime": "image/png", "filename": "here.png" },
                        { "id": "draft.1", "mime": "image/png" }],
    }));
    let here = crate::social_media::draft(
        BOB,
        "c1",
        &postrinch_store::DraftMedia::File {
            path: "/home/bob/here.png".into(),
            mime: Some("image/png".into()),
        },
    )
    .unwrap();
    let media = media_by_id(&item, &[("draft.0".into(), here.clone())]);
    let ids: Vec<&str> = media.iter().map(|(id, _)| id.as_str()).collect();
    // One neither its provider's nor here is left out.
    assert_eq!(ids, ["up", "draft.0"]);
    assert_eq!(media[1].1, here);
}
