//! The article and memo editor laid out in Social's pane, in a window of
//! its own, off screen.

use rinch::testing::TestApp;

use super::*;
use crate::social_test_world::{World, world};
use crate::ui::{
    social, social_head, social_reader_post, social_writer_article, social_writer_bar,
    social_writer_memo, social_writer_preview,
};

/// A window showing the view of both channels, its places loaded.
fn window() -> (World, State, TestApp) {
    let w = world();
    let state = State::with(crate::appearance::Settings::default());
    let view = w.view();
    state.social.views.set(w.commands.social_views().unwrap());
    let places = w.commands.social_view_places(&view).unwrap();
    state.social.open.set(view.clone());
    state.social.places.set((view, places));
    state
        .social
        .writer
        .places
        .set(w.commands.social_places().unwrap());
    let mut app = TestApp::builder(move |__scope| {
        rsx! {
            div { style: "display: flex; height: 700px;",
                style { {crate::ui::panel::CSS} {social::CSS} {social_head::CSS} }
                style { {CSS} {social_writer_bar::CSS} {social_writer_article::CSS} {social_writer_memo::CSS} }
                style { {social_writer_preview::CSS} {social_reader_post::CSS} }
                style { ".panes { flex: 1; display: flex; min-width: 0; } .sidebar { width: 200px; flex: none; }" }
                {social::social(__scope, state)}
            }
        }
    })
    .size(1400, 700)
    .mount();
    app.settle();
    (w, state, app)
}

fn shown(app: &TestApp, selector: &str) -> bool {
    app.query(selector).is_some() && app.bounds(selector).width > 0.0
}

#[test]
fn new_post_opens_the_editor_in_the_pane_with_publish_rightmost() {
    let (_w, _state, mut app) = window();
    assert!(app.text(".social-head").contains("New post"));
    assert!(!shown(&app, ".swr"));
    app.click_on(".social-head-row .social-ghost");
    app.settle();
    assert!(shown(&app, ".swr-bar") && shown(&app, ".swr-article"));
    assert!(!shown(&app, ".social-head"), "the editor has the pane");
    assert!(app.text(".swr-to").contains("general"));
    let publish = app.bounds(".swr-bar .social-btn.filled");
    let discard = app.bounds(".swr-bar .social-btn");
    assert!(publish.x > discard.x, "Publish is rightmost");
    assert!(app.text(".swr-foot").contains("Written as Markdown"));
    assert!(app.text(".swr-foot").contains("0 words"));
}

#[test]
fn a_memo_has_its_text_and_tray_and_discard_asks_first() {
    let (w, state, mut app) = window();
    state.new_post();
    let writer = state.social.writer;
    writer.typed_body("kept until discarded".into());
    writer.save();
    app.settle();
    writer.set_kind(postrinch_store::ContentKind::Memo);
    app.settle();
    assert!(shown(&app, ".swr-memo") && !shown(&app, ".swr-article"));
    assert!(app.text(".swr-foot").contains("A memo is a short post"));
    // Discard asks in the bar, and Keep writing keeps it.
    app.click_on(".swr-bar > div:last-child .social-btn");
    app.settle();
    assert!(shown(&app, ".swr-ask"));
    assert!(app.text(".swr-ask").contains("Discard this draft?"));
    app.click_on(".swr-ask .social-btn");
    app.settle();
    assert!(!shown(&app, ".swr-ask") && shown(&app, ".swr"));
    writer.discarding.set(true);
    app.settle();
    app.click_on(".swr-ask .social-btn.danger");
    app.settle();
    assert!(!shown(&app, ".swr"));
    assert!(w.drafts().is_empty());
}

#[test]
fn a_reopened_drafts_file_shows_its_size_once_it_is_looked_at() {
    let (_w, state, mut app) = window();
    state.new_post();
    let writer = state.social.writer;
    writer.set_kind(postrinch_store::ContentKind::Memo);
    let item = crate::social_compose::TrayItem {
        n: crate::social_writer::tile_number(),
        ..crate::social_test_world::file("take.mp4")
    };
    let n = item.n;
    writer.files.set(vec![item]);
    app.settle();
    assert!(!app.text(".swr-memo .satt-lbl").contains("KB"));
    writer.looked(vec![(n, (Some(4096), None))]);
    app.settle();
    assert!(
        app.text(".swr-memo .satt-lbl").contains("4 KB"),
        "{}",
        app.text(".swr-memo .satt-lbl")
    );
}

#[test]
fn preview_shows_the_post_as_readers_will_and_back_to_editing_returns() {
    let (_w, state, mut app) = window();
    state.new_post();
    let writer = state.social.writer;
    writer.typed_title("Ladder filters".into());
    writer.typed_body("The ladder is **four** poles.".into());
    app.settle();
    // Preview sits between Discard and Publish.
    let bar = app.text(".swr-bar");
    let (discard, preview, publish) = (
        bar.find("Discard").unwrap(),
        bar.find("Preview").unwrap(),
        bar.find("Publish").unwrap(),
    );
    assert!(discard < preview && preview < publish, "{bar}");
    state.preview_post();
    app.settle();
    assert!(shown(&app, ".swr-preview") && !shown(&app, ".swr-article"));
    let bar = app.text(".swr-preview .swr-bar");
    assert!(bar.contains("as readers will see it in"), "{bar}");
    assert!(bar.contains("general"), "{bar}");
    let post = app.text(".swr-preview .spost-scroll");
    assert!(
        post.contains("Ladder filters") && post.contains("four poles"),
        "{post}"
    );
    let back = app.bounds(".swr-preview .swr-bar .social-btn");
    let publish = app.bounds(".swr-preview .swr-bar .social-btn.filled");
    assert!(publish.x > back.x, "Publish is rightmost");
    app.click_on(".swr-preview .swr-bar .social-btn");
    app.settle();
    assert!(!shown(&app, ".swr-preview") && shown(&app, ".swr-article"));
    assert_eq!(writer.title.get(), "Ladder filters");
}
