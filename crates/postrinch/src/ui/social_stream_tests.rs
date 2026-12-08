//! The stream laid out in a window of its own, off screen: where it is
//! scrolled to as it loads, and when it goes further back.

use super::*;
use crate::social_stream::PAGE;
use crate::social_stream_older::Answer;
use crate::social_test_world::{ADA, GENERAL, HELP, to};
use crate::ui::social_test_window::{Window, at, minutes, stream};

const BOB: &str = "bob@far.example";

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
fn what_is_read_back_near_the_end_stays_when_ones_above_go() {
    let mut w = Window::open(range(100, 140));
    let list = w.list();
    w.scroll_to(list.scroll_height() - list.client_height() - 100.0);
    assert!(w.state.social.stream.reading_back.get());
    let was = w.y(130);
    // More goes above than was left below: layout clamps the scroll.
    w.show(range(106, 140));
    assert!(near(w.y(130), was), "{was}, then {}", w.y(130));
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
    let asked = w.ask();
    w.state.social.stream.older.update(|o| {
        let page = Answer::Page {
            shown: 0,
            more: true,
        };
        o.answered(&asked, page);
    });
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
fn a_filtered_view_shows_its_own_ask_and_not_one_from_before() {
    let mut w = Window::open(range(100, 140));
    let mut l = stream(w.state, range(100, 140));
    l.whole = false;
    l.ask = Some(to(GENERAL).place);
    w.load(l);
    w.app.settle();
    assert_eq!(w.app.text(".sstream-older").trim(), "Look further back");
    let _ = w.ask();
    w.app.settle();
    // Asking: the line says so, and there is nothing to press meanwhile.
    assert_eq!(
        w.app.text(".sstream-older").trim(),
        "Getting older messages\u{2026}"
    );
    // The view is opened again, as from the sidebar: what was asked for
    // the last showing is not this one's.
    w.state.open_social_view("v");
    let mut l = stream(w.state, range(100, 140));
    l.whole = false;
    w.load(l.clone());
    w.app.settle();
    assert_eq!(w.app.text(".sstream-older").trim(), "");
    // Filtered again, it offers its own "Look further back", not the ask
    // still out for the last.
    l.ask = Some(to(GENERAL).place);
    w.load(l);
    w.app.settle();
    assert_eq!(w.app.text(".sstream-older").trim(), "Look further back");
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

#[test]
fn the_view_or_tab_open_already_opened_again_goes_to_its_newest() {
    let open: [fn(State); 2] = [
        |state| state.open_social_view("v"),
        |state| state.choose_social_tab(None),
    ];
    for open in open {
        let mut w = Window::open(range(100, 140));
        w.scroll_to(60.0);
        open(w.state);
        w.app.settle();
        w.show(range(90, 140));
        assert!(w.left() < 12.0, "{}", w.left());
        assert!(!w.state.social.stream.reading_back.get());
    }
}

#[test]
fn the_persons_own_message_becoming_the_newest_again_moves_nothing() {
    for posted in [true, false] {
        let with_own = |until: i64| {
            let mut all = range(100, until);
            all[38] = at(138, ADA);
            all[38].item.posted = posted;
            all
        };
        let mut w = Window::open(with_own(140));
        w.scroll_to(60.0);
        let was = w.y(104);
        // The newest went away (deleted, or given up).
        w.show(with_own(139));
        assert!(near(w.y(104), was), "{was}, then {}", w.y(104));
        assert!(w.state.social.stream.reading_back.get());
    }
}

#[test]
fn the_persons_own_message_moves_nothing_once_it_is_posted() {
    let with_own = |id: &str, posted: bool| {
        let mut own = at(140, ADA);
        own.item.posted = posted;
        own.item.message.id = id.into();
        own.item.message.message = serde_json::json!({"clientMessageId": "local"});
        let mut all = range(100, 140);
        all.push(own);
        all
    };
    let mut w = Window::open(with_own("local", false));
    w.scroll_to(60.0);
    let was = w.y(104);
    // Its provider gives it an id of its own.
    w.show(with_own("theirs", true));
    assert!(near(w.y(104), was), "{was}, then {}", w.y(104));
    assert!(w.state.social.stream.reading_back.get());
}

#[test]
fn scrolling_what_was_open_before_does_not_read_back_in_what_is_open_now() {
    let mut w = Window::open(range(100, 140));
    // Until it is loaded, the one before shows.
    w.state.choose_social_tab(Some(to(HELP).place));
    w.app.settle();
    w.scroll_to(60.0);
    assert!(!w.state.social.stream.reading_back.get());
    w.show(range(100, 140));
    w.scroll_to(60.0);
    assert!(w.state.social.stream.reading_back.get());
}

#[test]
fn a_late_load_of_what_was_open_before_does_not_read_back_either() {
    let mut w = Window::open(range(100, 140));
    w.scroll_to(60.0);
    let late = stream(w.state, range(99, 140));
    w.state.choose_social_tab(Some(to(HELP).place));
    w.load(late);
    assert!(!w.state.social.stream.reading_back.get());
}

#[test]
fn a_stream_of_another_view_or_tab_is_not_what_is_open() {
    let w = Window::open(range(0, 2));
    let now = stream(w.state, range(0, 2));
    assert!(w.state.is_open_social(&now));
    let view = Loaded {
        view: "other".into(),
        ..now.clone()
    };
    assert!(!w.state.is_open_social(&view));
    let tab = Loaded {
        tab: Some(to(HELP).place),
        ..now
    };
    assert!(!w.state.is_open_social(&tab));
}
