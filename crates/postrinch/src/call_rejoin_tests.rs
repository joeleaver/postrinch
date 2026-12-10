//! A call whose line was lost for good (`call_rejoin.rs`): kept on the
//! screen with why, holding no device, joined again only by Rejoin, with
//! what was kept and chosen since, and let go by Leave.

use std::cell::Cell;
use std::rc::Rc;

use postrinch_social::{CallEnd, NotBack};

use super::tests::joining::{ended_in, in_call, standup, window};
use crate::call_act::{Act, act};
use crate::call_join::{leave, session};
use crate::call_join_fake::{AskedRejoin, CALL_ID, DropFlag, Fake, cameras, rejoins};
use crate::call_line::{Bring, Joined, NotRejoined};
use crate::call_rejoin::kept;
use crate::call_ui::Lost;
use crate::state::State;

const AWAY: &str = "forumall.app isn't answering.";

fn lost(state: State) -> Option<Lost> {
    state.social.call.live.get().and_then(|l| l.lost)
}

/// In standup's call, its line lost for good: the host isn't answering.
fn lost_call(state: State, app: &mut rinch::testing::TestApp) -> Rc<Fake> {
    let fake = Fake::new();
    in_call(state, &fake);
    fake.end(CallEnd::Lost(AWAY.into()));
    app.settle();
    fake
}

/// In standup's call, heard through a microphone, its line then lost for
/// good.
fn lost_heard(state: State, app: &mut rinch::testing::TestApp) -> Rc<Fake> {
    let fake = Fake::new();
    in_call(state, &fake);
    act(state, Act::Mute(false));
    fake.finish_open(Ok(()));
    app.settle();
    assert!(!fake.muted());
    fake.end(CallEnd::Lost(AWAY.into()));
    app.settle();
    fake
}

/// The host's yes to `asked`, with `again` admitted as it asked.
pub(super) fn answer(asked: AskedRejoin, again: &Rc<Fake>) {
    again.admit(&asked.options);
    (asked.answer)(Ok(again.joined(Rc::default())));
    assert!(session().is_some(), "in the call again");
}

/// Rejoin pressed: the one join again asked of the host.
pub(super) fn rejoin(state: State) -> AskedRejoin {
    act(state, Act::Rejoin);
    let mut asked = rejoins();
    assert_eq!(asked.len(), 1, "one join again asked of the host");
    asked.remove(0)
}

#[test]
fn a_dropped_line_keeps_the_call_faded_while_it_comes_back() {
    let (state, mut app) = window();
    let fake = Fake::new();
    in_call(state, &fake);
    fake.line_down(true);
    app.settle();
    let ui = state.social.call;
    assert!(ui.view.get().unwrap().down, "the stage fades");
    assert!(session().is_some() && lost(state).is_none(), "still in it");
    fake.line_down(false);
    app.settle();
    assert!(!ui.view.get().unwrap().down, "back");
}

#[test]
fn a_line_lost_for_good_waits_for_rejoin_and_says_why() {
    let (state, mut app) = window();
    let fake = lost_call(state, &mut app);
    assert!(session().is_none(), "the media is let go");
    assert_eq!(Rc::strong_count(&fake), 1, "and every device with it");
    assert_eq!(lost(state), Some(Lost::Failed(AWAY.into())));
    let seen = state.social.call.view.get().expect("still on the screen");
    assert!(seen.down, "faded");
    assert!(rejoins().is_empty(), "not joined again on its own");
    assert_eq!(ended_in(state), None);
}

#[test]
fn rejoin_joins_the_same_call_again() {
    let (state, mut app) = window();
    lost_call(state, &mut app);
    let asked = rejoin(state);
    assert_eq!(asked.place, standup());
    assert_eq!(asked.call, CALL_ID, "that call and no other");
    assert_eq!(asked.options.muted, Some(true), "no microphone: muted");
    assert_eq!(asked.options.deafened, Some(false));
    assert_eq!(asked.options.camera, Some(false));
    assert_eq!(lost(state), Some(Lost::Rejoining));
    let again = Fake::new();
    answer(asked, &again);
    assert_eq!(lost(state), None);
    assert!(!state.social.call.view.get().unwrap().down);
    assert!(again.opening().is_empty(), "none had, none opened");
    assert!(cameras().is_empty());
}

#[test]
fn rejoin_opens_the_microphone_and_camera_chosen_anew() {
    let (state, mut app) = window();
    let fake = lost_heard(state, &mut app);
    assert_eq!(
        Rc::strong_count(&fake),
        1,
        "the microphone went with the media"
    );
    act(state, Act::Camera(true));
    assert!(cameras().is_empty(), "only chosen while out: nothing opens");
    let me = state.social.call.view.get().unwrap().me;
    assert_eq!(
        me.camera,
        postrinch_calls::CameraState::On,
        "shown as chosen"
    );
    let ui = state.social.call;
    ui.choice.update(|c| {
        c.microphone = Some("mic-b".into());
        c.camera = Some("cam-b".into());
    });

    let asked = rejoin(state);
    assert!(cameras().is_empty(), "nothing opens before the host's yes");
    let again = Fake::new();
    answer(asked, &again);
    assert_eq!(again.opening(), [Some("mic-b".to_owned())]);
    assert_eq!(cameras(), [Some("cam-b".to_owned())]);
    assert!(!again.muted(), "unmuted as one was: heard once it is open");
}

/// §9.5: unmuted, deafened, the line lost, Rejoin, then undeafened: one
/// is unmuted again, as before deafening.
#[test]
fn undeafening_after_a_rejoin_goes_back_to_the_mute_before_deafening() {
    let (state, mut app) = window();
    let fake = Fake::new();
    in_call(state, &fake);
    act(state, Act::Mute(false));
    fake.finish_open(Ok(()));
    act(state, Act::Deafen(true));
    assert!(fake.muted());
    fake.end(CallEnd::Lost(AWAY.into()));
    app.settle();

    let asked = rejoin(state);
    assert_eq!(asked.options.deafened, Some(true));
    let again = Fake::new();
    answer(asked, &again);
    let me = again.view.borrow().me.clone();
    assert!(me.deafened && me.muted && !me.muted_before_deafening);
    act(state, Act::Deafen(false));
    assert!(!again.muted(), "unmuted, as before deafening");
}

#[test]
fn choices_made_while_a_rejoin_is_under_way_hold_once_joined() {
    let (state, mut app) = window();
    lost_call(state, &mut app);
    let asked = rejoin(state);
    assert_eq!(asked.options.deafened, Some(false));
    act(state, Act::Deafen(true));
    act(state, Act::Camera(true));
    let me = state.social.call.view.get().unwrap().me;
    assert!(me.deafened, "shown while rejoining");
    let again = Fake::new();
    answer(asked, &again);
    let me = again.view.borrow().me.clone();
    assert!(me.deafened && me.muted, "deafened as chosen meanwhile");
    assert_eq!(cameras(), [None], "the camera chosen, opened once in");
}

#[test]
fn a_rejoin_refused_says_why_and_may_be_tried_again() {
    let (state, mut app) = window();
    lost_call(state, &mut app);
    let asked = rejoin(state);
    (asked.answer)(Err(NotRejoined::Why("the provider is busy.".into())));
    assert_eq!(
        lost(state),
        Some(Lost::Failed("the provider is busy.".into()))
    );
    let again = rejoin(state);
    assert_eq!(again.call, CALL_ID, "with what was kept");
}

#[test]
fn a_call_over_meanwhile_lands_on_the_channel_saying_so() {
    let (state, mut app) = window();
    lost_call(state, &mut app);
    let asked = rejoin(state);
    (asked.answer)(Err(NotRejoined::Over));
    assert!(state.social.call.live.with(Option::is_none));
    assert_eq!(
        ended_in(state).as_deref(),
        Some("The call ended while your connection was down.")
    );
    act(state, Act::Rejoin);
    assert!(rejoins().is_empty(), "nothing left to rejoin");
}

#[test]
fn leave_after_the_line_was_lost_lands_on_the_channel() {
    let (state, mut app) = window();
    let fake = lost_call(state, &mut app);
    leave(state);
    let ui = state.social.call;
    assert!(ui.live.with(Option::is_none) && ui.view.with(Option::is_none));
    assert!(!fake.left.get(), "nothing left to tell the host");
    assert!(!kept(), "nothing kept to open again");
    assert!(cameras().is_empty() && fake.opening().is_empty());
    assert_eq!(ended_in(state), None, "the channel shows the call as it is");
    act(state, Act::Rejoin);
    assert!(rejoins().is_empty());
}

#[test]
fn leave_while_rejoining_lets_the_participation_go() {
    let (state, mut app) = window();
    lost_call(state, &mut app);
    let asked = rejoin(state);
    leave(state);
    let (started, dropped) = (Rc::new(Cell::new(false)), Rc::new(Cell::new(false)));
    let start = Fake::new().joined(started.clone());
    let flag = DropFlag(dropped.clone());
    let held: Joined = Box::new(move |bring: Bring| {
        let _held = &flag;
        start(bring)
    });
    (asked.answer)(Ok(held));
    assert!(!started.get() && dropped.get(), "nothing started, let go");
    assert!(session().is_none() && state.social.call.live.with(Option::is_none));
}

#[test]
fn what_one_chooses_while_out_is_what_rejoin_joins_with() {
    let (state, mut app) = window();
    lost_call(state, &mut app);
    act(state, Act::Deafen(true));
    let me = state.social.call.view.get().unwrap().me;
    assert!(me.deafened && me.muted, "shown on the faded stage");
    let asked = rejoin(state);
    assert_eq!(asked.options.deafened, Some(true));
    assert_eq!(asked.options.muted, Some(true));
}

#[test]
fn a_call_that_ended_is_not_kept_to_rejoin() {
    let (state, mut app) = window();
    let fake = Fake::new();
    in_call(state, &fake);
    fake.end(CallEnd::NotBack(NotBack::CallEnded));
    app.settle();
    assert!(state.social.call.live.with(Option::is_none));
    assert_eq!(
        ended_in(state).as_deref(),
        Some("The call ended while your connection was down.")
    );
}
