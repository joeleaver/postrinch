use postrinch_commands::MENTIONS;

use super::*;
use crate::social_stream_older::{Older, Wants};
use crate::social_stream_shown::to_mark;
use crate::social_test_world::{ADA, GENERAL, HELP, World, to, world};

const BOB: &str = "bob@far.example";

fn ask(limit: usize) -> StreamAsk {
    StreamAsk {
        view: "both".into(),
        tab: None,
        limit,
        thread: None,
        keep: None,
        older: Wants::default(),
        reaches: None,
        apart: Vec::new(),
        list: false,
        replies: Default::default(),
    }
}

fn reach(id: &str, below: i64) -> Reach {
    Reach {
        place: to(id).place,
        below,
    }
}

fn ids(l: &Loaded) -> Vec<String> {
    l.messages.iter().map(|s| s.message().id.clone()).collect()
}

fn load_with(w: &World, ask: &StreamAsk, reaches: &[Reach]) -> Loaded {
    w.view();
    load(&w.commands, ask, |places| {
        reaches
            .iter()
            .filter(|r| places.iter().any(|p| is_place(p, &r.place)))
            .cloned()
            .collect()
    })
    .unwrap()
    .expect("what it is of is known")
}

/// #general back to 1, #help back to 5.
fn two_places() -> World {
    let w = world();
    for at in 1..=8 {
        let place = if at >= 5 && at % 2 == 1 {
            HELP
        } else {
            GENERAL
        };
        w.put_in(place, &format!("m{at}"), BOB, at);
    }
    w
}

#[test]
fn all_shows_nothing_below_where_a_place_may_have_gaps() {
    let w = two_places();
    let l = load_with(&w, &ask(50), &[reach(GENERAL, 1), reach(HELP, 5)]);
    assert_eq!(ids(&l), ["m5", "m6", "m7", "m8"]);
    assert!(!l.older);
    assert_eq!(l.ask, Some(to(HELP).place));
}

#[test]
fn what_the_floor_lets_show_and_the_limit_does_not_waits_in_the_store() {
    let w = two_places();
    let l = load_with(&w, &ask(2), &[reach(HELP, 5)]);
    assert_eq!(ids(&l), ["m7", "m8"]);
    assert!(l.older);
}

#[test]
fn what_the_floor_hides_is_not_offered_from_the_store() {
    let w = two_places();
    // The limit leaves more in the store, but all of it is below the floor.
    let l = load_with(&w, &ask(4), &[reach(HELP, 7)]);
    assert_eq!(ids(&l), ["m7", "m8"]);
    assert!(!l.older);
}

#[test]
fn a_tab_shows_all_that_is_kept_of_its_place() {
    let w = two_places();
    let ask = StreamAsk {
        tab: Some(to(GENERAL).place),
        ..ask(50)
    };
    // A conversation's sides may go back unevenly: nothing of it is hidden.
    let l = load_with(&w, &ask, &[reach(GENERAL, 6), reach(HELP, 7)]);
    assert_eq!(ids(&l), ["m1", "m2", "m3", "m4", "m6", "m8"]);
    assert_eq!(l.ask, Some(to(GENERAL).place), "its own place alone");
}

#[test]
fn a_filtered_view_shows_all_it_holds_and_asks_the_place_going_least_far_back() {
    let w = world();
    let mut m = crate::social_test_world::message(GENERAL, "m1", BOB, 1);
    m.mentions_me = true;
    w.store.put_social_message(&m, "hi").unwrap();
    let ask = StreamAsk {
        view: MENTIONS.into(),
        ..ask(50)
    };
    let l = load_with(&w, &ask, &[reach(GENERAL, 1), reach(HELP, 5)]);
    // Below HELP's reach, so "All" of a whole view would hide it.
    assert_eq!(ids(&l), ["m1"]);
    // "Look further back" goes on where least is kept.
    assert_eq!(l.ask, Some(to(HELP).place));
}

#[test]
fn a_place_nothing_is_kept_of_is_asked_and_hides_nothing() {
    let w = two_places();
    let l = load_with(&w, &ask(50), &[reach(GENERAL, 1), reach(HELP, i64::MAX)]);
    assert_eq!(l.messages.len(), 8);
    assert_eq!(l.ask, Some(to(HELP).place));
}

#[test]
fn without_an_engine_there_is_no_floor_and_nobody_to_ask() {
    let w = two_places();
    let l = load_with(&w, &ask(50), &[]);
    assert_eq!((l.messages.len(), l.ask), (8, None));
}

#[test]
fn new_messages_push_none_out_while_the_person_reads_back() {
    let w = world();
    let oldest = w.put("m0", BOB, 100);
    for at in 1..200 {
        w.put(&format!("m{at}"), BOB, 100 + at);
    }
    let keep = Some(Keep {
        at: oldest,
        created: 100,
    });
    let held = StreamAsk { keep, ..ask(50) };
    let l = load_with(&w, &held, &[]);
    // Every one down to it, each once, in order.
    let ids: Vec<_> = l.messages.iter().map(|m| m.message().id.clone()).collect();
    let all: Vec<_> = (0..200).map(|at| format!("m{at}")).collect();
    assert_eq!(ids, all);
    assert!(!l.older);
    assert_eq!(l.limit, 50, "the limit itself is as it was");
    assert_eq!(load_with(&w, &ask(50), &[]).messages.len(), 50);
}

#[test]
fn one_kept_that_is_gone_stops_where_it_was() {
    let w = world();
    for at in 0..200 {
        w.put(&format!("m{at}"), BOB, 100 + at);
    }
    let keep = Some(Keep {
        at: MessageAt {
            account: ADA.into(),
            place: GENERAL.into(),
            id: "gone".into(),
        },
        created: 200,
    });
    let l = load_with(&w, &StreamAsk { keep, ..ask(50) }, &[]);
    assert!((100..=150).contains(&l.messages.len()));
    assert!(l.older);
}

#[test]
fn one_made_at_the_same_time_is_not_taken_for_the_one_kept() {
    let w = world();
    let first = w.put("a", BOB, 100);
    w.put("b", BOB, 100);
    let keep = Some(Keep {
        at: first,
        created: 100,
    });
    let l = load_with(&w, &StreamAsk { keep, ..ask(1) }, &[]);
    assert_eq!(ids(&l), ["a", "b"]);
}

#[test]
fn what_the_person_reads_is_not_hidden_by_a_floor_that_rises() {
    let w = two_places();
    let keep = Some(Keep {
        at: MessageAt {
            account: ADA.into(),
            place: GENERAL.into(),
            id: "m2".into(),
        },
        created: 2,
    });
    let l = load_with(&w, &StreamAsk { keep, ..ask(50) }, &[reach(HELP, 5)]);
    assert_eq!(l.messages.first().unwrap().message().id, "m2");
}

#[test]
fn a_page_newer_than_the_oldest_shown_takes_its_place_among_them() {
    let w = two_places();
    let both = [reach(GENERAL, 1), reach(HELP, i64::MAX)];
    assert_eq!(ids(&load_with(&w, &ask(50), &both)).len(), 8);
    // #help's page holds messages made among #general's.
    w.put_in(HELP, "h1", BOB, 2);
    w.put_in(HELP, "h2", BOB, 4);
    let l = load_with(&w, &ask(50), &[reach(GENERAL, 1), reach(HELP, 1)]);
    let expected = ["m1", "m2", "h1", "m3", "m4", "h2", "m5", "m6", "m7", "m8"];
    let mut sorted = ids(&l);
    let in_time: Vec<i64> = l.messages.iter().map(|s| s.message().created).collect();
    assert!(in_time.is_sorted());
    sorted.sort();
    let mut all = expected.map(str::to_owned).to_vec();
    all.sort();
    assert_eq!(sorted, all, "each once");
}

#[test]
fn older_messages_mark_nothing_read_but_the_newest_shown() {
    let w = world();
    let mut old = crate::social_test_world::message(HELP, "old", BOB, 1);
    old.unread = false;
    w.store.put_social_message(&old, "hi").unwrap();
    w.put("new", BOB, 9);
    let before = ask(50);
    let l = load_with(&w, &before, &[]);
    let marks = to_mark(l.messages.iter().map(|s| &s.item), &[]);
    assert_eq!(marks, [(ADA.into(), GENERAL.into(), "new".into())]);
}

#[test]
fn of_messages_made_at_one_time_showing_them_marks_the_later_read() {
    let w = world();
    // "10" came after "9", though it is the lesser as text.
    w.put("9", BOB, 100);
    w.put("10", BOB, 100);
    let l = load_with(&w, &ask(50), &[]);
    assert_eq!(ids(&l), ["9", "10"]);
    let marks = to_mark(l.messages.iter().map(|s| &s.item), &[]);
    assert_eq!(marks, [(ADA.into(), GENERAL.into(), "10".into())]);
}

#[test]
fn what_is_loaded_says_what_it_was_loaded_for() {
    let w = world();
    let mut older = Older::default();
    older.reset();
    let ask = StreamAsk {
        older: older.wants(),
        ..ask(70)
    };
    let l = load_with(&w, &ask, &[]);
    assert_eq!((l.limit, l.at), (70, older.wants().at));
}

#[test]
fn a_channel_opened_from_all_channels_is_read_by_itself_and_whole() {
    let w = two_places();
    let ask = StreamAsk {
        view: ALL_CHANNELS.into(),
        tab: Some(to(HELP).place),
        ..ask(50)
    };
    let l = load_with(&w, &ask, &[reach(GENERAL, 8), reach(HELP, 5)]);
    assert_eq!(ids(&l), ["m5", "m7"]);
    assert!(l.whole, "showing it marks it read");
    assert_eq!(l.places.len(), 1);
    assert!(is_place(&l.places[0], &to(HELP).place));
    assert_eq!(l.ask, Some(to(HELP).place), "it goes on at its provider");
}

#[test]
fn a_channel_opened_from_all_channels_goes_back_to_what_the_person_reads() {
    let w = two_places();
    let keep = Some(Keep {
        at: MessageAt {
            account: ADA.into(),
            place: GENERAL.into(),
            id: "m1".into(),
        },
        created: 1,
    });
    let ask = StreamAsk {
        view: ALL_CHANNELS.into(),
        tab: Some(to(GENERAL).place),
        keep,
        ..ask(1)
    };
    let l = load_with(&w, &ask, &[]);
    assert_eq!(l.messages.first().unwrap().message().id, "m1");
}

/// A load that fails says so, for the stream to be loaded again (see
/// `go_back_social`); one that ends says it no longer is.
#[test]
fn a_load_says_whether_it_failed() {
    let w = two_places();
    w.view();
    let state = crate::state::State::new();
    let stream = state.social.stream;
    let attempt = || state.error.start_unasked("load a stream", "both");
    let mut gone = ask(PAGE);
    gone.view = "no such view".into();
    answer(&w.commands, state, gone, attempt());
    assert!(stream.failed.get());
    assert_eq!(stream.loaded.get(), None);
    answer(&w.commands, state, ask(PAGE), attempt());
    assert!(!stream.failed.get());
    assert!(stream.loaded.get().is_some());
}

/// Removed from the group of a channel opened from All channels: its load
/// is no failure, says nothing in the title bar, and shows nothing.
#[test]
fn a_channel_gone_from_all_channels_is_no_error() {
    let w = two_places();
    w.view();
    let state = crate::state::State::new();
    let stream = state.social.stream;
    let mut gone = to(HELP).place;
    gone.id = "https://groups.example/api/groups/g1/channels/gone".into();
    let ask = StreamAsk {
        view: ALL_CHANNELS.into(),
        tab: Some(gone),
        ..ask(PAGE)
    };
    stream
        .loaded
        .set(Some(load_with(&w, &self::ask(PAGE), &[])));
    let loading = state.error.start_unasked("load a stream", "all channels");
    answer(&w.commands, state, ask, loading);
    assert_eq!(state.error.shown(), None, "nothing to tell");
    assert!(!stream.failed.get());
    assert_eq!(stream.loaded.get(), None);
}

/// A reply from `author` to `parent` in #general.
fn reply(w: &World, id: &str, parent: &str, author: &str, created: i64) -> MessageAt {
    let mut m = crate::social_test_world::message(GENERAL, id, author, created);
    m.parent = Some(parent.into());
    w.store.put_social_message(&m, "hi").unwrap();
    MessageAt {
        account: ADA.into(),
        place: GENERAL.into(),
        id: id.into(),
    }
}

/// The unkept-replies mockup: a reply whose thread begins further back
/// shows by itself, and goes on doing so once that start comes; in its
/// thread, a reply to a reply names whom it answers.
#[test]
fn a_reply_further_back_shows_apart_and_its_thread_says_whom_each_answers() {
    let w = world();
    let priya = reply(&w, "p", "start", "priya@far.example", 5);
    reply(&w, "s", "p", "sam@far.example", 6);
    reply(&w, "t", "s", BOB, 7);
    let mut asked = ask(PAGE);
    asked.thread = Some(priya.clone());
    let loaded = load_with(&w, &asked, &[]);
    assert_eq!(ids(&loaded), ["p"]);
    assert!(loaded.messages[0].item.apart);
    let thread = loaded.thread.unwrap();
    assert!(thread.root.item.apart);
    let answering: Vec<_> = thread.replies.iter().map(|r| r.answering.clone()).collect();
    let sam = postrinch_model::name_for_window("sam");
    assert_eq!(answering, [None, Some(sam)], "the first answers the start");

    // The start comes: held apart, the reply stays where it is.
    w.put("start", BOB, 1);
    assert_eq!(ids(&load_with(&w, &ask(PAGE), &[])), ["start"]);
    asked.apart = vec![priya];
    let loaded = load_with(&w, &asked, &[]);
    assert_eq!(ids(&loaded), ["start", "p"]);
    assert!(loaded.messages[1].item.apart);
    let thread = loaded.thread.unwrap();
    assert_eq!(thread.root.message().id, "start");
    assert!(!thread.root.item.apart);
}

/// A view read as a list loads its posts alone, never as shown whole, and
/// pages them as a stream does.
#[test]
fn a_list_loads_its_posts_alone_and_never_whole() {
    let w = world();
    for (id, at, kind) in [
        ("a1", 1, "article"),
        ("c1", 2, "message"),
        ("m1", 3, "memo"),
    ] {
        let mut m = crate::social_test_world::message(GENERAL, id, BOB, at);
        m.kind = kind.into();
        w.store.put_social_message(&m, id).unwrap();
    }
    let stream = load_with(&w, &ask(PAGE), &[]);
    assert_eq!(ids(&stream), ["a1", "c1", "m1"]);
    assert!(stream.whole && !stream.list);

    let mut listed = ask(PAGE);
    listed.list = true;
    let list = load_with(&w, &listed, &[]);
    assert_eq!(ids(&list), ["a1", "m1"]);
    assert!(!list.whole, "showing it marks nothing read");
    assert!(list.list);
    listed.limit = 1;
    let first = load_with(&w, &listed, &[]);
    assert_eq!(ids(&first), ["m1"]);
    assert!(first.older);
}
