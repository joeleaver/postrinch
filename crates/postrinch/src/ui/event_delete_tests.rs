//! The event pane's Delete asks before anything is deleted; Keep it keeps
//! the event, and the question says what goes and who is told.

use postrinch_commands::Happening;
use postrinch_model::{Attendee, CalendarEvent, EmailAddress, EventWhen, Mailbox, Timestamp};
use rinch::testing::TestApp;

use super::*;
use crate::appearance::Settings;

fn me() -> EmailAddress {
    EmailAddress::parse("me@example.org").unwrap()
}

fn h() -> Happening {
    let at =
        |s: &str| Timestamp::from_millis(s.parse::<jiff::Timestamp>().unwrap().as_millisecond());
    Happening {
        account: me(),
        event: CalendarEvent {
            id: "e1".into(),
            calendar: "me@example.org".into(),
            summary: Some("Planning".into()),
            location: None,
            description: None,
            busy: true,
            when: EventWhen::Times {
                start: at("2026-11-24T09:00:00Z"),
                end: at("2026-11-24T10:00:00Z"),
            },
            organizer: None,
            attendees: Vec::new(),
            guest: false,
            answer: None,
            cancelled: false,
            repeating: false,
            link: None,
            reminders: None,
        },
    }
}

fn guest(address: &str) -> Attendee {
    Attendee {
        mailbox: Mailbox::new(None, EmailAddress::parse(address).unwrap()),
        answer: None,
    }
}

fn window(state: State) -> TestApp {
    TestApp::builder(move |__scope| {
        rsx! { div { style { {crate::ui::style::CSS} } {event_delete(__scope, state)} } }
    })
    .theme(rinch::ThemeProviderProps::default())
    .size(1000, 700)
    .mount()
}

#[test]
fn delete_asks_and_keep_it_keeps_the_event() {
    let state = State::with(Settings::default());
    let mut app = window(state);
    state.open_event(Some(h()));
    app.settle();
    assert!(app.query_all(".dialog").is_empty(), "nothing asked yet");

    state.ask_delete_event();
    app.settle();
    assert_eq!(
        app.text(".dialog-title"),
        "Delete \u{201c}Planning\u{201d}?"
    );
    let buttons = app.query_all(".dialog-actions button");
    assert_eq!(buttons.len(), 2);
    let (keep, delete) = (app.bounds(&buttons[0]), app.bounds(&buttons[1]));
    assert!(delete.x > keep.x, "the red button is rightmost");
    assert_eq!(app.text(&buttons[1]), "Delete");

    app.click_on(&buttons[0]);
    app.settle();
    assert!(
        app.query_all(".dialog").is_empty(),
        "Keep it closes the question"
    );
    assert!(state.calendar.deleting.with(Option::is_none));
    assert_eq!(state.error.shown(), None, "no delete was tried");
    assert!(
        state.calendar.open.with(Option::is_some),
        "the event is still open"
    );
}

#[test]
fn escape_keeps_the_event() {
    let state = State::with(Settings::default());
    let mut app = window(state);
    state.open_event(Some(h()));
    state.ask_delete_event();
    app.settle();
    app.press_key("Escape");
    app.settle();
    assert!(app.query_all(".dialog").is_empty());
    assert!(state.calendar.deleting.with(Option::is_none));
}

#[test]
fn the_question_says_who_is_told_and_what_stays() {
    let mut one = h();
    assert_eq!(says(&one).1, "This can\u{2019}t be undone.");

    one.event.attendees = vec![guest("me@example.org"), guest("ada@example.org")];
    assert!(
        says(&one).1.starts_with("Its guest is told"),
        "the account is not a guest of its own"
    );
    one.event.attendees.push(guest("bo@example.org"));
    assert!(says(&one).1.starts_with("Its 2 guests are told"));

    one.event.repeating = true;
    let (title, hint, act) = says(&one);
    assert_eq!(title, "Delete this time of \u{201c}Planning\u{201d}?");
    assert!(hint.contains("The other times stay."));
    assert_eq!(act, "Delete this time");

    // Someone else's event, on the account's calendar as a guest: one
    // time of it, then a single one.
    one.event.organizer = Some(Mailbox::new(
        None,
        EmailAddress::parse("ada@example.org").unwrap(),
    ));
    assert_eq!(
        says(&one).0,
        "Remove this time of \u{201c}Planning\u{201d} from your calendar?"
    );
    one.event.repeating = false;
    one.event.organizer = Some(Mailbox::new(
        None,
        EmailAddress::parse("ada@example.org").unwrap(),
    ));
    let (title, hint, act) = says(&one);
    assert_eq!(title, "Remove \u{201c}Planning\u{201d} from your calendar?");
    assert!(hint.starts_with("Nobody is told."));
    assert_eq!(act, "Remove");
}

/// Confirming hands the event to the delete, which, with no sync here,
/// fails and says so; the question closes either way.
#[test]
fn confirming_deletes_and_closes_the_question() {
    let state = State::with(Settings::default());
    let mut app = window(state);
    state.open_event(Some(h()));
    state.ask_delete_event();
    app.settle();
    let buttons = app.query_all(".dialog-actions button");
    assert_eq!(state.error.shown(), None, "nothing tried yet");
    app.click_on(&buttons[1]);
    app.settle();
    assert!(app.query_all(".dialog").is_empty());
    assert!(state.calendar.deleting.with(Option::is_none));
    assert!(state.error.shown().is_some(), "the delete was tried");
}
