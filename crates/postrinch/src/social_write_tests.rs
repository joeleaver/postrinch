use super::*;
use crate::social_stream::{Loaded, PAGE};
use crate::social_stream_older::Line;
use crate::social_stream_shown::Shown;
use crate::social_test_world::{GENERAL, HELP, message, to, world};

fn state() -> State {
    let state = State::new();
    state.social.open.set("v".into());
    show(state, Some(GENERAL));
    state
}

/// The stream loaded as it is asked for now.
fn show(state: State, ask: Option<&str>) {
    state.social.stream.loaded.set(Some(loaded(state, ask)));
}

/// The stream as loaded when asked for now.
fn loaded(state: State, ask: Option<&str>) -> Loaded {
    let stream = state.social.stream;
    Loaded {
        view: "v".into(),
        tab: None,
        whole: true,
        messages: Vec::new(),
        older: false,
        ask: ask.map(|id| to(id).place),
        limit: stream.limit.get(),
        at: stream.older.get().wants().at,
        places: Vec::new(),
        thread: None,
        list: false,
        replies: Default::default(),
        kept: None,
    }
}

/// An ask as it would be out.
fn asked(state: State, id: &str) -> Asked {
    let mut asked = None;
    state
        .social
        .stream
        .older
        .update(|o| asked = o.ask(to(id).place));
    asked.unwrap()
}

fn page(shown: usize) -> Answer {
    Answer::Page { shown, more: true }
}

#[test]
fn a_page_raises_what_is_shown_by_all_it_holds() {
    let state = state();
    let asked = asked(state, GENERAL);
    state.older_social_came(&asked, page(80));
    assert_eq!(state.social.stream.limit.get(), PAGE.max(80));
    assert_eq!(state.social.stream.older.get().line(), None);
}

#[test]
fn an_answer_for_a_view_left_shows_nothing_here() {
    let state = state();
    let asked = asked(state, GENERAL);
    state.social.stream.reset();
    let before = state.social.stream.older.get();
    state.older_social_came(&asked, page(80));
    assert_eq!(state.social.stream.limit.get(), PAGE);
    assert_eq!(state.social.stream.older.get(), before);
}

#[test]
fn a_failure_leaves_what_is_shown() {
    let state = state();
    let asked = asked(state, GENERAL);
    state.older_social_came(&asked, Answer::Failed { retry: true });
    assert_eq!(state.social.stream.limit.get(), PAGE);
    let line = state.social.stream.older.get().line();
    assert_eq!(line, Some(Line::Failed { retry: true }));
}

#[test]
fn going_back_shows_more_of_the_store_then_asks() {
    let _w = world();
    let state = state();
    state
        .social
        .stream
        .loaded
        .update(|l| l.as_mut().unwrap().older = true);
    state.go_back_social(false);
    assert_eq!(state.social.stream.limit.get(), PAGE);
    state.go_back_social(true);
    assert_eq!(state.social.stream.limit.get(), 2 * PAGE);
    show(state, Some(HELP));
    state.go_back_social(true);
    // No engine runs here, so the ask fails for good at once.
    let older = state.social.stream.older.get();
    assert_eq!(older.line(), Some(Line::Failed { retry: false }));
    assert_eq!(older.wants().skip, [to(HELP).place]);
}

#[test]
fn a_stream_of_another_view_or_tab_is_not_gone_back_in() {
    let _w = world();
    let state = state();
    state.social.open.set("w".into());
    state.go_back_social(true);
    assert_eq!(state.social.stream.older.get().line(), None);
}

/// What is open failed to load, and what shows is what was open before:
/// going back in it loads what is open again, once for each failure.
#[test]
fn a_stream_that_failed_to_load_loads_again_when_gone_back_in() {
    let _w = world();
    let state = state();
    let stream = state.social.stream;
    state.choose_social_tab(Some(to(HELP).place));
    // Its load is on its way: nothing is asked again.
    state.go_back_social(true);
    assert_eq!(stream.again.get(), 0);
    stream.failed.set(true);
    state.go_back_social(false);
    assert_eq!(stream.again.get(), 1);
    assert!(!stream.failed.get());
    // Asked again: until that fails too, nothing more.
    state.go_back_social(true);
    assert_eq!(stream.again.get(), 1);
    stream.failed.set(true);
    state.go_back_social(true);
    assert_eq!(stream.again.get(), 2);
    // Nothing older was asked of what shows, which is not open.
    assert_eq!(stream.older.get().line(), None);
}

#[test]
fn a_failed_load_of_what_shows_leaves_going_back_as_it_was() {
    let _w = world();
    let state = state();
    let stream = state.social.stream;
    stream.failed.set(true);
    state.go_back_social(true);
    assert_eq!(stream.again.get(), 0);
    // A view or tab opened starts afresh.
    state.choose_social_tab(Some(to(HELP).place));
    assert!(!stream.failed.get());
}

#[test]
fn opening_another_view_or_tab_starts_afresh() {
    let state = state();
    asked(state, GENERAL);
    state.social.stream.reading_back.set(true);
    state.choose_social_tab(Some(to(HELP).place));
    assert!(!state.social.stream.reading_back.get());
    assert_eq!(state.social.stream.older.get().line(), None);
}

/// Each action's error on a message goes once the same succeeds on it, and
/// no other action's does.
#[test]
fn a_messages_error_goes_once_its_action_succeeds() {
    type Act = fn(State, &SocialItem);
    let acts: [Act; 3] = [
        |s, i| s.react_social(i, "heart"),
        |s, i| s.mark_social_unread(i),
        |s, i| {
            s.ask_delete_social(i);
            s.delete_social();
        },
    ];
    let w = world();
    for (n, act) in acts.into_iter().enumerate() {
        let state = State::with(crate::appearance::Settings::default());
        let told = || state.error.shown().is_some();
        let put = |place: &str, id: &str| {
            let at = w.put_in(place, id, "ada@groups.example", 1);
            let t = w.commands.social_thread(&at.account, place, id);
            t.unwrap().expect("it is kept").root
        };
        let id = format!("m{n}");
        let (kept, other) = (put(GENERAL, &id), put(GENERAL, &format!("other{n}")));
        let mut lost = kept.clone();
        lost.message.place = HELP.into();
        act(state, &lost);
        assert!(told(), "there is no such message there");
        act(state, &other);
        assert!(told(), "it succeeded on another message");
        act(state, &kept);
        assert!(told(), "nor is this the one that failed");
        put(HELP, &id);
        act(state, &lost);
        assert!(!told(), "it succeeded");
    }
}

/// The stream loaded with `items`, at once.
fn show_items(state: State, items: &[SocialItem]) {
    let shown = |item: &SocialItem| Shown {
        item: item.clone(),
        html: String::new(),
        place: None,
        media: Vec::new(),
        answering: None,
    };
    let messages = items.iter().map(shown).collect();
    let loaded = Loaded {
        messages,
        ..loaded(state, None)
    };
    state.social.stream.loaded.set(Some(loaded));
}

/// An error on a message stays while the message shows, and goes once it
/// doesn't: a post sent shows under its provider's id, a message deleted
/// by its provider shows a tombstone with nothing to act on, and another
/// stream shows other messages.
#[test]
fn a_messages_error_goes_once_the_message_no_longer_shows() {
    type Then = fn(&mut SocialItem) -> bool;
    let ways: [(&str, Then); 3] = [
        ("sent", |i| {
            i.message.id = "provider-id".into();
            i.posted = true;
            true
        }),
        ("deleted by someone", |i| {
            i.message.deleted = true;
            true
        }),
        ("still there", |i| {
            i.replies = 2;
            false
        }),
    ];
    let _w = world();
    for (way, then) in ways {
        let state = State::with(crate::appearance::Settings::default());
        state.watch_gone();
        let mut post = SocialItem {
            message: message(HELP, "client-id", "ada@groups.example", 1),
            posted: false,
            replies: 0,
            pending: None,
            apart: false,
            newest_unread_reply: None,
            quote: None,
        };
        show_items(state, std::slice::from_ref(&post));
        // There is no such message: it fails.
        state.react_social(&post, "heart");
        assert!(state.error.shown().is_some(), "{way}");
        let gone = then(&mut post);
        show_items(state, &[post]);
        assert_eq!(state.error.shown().is_none(), gone, "{way}");
    }
}

/// Leaving the stream takes its messages' errors with it.
#[test]
fn a_messages_error_goes_with_its_stream() {
    let _w = world();
    let state = State::with(crate::appearance::Settings::default());
    state.watch_gone();
    let post = SocialItem {
        message: message(HELP, "m", "ada@groups.example", 1),
        posted: true,
        replies: 0,
        pending: None,
        apart: false,
        newest_unread_reply: None,
        quote: None,
    };
    show_items(state, std::slice::from_ref(&post));
    state.react_social(&post, "heart");
    assert!(state.error.shown().is_some());
    show_items(state, &[]);
    assert!(state.error.shown().is_none());
}
