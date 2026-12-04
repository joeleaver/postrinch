//! What the Social window draws of writing and of pictures, over the demo
//! store: the composer under a stream, empty and with text; the article
//! editor, empty and with a title; a picture in a message and the picture
//! full size (social_visual_checks.rs says what "drawn" is checked as).

use postrinch_store::SocialMessage;
use serde_json::json;

use super::social_visual_checks::*;
use super::social_visual_window::{HEIGHT, WIDTH, Window};
use crate::social_media_decode::Shape;
use crate::social_pictures::{Pic, pic_key};

/// Rust Audio's #general, in the demo store.
const GENERAL: &str = "https://forumall.example/api/groups/rust-audio/channels/general";

/// The picture's own size.
const PICTURE: (u32, u32) = (640, 360);

/// The composer at the stream's foot: its box, its marks and ＋, the line
/// on what the keys do, and Send, the rightmost; typing shows the text in
/// the box, which stays in the window.
#[test]
fn the_composer_empty_and_with_text() {
    let mut w = Window::demo();
    w.open("Rust Audio", ".sstream-scroll .smsg");
    let app = &mut w.app;
    let composer = seen_at(app, ".scomp");
    let field = seen_at(app, ".scomp textarea");
    within(field, composer, "the text box");
    let marks: Vec<_> = app
        .query_all(".scomp-marks .scomp-mark")
        .iter()
        .map(|m| within_seen(app, m, composer))
        .collect();
    assert!(marks.len() > 1, "＋ and the marks");
    apart(&marks, "the composer's buttons");
    reads_at(app, ".scomp-foot span", "Enter sends");
    let send = reads_at(app, ".scomp-send", "Send");
    within(send, composer, "Send");
    for b in app.query_all(".scomp-foot span") {
        let said = app.bounds(&b);
        if said.width > 0.0 {
            assert!(send.x >= said.x + said.width - 0.5, "Send is rightmost");
        }
    }
    let empty = field;
    app.focus(".scomp textarea");
    app.type_text("Soldering tonight, anyone in?");
    app.settle();
    assert_eq!(
        app.value(".scomp textarea").as_deref(),
        Some("Soldering tonight, anyone in?")
    );
    let typed = reads_at(app, ".scomp textarea", "Soldering tonight");
    assert!(typed.height >= empty.height, "the box keeps its line");
    within(typed, seen_at(app, ".scomp"), "the text box");
    within(seen_at(app, ".scomp"), whole_window(), "the composer");
}

/// New post opens the editor in the pane, and Article in its bar the
/// article: the bar with the kind, where it goes, Discard, Preview and
/// Publish (rightmost), the title over the body; a title typed shows in its
/// field.
#[test]
fn the_editor_empty_and_with_a_title() {
    let mut w = Window::demo();
    reads_at(&w.app, ".social-head-row .social-ghost", "New post");
    w.app.click_on(".social-head-row .social-ghost");
    w.until("the editor", |w| w.app.query(".swr-bar .swr-seg").is_some());
    let article = w
        .app
        .query_all(".swr-seg .swr-kind")
        .into_iter()
        .find(|k| w.app.text(k) == "Article")
        .expect("Article in the bar");
    w.app.click_on(&article);
    w.until("the article", |w| w.app.query(".swr-article").is_some());
    let app = &mut w.app;
    let pane = seen_at(app, ".swr-article");
    let bar = seen_at(app, ".swr-bar");
    assert!(
        pane.y >= bar.y + bar.height - 0.5,
        "the article under its bar"
    );
    let kinds: Vec<_> = ["Article", "Memo"]
        .into_iter()
        .map(|kind| within_seen_reads(app, ".swr-seg .swr-kind", kind, bar))
        .collect();
    apart(&kinds, "the kinds");
    let on = one(app, ".swr-seg .swr-kind.on");
    assert_eq!(app.text(&on), "Article", "Article chosen");
    let to = within_seen(app, &one(app, ".swr-to"), bar);
    apart(&[to, kinds[1]], "the kind and where it goes");
    let buttons: Vec<_> = ["Discard", "Preview", "Publish"]
        .into_iter()
        .map(|name| within_seen_reads(app, ".swr-bar > div:last-child .social-btn", name, bar))
        .collect();
    apart(&buttons, "the bar's buttons");
    assert!(
        buttons.windows(2).all(|p| p[1].x > p[0].x),
        "Publish rightmost"
    );
    let title = seen_at(app, ".swr-title input");
    within(title, pane, "the title");
    let body = seen_at(app, ".swr-body");
    within(body, pane, "the body");
    assert!(
        body.y >= title.y + title.height - 0.5,
        "the body under the title"
    );
    reads_at(app, ".swr-foot", "0 words");
    app.focus(".swr-title input");
    app.type_text("A ladder filter, step by step");
    app.settle();
    assert_eq!(
        app.value(".swr-title input").as_deref(),
        Some("A ladder filter, step by step")
    );
    reads_at(app, ".swr-title input", "A ladder filter");
    within(seen_at(app, ".swr-title input"), pane, "the title typed");
}

/// A message with a picture shows it in its box, inside the message and
/// the stream; a click shows it full size over the window, centred, with
/// its caption and Close, until closed.
#[test]
fn a_picture_in_a_message_and_full_size() {
    let mut w = Window::demo();
    let id = "stage-photo";
    put_picture_message(&w, id);
    w.open("Rust Audio", ".sstream-scroll .smsg");
    let media = w.state.social.stream.loaded.with(|l| {
        let shown = l.as_ref().unwrap().messages.iter();
        let shown = shown.into_iter().find(|s| s.message().id == id);
        shown.expect("the message with the picture").media[0].clone()
    });
    // What the engine would have made of its bytes. The test window has no
    // engine, so nothing else loads it.
    let (width, height) = PICTURE;
    let pixels: Vec<u8> = [40u8, 90, 160, 255].repeat((width * height) as usize);
    let src = rinch::image::register_rgba("visual-stage", width, height, pixels).unwrap();
    let ready = move |w: &Window, shape| {
        let pic = Pic::Ready {
            src: src.clone(),
            small: false,
            width,
            height,
        };
        let key = pic_key(&media, shape);
        w.state.social.pictures.pics.update(|p| {
            p.insert(key, pic);
        });
    };
    ready(&w, Shape::Single);
    w.until("the picture", |w| w.app.query(".spic-img").is_some());
    let app = &mut w.app;
    let stream = app.bounds(".sstream-scroll");
    let frame = within_seen(app, &one(app, ".spic"), stream);
    let picture = within_seen(app, &one(app, ".spic-img"), frame);
    assert!(
        picture.width >= 100.0 && picture.height >= 60.0,
        "{picture:?}"
    );
    let message = app
        .query_all(".smsg")
        .into_iter()
        .find(|m| m.query_selector(".spic").is_some())
        .unwrap();
    within(frame, app.bounds(&message), "the picture in its message");
    reads_at(app, ".smsg-body", "Stage before the doors");

    app.click_on(".spic-open");
    app.settle();
    // Showing one full size lets go of any other full size, so its picture
    // comes after.
    ready(&w, Shape::Full);
    w.until("the picture full size", |w| {
        w.app.query(".sfull-pic img").is_some()
    });
    let app = &mut w.app;
    // Over the whole window below its title bar (36px, `.sfull`'s top).
    let over = seen_at(app, ".sfull");
    assert!(
        over.x <= 0.5
            && (over.y - 36.0).abs() <= 0.5
            && over.width >= WIDTH as f32 - 1.0
            && over.y + over.height >= HEIGHT as f32 - 1.0,
        "over the window: {over:?}"
    );
    let full = within_seen(app, &one(app, ".sfull-pic img"), over);
    assert!(full.width > picture.width, "bigger than in the message");
    let ratio = full.width / full.height;
    let own = width as f32 / height as f32;
    assert!((ratio - own).abs() < 0.02, "its own proportions: {ratio}");
    let middle = full.x + full.width / 2.0;
    let across = over.x + over.width / 2.0;
    assert!(
        (middle - across).abs() < 2.0,
        "centred: {full:?} in {over:?}"
    );
    let caption = within_seen(app, &one(app, ".sfull-cap"), over);
    assert!(
        caption.y >= full.y + full.height - 0.5,
        "the caption under it"
    );
    reads_at(app, ".sfull-acts .sfull-act", "Save");
    let close = reads_at(app, ".sfull-x", "\u{2715}");
    apart(&[close, full], "Close and the picture");
    app.click_on(".sfull-x");
    app.settle();
    assert_eq!(
        app.computed_style(".sfull", "display").as_deref(),
        Some("None")
    );
}

/// [`reads_at`], inside `outer`.
fn within_seen_reads(
    app: &rinch::testing::TestApp,
    selector: &str,
    text: &str,
    outer: rinch::embed::ElementBounds,
) -> rinch::embed::ElementBounds {
    let b = reads_at(app, selector, text);
    within(b, outer, text);
    b
}

/// The window's whole box.
fn whole_window() -> rinch::embed::ElementBounds {
    rinch::embed::ElementBounds {
        x: 0.0,
        y: 0.0,
        width: WIDTH as f32,
        height: HEIGHT as f32,
    }
}

/// Keep a message from Mira in #general, newer than the rest, carrying one
/// picture.
fn put_picture_message(w: &Window, id: &str) {
    let now = jiff::Timestamp::now().as_millisecond();
    let message = SocialMessage {
        account: postrinch_demo::SAM_SOCIAL.into(),
        place: GENERAL.into(),
        id: id.into(),
        author: "mira@forumall.example".into(),
        kind: "message".into(),
        created: now,
        seq: 0,
        parent: None,
        deleted: false,
        mentions_me: false,
        unread: false,
        message: json!({
            "id": id,
            "content": { "mime": "text/plain", "text": "Stage before the doors" },
            "attachments": [{
                "id": "att_stage", "mime": "image/png", "size": 48_000,
                "filename": "stage.png", "url": "https://cdn.forumall.example/stage.png",
                "width": PICTURE.0, "height": PICTURE.1,
            }],
        }),
        reactions: vec![],
    };
    w.store
        .put_social_message(&message, "Stage before the doors")
        .unwrap();
}
