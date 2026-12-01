use rinch::testing::TestApp;

use super::*;
use crate::appearance::Settings;

#[test]
fn the_page_says_there_is_no_tray_only_when_one_was_chosen() {
    let state = State::with(Settings::default());
    let mut app = TestApp::builder(move |__scope| general(__scope, state))
        .size(900, 700)
        .mount();
    app.settle();
    assert!(app.query(".tray-note").is_none());
    state.closing.choice.set(OnClose::Tray);
    app.settle();
    assert!(app.query(".tray-note").is_some());
    state.closing.tray_here.set(true);
    app.settle();
    assert!(app.query(".tray-note").is_none());
}

#[test]
fn the_window_says_why_it_came_back_until_clicked() {
    let state = State::with(Settings::default());
    let mut app = TestApp::builder(move |__scope| came_back(__scope, state))
        .size(900, 700)
        .mount();
    app.settle();
    assert!(app.query(".tray-gone").is_none());
    state.closing.came_back.set(true);
    app.settle();
    app.click_on(".tray-gone");
    app.settle();
    assert!(app.query(".tray-gone").is_none());
    assert!(!state.closing.came_back.get());
}
