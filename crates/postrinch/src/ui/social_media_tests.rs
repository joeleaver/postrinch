use rinch::testing::TestApp;
use serde_json::json;

use super::*;
use crate::social_media::media_of;
use crate::social_stream_shown::Shown;
use crate::ui::social_test_window::{Window, at, row_at};

const BOB: &str = "bob@far.example";

/// Past when the boxes are looked at after a change.
const LOOKED: std::time::Duration = std::time::Duration::from_millis(200);

/// Message `n`, saying `html` and carrying `files` (type and name).
fn carrying(n: i64, html: &str, files: &[(&str, &str)]) -> Shown {
    let mut shown = at(n, BOB);
    let files: Vec<_> = files
        .iter()
        .enumerate()
        .map(|(i, (mime, name))| {
            json!({ "id": format!("att_{n}_{i}"), "mime": mime, "size": 2048, "filename": name,
                    "url": format!("https://cdn.example/{n}/{i}") })
        })
        .collect();
    shown.item.message.message["attachments"] = json!(files);
    shown.media = media_of(&shown.item);
    shown.html = html.into();
    shown
}

fn pic(w: &Window, media: &Media, shape: Shape, pic: Pic) {
    let key = pic_key(media, shape);
    w.state.social.pictures.pics.update(|p| {
        p.insert(key, pic);
    });
}

fn ready(name: &str) -> Pic {
    let src = rinch::image::register_rgba(name, 2, 2, vec![255u8; 16]).unwrap();
    Pic::Ready {
        src,
        small: false,
        width: 2,
        height: 2,
    }
}

fn texts(app: &TestApp, selector: &str) -> String {
    app.text(selector)
}

#[test]
fn a_message_that_is_only_a_file_has_no_empty_body() {
    let mut w = Window::open(vec![
        carrying(0, "", &[("application/pdf", "setlist.pdf")]),
        carrying(1, "<p>hi</p>", &[("application/pdf", "setlist.pdf")]),
    ]);
    w.app.settle();
    let has = |n, what: &str| w.app.query(&format!("{} {what}", row_at(n))).is_some();
    assert!(!has(0, ".smsg-body") && has(0, ".sfile"));
    assert!(has(1, ".smsg-body") && has(1, ".sfile"));
}

#[test]
fn a_picture_takes_its_room_before_it_is_here() {
    let one = carrying(0, "", &[("image/png", "stage.png")]);
    let two = carrying(1, "", &[("image/png", "a.png"), ("image/jpeg", "b.jpg")]);
    let mut w = Window::open(vec![one.clone(), two.clone()]);
    w.app.settle();
    let bounds = |w: &Window, n: i64| w.app.bounds(format!("{} .spic", row_at(n)).as_str());
    let before = (bounds(&w, 0), bounds(&w, 1));
    assert_eq!(before.0.height, 220.0);
    assert_eq!(before.1.height, 160.0);
    assert!(before.1.width < before.0.width);

    pic(&w, &one.media[0], Shape::Single, ready("test-single"));
    pic(&w, &two.media[0], Shape::Pair, Pic::Not(Trouble::Failed));
    w.app.settle();
    assert!(w.app.query(&format!("{} .spic-img", row_at(0))).is_some());
    let said = texts(&w.app, &format!("{} .spic-failed", row_at(1)));
    assert_eq!(said, "Couldn't load a.png");
    let after = (bounds(&w, 0), bounds(&w, 1));
    assert_eq!(before, after);
}

#[test]
fn a_program_is_only_saved() {
    let mut w = Window::open(vec![
        carrying(0, "", &[("application/pdf", "setup.exe")]),
        carrying(1, "", &[("application/pdf", "setlist.pdf")]),
    ]);
    w.app.settle();
    assert_eq!(
        texts(&w.app, &format!("{} .sfile-line", row_at(0))),
        "2 KB \u{b7} a program, so it can only be saved"
    );
    let card = |n| texts(&w.app, &format!("{} .sfile", row_at(n)));
    assert!(card(0).contains("Save\u{2026}") && !card(0).contains("Open"));
    assert!(card(1).contains("Save\u{2026}") && card(1).contains("Open"));
}

#[test]
fn a_card_says_how_its_file_comes() {
    let shown = carrying(0, "", &[("application/pdf", "setlist.pdf")]);
    let mut w = Window::open(vec![shown.clone()]);
    let line = format!("{} .sfile-line", row_at(0));
    for (state, said) in [
        (FileState::Downloading(1024), "Downloading 1 KB of 2 KB"),
        (FileState::Not(Trouble::Failed), "Couldn't download"),
        (FileState::Not(Trouble::Gone), "No longer available"),
    ] {
        w.state.social.files.states.update(|s| {
            s.insert(shown.media[0].key.clone(), state);
        });
        w.app.settle();
        assert_eq!(texts(&w.app, &line), said);
    }
    let card = texts(&w.app, &format!("{} .sfile", row_at(0)));
    assert!(!card.contains("Save"), "{card}");
}

#[test]
fn a_click_shows_a_messages_pictures_full_size() {
    let shown = carrying(
        0,
        "",
        &[
            ("image/png", "a.png"),
            ("application/pdf", "b.pdf"),
            ("image/png", "c.png"),
        ],
    );
    let media = shown.media[0].clone();
    let mut w = Window::open(vec![shown]);
    w.app.settle();
    pic(&w, &media, Shape::Pair, ready("test-full"));
    w.app.settle();
    w.app.click_on(format!("{} .spic-open", row_at(0)).as_str());
    w.app.settle();
    let full = || w.state.social.full.get();
    let open = full().expect("it shows");
    assert_eq!(open.picture().name, "a.png");
    assert_eq!(open.of().as_deref(), Some("1 of 2"));
    assert!(open.caption.contains("bob"), "{}", open.caption);

    assert!(w.state.full_key("ArrowRight"));
    assert_eq!(full().unwrap().picture().name, "c.png");
    assert!(w.state.full_key("ArrowRight"));
    assert_eq!(full().unwrap().at, 1);
    assert!(w.state.full_key("ArrowLeft"));
    assert_eq!(full().unwrap().at, 0);
    // Other keys do not reach what is behind.
    assert!(w.state.full_key("e"));
    assert!(w.state.full_key("Escape"));
    assert_eq!(full(), None);
    assert!(!w.state.full_key("Escape"));
}

#[test]
fn full_size_closes_once_its_message_is_deleted() {
    use crate::social_lightbox::MessageOf;
    let shown = carrying(0, "", &[("image/png", "a.png")]);
    let media = shown.media.clone();
    let w = Window::open(vec![shown]);
    let lightbox = Lightbox::at(&media, &media[0].key, String::new()).unwrap();
    let of = lightbox.message().expect("a posted message's");
    w.state.show_full(lightbox);
    // Another message's going changes nothing.
    w.state.full_gone(&MessageOf {
        message: "another".into(),
        ..of.clone()
    });
    assert!(w.state.social.full.get().is_some());
    w.state.full_gone(&of);
    assert_eq!(w.state.social.full.get(), None);
}

#[test]
fn from_the_fifth_on_the_fourth_box_counts_the_rest() {
    let shown = carrying(0, "", &[("image/png", "a.png"); 6]);
    let mut w = Window::open(vec![shown]);
    w.app.settle();
    assert_eq!(w.app.query_all(".spic").len(), 4);
    assert_eq!(texts(&w.app, ".spic-more"), "+2");
    // It opens what it covers, from where the rest are stepped to.
    w.app.click_on(".spic-more");
    w.app.settle();
    let full = w.state.social.full.get().expect("full size");
    assert_eq!((full.pictures.len(), full.at), (6, 3));
}

#[test]
fn one_that_cannot_be_drawn_is_a_file_to_save() {
    let shown = carrying(0, "", &[("image/png", "bad.png")]);
    let media = shown.media[0].clone();
    let mut w = Window::open(vec![shown]);
    w.app.settle();
    let before = w.app.bounds(".spic");
    pic(&w, &media, Shape::Single, Pic::Not(Trouble::Bad));
    w.app.settle();
    let card = texts(&w.app, ".spic .sfile");
    assert!(card.contains("Save") && !card.contains("Open"), "{card}");
    assert_eq!(w.app.bounds(".spic"), before);
}

#[test]
fn a_box_made_anew_asks_again_for_what_may_have_passed() {
    // Its box made again (the conversation opened anew, the message
    // changed) is no reason to keep saying what was so before.
    let shown = carrying(0, "", &[("image/png", "a.png"), ("image/png", "b.png")]);
    let (a, b) = (shown.media[0].clone(), shown.media[1].clone());
    let mut w = Window::open(Vec::new());
    // What was so when another box showed them.
    pic(&w, &a, Shape::Pair, Pic::Not(Trouble::Unreachable));
    pic(&w, &b, Shape::Pair, Pic::Not(Trouble::Gone));
    w.show(vec![shown]);
    w.app.advance_time(LOOKED);
    let stands = |media: &Media| {
        let key = pic_key(media, Shape::Pair);
        w.state.social.pictures.pics.with(|p| p.get(&key).cloned())
    };
    // No engine here to load it with: asked for, it is nothing yet.
    assert_eq!(stands(&a), None);
    assert_eq!(stands(&b), Some(Pic::Not(Trouble::Gone)));

    // Near sight already, the box keeps what it is told.
    pic(&w, &a, Shape::Pair, Pic::Not(Trouble::Unreachable));
    w.state.social.pictures.look_soon();
    w.app.advance_time(LOOKED);
    assert_eq!(stands(&a), Some(Pic::Not(Trouble::Unreachable)));
}

#[test]
fn loading_again_is_said_only_once_it_is_slow_again() {
    let shown = carrying(0, "", &[("image/png", "stage.png")]);
    let media = shown.media[0].clone();
    let mut w = Window::open(vec![shown]);
    w.app.settle();
    let ms = std::time::Duration::from_millis;
    let says_loading = |w: &Window| {
        let said = w.app.query(&format!("{} .spic-not", row_at(0)));
        said.is_some() && texts(&w.app, &format!("{} .spic-not", row_at(0))).contains("Loading")
    };
    pic(&w, &media, Shape::Single, Pic::Loading);
    w.app.advance_time(ms(300));
    pic(&w, &media, Shape::Single, ready("test-again"));
    w.app.settle();
    pic(&w, &media, Shape::Single, Pic::Loading);
    w.app.settle();
    // The first load's moment to say so passes: the second is not slow.
    w.app.advance_time(ms(200));
    assert!(!says_loading(&w));
    w.app.advance_time(ms(300));
    assert!(says_loading(&w));
}
