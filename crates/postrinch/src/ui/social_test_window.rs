//! The stream in a window of its own, off screen, with the window's keys,
//! for the tests of what is in it.

use postrinch_commands::SocialItem;
use rinch::prelude::*;
use rinch::testing::TestApp;

use crate::social_stream::Loaded;
use crate::social_stream_older::Asked;
use crate::social_stream_shown::{Row, Shown};
use crate::social_test_world::{GENERAL, message, to, world};
use crate::state::State;
use crate::ui::{social_message, social_stream};

const HOUR: i64 = 3_600_000;

/// A window with the stream of the view "v" alone in it.
pub struct Window {
    pub app: TestApp,
    pub state: State,
    _world: crate::social_test_world::World,
}

/// Message `n`, an hour after the one before.
pub fn at(n: i64, author: &str) -> Shown {
    // So far apart that none goes on another's run.
    minutes(n, n * 60, author)
}

/// Message `n`, written at `minute`.
pub fn minutes(n: i64, minute: i64, author: &str) -> Shown {
    let noon = 1_700_000_000_000 / HOUR * HOUR;
    Shown {
        item: SocialItem {
            message: message(GENERAL, &format!("m{n}"), author, noon + minute * 60_000),
            posted: true,
            replies: 0,
            pending: None,
            apart: false,
            newest_unread_reply: None,
            quote: None,
        },
        html: "<p>hi</p>".into(),
        place: None,
        media: Vec::new(),
        answering: None,
    }
}

/// The stream of "v" with `messages`, as it is asked for now.
pub fn stream(state: State, messages: Vec<Shown>) -> Loaded {
    let stream = state.social.stream;
    Loaded {
        view: "v".into(),
        tab: None,
        whole: true,
        messages,
        older: false,
        ask: None,
        limit: stream.limit.get(),
        at: stream.older.get().wants().at,
        places: Vec::new(),
        thread: None,
        list: false,
        replies: Default::default(),
        kept: None,
    }
}

impl Window {
    pub fn open(messages: Vec<Shown>) -> Self {
        let world = world();
        let state = State::new();
        state.social.open.set("v".into());
        let app = TestApp::builder(move |__scope| {
            let composer = state.social.stream.composer;
            let root = rsx! {
                div { style: "display: flex; flex-direction: column; height: 400px;",
                    style { {social_stream::CSS} {social_message::CSS} {crate::ui::social_media::CSS} {crate::ui::social_video::CSS} }
                    {social_stream::social_stream(__scope, state, composer)}
                }
            };
            crate::ui::keys::listen(root.clone(), state);
            root
        })
        .size(600, 400)
        .mount();
        let mut window = Self {
            app,
            state,
            _world: world,
        };
        window.load(stream(state, messages));
        window
    }

    pub fn load(&mut self, loaded: Loaded) {
        self.state.social.stream.loaded.set(Some(loaded));
        self.app.settle();
    }

    pub fn show(&mut self, messages: Vec<Shown>) {
        self.load(stream(self.state, messages));
    }

    /// Where message `n` is in the window.
    pub fn y(&self, n: i64) -> f32 {
        self.app.bounds(row_at(n).as_str()).y
    }

    pub fn list(&self) -> NodeHandle {
        self.app.query(".sstream-scroll").unwrap()
    }

    pub fn left(&self) -> f64 {
        let list = self.list();
        list.scroll_height() - list.client_height() - list.scroll_top()
    }

    /// Scroll to `top`, by the wheel.
    pub fn scroll_to(&mut self, top: f64) {
        let by = top - self.list().scroll_top();
        self.app.wheel_on(".sstream-scroll", 0.0, by);
        self.app.settle();
        let now = self.list().scroll_top();
        assert!((now - top).abs() < 1.0, "scrolled to {now}, not {top}");
    }

    /// An ask as it would be out.
    pub fn ask(&self) -> Asked {
        let mut asked = None;
        self.state
            .social
            .stream
            .older
            .update(|o| asked = o.ask(to(GENERAL).place));
        asked.unwrap()
    }
}

/// A selector for message `n`'s row.
pub fn row_at(n: i64) -> String {
    let row = Row::Message {
        shown: Box::new(at(n, "bob@far.example")),
        cont: false,
    };
    format!("#{}", social_stream::row_id(&row))
}
