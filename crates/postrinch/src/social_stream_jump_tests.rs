use postrinch_commands::{SocialItem, SocialQuote};
use postrinch_store::SocialReplies;

use super::*;
use crate::social_stream_shown::Shown;
use crate::social_test_world::{ADA, GENERAL, message};

const BOB: &str = "bob@far.example";

fn shown(id: &str, created: i64) -> Shown {
    Shown {
        item: SocialItem {
            message: message(GENERAL, id, BOB, created),
            posted: true,
            replies: 0,
            pending: None,
            apart: false,
            newest_unread_reply: None,
            quote: None,
        },
        html: String::new(),
        place: None,
        media: Vec::new(),
        answering: None,
    }
}

fn at(id: &str) -> MessageAt {
    MessageAt {
        account: ADA.into(),
        place: GENERAL.into(),
        id: id.into(),
    }
}

fn loaded(messages: Vec<Shown>, older: bool) -> Loaded {
    Loaded {
        view: "v".into(),
        tab: None,
        whole: true,
        messages,
        older,
        ask: None,
        limit: 50,
        at: Default::default(),
        places: Vec::new(),
        thread: None,
        list: false,
        replies: SocialReplies::Stream,
        kept: None,
    }
}

/// A reply, `r`, made at 50, to `parent`, made at `created`.
fn reply(parent: &str, created: i64, listed: bool) -> SocialItem {
    let mut item = shown("r", 50).item;
    item.message.parent = Some(parent.into());
    item.quote = Some(SocialQuote {
        id: parent.into(),
        author: BOB.into(),
        text: "asked".into(),
        deleted: false,
        created,
        seq: 0,
        listed,
    });
    item
}

#[test]
fn a_jump_arrives_once_its_message_is_loaded_or_is_missed_past_it() {
    let jump = Jump {
        to: Keep {
            at: at("p"),
            created: 10,
        },
        from: at("r"),
        from_time: "10:15".into(),
        at: None,
        missed: false,
    };
    assert_eq!(jump.on_the_way().map(|k| k.created), Some(10));
    // Not as far back yet, more in the store: still on the way.
    assert_eq!(jump.arrives(&loaded(vec![shown("x", 20)], true)), None);
    let there = jump
        .arrives(&loaded(vec![shown("p", 10), shown("x", 20)], true))
        .unwrap();
    assert_eq!(there.at, Some(at("p")));
    assert_eq!(there.on_the_way(), None);
    assert_eq!(there.arrives(&loaded(vec![shown("p", 10)], true)), None);
    // Gone: loaded past it, or nothing older left.
    assert!(
        jump.arrives(&loaded(vec![shown("x", 5)], true))
            .unwrap()
            .missed
    );
    let asked = |kept: Option<i64>| Loaded {
        kept: kept.map(|created| Keep {
            at: at("k"),
            created,
        }),
        ..loaded(vec![shown("x", 20)], false)
    };
    assert!(jump.arrives(&asked(Some(10))).unwrap().missed);
    assert!(jump.arrives(&asked(Some(4))).unwrap().missed);
    // Nothing older, but the load wasn't asked to go back to it (one from
    // before the quote was followed, stopped at a view's floor): still on
    // the way, for the load that is.
    assert_eq!(jump.arrives(&asked(None)), None);
    assert_eq!(jump.arrives(&asked(Some(15))), None);
}

#[test]
fn following_a_quote_loads_back_to_it_and_keeps_it_until_back() {
    let state = State::new();
    let stream = state.social.stream;
    let again = stream.again.get();
    state.follow_quote(&reply("p", 10, true));
    assert_eq!(stream.again.get(), again + 1);
    assert_eq!(stream.keep().map(|k| k.at), Some(at("p")));
    // Reading back, the older of the two is kept.
    stream.reading_back.set(true);
    stream
        .loaded
        .set(Some(loaded(vec![shown("x", 30), shown("r", 50)], true)));
    assert_eq!(stream.keep().map(|k| k.at), Some(at("p")));
    stream
        .loaded
        .set(Some(loaded(vec![shown("o", 5), shown("r", 50)], true)));
    assert_eq!(stream.keep().map(|k| k.at), Some(at("o")));

    let l = loaded(vec![shown("p", 10), shown("r", 50)], true);
    assert_eq!(state.quote_arrives(&l), Some(at("p")));
    assert_eq!(state.quote_arrives(&l), None, "once");
    assert_eq!(state.back_from_quote(), Some(at("r")));
    assert_eq!(stream.jump.get(), None);
}

#[test]
fn a_quote_gone_meanwhile_ends_the_jump() {
    let state = State::new();
    state.follow_quote(&reply("p", 10, true));
    // Loaded as asked, back to it, and it isn't there.
    let l = Loaded {
        kept: state.social.stream.keep(),
        ..loaded(vec![shown("x", 20)], false)
    };
    assert_eq!(state.quote_arrives(&l), None);
    assert_eq!(state.social.stream.jump.get(), None);
}

#[test]
fn a_quote_not_listed_opens_its_thread_and_a_view_opened_ends_a_jump() {
    let state = State::new();
    let stream = state.social.stream;
    state.follow_quote(&reply("p", 10, false));
    assert_eq!(stream.thread.get(), Some(at("p")));
    assert_eq!(stream.jump.get(), None);
    state.follow_quote(&reply("p", 10, true));
    assert!(stream.jump.get().is_some());
    stream.reset();
    assert_eq!(stream.jump.get(), None);
}
