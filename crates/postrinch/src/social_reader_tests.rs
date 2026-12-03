use super::*;
use crate::social_stream::OpenMenu;
use crate::social_test_world::{ADA, GENERAL, world};

fn at(id: &str) -> MessageAt {
    MessageAt {
        account: ADA.into(),
        place: GENERAL.into(),
        id: id.into(),
    }
}

#[test]
fn opening_a_post_closes_the_thread_and_menu_and_closing_it_leaves_none() {
    let state = State::new();
    let stream = state.social.stream;
    stream.thread.set(Some(at("t1")));
    stream.menu.set(Some(OpenMenu {
        of: "t1".into(),
        react: false,
        above: false,
    }));
    state.open_social_post(at("p1"));
    assert_eq!(state.social.reader.open.get(), Some(at("p1")));
    assert_eq!(stream.thread.get(), None);
    assert_eq!(stream.menu.get(), None);
    state.close_social_post();
    assert_eq!(state.social.reader.open.get(), None);
}

#[test]
fn what_is_shown_is_what_was_loaded_for_the_post_open() {
    let w = world();
    w.put("p1", ADA, 1);
    let loaded = crate::social_reader_load::load(&w.commands, &at("p1"))
        .unwrap()
        .unwrap();
    let reader = ReaderUi::new();
    reader.loaded.set(Some(loaded.clone()));
    assert_eq!(reader.shown(), None, "nothing open");
    reader.open.set(Some(at("p2")));
    assert_eq!(reader.shown(), None, "loaded for another");
    reader.open.set(Some(at("p1")));
    assert_eq!(reader.shown(), Some(loaded));
}
