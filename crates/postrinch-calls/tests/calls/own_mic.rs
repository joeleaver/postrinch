//! One's own microphone opening during a call (§9.5): the host is never
//! told unmuted while none is open, and an open that finishes late puts
//! the microphone in use without undoing a Mute or Deafen pressed
//! meanwhile.

use std::time::Duration;

use postrinch_calls::{DeviceProblem, Link, MicrophoneState};
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::JoinOptions;
use tokio::sync::oneshot;

use crate::harness::{drive, init, mic, pump_for, until};
use crate::room::{join, room};

/// Long enough for an update to cross the provider, had one been sent.
const SETTLE: Duration = Duration::from_millis(600);

fn muted() -> JoinOptions {
    JoinOptions {
        muted: Some(true),
        ..JoinOptions::default()
    }
}

/// Cases 1 and 2: joined with no microphone, unmuting asks for one; the
/// host still hears muted. Deafen is pressed before the slow open (a
/// permission prompt, say) finishes: when it does, one stays deafened and
/// muted, and nothing is sent. Undeafening then unmutes, as before.
#[test]
fn deafening_while_the_microphone_opens_to_unmute_holds() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, None, None, muted());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    until("Ada and Bob to connect", || {
        ada.sees(&bob).is_some_and(|p| p.link == Link::Connected)
            && bob.sees(&ada).is_some_and(|p| p.link == Link::Connected)
    });

    ada.media.set_muted(false);
    let (give, given) = oneshot::channel();
    let opening = ada
        .media
        .use_microphone(async move { given.await.map_err(|_| DeviceProblem::Missing) });
    let me = ada.view().me;
    assert!(!me.muted, "Ada's unmute shows");
    assert_eq!(me.microphone, MicrophoneState::Opening);
    pump_for(SETTLE);
    assert!(
        bob.sees(&ada).is_some_and(|p| p.muted),
        "nobody is told Ada is unmuted while no microphone sends"
    );

    ada.media.set_deafened(true);
    until("Bob to see Ada deafened", || {
        bob.sees(&ada).is_some_and(|p| p.deafened && p.muted)
    });
    give.send(mic(0)).expect("the open is waited on");
    assert_eq!(drive(opening), Ok(()));
    let me = ada.view().me;
    assert!(me.deafened && me.muted, "the late open undid nothing");
    assert_eq!(me.microphone, MicrophoneState::Open);
    pump_for(SETTLE);
    assert!(bob.sees(&ada).is_some_and(|p| p.deafened && p.muted));
    assert!(!bob.hears(&ada), "Ada's microphone sends nothing");

    ada.media.set_deafened(false);
    assert!(!ada.view().me.muted, "back to unmuted, as before deafening");
    until("Bob to hear Ada", || {
        bob.sees(&ada).is_some_and(|p| !p.muted && !p.deafened) && bob.hears(&ada)
    });
}

/// Case 3 at the engine: the microphone asked for first, finishing last,
/// is let go; the one asked for last is the one in use.
#[test]
fn a_microphone_superseded_while_opening_is_let_go() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, None, None, muted());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    ada.media.set_muted(false);
    let (give_first, first) = oneshot::channel();
    let first = ada
        .media
        .use_microphone(async move { first.await.map_err(|_| DeviceProblem::Missing) });
    let (give_last, last) = oneshot::channel();
    let last = ada
        .media
        .use_microphone(async move { last.await.map_err(|_| DeviceProblem::Missing) });
    give_last.send(mic(0)).expect("the open is waited on");
    assert_eq!(drive(last), Ok(()));
    until("Bob to hear Ada", || bob.hears(&ada));
    // The first finishes now: with a microphone that would not open had
    // it been used, so a use of it would come to an error.
    drop(give_first);
    assert_eq!(drive(first), Ok(()), "superseded: let go, nothing to say");
    assert_eq!(ada.view().me.microphone, MicrophoneState::Open);
    pump_for(SETTLE);
    assert!(bob.hears(&ada), "the one asked for last is still in use");
}

/// Joined unmuted with no microphone (as a listener might be): the host
/// is told muted at once, and unmuted once one is switched to.
#[test]
fn joined_unmuted_with_no_microphone_is_told_muted() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, None, None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    until("Bob to see Ada muted", || {
        bob.sees(&ada).is_some_and(|p| p.muted)
    });
    assert!(!ada.view().me.muted, "Ada asked to be heard");
    assert_eq!(ada.view().me.microphone, MicrophoneState::Missing);
    ada.media.switch_microphone(mic(0));
    until("Bob to hear Ada", || {
        bob.sees(&ada).is_some_and(|p| !p.muted) && bob.hears(&ada)
    });
}

/// A microphone that won't open, with none in use, mutes one again.
#[test]
fn a_microphone_that_wont_open_mutes_again() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, None, None, muted());
    ada.media.set_muted(false);
    let opening = ada
        .media
        .use_microphone(async { Err(DeviceProblem::Refused) });
    assert_eq!(drive(opening), Err(DeviceProblem::Refused));
    let me = ada.view().me;
    assert!(me.muted);
    assert_eq!(me.microphone, MicrophoneState::Missing);
}

/// Leaving reaches the host, and says so, ahead of anything queued.
#[test]
fn leaving_says_when_the_host_heard() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    until("Bob to see Ada", || bob.sees(&ada).is_some());
    // An update queued just before: the leave does not wait behind it.
    ada.media.set_muted(true);
    let leaving = ada.media.leave();
    assert!(drive(leaving.heard()), "the host heard Ada leave");
    until("Bob to see Ada gone", || bob.sees(&ada).is_none());
    // Left already, a second leave has nothing to wait for.
    assert!(!drive(ada.media.leave().heard()));
}
