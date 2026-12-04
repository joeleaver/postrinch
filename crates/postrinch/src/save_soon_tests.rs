use rinch::testing::TestApp;

use super::*;
use crate::social_test_world::{GENERAL, to, world};

/// A window whose closing saves what is waiting.
fn window() -> TestApp {
    TestApp::builder(move |__scope| {
        save_waiting_on_close();
        rsx! { div {} }
    })
    .mount()
}

#[test]
fn an_article_typed_just_before_the_window_closes_is_kept() {
    let w = world();
    let state = w.window();
    let app = window();
    state.new_post();
    let writer = state.social.writer;
    writer.typed_title("Last".into());
    writer.typed_body("the last words".into());
    assert!(w.drafts().is_empty(), "its moment has not come");
    drop(app);
    let kept = &w.drafts()[0];
    assert_eq!(kept.title.as_deref(), Some("Last"));
    assert_eq!(kept.body, "the last words");
}

#[test]
fn a_message_typed_just_before_the_window_closes_is_kept() {
    let w = world();
    let c = w.c;
    let app = window();
    c.writes("general", Some(to(GENERAL)));
    let m = c.message.get();
    c.expect(m);
    c.arrived(m, Ok(crate::social_test_world::file("a")));
    c.typed("the last words".into());
    assert_eq!(w.drafts()[0].body, "", "its moment has not come");
    drop(app);
    assert_eq!(w.drafts()[0].body, "the last words");
}

#[test]
fn only_the_last_change_is_saved_and_only_once() {
    let keys = Signal::new(0);
    let saved = Signal::new(Vec::new());
    save_soon(keys, move || saved.update(|s| s.push("first")));
    save_soon(keys, move || saved.update(|s| s.push("last")));
    save_waiting_now();
    save_waiting_now();
    assert_eq!(saved.get(), ["last"]);
}
