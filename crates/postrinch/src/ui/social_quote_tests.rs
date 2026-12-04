use postrinch_commands::SocialQuote;
use postrinch_store::SocialReplies;

use crate::social_stream::{Loaded, MessageAt};
use crate::social_stream_shown::Shown;
use crate::social_test_world::{ADA, GENERAL};
use crate::ui::social_test_window::{Window, at, row_at, stream};

const BOB: &str = "bob@far.example";

/// Messages 0 to 39, an hour apart, and 40, a reply that quotes `parent`.
fn messages(parent: i64, listed: bool) -> Vec<Shown> {
    let mut all: Vec<Shown> = (0..40).map(|n| at(n, BOB)).collect();
    let quoted = all[parent as usize].message().clone();
    let mut reply = at(40, BOB);
    reply.item.message.parent = Some(quoted.id.clone());
    reply.item.quote = Some(SocialQuote {
        id: quoted.id,
        author: BOB.into(),
        text: "what was asked".into(),
        deleted: false,
        created: quoted.created,
        seq: quoted.seq,
        listed,
    });
    all.push(reply);
    all
}

fn inline(w: &Window, messages: Vec<Shown>) -> Loaded {
    Loaded {
        replies: SocialReplies::Stream,
        ..stream(w.state, messages)
    }
}

fn open(messages: Vec<Shown>) -> Window {
    let mut w = Window::open(Vec::new());
    let l = inline(&w, messages);
    w.load(l);
    w
}

fn quote_of(n: i64) -> String {
    format!("{} .smsg-quote", row_at(n))
}

fn back_shows(w: &Window) -> bool {
    let style = w.app.handle(".sstream-back").get_attribute("style");
    !style.unwrap_or_default().contains("display: none")
}

fn in_sight(w: &Window, n: i64) -> bool {
    let list = w.app.bounds(".sstream-scroll");
    let y = w.y(n);
    y >= list.y && y < list.y + list.height
}

#[test]
fn a_reply_quotes_what_it_answers_and_a_click_goes_there_and_back() {
    let mut w = open(messages(2, true));
    let line = w.app.text(quote_of(40).as_str());
    assert!(line.contains("bob"), "{line}");
    assert!(line.contains("what was asked"), "{line}");
    assert!(in_sight(&w, 40) && !in_sight(&w, 2), "opens at the newest");
    assert!(!back_shows(&w), "no Back before a quote is followed");

    w.app.click_on(quote_of(40).as_str());
    w.app.settle();
    assert!(in_sight(&w, 2), "went to what it quotes");
    let marked = w.app.handle(row_at(2).as_str()).get_attribute("class");
    assert_eq!(marked.as_deref(), Some("sstream-row marked"));
    let back = w.app.text(".sstream-back-pill");
    assert!(back.starts_with("\u{2193} Back to "), "{back}");

    w.app.click_on(".sstream-back-pill");
    w.app.settle();
    assert!(in_sight(&w, 40), "back at the reply");
    assert_eq!(w.state.social.stream.jump.get(), None);
    assert!(!back_shows(&w));
    let unmarked = w.app.handle(row_at(2).as_str()).get_attribute("class");
    assert_eq!(unmarked.as_deref(), Some("sstream-row"));
}

#[test]
fn a_quote_of_a_message_not_yet_shown_loads_back_to_it() {
    let mut w = open(messages(2, true));
    let all = w.state.social.stream.loaded.get().unwrap().messages;
    // Shown are the newest; the quoted one waits in the store.
    let mut l = inline(&w, all[10..].to_vec());
    l.older = true;
    w.load(l);
    let again = w.state.social.stream.again.get();
    w.app.click_on(quote_of(40).as_str());
    w.app.settle();
    assert_eq!(w.state.social.stream.again.get(), again + 1, "loads again");
    let keep = w
        .state
        .social
        .stream
        .jump
        .get()
        .unwrap()
        .on_the_way()
        .unwrap();
    assert_eq!(keep.at.id, "m2");
    // The load that reaches it goes there.
    let l = inline(&w, all);
    w.load(l);
    assert!(in_sight(&w, 2), "went to it once loaded");
}

#[test]
fn a_quote_below_a_views_floor_waits_for_the_load_that_goes_back_to_it() {
    let mut w = open(messages(2, true));
    let all = w.state.social.stream.loaded.get().unwrap().messages;
    // Shown whole to a floor: nothing older is offered, yet it is kept.
    w.load(inline(&w, all[10..].to_vec()));
    w.app.click_on(quote_of(40).as_str());
    w.app.settle();
    let jump = w.state.social.stream.jump.get();
    assert!(jump.is_some_and(|j| j.on_the_way().is_some()), "on its way");
    w.load(inline(&w, all));
    assert!(in_sight(&w, 2), "went to it once loaded");
}

#[test]
fn scrolling_back_to_the_newest_ends_a_jump_to_an_older_message() {
    let mut w = open(messages(2, true));
    w.app.click_on(quote_of(40).as_str());
    w.app.settle();
    assert!(back_shows(&w));
    let most = w.list().scroll_height() - w.list().client_height();
    w.scroll_to(most);
    w.app.settle();
    assert_eq!(w.state.social.stream.jump.get(), None);
    assert!(!back_shows(&w));
}

#[test]
fn a_quote_of_one_of_the_newest_stays_marked_at_the_end() {
    let mut w = open(messages(38, true));
    w.app.click_on(quote_of(40).as_str());
    w.app.settle();
    let marked = w.app.handle(row_at(38).as_str()).get_attribute("class");
    assert_eq!(marked.as_deref(), Some("sstream-row marked"));
    assert!(back_shows(&w));
    // At the newest it is in sight still, so only Back ends it.
    let most = w.list().scroll_height() - w.list().client_height();
    w.scroll_to(most);
    w.app.settle();
    assert!(back_shows(&w));
    w.app.click_on(".sstream-back-pill");
    w.app.settle();
    assert_eq!(w.state.social.stream.jump.get(), None);
}

#[test]
fn a_quote_the_stream_doesnt_list_opens_its_thread() {
    let mut w = open(messages(2, false));
    w.app.click_on(quote_of(40).as_str());
    w.app.settle();
    let thread = w.state.social.stream.thread.get();
    assert_eq!(
        thread,
        Some(MessageAt {
            account: ADA.into(),
            place: GENERAL.into(),
            id: "m2".into(),
        })
    );
    assert_eq!(w.state.social.stream.jump.get(), None);
}

#[test]
fn a_reply_to_a_message_further_back_opens_what_is_held_of_its_thread() {
    let mut all: Vec<Shown> = (0..3).map(|n| at(n, BOB)).collect();
    all[2].item.message.parent = Some("gone".into());
    all[2].item.apart = true;
    let mut w = open(all);
    let line = format!("{} .smsg-above", row_at(2));
    assert_eq!(
        w.app.text(line.as_str()).trim(),
        "\u{21a9} to a message further back"
    );
    let row = w.app.handle(format!("{} .smsg", row_at(2)).as_str());
    let class = row.get_attribute("class").unwrap_or_default();
    assert!(!class.contains("apart"), "not set in: {class}");
    w.app.click_on(line.as_str());
    w.app.settle();
    assert_eq!(
        w.state.social.stream.thread.get().map(|t| t.id),
        Some("m2".into())
    );
}

#[test]
fn reply_offers_the_composer_and_open_thread_the_thread() {
    let mut w = open(messages(2, true));
    w.app.hover(row_at(40).as_str());
    w.app.settle();
    let reply = format!("{} [title=Reply]", row_at(40));
    w.app.click_on(reply.as_str());
    w.app.settle();
    let to = w.state.social.stream.composer.place.get().unwrap();
    assert_eq!(to.reply_to.as_deref(), Some("m40"));
    assert_eq!(to.place.id, GENERAL);
    assert!(w.state.social.stream.composer.focus.get() > 0);

    w.app.hover(row_at(40).as_str());
    w.app.settle();
    let thread = format!("{} [title=\"Open thread\"]", row_at(40));
    w.app.click_on(thread.as_str());
    w.app.settle();
    assert_eq!(
        w.state.social.stream.thread.get().map(|t| t.id),
        Some("m40".into())
    );
}

#[test]
fn in_threads_a_reply_quotes_nothing_and_reply_opens_its_thread() {
    let mut w = Window::open(messages(2, true));
    assert!(w.app.query(quote_of(40).as_str()).is_none());
    w.app.hover(row_at(40).as_str());
    w.app.settle();
    assert!(
        w.app
            .query(format!("{} [title=\"Open thread\"]", row_at(40)).as_str())
            .is_none()
    );
    w.app
        .click_on(format!("{} [title=\"Reply in thread\"]", row_at(40)).as_str());
    w.app.settle();
    assert!(w.state.social.stream.thread.get().is_some());
    assert_eq!(w.state.social.stream.composer.place.get(), None);
}
