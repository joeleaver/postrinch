use rinch::testing::TestApp;

use super::*;
use crate::ui::social_test_window::{Window, at, row_at};

const BOB: &str = "bob@far.example";

#[test]
fn a_menu_opens_above_only_where_it_would_be_cut_off_below() {
    assert!(!opens_above(500.0, 300.0));
    assert!(opens_above(500.0, 20.0));
    // A short list: the side with more room.
    assert!(!opens_above(10.0, 60.0));
}

fn bar(n: i64) -> String {
    format!("{} .smsg-tools", row_at(n))
}

/// Press ⋯ of message `n`, once the mouse is over it.
fn press_more(app: &mut TestApp, n: i64) {
    app.hover(row_at(n).as_str());
    app.settle();
    let more = format!("{} [title=More]", row_at(n));
    app.click_on(more.as_str());
    app.settle();
}

/// The messages, `replied` with two replies.
fn messages(replied: Option<i64>) -> Vec<Shown> {
    let mut all: Vec<Shown> = (0..40).map(|n| at(n, BOB)).collect();
    if let Some(n) = replied {
        all[n as usize].item.replies = 2;
    }
    all
}

#[test]
fn the_room_around_a_toolbar_is_that_in_its_list_as_scrolled() {
    let mut w = Window::open(messages(None));
    for top in [400.0, 480.0] {
        w.scroll_to(top);
        let n = (0..40).find(|n| w.y(*n) > 100.0).unwrap();
        w.app.hover(row_at(n).as_str());
        w.app.settle();
        let handle = w.app.handle(bar(n).as_str());
        let (over, under) = room_around(&handle).expect("it is in a list");
        assert!(over > 0.0 && under > 0.0, "{over} over, {under} under");
        // The same as on screen.
        let on_screen = w.app.bounds(bar(n).as_str());
        let list = w.app.bounds(".sstream-scroll");
        assert!((on_screen.y - list.y - over).abs() < 1.0, "{over} over");
        let end = list.y + list.height - on_screen.y - on_screen.height;
        assert!((end - under).abs() < 1.0, "{under} under");
    }
}

#[test]
fn a_toolbar_in_no_list_has_no_room_to_tell() {
    let app = TestApp::mount(|__scope| rsx! { div { div { class: "smsg-tools" } } });
    assert_eq!(room_around(&app.handle(".smsg-tools")), None);
}

#[test]
fn a_menu_near_the_lists_end_opens_above_and_stays_so_drawn_again() {
    let mut w = Window::open(messages(None));
    press_more(&mut w.app, 39);
    let class = |w: &Window| w.app.attribute(bar(39).as_str(), "class");
    let above = Some("smsg-tools open above".to_owned());
    assert_eq!(class(&w), above);
    let drawn = w.app.handle(row_at(39).as_str()).node_id();
    // Its message has replies now.
    w.show(messages(Some(39)));
    let now = w.app.handle(row_at(39).as_str()).node_id();
    assert_ne!(now, drawn, "it was drawn again");
    assert_eq!(class(&w), above);
    assert!(w.app.query(".smsg-menu").is_some());
}

#[test]
fn a_menu_near_the_lists_top_opens_below() {
    let mut w = Window::open(messages(None));
    w.scroll_to(0.0);
    press_more(&mut w.app, 1);
    let class = w.app.attribute(bar(1).as_str(), "class");
    assert_eq!(class.as_deref(), Some("smsg-tools open"));
}
