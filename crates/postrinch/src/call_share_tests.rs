//! Sharing one's screen from the call screen (`call_share.rs`): the
//! picker's choice is shared only if it is still the last ask in the same
//! call, and no share is held once one stops, leaves, or the call is lost;
//! Rejoin does not share again by itself.

use postrinch_calls::{CameraState, VideoSourceWriter};
use postrinch_social::CallEnd;
use rinch::testing::TestApp;

use super::rejoin_tests::{answer, rejoin};
use super::tests::joining::{in_call, window};
use crate::call_act::{Act, act};
use crate::call_join::leave;
use crate::call_join_fake::{Fake, finish_screen, screens_asked};
use crate::call_stage::{Layout, stage};
use crate::state::State;

/// In a call on a new fake, sharing a screen just picked.
fn sharing(state: State, app: &mut TestApp) -> (std::rc::Rc<Fake>, VideoSourceWriter) {
    let fake = Fake::new();
    in_call(state, &fake);
    act(state, Act::Share(true));
    assert_eq!(screens_asked(), 1, "the picker opened");
    let picked = finish_screen();
    app.settle();
    (fake, picked)
}

#[test]
fn the_screen_picked_is_shared_and_takes_the_stage() {
    let (state, mut app) = window();
    let (fake, picked) = sharing(state, &mut app);
    assert!(fake.screen.borrow().is_some(), "shared once picked");
    let ui = state.social.call;
    assert!(ui.choices.get().own_screen.is_some(), "shown on the stage");
    let laid = stage(&ui.view.get().unwrap(), &ui.choices.get());
    assert_eq!(laid.layout, Layout::Share);
    assert!(laid.shared.is_some_and(|s| s.me));
    assert!(!picked.is_ended());

    act(state, Act::Share(false));
    app.settle();
    assert!(fake.screen.borrow().is_none());
    assert_eq!(fake.view.borrow().me.screen, CameraState::Off);
    assert!(ui.choices.get().own_screen.is_none());
    assert!(picked.is_ended(), "nothing holds the share once stopped");
}

#[test]
fn stop_sharing_while_the_picker_is_open_shares_nothing() {
    let (state, mut app) = window();
    let fake = Fake::new();
    in_call(state, &fake);
    act(state, Act::Share(true));
    act(state, Act::Share(false));
    let picked = finish_screen();
    app.settle();
    assert!(fake.screen.borrow().is_none(), "stop was the last asked");
    assert!(picked.is_ended(), "the share picked too late was let go");
}

#[test]
fn a_screen_picked_after_its_call_ended_is_not_shared_in_the_next() {
    let (state, mut app) = window();
    let first = Fake::new();
    in_call(state, &first);
    act(state, Act::Share(true));
    drop(leave(state));
    app.settle();
    let next = Fake::new();
    in_call(state, &next);
    let picked = finish_screen();
    app.settle();
    assert!(next.screen.borrow().is_none(), "asked in the call before");
    assert!(first.screen.borrow().is_none());
    assert!(picked.is_ended());
}

#[test]
fn leaving_lets_the_share_go() {
    let (state, mut app) = window();
    let (fake, picked) = sharing(state, &mut app);
    drop(leave(state));
    app.settle();
    drop(fake);
    assert!(picked.is_ended(), "no share held once out of the call");
}

#[test]
fn a_lost_call_lets_the_share_go_and_rejoin_does_not_share_again() {
    let (state, mut app) = window();
    let (fake, picked) = sharing(state, &mut app);
    fake.end(CallEnd::Lost("forumall.app isn't answering.".into()));
    app.settle();
    drop(fake);
    assert!(picked.is_ended(), "no share held while out");
    let ui = state.social.call;
    assert!(ui.choices.get().own_screen.is_none());
    assert_eq!(ui.view.get().unwrap().me.screen, CameraState::Off);

    act(state, Act::Share(true));
    assert_eq!(screens_asked(), 0, "no picker while out of the call");
    let asked = rejoin(state);
    let again = Fake::new();
    answer(asked, &again);
    app.settle();
    assert_eq!(screens_asked(), 0, "the share is not asked for again");
    assert!(again.screen.borrow().is_none());
}
