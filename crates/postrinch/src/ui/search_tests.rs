use std::rc::Rc;

use rinch::platform::AppAction;
use rinch::testing::TestApp;

use super::*;
use crate::ui::{keys, style};

const BOX: &str = ".title-search input";
const ELSEWHERE: [View; 3] = [View::Calendar, View::Social, View::Settings];

struct Window {
    app: TestApp,
    state: State,
}

/// The middle of a title bar with a part after it, and the window's keys.
fn window() -> Window {
    let state = State::new();
    let app = TestApp::builder(move |__scope| {
        let root = rsx! {
            div {
                style { {style::CSS} {CSS} }
                div { class: "bar", style: "position: relative; display: flex; height: 40px;",
                    {title_center(__scope, state)}
                    div { class: "after", "after" }
                }
            }
        };
        keys::listen(root.clone(), state);
        root
    })
    .size(800, 600)
    .mount();
    Window { app, state }
}

impl Window {
    fn go(&mut self, mode: View) {
        self.state.view.set(mode);
        self.app.settle();
    }

    /// Search mail for `text` from the box.
    fn search(&mut self, text: &str) {
        self.app.focus(BOX);
        self.app.type_text(text);
        self.app.press_key("Enter");
        self.app.settle();
    }
}

#[test]
fn only_mail_has_the_box() {
    let mut w = window();
    for mode in ELSEWHERE {
        assert!(w.app.query(BOX).is_some());
        w.go(mode);
        assert!(w.app.query("input").is_none(), "{mode:?}");
        w.go(View::Mail);
    }
}

#[test]
fn nothing_moves_when_the_box_goes() {
    let mut w = window();
    let at = |w: &Window, part: &str| {
        let b = w.app.bounds(part);
        (b.x, b.y, b.width, b.height)
    };
    let before = (at(&w, ".title-center"), at(&w, ".after"));
    for mode in ELSEWHERE {
        w.go(mode);
        let now = (at(&w, ".title-center"), at(&w, ".after"));
        assert_eq!(now, before, "{mode:?}");
    }
}

#[test]
fn the_window_is_dragged_where_the_box_was() {
    let state = State::new();
    let mut app = TestApp::builder(move |__scope| {
        let right: SectionRenderer = Rc::new(move |__scope| title_center(__scope, state));
        rsx! {
            div {
                style { {style::CSS} {CSS} }
                BorderlessWindow { title: "", right_section: Some(right) }
            }
        }
    })
    .size(800, 600)
    .mount();
    let (x, y) = app.center(BOX);
    let drags = |app: &mut TestApp| {
        app.take_actions();
        app.click(x, y);
        let actions = app.take_actions();
        actions.iter().any(|a| matches!(a, AppAction::DragWindow))
    };
    for mode in ELSEWHERE {
        state.view.set(mode);
        app.settle();
        assert!(drags(&mut app), "{mode:?}");
    }
}

#[test]
fn a_search_is_there_again_after_another_mode() {
    let mut w = window();
    w.search("from:ada");
    assert_eq!(w.state.search.get().as_deref(), Some("from:ada"));
    for mode in ELSEWHERE {
        w.go(mode);
        w.go(View::Mail);
        assert_eq!(w.app.value(BOX).as_deref(), Some("from:ada"));
        assert_eq!(w.state.search.get().as_deref(), Some("from:ada"));
    }
}

#[test]
fn so_is_what_was_typed_and_not_searched_for() {
    let mut w = window();
    w.app.focus(BOX);
    w.app.type_text("invo");
    w.go(View::Calendar);
    w.go(View::Mail);
    assert_eq!(w.app.value(BOX).as_deref(), Some("invo"));
    assert_eq!(w.state.search.get(), None);
}

#[test]
fn a_box_that_has_gone_takes_no_keys() {
    for mode in ELSEWHERE {
        let mut w = window();
        w.app.focus(BOX);
        w.app.type_text("invo");
        w.go(mode);
        w.app.type_text("ice");
        w.app.press_key("Enter");
        w.app.settle();
        assert_eq!(w.state.search_draft.get(), "invo", "{mode:?}");
        assert_eq!(w.state.search.get(), None, "{mode:?}");
        assert_eq!(w.state.view.get(), mode, "{mode:?}");
    }
}

#[test]
fn escape_elsewhere_leaves_mails_search_alone() {
    let mut w = window();
    w.search("from:ada");
    w.state.edit_search();
    for mode in [View::Calendar, View::Social] {
        w.go(mode);
        w.app.press_key("Escape");
        w.app.settle();
        assert_eq!(w.state.view.get(), mode, "{mode:?}");
        assert!(w.state.view_edit.get().is_some(), "{mode:?}");
        assert_eq!(w.state.search.get().as_deref(), Some("from:ada"));
        assert_eq!(w.state.search_draft.get(), "from:ada");
    }
    // Out of Settings into the search, then out of its panel, then of it.
    w.go(View::Settings);
    w.app.press_key("Escape");
    w.app.settle();
    assert_eq!(w.state.view.get(), View::Mail);
    assert_eq!(w.state.search.get().as_deref(), Some("from:ada"));
    w.app.press_key("Escape");
    assert!(w.state.view_edit.get().is_none());
    w.app.press_key("Escape");
    assert_eq!(w.state.search.get(), None);
}
