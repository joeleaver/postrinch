use super::*;
use crate::notice_object::Thing;
use crate::social_stream::OpenMenu;
use crate::social_test_world::{ADA, GENERAL, message, world};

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

#[test]
fn opening_another_view_or_tab_closes_the_post() {
    let w = world();
    w.put("p1", ADA, 1);
    let loaded = crate::social_reader_load::load(&w.commands, &at("p1"))
        .unwrap()
        .unwrap();
    let state = State::new();
    let reader = state.social.reader;
    let p1 = Thing::social_message(&loaded.root.message);
    let open = |state: State| {
        state.open_social_post(at("p1"));
        reader.loaded.set(Some(loaded.clone()));
        let shown = state.shown_messages().unwrap_or_default();
        assert!(shown.contains(&p1), "{shown:?}");
    };
    open(state);
    state.open_social_view("another");
    assert_eq!(reader.open.get(), None, "another view");
    let shown = state.shown_messages().unwrap_or_default();
    assert!(!shown.contains(&p1), "its messages no longer shown");
    open(state);
    state.choose_social_tab(None);
    assert_eq!(reader.open.get(), None, "another tab");
}

#[test]
fn a_post_shown_is_marked_read_with_its_replies() {
    let w = world();
    let bob = "bob@a.example";
    let mut post = message(GENERAL, "p1", bob, 1);
    post.kind = "memo".into();
    w.store.put_social_message(&post, "memo").unwrap();
    let mut reply = message(GENERAL, "r1", "carol@a.example", 2);
    reply.parent = Some("p1".into());
    w.store.put_social_message(&reply, "reply").unwrap();
    let load = || {
        crate::social_reader_load::load(&w.commands, &at("p1"))
            .unwrap()
            .unwrap()
    };
    let unread = |l: &LoadedPost| {
        let replies = l.replies.iter().map(|r| r.item.message.unread);
        std::iter::once(l.root.message.unread)
            .chain(replies)
            .collect::<Vec<_>>()
    };
    let before = load();
    assert_eq!(unread(&before), [true, true]);

    let state = State::new();
    state.view.set(View::Social);
    state.load_social_post(|_| {});
    state.social.reader.loaded.set(Some(before));
    assert_eq!(unread(&load()), [true, true], "not until it is open");
    state.open_social_post(at("p1"));
    assert_eq!(unread(&load()), [false, false]);
}
