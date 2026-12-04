use super::*;
use crate::social_test_world::{ADA, GENERAL, to, world};
use postrinch_commands::BuiltInView;

#[test]
fn only_what_is_open_and_shown_whole_marks_read() {
    let general = to(GENERAL).place;
    let loaded = Loaded {
        view: "v".into(),
        tab: Some(general.clone()),
        whole: true,
        messages: Vec::new(),
        older: false,
        ask: None,
        limit: PAGE,
        at: Stamp::default(),
        places: Vec::new(),
        thread: None,
        list: false,
        replies: Default::default(),
        kept: None,
    };
    assert!(marks(&loaded, "v", Some(&general)));
    assert!(!marks(&loaded, "other", Some(&general)));
    assert!(!marks(&loaded, "v", None), "another tab opened since");
    let listed = Loaded {
        list: true,
        ..loaded.clone()
    };
    assert!(!marks(&listed, "v", Some(&general)), "a list");
    let filtered = Loaded {
        whole: false,
        ..loaded
    };
    assert!(!marks(&filtered, "v", Some(&general)));
}

#[test]
fn the_accounts_something_was_marked_for_are_named_once() {
    let w = world();
    w.put("m1", "bob@far.example", 1);
    w.put("m2", "bob@far.example", 2);
    let up_to = |id: &str| (ADA.to_owned(), GENERAL.to_owned(), id.to_owned());
    let both = vec![up_to("m1"), up_to("m2")];
    let errors = NoticeBoard::new();
    let mark = |unread| mark_read(&w.commands, errors, unread);
    assert_eq!(mark(both.clone()), [ADA]);
    assert!(mark(both).is_empty());
    assert_eq!(errors.shown(), None);
    w.put("m3", "bob@far.example", 3);
    let gone = (ADA.to_owned(), "nowhere".to_owned(), "x".to_owned());
    assert_eq!(mark(vec![up_to("m3"), gone.clone()]), [ADA]);
    assert!(errors.shown().is_some());
    assert!(mark(vec![up_to("m3")]).is_empty());
    assert!(errors.shown().is_some(), "marking another place is not it");
    errors.gone(Thing::place(ADA, &gone.1));
    assert_eq!(errors.shown(), None);
}

/// The window's own watchers and loads: what a load of the stream came to
/// is told while that stream is on screen, until it loads.
#[test]
fn a_streams_failed_load_is_told_while_it_is_open() {
    let w = world();
    w.view();
    let state = State::with(crate::appearance::Settings::default());
    state.watch_gone();
    state.social.views.set(w.commands.social_views().unwrap());
    state.social.open.set("both".into());
    state.view.set(View::Social);
    let load = || {
        let ask = StreamAsk {
            view: state.social.open.get(),
            tab: state.social.open_tab(),
            limit: PAGE,
            thread: None,
            keep: None,
            older: Wants::default(),
            reaches: None,
            apart: Vec::new(),
            list: false,
            replies: Default::default(),
        };
        state.loading_stream(&ask)
    };
    let told = || state.error.shown().is_some();
    load().failed("no");
    assert!(told());
    load().done();
    assert!(!told(), "it loaded");
    load().failed("no");
    let late = load();
    state.view.set(View::Mail);
    assert!(!told(), "Social is left");
    late.failed("no");
    assert!(!told(), "and the load fails then");
    state.view.set(View::Social);
    assert!(!told(), "nothing comes back");
    load().failed("no");
    let places = w.commands.social_view_places("both").unwrap();
    state.social.places.set(("both".into(), places));
    assert!(told(), "All is still open");
    state.choose_social_tab(Some(to(GENERAL).place));
    assert!(!told(), "another tab is open");
    load().failed("no");
    state.open_social_view("nowhere");
    assert!(!told(), "another view is open");
}

#[test]
fn all_channels_streams_only_the_channel_opened_from_it() {
    let w = world();
    let views = w.commands.social_views().unwrap();
    let all = views
        .iter()
        .find(|e| e.built_in == Some(BuiltInView::AllChannels));
    let general = to(GENERAL).place;
    assert_eq!(reads(all.unwrap(), None), None);
    assert_eq!(reads(all.unwrap(), Some(&general)), Some(Reads::Stream));

    let state = State::with(crate::appearance::Settings::default());
    state.watch_gone();
    state.social.views.set(views);
    state.view.set(View::Social);
    let ask = crate::social_load::Ask {
        open: postrinch_commands::ALL_CHANNELS.into(),
        panel: false,
        writer: false,
    };
    crate::social_load::answer(&w.commands, state, ask);
    state.open_social_view(postrinch_commands::ALL_CHANNELS);
    assert_eq!(state.shown_stream(), None);
    state.open_directory_channel(general.clone());
    let shown = Thing::stream(postrinch_commands::ALL_CHANNELS, Some(&general));
    assert_eq!(state.shown_stream(), Some(shown));
}

/// Ada's message with Bob's reply to it, its thread loaded in the view of
/// both channels, which is open.
fn with_thread() -> (crate::social_test_world::World, State, MessageAt) {
    let w = world();
    let view = w.view();
    let root = w.put("m1", ADA, 1);
    let mut reply = crate::social_test_world::message(GENERAL, "r1", "bob@far.example", 2);
    reply.parent = Some("m1".into());
    w.store.put_social_message(&reply, "hi").unwrap();
    let state = State::with(crate::appearance::Settings::default());
    state.social.views.set(w.commands.social_views().unwrap());
    state.view.set(View::Social);
    state.social.open.set(view.clone());
    state.social.stream.thread.set(Some(root.clone()));
    let thread = w.commands.social_thread(ADA, GENERAL, "m1").unwrap();
    let thread = thread.unwrap();
    let shown = |item| Shown {
        item,
        html: String::new(),
        place: None,
        media: Vec::new(),
        answering: None,
    };
    let loaded = Loaded {
        view,
        tab: None,
        whole: true,
        messages: Vec::new(),
        older: false,
        ask: None,
        limit: PAGE,
        at: Stamp::default(),
        places: Vec::new(),
        thread: Some(LoadedThread {
            at: root.clone(),
            place: w.commands.social_place(ADA, GENERAL).unwrap(),
            root: shown(thread.root),
            replies: thread.replies.into_iter().map(shown).collect(),
        }),
        list: false,
        replies: Default::default(),
        kept: None,
    };
    state.social.stream.loaded.set(Some(loaded));
    (w, state, root)
}

#[test]
fn a_reply_is_marked_read_only_while_its_thread_is_shown() {
    let (w, state, root) = with_thread();
    let unread = || {
        let thread = w.commands.social_thread(ADA, GENERAL, "m1").unwrap();
        thread.unwrap().replies[0].message.unread
    };
    let mark = || state.mark_shown_read(&state.social.stream.loaded.get().unwrap());
    // The panel has its place.
    state.toggle_social_edit("both");
    mark();
    assert!(unread());
    // Another thread opens as the panel closes, before it is loaded.
    state.finish_social_edit();
    state.social.stream.thread.set(Some(w.put("m2", ADA, 3)));
    mark();
    assert!(unread());
    // Or the view opens again, with no thread.
    state.social.stream.thread.set(None);
    mark();
    assert!(unread());
    state.social.stream.thread.set(Some(root));
    mark();
    assert!(!unread());
}

/// A call channel shows its call, not its messages: what it holds is not
/// marked read for being loaded.
#[test]
fn a_call_channels_messages_are_not_marked_read() {
    let (w, state, _root) = with_thread();
    let general = to(GENERAL).place;
    let open = state.social.open.get();
    let as_kind = |kind: &str| {
        let mut places = w.commands.social_view_places(&open).unwrap();
        for p in &mut places {
            if p.place.id == GENERAL {
                p.place.object["type"] = serde_json::json!(kind);
            }
        }
        state.social.places.set((open.clone(), places));
    };
    state.social.tab.set(Some(general.clone()));
    state.social.stream.loaded.update(|l| {
        if let Some(l) = l {
            l.tab = Some(general.clone());
        }
    });
    let unread = || {
        let thread = w.commands.social_thread(ADA, GENERAL, "m1").unwrap();
        thread.unwrap().replies[0].message.unread
    };
    let mark = || state.mark_shown_read(&state.social.stream.loaded.get().unwrap());
    as_kind("call");
    mark();
    assert!(unread());
    as_kind("text");
    mark();
    assert!(!unread(), "a text channel's are");
}
