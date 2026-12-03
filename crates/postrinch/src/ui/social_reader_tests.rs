//! Opening an article from a stream, in Social laid out in a window of its
//! own, off screen.

use postrinch_commands::SocialItem;
use postrinch_store::SocialMessage;
use rinch::testing::TestApp;
use serde_json::json;

use super::*;
use crate::social_stream::MessageAt;
use crate::social_stream_shown::Shown;
use crate::social_test_world::{ADA, GENERAL, World, message, world};
use crate::ui::social_test_window::stream;
use crate::ui::{
    social, social_media, social_message, social_post_card, social_reader_post, social_stream,
    social_thread,
};

const BOB: &str = "bob@a.example";
const WHEN: i64 = 1_700_000_000_000;

/// Bob's article in #general, as kept.
fn article() -> SocialMessage {
    let mut m = message(GENERAL, "a1", BOB, WHEN);
    m.kind = "article".into();
    m.message = json!({
        "id": "a1",
        "type": "article",
        "title": "Ladder filters",
        "summary": "Part three of the series.",
        "tags": ["synths"],
        "content": { "mime": "text/markdown", "text": "The ladder is **four** poles." },
    });
    m
}

fn item(message: SocialMessage) -> SocialItem {
    SocialItem {
        message,
        posted: true,
        replies: 1,
        pending: None,
        apart: false,
        newest_unread_reply: None,
    }
}

/// A window of Social showing the view of both channels, its stream
/// holding Bob's article.
fn window() -> (World, State, TestApp, MessageAt) {
    let w = world();
    let article = article();
    w.store.put_social_message(&article, "ladder").unwrap();
    let mut reply = message(GENERAL, "r1", ADA, WHEN + 60_000);
    reply.parent = Some("a1".into());
    reply.message["content"]["text"] = json!("Great write-up");
    w.store.put_social_message(&reply, "great").unwrap();

    let state = State::with(crate::appearance::Settings::default());
    let view = w.view();
    state.social.views.set(w.commands.social_views().unwrap());
    let places = w.commands.social_view_places(&view).unwrap();
    state.social.open.set(view.clone());
    state.social.places.set((view.clone(), places.clone()));
    let item = item(article);
    let shown = Shown {
        item: item.clone(),
        html: "<p>The ladder is <strong>four</strong> poles.</p>".into(),
        place: None,
        media: Vec::new(),
        answering: None,
    };
    let mut loaded = stream(state, vec![shown]);
    loaded.view = view;
    loaded.places = places;
    state.social.stream.loaded.set(Some(loaded));
    let mut app = TestApp::builder(move |__scope| {
        rsx! {
            div { style: "display: flex; height: 700px;",
                style { {crate::ui::panel::CSS} {social::CSS} {social_stream::CSS} {social_message::CSS} {social_media::CSS} }
                style { {CSS} {social_reader_post::CSS} {social_post_card::CSS} {social_thread::CSS} }
                style { ".panes { flex: 1; display: flex; min-width: 0; } .sidebar { width: 200px; flex: none; }" }
                {social::social(__scope, state)}
            }
        }
    })
    .size(1400, 700)
    .mount();
    app.settle();
    (w, state, app, MessageAt::of(&item))
}

fn shown(app: &TestApp, selector: &str) -> bool {
    app.query(selector).is_some() && app.bounds(selector).width > 0.0
}

#[test]
fn an_article_in_a_stream_is_a_card_that_opens_it_in_the_reader_beside() {
    let (w, state, mut app, at) = window();
    let card = app.text(".spcard");
    assert!(card.contains("Ladder filters"), "{card}");
    assert!(card.contains("Part three of the series."), "{card}");
    assert!(!shown(&app, ".spost-pane"));

    app.click_on(".spcard-open");
    app.settle();
    assert_eq!(state.social.reader.open.get(), Some(at.clone()));
    assert!(shown(&app, ".spost-pane"));
    assert!(app.text(".spost-pane").contains("Loading"));

    // What the loader answers with.
    let loaded = crate::social_reader_load::load(&w.commands, &at).unwrap();
    state.social.reader.loaded.set(loaded);
    app.settle();
    let pane = app.text(".spost-pane");
    assert!(!pane.contains("Loading"), "{pane}");
    assert!(app.text(".sthread-head").contains("Article"));
    assert!(app.text(".sthread-head").contains("general"));
    for said in [
        "Ladder filters",
        "four poles",
        "synths",
        "1 reply",
        "Great write-up",
    ] {
        assert!(pane.contains(said), "{said:?} in {pane}");
    }
    // Beside the stream, which stays.
    let stream = app.bounds(".sstream-scroll");
    let reader = app.bounds(".spost-pane");
    assert!(reader.x >= stream.x + stream.width - 1.0);

    // ✕ closes it.
    app.click_on(".spost-pane .sthread-close");
    app.settle();
    assert_eq!(state.social.reader.open.get(), None);
    assert!(!shown(&app, ".spost-pane"));
}

#[test]
fn opening_a_thread_closes_the_post() {
    let (_w, state, mut app, at) = window();
    state.open_social_post(at);
    app.settle();
    assert!(shown(&app, ".spost-pane"));
    state.open_social_thread(&item(article()));
    app.settle();
    assert_eq!(state.social.reader.open.get(), None);
    assert!(!shown(&app, ".spost-pane"));
}

#[test]
fn marking_the_post_read_leaves_its_reaction_picker_open() {
    let (w, state, mut app, at) = window();
    state.open_social_post(at.clone());
    let loaded = crate::social_reader_load::load(&w.commands, &at)
        .unwrap()
        .unwrap();
    assert!(loaded.root.message.unread);
    state.social.reader.loaded.set(Some(loaded.clone()));
    app.settle();
    app.click_on(".spost-react-add .smsg-react");
    app.settle();
    assert!(shown(&app, ".spost-picks"), "☺ opens the picker");
    // Shown, it is marked read, and loads again so.
    let mut read = loaded;
    read.root.message.unread = false;
    state.social.reader.loaded.set(Some(read));
    app.settle();
    assert!(shown(&app, ".spost-picks"), "still open");
}
