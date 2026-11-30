//! The thread laid out in a window of its own, off screen: where it is
//! scrolled to as its replies come and go.

use rinch::testing::TestApp;

use super::*;
use crate::social_test_world::{ADA, World, world};
use crate::ui::social_test_window::{at, stream};

const BOB: &str = "bob@far.example";

struct Window {
    app: TestApp,
    state: State,
    world: World,
}

impl Window {
    /// A thread of message 0 with `replies`, scrolled to its top.
    fn open(replies: Vec<Shown>) -> Self {
        let world = world();
        let state = State::new();
        state.social.open.set("v".into());
        let app = TestApp::builder(move |__scope| {
            let composer = state.social.stream.thread_composer;
            rsx! {
                div { style: "display: flex; height: 400px;",
                    style { {CSS} {crate::ui::social_message::CSS} }
                    {social_thread(__scope, state, composer)}
                }
            }
        })
        .size(400, 400)
        .mount();
        let mut window = Self { app, state, world };
        window.show(replies);
        let top = window.list().scroll_top();
        assert!(top > 100.0, "it opens at the newest");
        window.app.wheel_on(".sthread-scroll", 0.0, -top);
        window.app.settle();
        assert_eq!(window.list().scroll_top(), 0.0);
        window
    }

    fn show(&mut self, replies: Vec<Shown>) {
        let view = self.world.view();
        let places = self.world.commands.social_view_places(&view).unwrap();
        let root = at(0, BOB);
        let mut loaded = stream(self.state, vec![root.clone()]);
        loaded.thread = Some(LoadedThread {
            at: MessageAt::of(&root.item),
            place: places[0].clone(),
            root,
            replies,
        });
        self.state.social.stream.loaded.set(Some(loaded));
        self.app.settle();
    }

    fn list(&self) -> NodeHandle {
        self.app.query(".sthread-scroll").unwrap()
    }
}

/// Replies up to `until`, the one numbered `own` the person's.
fn replies(until: i64, own: i64) -> Vec<Shown> {
    (1..until)
        .map(|n| at(n, if n == own { ADA } else { BOB }))
        .collect()
}

#[test]
fn the_persons_own_reply_becoming_the_newest_again_moves_nothing() {
    let mut w = Window::open(replies(30, 28));
    // The newest went away.
    w.show(replies(29, 28));
    assert_eq!(w.list().scroll_top(), 0.0);
}

#[test]
fn the_persons_own_new_reply_goes_to_the_end_and_anothers_does_not() {
    let mut w = Window::open(replies(30, 0));
    w.show(replies(31, 0));
    assert_eq!(w.list().scroll_top(), 0.0);
    w.show(replies(32, 31));
    let list = w.list();
    let left = list.scroll_height() - list.client_height() - list.scroll_top();
    assert!(left < 12.0, "{left}");
}
