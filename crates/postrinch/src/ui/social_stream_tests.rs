//! The stream laid out in a window of its own, off screen: where it is
//! scrolled to as it loads, and when it goes further back.

use rinch::testing::TestApp;

use super::*;
use crate::social_stream::PAGE;
use crate::social_stream_older::{Answer, Asked};
use crate::social_test_world::{ADA, GENERAL, message, to, world};
use postrinch_commands::SocialItem;

const BOB: &str = "bob@far.example";
const HOUR: i64 = 3_600_000;

struct Window {
    app: TestApp,
    state: State,
    _world: crate::social_test_world::World,
}

fn at(n: i64, author: &str) -> Shown {
    // An hour apart: none goes on another's run.
    minutes(n, n * 60, author)
}

fn minutes(n: i64, minute: i64, author: &str) -> Shown {
    let noon = 1_700_000_000_000 / HOUR * HOUR;
    Shown {
        item: SocialItem {
            message: message(GENERAL, &format!("m{n}"), author, noon + minute * 60_000),
            posted: true,
            replies: 0,
            pending: None,
        },
        html: "<p>hi</p>".into(),
        place: None,
    }
}

fn stream(state: State, messages: Vec<Shown>) -> Loaded {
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
    }
}

impl Window {
    fn open(messages: Vec<Shown>) -> Self {
        let world = world();
        let state = State::new();
        state.social.open.set("v".into());
        let app = TestApp::builder(move |__scope| {
            let composer = state.social.stream.composer;
            rsx! {
                div { style: "display: flex; flex-direction: column; height: 400px;",
                    style { {CSS} {crate::ui::social_message::CSS} }
                    {social_stream(__scope, state, composer)}
                }
            }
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

    fn load(&mut self, loaded: Loaded) {
        self.state.social.stream.loaded.set(Some(loaded));
        self.app.settle();
    }

    fn show(&mut self, messages: Vec<Shown>) {
        self.load(stream(self.state, messages));
    }

    /// Where message `n` is in the window.
    fn y(&self, n: i64) -> f32 {
        self.app
            .bounds(
                format!(
                    "#{}",
                    row_id(&Row::Message {
                        shown: Box::new(at(n, BOB)),
                        cont: false,
                    })
                )
                .as_str(),
            )
            .y
    }

    fn list(&self) -> NodeHandle {
        self.app.query(".sstream-scroll").unwrap()
    }

    fn left(&self) -> f64 {
        let list = self.list();
        list.scroll_height() - list.client_height() - list.scroll_top()
    }

    /// Scroll to `top`, by the wheel.
    fn scroll_to(&mut self, top: f64) {
        let by = top - self.list().scroll_top();
        self.app.wheel_on(".sstream-scroll", 0.0, by);
        self.app.settle();
        let now = self.list().scroll_top();
        assert!((now - top).abs() < 1.0, "scrolled to {now}, not {top}");
    }

    fn ask(&self) -> Asked {
        let mut asked = None;
        self.state
            .social
            .stream
            .older
            .update(|o| asked = o.ask(to(GENERAL).place));
        asked.unwrap()
    }
}

fn range(from: i64, until: i64) -> Vec<Shown> {
    (from..until).map(|n| at(n, BOB)).collect()
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.6
}

#[test]
fn it_opens_at_the_newest_and_follows_it() {
    let mut w = Window::open(range(0, 30));
    assert!(w.left() < 12.0, "{}", w.left());
    w.show(range(0, 31));
    assert!(w.left() < 12.0, "{}", w.left());
    assert!(!w.state.social.stream.reading_back.get());
}

#[test]
fn a_page_put_above_moves_nothing_in_sight() {
    for top in [0.0, 60.0, 333.0] {
        let mut w = Window::open(range(100, 140));
        w.scroll_to(top);
        assert!(w.state.social.stream.reading_back.get());
        let was = w.y(104);
        w.show(range(70, 140));
        assert!(near(w.y(104), was), "from {top}: {was}, then {}", w.y(104));
        assert!(w.state.social.stream.reading_back.get());
        // And again, with nothing scrolled between.
        w.show(range(40, 140));
        assert!(near(w.y(104), was), "from {top}: {was}, then {}", w.y(104));
    }
}

#[test]
fn a_run_that_takes_in_the_oldest_moves_no_text() {
    let mut w = Window::open(range(100, 140));
    w.scroll_to(0.0);
    let was = w.y(101);
    // Written a minute before the oldest, by its author: it loses its name.
    let mut more = vec![minutes(99, 100 * 60 - 1, BOB)];
    more.extend(range(100, 140));
    w.show(more);
    assert!(near(w.y(101), was), "{was}, then {}", w.y(101));
}

#[test]
fn a_page_and_a_new_message_in_one_load_move_nothing_either() {
    let mut w = Window::open(range(100, 140));
    w.scroll_to(60.0);
    let was = w.y(104);
    w.show(range(70, 142));
    assert!(near(w.y(104), was), "{was}, then {}", w.y(104));
}

#[test]
fn what_was_scrolled_after_the_page_stays_scrolled() {
    let mut w = Window::open(range(100, 140));
    w.scroll_to(200.0);
    let was = w.y(106);
    // The page is in, not laid out, and the person scrolls on.
    w.state
        .social
        .stream
        .loaded
        .set(Some(stream(w.state, range(70, 140))));
    let list = w.list();
    list.set_scroll_top(list.scroll_top() - 50.0);
    w.app.settle();
    assert!(near(w.y(106), was + 50.0), "{was}, then {}", w.y(106));
}

#[test]
fn the_persons_own_message_goes_to_the_end() {
    let mut w = Window::open(range(100, 140));
    w.scroll_to(60.0);
    let mut more = range(100, 140);
    let mut own = at(140, ADA);
    own.item.posted = false;
    more.push(own);
    w.show(more);
    assert!(w.left() < 12.0, "{}", w.left());
    assert!(!w.state.social.stream.reading_back.get());
}

#[test]
fn the_persons_own_message_goes_to_the_end_also_when_ones_above_go() {
    let mut w = Window::open(range(100, 140));
    w.scroll_to(300.0);
    let mut fewer = range(103, 140);
    let mut own = at(140, ADA);
    own.item.posted = false;
    fewer.push(own);
    w.show(fewer);
    assert!(w.left() < 12.0, "{}", w.left());
    assert!(!w.state.social.stream.reading_back.get());
}

#[test]
fn a_page_of_a_place_nothing_was_shown_of_does_not_go_to_the_end() {
    let mut w = Window::open(range(100, 140));
    w.scroll_to(60.0);
    let was = w.y(104);
    let mut more = range(100, 140);
    let mut own = at(140, ADA);
    own.item.message.place = "elsewhere".into();
    more.push(own);
    w.show(more);
    assert!(near(w.y(104), was), "{was}, then {}", w.y(104));
}

#[test]
fn a_page_for_a_list_too_short_to_scroll_ends_at_the_newest() {
    let mut w = Window::open(range(100, 102));
    w.show(range(60, 102));
    assert!(w.left() < 12.0, "{}", w.left());
}

#[test]
fn another_tab_opens_at_its_newest() {
    let mut w = Window::open(range(100, 140));
    w.scroll_to(60.0);
    let mut l = stream(w.state, range(90, 140));
    l.tab = Some(to(GENERAL).place);
    w.load(l);
    assert!(w.left() < 12.0, "{}", w.left());
}

#[test]
fn the_line_comes_and_goes_without_moving_anything() {
    let mut w = Window::open(range(100, 140));
    w.scroll_to(60.0);
    let was = w.y(104);
    let asked = w.ask();
    w.app.settle();
    assert_eq!(
        w.app.text(".sstream-older").trim(),
        "Getting older messages…"
    );
    assert!(near(w.y(104), was), "{was}, then {}", w.y(104));
    w.state.social.stream.older.update(|o| {
        o.answered(&asked, Answer::Failed { retry: true });
    });
    w.app.settle();
    let text = w.app.text(".sstream-older");
    assert!(text.contains("Couldn't get older messages."), "{text}");
    assert!(text.contains("Try again"), "{text}");
    assert!(near(w.y(104), was), "{was}, then {}", w.y(104));
    w.state.social.stream.older.update(|o| o.reset());
    w.app.settle();
    assert!(near(w.y(104), was), "{was}, then {}", w.y(104));
    let height = w.list().scroll_height();
    let mut l = stream(w.state, range(100, 140));
    l.ask = Some(to(GENERAL).place);
    l.whole = false;
    w.load(l);
    assert!(w.list().scroll_height() > height, "its room is kept");
    assert!(near(w.y(104), was), "{was}, then {}", w.y(104));
}

#[test]
fn a_line_that_was_not_asked_of_whole_places_does_not_show() {
    let mut w = Window::open(range(100, 140));
    let mut l = stream(w.state, range(100, 140));
    l.whole = false;
    w.load(l);
    let _ = w.ask();
    w.app.settle();
    assert_eq!(w.app.text(".sstream-older").trim(), "");
}

/// Whether the stream asked: no engine runs, so an ask fails at once.
fn has_asked(w: &Window) -> bool {
    w.state.social.stream.older.get().line().is_some()
}

#[test]
fn a_list_too_short_to_scroll_asks_by_itself_an_empty_one_too() {
    for n in [0, 2] {
        let mut w = Window::open(range(0, n));
        assert!(!has_asked(&w), "nobody to ask");
        let mut l = stream(w.state, range(0, n));
        l.ask = Some(to(GENERAL).place);
        w.load(l);
        assert!(has_asked(&w), "with {n} messages");
    }
}

#[test]
fn a_tab_laid_out_just_as_the_one_before_asks_for_its_own() {
    let mut w = Window::open(range(0, 2));
    w.state.social.stream.reset();
    let mut l = stream(w.state, range(0, 2));
    l.view = "v".into();
    l.ask = Some(to(GENERAL).place);
    w.load(l);
    assert!(has_asked(&w));
}

#[test]
fn a_full_list_asks_once_scrolled_near_its_top() {
    let mut w = Window::open(range(100, 140));
    let mut l = stream(w.state, range(100, 140));
    l.ask = Some(to(GENERAL).place);
    w.load(l);
    assert!(!has_asked(&w));
    w.scroll_to(NEAR_TOP + 50.0);
    assert!(!has_asked(&w));
    w.scroll_to(NEAR_TOP - 50.0);
    assert!(has_asked(&w));
}

#[test]
fn a_page_that_lands_is_not_followed_by_another_until_its_top_is_near() {
    let mut w = Window::open(range(100, 140));
    w.scroll_to(10.0);
    let mut l = stream(w.state, range(40, 140));
    l.ask = Some(to(GENERAL).place);
    w.load(l);
    assert!(!has_asked(&w));
}

#[test]
fn the_store_shows_more_by_itself_when_a_page_does_not_fill_the_list() {
    let mut w = Window::open(range(0, 2));
    let mut l = stream(w.state, range(0, 2));
    l.older = true;
    w.load(l);
    assert_eq!(w.state.social.stream.limit.get(), 2 * PAGE);
}
