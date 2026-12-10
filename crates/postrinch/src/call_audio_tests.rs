//! One's microphone and leaving, as the window asks them of the call's
//! media: what it asks, and what it says. The media's rules for mute,
//! deafen and which microphone is used are `postrinch-calls`' and tested
//! there (`own_audio_tests.rs`, `tests/calls/own_mic.rs`).

use std::cell::Cell;
use std::rc::Rc;

use postrinch_calls::{DeviceProblem, MicrophoneState};

use super::session;
use super::tests::joining::{ADA, in_call, window};
use crate::call_act::{Act, act};
use crate::call_join::account_going;
use crate::call_join_fake::Fake;

/// Case 1: in a call joined with no microphone, Unmute asks for the one
/// chosen, and is kept as asked; the stage shows it opening.
#[test]
fn unmuting_with_no_microphone_opens_the_one_chosen() {
    let (state, mut app) = window();
    let fake = Fake::new();
    in_call(state, &fake);
    state
        .social
        .call
        .choice
        .update(|c| c.microphone = Some("mic-b".into()));
    act(state, Act::Mute(false));
    assert!(!fake.muted(), "the unmute is the media's to keep");
    assert_eq!(fake.opening(), [Some("mic-b".to_owned())]);
    let seen = state.social.call.view.get().expect("on the stage");
    assert_eq!(seen.me.microphone, MicrophoneState::Opening);
    fake.finish_open(Ok(()));
    app.settle();
    assert!(state.social.call.refused.get().is_none());
    let seen = state.social.call.view.get().expect("on the stage");
    assert_eq!(seen.me.microphone, MicrophoneState::Open);
}

/// Case 1: with a microphone open, Unmute opens nothing.
#[test]
fn unmuting_with_a_microphone_opens_none() {
    let (state, _app) = window();
    let fake = Fake::new();
    fake.view.borrow_mut().me.microphone = MicrophoneState::Open;
    in_call(state, &fake);
    act(state, Act::Mute(false));
    assert!(!fake.muted());
    assert!(fake.opening().is_empty());
}

/// Case 4: Unmute again while the microphone opens asks for no second
/// one.
#[test]
fn unmuting_twice_opens_one_microphone() {
    let (state, _app) = window();
    let fake = Fake::new();
    in_call(state, &fake);
    act(state, Act::Mute(false));
    act(state, Act::Mute(false));
    assert_eq!(fake.opening().len(), 1);
}

/// Case 3: choosing a microphone while one opens asks for it; the media
/// uses the one asked for last.
#[test]
fn choosing_a_microphone_while_one_opens_asks_for_it() {
    let (state, _app) = window();
    let fake = Fake::new();
    in_call(state, &fake);
    act(state, Act::Mute(false));
    act(state, Act::Microphone(Some("mic-b".into())));
    assert_eq!(fake.opening(), [None, Some("mic-b".to_owned())]);
    assert_eq!(
        state.social.call.choice.with(|c| c.microphone.clone()),
        Some("mic-b".into())
    );
}

/// A microphone that won't open says why.
#[test]
fn a_microphone_that_wont_open_says_why() {
    let (state, mut app) = window();
    let fake = Fake::new();
    in_call(state, &fake);
    act(state, Act::Mute(false));
    fake.finish_open(Err(DeviceProblem::Missing));
    app.settle();
    assert_eq!(
        state.social.call.refused.get().as_deref(),
        Some("No microphone: not found")
    );
}

/// Case 4: an open from a call left, finishing in the next call, says
/// nothing there and changes nothing of it.
#[test]
fn an_open_from_a_call_left_says_nothing_in_the_next() {
    let (state, mut app) = window();
    let first = Fake::new();
    in_call(state, &first);
    act(state, Act::Mute(false));
    act(state, Act::Leave);
    let next = Fake::new();
    in_call(state, &next);
    first.finish_open(Err(DeviceProblem::Refused));
    app.settle();
    assert!(state.social.call.refused.get().is_none());
    assert!(next.muted() && next.opening().is_empty());
}

/// Removing the account of the call one is in: the account goes only
/// once the host heard one leave, as its key is what the leave is sent
/// with.
#[test]
fn an_account_going_waits_for_its_call_to_be_left() {
    let (state, mut app) = window();
    let fake = Fake::new();
    in_call(state, &fake);
    let gone = Rc::new(Cell::new(false));
    let going = gone.clone();
    account_going(state, ADA, move || going.set(true));
    assert!(fake.left.get(), "the host is told");
    assert!(session().is_none(), "the window lets the call go at once");
    app.settle();
    assert!(!gone.get(), "not before the host heard");
    fake.hear_leave();
    app.settle();
    assert!(gone.get());
}

/// With no call of the account's, it goes at once.
#[test]
fn an_account_with_no_call_goes_at_once() {
    let (state, _app) = window();
    let gone = Rc::new(Cell::new(false));
    let going = gone.clone();
    account_going(state, ADA, move || going.set(true));
    assert!(gone.get());
}
