use super::*;
use crate::social_send::{Sent, send};
use crate::social_test_world::{ADA, GENERAL, HELP, to, world};

fn at(place: &str, id: &str) -> MessageAt {
    MessageAt {
        account: ADA.into(),
        place: place.into(),
        id: id.into(),
    }
}

fn answering(place: &str, id: &str) -> WriteTo {
    WriteTo {
        reply_to: Some(id.into()),
        ..to(place)
    }
}

#[test]
fn reply_makes_what_is_written_answer_the_message_until_stopped() {
    let w = world();
    let c = w.c;
    c.writes("all", Some(to(GENERAL)));
    c.reply_to(&at(HELP, "m1"));
    assert_eq!(c.place.get(), Some(answering(HELP, "m1")), "in its place");
    assert_eq!(c.focus.get(), 1, "the text box takes the keys");
    // Writing and emptying the text leaves the reply chosen.
    c.typed("hi".into());
    c.typed(String::new());
    assert_eq!(c.place.get(), Some(answering(HELP, "m1")));
    // ✕ with nothing written: it goes where the stream posts again.
    c.stop_replying();
    assert_eq!(c.place.get(), None);
}

#[test]
fn stopping_a_reply_with_text_written_keeps_its_place() {
    let w = world();
    let c = w.c;
    c.writes("all", Some(to(GENERAL)));
    c.typed("half".into());
    c.reply_to(&at(HELP, "m1"));
    c.stop_replying();
    assert_eq!(c.place.get(), Some(to(HELP)));
    assert_eq!(c.text.get(), "half");
}

#[test]
fn a_reply_is_not_chosen_while_editing() {
    let w = world();
    let c = w.c;
    c.writes("general", Some(to(GENERAL)));
    c.begin_edit(at(GENERAL, "mine"), "sent".into(), Vec::new());
    c.reply_to(&at(GENERAL, "m1"));
    assert_eq!(c.place.get(), None);
    assert_eq!(c.focus.get(), 0);
}

#[test]
fn a_threads_own_reply_is_let_go_when_emptied() {
    let w = world();
    let c = w.c;
    // A thread's composer answers what the thread begins with anyway.
    c.writes("thread", Some(answering(GENERAL, "root")));
    c.typed("hi".into());
    assert_eq!(c.place.get(), Some(answering(GENERAL, "root")));
    c.typed(String::new());
    assert_eq!(c.place.get(), None);
}

#[test]
fn a_reply_written_in_the_stream_is_sent_as_a_reply() {
    let w = world();
    let c = w.c;
    w.put("m1", "bob@far.example", 1);
    c.writes("general", Some(to(GENERAL)));
    c.reply_to(&at(GENERAL, "m1"));
    c.typed("yes".into());
    let sent = send(&w.commands, c, c.message.get());
    assert!(matches!(sent, Sent::Posted { .. }), "{sent:?}");
    let listing = postrinch_commands::SocialListing {
        replies: postrinch_store::SocialReplies::Stream,
        ..Default::default()
    };
    let page = w
        .commands
        .social_place_page_listed(ADA, GENERAL, None, 10, &listing)
        .unwrap();
    assert_eq!(page.items[0].message.parent.as_deref(), Some("m1"));
    assert_eq!(c.place.get(), None, "the next message answers nothing");
}
