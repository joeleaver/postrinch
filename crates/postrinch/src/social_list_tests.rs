use std::cell::RefCell;
use std::rc::Rc;

use postrinch_commands::{ALL_CHANNELS, DRAFTS, HOME, MENTIONS, MESSAGES};

use super::*;
use crate::loader::Request;
use crate::social_stream::{PAGE, StreamAsk};
use crate::social_stream_older::Stamp;
use crate::social_test_world::{GENERAL, World, to, world};
use crate::state::View;

fn entry(w: &World, id: &str) -> SocialViewEntry {
    let views = w.commands.social_views().unwrap();
    views.into_iter().find(|e| e.view.id == id).unwrap()
}

/// A list of "both" as loaded, for the view and tab open.
fn list_of(view: &str) -> Loaded {
    Loaded {
        view: view.into(),
        tab: None,
        whole: false,
        messages: Vec::new(),
        older: false,
        ask: None,
        limit: PAGE,
        at: Stamp::default(),
        places: Vec::new(),
        thread: None,
        list: true,
        replies: Default::default(),
        kept: None,
    }
}

/// Social open on `view`, with what the window knows of the views.
fn open(w: &World, view: &str) -> State {
    let state = State::with(crate::appearance::Settings::default());
    state.social.views.set(w.commands.social_views().unwrap());
    state.social.open.set(view.into());
    state.view.set(View::Social);
    state
}

#[test]
fn home_and_a_view_read_as_a_list_list_their_posts() {
    let w = world();
    let both = w.view();
    let general = to(GENERAL).place;
    assert_eq!(reads(&entry(&w, HOME), None), Some(Reads::List));
    assert_eq!(reads(&entry(&w, MENTIONS), None), Some(Reads::Stream));
    assert_eq!(reads(&entry(&w, DRAFTS), None), None);
    assert_eq!(reads(&entry(&w, ALL_CHANNELS), None), None);
    let all = entry(&w, ALL_CHANNELS);
    assert_eq!(reads(&all, Some(&general)), Some(Reads::Stream));
    assert_eq!(reads(&entry(&w, MESSAGES), None), None);
    assert_eq!(reads(&entry(&w, &both), None), Some(Reads::Stream));
    let mut listed = entry(&w, &both);
    listed.view.read_as = ReadAs::List;
    assert_eq!(reads(&listed, None), Some(Reads::List));
    // Messages reads as a stream, however it is saved.
    let mut messages = entry(&w, MESSAGES);
    messages.view.read_as = ReadAs::List;
    assert_eq!(reads(&messages, Some(&general)), Some(Reads::Stream));
}

/// Home was blank: nothing loaded for a view read as a list.
#[test]
fn opening_home_loads_its_posts_as_a_list() {
    let w = world();
    let state = open(&w, HOME);
    assert!(state.social_lists());
    let asked: Rc<RefCell<Vec<StreamAsk>>> = Rc::default();
    let into = asked.clone();
    state.load_social_stream(move |request| {
        if let Request::SocialStream(ask, _) = request {
            into.borrow_mut().push(*ask);
        }
    });
    let asked = asked.borrow();
    let ask = asked.last().expect("Home's posts are asked for");
    assert_eq!(ask.view, HOME);
    assert!(ask.list);
    assert_eq!(ask.thread, None);
    assert_eq!(
        state.shown_stream(),
        Some(crate::notice_object::Thing::stream(HOME, None))
    );
}

#[test]
fn only_the_open_views_list_shows() {
    let w = world();
    let state = open(&w, HOME);
    state.social.stream.loaded.set(Some(list_of(HOME)));
    assert_eq!(state.shown_list().map(|l| l.view), Some(HOME.to_owned()));
    // Another view's, and a stream of Home, are not.
    state.social.stream.loaded.set(Some(list_of("both")));
    assert_eq!(state.shown_list(), None);
    let stream = Loaded {
        list: false,
        ..list_of(HOME)
    };
    state.social.stream.loaded.set(Some(stream));
    assert_eq!(state.shown_list(), None);
}

#[test]
fn reading_down_a_list_keeps_what_shows_and_near_its_end_shows_more() {
    let w = world();
    let state = open(&w, HOME);
    let stream = state.social.stream;
    let at = stream.older.with(|o| o.wants().at);
    let loaded = Loaded {
        at,
        older: true,
        ..list_of(HOME)
    };
    stream.loaded.set(Some(loaded));
    state.social_list_moved(true, false);
    assert!(stream.reading_back.get());
    assert_eq!(stream.limit.get(), PAGE, "not near the end");
    state.social_list_moved(true, true);
    assert_eq!(stream.limit.get(), 2 * PAGE, "a page more of the store");
    state.social_list_moved(false, false);
    assert!(!stream.reading_back.get());
}

#[test]
fn trying_a_failed_list_again_loads_it_again() {
    let w = world();
    let state = open(&w, HOME);
    let stream = state.social.stream;
    stream.failed.set(true);
    let before = stream.again.get();
    state.load_social_list_again();
    assert!(!stream.failed.get());
    assert_eq!(stream.again.get(), before + 1);
}
