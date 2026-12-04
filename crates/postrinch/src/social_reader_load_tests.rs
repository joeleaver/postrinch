use postrinch_store::{ContentKind, DraftMedia, SocialDraft, SocialMessage};
use serde_json::{Value, json};

use super::*;
use crate::social_post::PostPiece;
use crate::social_stream_load::place_label;
use crate::social_test_world::{ADA, GENERAL, World, message, world};
use crate::state::State;

const WHEN: i64 = 1_700_000_000_000;

fn attachment(id: &str, mime: &str, name: &str) -> Value {
    json!({ "id": id, "mime": mime, "url": format!("https://cdn.example/{id}"),
            "size": 1024, "filename": name })
}

fn at(id: &str) -> MessageAt {
    MessageAt {
        account: ADA.into(),
        place: GENERAL.into(),
        id: id.into(),
    }
}

/// Ada's article as her provider has it, once published.
fn published() -> SocialMessage {
    let mut m = message(GENERAL, "p1", ADA, WHEN);
    m.kind = "article".into();
    m.message = json!({
        "id": "p1",
        "type": "article",
        "author": ADA,
        "title": "Ladder filters",
        "tags": ["synths"],
        "cover": "cov",
        "content": { "mime": "text/markdown", "text":
            "Intro words here.\n\n![The stage](attachment:att_1)\n\nSee [the notes](attachment:att_2)." },
        "attachments": [attachment("cov", "image/jpeg", "cover.jpg"),
                        attachment("att_1", "image/png", "stage.png"),
                        attachment("att_2", "application/pdf", "notes.pdf"),
                        attachment("att_3", "video/mp4", "sweep.mp4")],
    });
    m
}

/// The draft it was, its files all uploaded.
fn draft() -> SocialDraft {
    let up = |a: Value| DraftMedia::Uploaded { attachment: a };
    SocialDraft {
        id: "p1".into(),
        account: ADA.into(),
        place: Some(GENERAL.into()),
        reply_to: None,
        updated: WHEN,
        kind: ContentKind::Article,
        title: Some("Ladder filters".into()),
        body: "Intro words here.\n\n![The stage](attachment:draft.0)\n\n\
               See [the notes](attachment:draft.1)."
            .into(),
        tags: vec!["synths".into()],
        cover: Some(up(attachment("cov", "image/jpeg", "cover.jpg"))),
        attachments: vec![
            up(attachment("att_1", "image/png", "stage.png")),
            up(attachment("att_2", "application/pdf", "notes.pdf")),
            up(attachment("att_3", "video/mp4", "sweep.mp4")),
        ],
        edits: None,
        proposal: None,
    }
}

fn keep(w: &World, m: &SocialMessage) {
    w.store.put_social_message(m, "text").unwrap();
}

#[test]
fn the_reader_shows_a_post_whole_with_its_replies() {
    let w = world();
    keep(&w, &published());
    let mut reply = message(GENERAL, "r1", "bob@a.example", WHEN + 1);
    reply.parent = Some("p1".into());
    keep(&w, &reply);
    let loaded = load(&w.commands, &at("p1")).unwrap().unwrap();
    assert_eq!(loaded.at, at("p1"));
    assert_eq!(loaded.root.message.id, "p1");
    let ids: Vec<&str> = loaded
        .replies
        .iter()
        .map(|r| r.message().id.as_str())
        .collect();
    assert_eq!(ids, ["r1"]);
    let post = loaded.post.unwrap();
    assert_eq!(
        post.title,
        Some(postrinch_model::name_for_window("Ladder filters"))
    );
    assert_eq!(post.place, place_label(&loaded.place));
    assert_eq!(post.cover.map(|c| c.name), Some("cover.jpg".into()));
    let [
        PostPiece::Html(intro),
        PostPiece::Media { media, caption },
        PostPiece::Html(link),
    ] = &post.body[..]
    else {
        panic!("{:?}", post.body);
    };
    assert_eq!(intro, "<p>Intro words here.</p>");
    assert_eq!(media.name, "stage.png");
    assert_eq!(caption, &postrinch_model::name_for_window("The stage"));
    assert!(link.contains(r#"href="attachment:att_2""#), "{link}");
    // The video the body doesn't place follows it.
    let after: Vec<&str> = post.after.iter().map(|m| m.name.as_str()).collect();
    assert_eq!(after, ["sweep.mp4"]);
}

#[test]
fn preview_shows_a_draft_as_the_reader_will_once_it_is_published() {
    let w = world();
    keep(&w, &published());
    let loaded = load(&w.commands, &at("p1")).unwrap().unwrap();
    let read = loaded.post.unwrap();
    let place = place_label(&loaded.place);
    let mut preview = preview_of(&w.commands, &draft(), place).unwrap().unwrap();
    // Not yet published, it has no time.
    assert_eq!(preview.created, None);
    preview.created = read.created;
    assert_eq!(preview, read);
}

#[test]
fn a_file_not_yet_uploaded_previews_from_this_computer() {
    let w = world();
    let mut draft = draft();
    draft.attachments[0] = DraftMedia::File {
        path: "/home/ada/stage.png".into(),
        mime: Some("image/png".into()),
    };
    let preview = preview_of(&w.commands, &draft, String::new())
        .unwrap()
        .unwrap();
    let PostPiece::Media { media, .. } = &preview.body[1] else {
        panic!("{:?}", preview.body);
    };
    assert_eq!(media.name, "stage.png");
    assert!(media.posted().is_none(), "shown from its bytes here");
}

#[test]
fn a_post_gone_or_not_a_post_loads_nothing_to_show() {
    let w = world();
    assert_eq!(load(&w.commands, &at("nope")).unwrap(), None);
    w.put("m1", ADA, WHEN);
    let loaded = load(&w.commands, &at("m1")).unwrap().unwrap();
    assert_eq!(loaded.post, None, "a chat message is not a post");
}

/// What the loader's answer for `id` does to a reader showing `open`,
/// holding what was loaded for `held` (`p1`'s, as if it were `held`'s).
fn answered(id: &str, open: &str, held: &str) -> (State, Option<LoadedPost>) {
    let w = world();
    keep(&w, &published());
    let state = State::new();
    let reader = state.social.reader;
    let mut loaded = load(&w.commands, &at("p1")).unwrap().unwrap();
    loaded.at = at(held);
    reader.open.set(Some(at(open)));
    reader.loaded.set(Some(loaded.clone()));
    let loading = state.error.start_unasked("load a post", "");
    answer(&w.commands, state, at(id), loading);
    (state, Some(loaded))
}

#[test]
fn a_post_whose_place_was_left_or_account_removed_is_gone() {
    let w = world();
    keep(&w, &published());
    assert!(load(&w.commands, &at("p1")).unwrap().is_some());
    w.store.remove_social_place(ADA, GENERAL).unwrap();
    assert_eq!(load(&w.commands, &at("p1")).unwrap(), None);
    let w = world();
    keep(&w, &published());
    w.store.remove_social_account(ADA).unwrap();
    assert_eq!(load(&w.commands, &at("p1")).unwrap(), None);
}

#[test]
fn a_post_whose_place_was_left_closes_the_reader() {
    let w = world();
    keep(&w, &published());
    let state = State::new();
    let reader = state.social.reader;
    reader.open.set(Some(at("p1")));
    reader.loaded.set(load(&w.commands, &at("p1")).unwrap());
    w.store.remove_social_place(ADA, GENERAL).unwrap();
    let loading = state.error.start_unasked("load a post", "");
    answer(&w.commands, state, at("p1"), loading);
    assert_eq!(reader.open.get(), None);
    assert_eq!(reader.loaded.get(), None);
}

#[test]
fn a_post_gone_meanwhile_closes_the_reader() {
    let (state, _) = answered("gone", "gone", "gone");
    assert_eq!(state.social.reader.open.get(), None);
    assert_eq!(state.social.reader.loaded.get(), None);
}

#[test]
fn a_post_gone_that_is_no_longer_open_leaves_the_one_open() {
    let (state, p1) = answered("gone", "p1", "p1");
    assert_eq!(state.social.reader.open.get(), Some(at("p1")));
    assert_eq!(state.social.reader.loaded.get(), p1);
    assert_eq!(state.social.reader.shown(), p1);
    // What was last loaded for it goes, the one open staying.
    let (state, _) = answered("gone", "p1", "gone");
    assert_eq!(state.social.reader.open.get(), Some(at("p1")));
    assert_eq!(state.social.reader.loaded.get(), None);
}

#[test]
fn a_post_loaded_is_shown() {
    let w = world();
    keep(&w, &published());
    let state = State::new();
    state.social.reader.open.set(Some(at("p1")));
    let loading = state.error.start_unasked("load a post", "");
    answer(&w.commands, state, at("p1"), loading);
    let shown = state.social.reader.shown().expect("loaded");
    assert_eq!(Some(shown), load(&w.commands, &at("p1")).unwrap());
}
