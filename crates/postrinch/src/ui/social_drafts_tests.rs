//! Drafts laid out in a window of its own, off screen: an article's row
//! draws its cover small from the draft's kept bytes.

use std::time::{Duration, Instant};

use postrinch_commands::DRAFTS;
use postrinch_store::ContentKind;
use rinch::testing::TestApp;

use super::*;
use crate::social_compose_join::kept_item;
use crate::social_drafts::listed;
use crate::social_test_world::{ADA, GENERAL, World, world};

/// A picture's bytes, as a PNG.
fn png() -> Vec<u8> {
    let mut bytes = std::io::Cursor::new(Vec::new());
    ::image::RgbaImage::from_pixel(8, 6, ::image::Rgba([40, 90, 200, 255]))
        .write_to(&mut bytes, ::image::ImageFormat::Png)
        .unwrap();
    bytes.into_inner()
}

/// An article kept now in #general, with a cover if `cover`.
fn article(w: &World, title: &str, cover: bool) -> String {
    let mut d = w
        .commands
        .start_social_draft(ADA, Some(GENERAL), None, ContentKind::Article)
        .unwrap();
    d.title = Some(title.into());
    d.body = "Words.".into();
    if cover {
        let item = kept_item(&w.commands, Some(ADA), "cover.png", &png()).unwrap();
        d.cover = Some(item.media);
    }
    w.commands.save_social_draft(&d).unwrap().id
}

/// Drafts, mounted, its drafts loaded.
fn mounted(w: &World) -> TestApp {
    let state = w.window();
    state.social.open.set(DRAFTS.to_owned());
    state
        .social
        .drafts
        .set(Some(listed(&w.commands, w.drafts())));
    let mut app = TestApp::builder(move |__scope| {
        rsx! {
            div { style: "display: flex; height: 600px;",
                style { {CSS} }
                {social_drafts(__scope, state)}
            }
        }
    })
    .size(1200, 600)
    .mount();
    app.settle();
    app
}

/// Settle `app` until `selector` is there, drawn off the window's thread.
fn until_there(app: &mut TestApp, selector: &str) {
    let started = Instant::now();
    while app.query(selector).is_none() {
        assert!(
            started.elapsed() < Duration::from_secs(20),
            "{selector} never came"
        );
        std::thread::sleep(Duration::from_millis(10));
        app.settle();
    }
}

#[test]
fn an_articles_row_draws_its_cover_small_beside_its_words() {
    let w = world();
    article(&w, "With a cover", true);
    let mut app = mounted(&w);
    until_there(&mut app, ".sdraft-thumb");
    let thumbs = app.query_all(".sdraft-thumb");
    assert_eq!(thumbs.len(), 1);
    let src = app.attribute(".sdraft-thumb", "src").unwrap_or_default();
    assert!(src.starts_with("data:image/"), "{src}");
    let thumb = app.bounds(".sdraft-thumb");
    assert_eq!((thumb.width, thumb.height), (64.0, 48.0));
    let words = app.bounds(".sdraft-words");
    assert!(thumb.x >= words.x + words.width, "beside its words");
}

#[test]
fn an_article_without_a_cover_has_no_picture_in_its_row() {
    let w = world();
    article(&w, "Bare", false);
    let mut app = mounted(&w);
    app.settle();
    assert!(app.text(".sdraft").contains("Bare"));
    assert!(app.query(".sdraft-thumb").is_none());
}
