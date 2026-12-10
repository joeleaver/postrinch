//! One's microphone going away during a call (§9.5): unplugged while in
//! use, the person is muted, the host hears muted, and they are told; and
//! an open that never finishes is given up on.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use postrinch_calls::{DeviceProblem, Link, Microphone, MicrophoneState, Notice};
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::JoinOptions;

use std::sync::PoisonError;

use crate::harness::{DEVICES, MICS, drive, init, mic, pump_for, until};
use crate::room::{join, room};

/// Long enough for an update to cross the provider, had one been sent.
const SETTLE: Duration = Duration::from_millis(600);

/// Unplugged while unmuted: everyone sees Ada muted, she is told, and
/// her view says she has no microphone. A new one, once unmuted, is heard.
#[test]
fn a_microphone_unplugged_while_unmuted_mutes_and_says_so() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    until("Bob to hear Ada", || {
        bob.sees(&ada)
            .is_some_and(|p| p.link == Link::Connected && !p.muted)
            && bob.hears(&ada)
    });

    unplug(MICS[0]);
    until("Bob to see Ada muted", || {
        bob.sees(&ada).is_some_and(|p| p.muted)
    });
    let me = ada.view().me;
    assert!(me.muted, "Ada shows muted");
    assert_eq!(me.microphone, MicrophoneState::Missing);
    assert_eq!(ada.view().notices, [Notice::MicrophoneLost]);
    assert!(!ada.media.has_microphone());

    ada.media.switch_microphone(mic(2));
    pump_for(SETTLE);
    assert!(
        bob.sees(&ada).is_some_and(|p| p.muted),
        "a new microphone doesn't unmute by itself"
    );
    ada.media.set_muted(false);
    until("Bob to hear Ada again", || {
        bob.sees(&ada).is_some_and(|p| !p.muted) && bob.hears(&ada)
    });
}

/// A microphone replaced, then unplugged while still open elsewhere (the
/// getting-ready preview, say): Ada stays heard through the new one.
#[test]
fn a_microphone_unplugged_after_it_was_replaced_changes_nothing() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let first = mic(0);
    let ada = join(
        &main,
        &r,
        0,
        Some(first.clone()),
        None,
        JoinOptions::default(),
    );
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    until("Bob to hear Ada", || bob.hears(&ada));
    ada.media.switch_microphone(mic(2));

    unplug(MICS[0]);
    until("the first microphone to end", || first.ended());
    pump_for(SETTLE);
    let me = ada.view().me;
    assert!(!me.muted);
    assert_eq!(me.microphone, MicrophoneState::Open);
    assert!(ada.view().notices.is_empty());
    assert!(bob.sees(&ada).is_some_and(|p| !p.muted));
    assert!(bob.hears(&ada));
}

/// A microphone followed by others besides the call (the getting-ready
/// screen, before Join hands it on and if it shows it again after): an
/// unplug tells each of them, those registered before the call's engine
/// and after it, and the call still mutes.
#[test]
fn a_microphone_unplugged_tells_everyone_following_it() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let shared = mic(0);
    let told = Rc::new(Cell::new((0, 0)));
    let before = told.clone();
    shared.on_ended(move || before.set((before.get().0 + 1, before.get().1)));
    let ada = join(
        &main,
        &r,
        0,
        Some(shared.clone()),
        None,
        JoinOptions::default(),
    );
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    until("Bob to hear Ada", || bob.hears(&ada));
    let after = told.clone();
    shared.on_ended(move || after.set((after.get().0, after.get().1 + 1)));

    unplug(MICS[0]);
    until("Bob to see Ada muted", || {
        bob.sees(&ada).is_some_and(|p| p.muted)
    });
    assert_eq!(ada.view().notices, [Notice::MicrophoneLost]);
    assert_eq!(
        told.get(),
        (1, 1),
        "each following before and after the call is told once"
    );
}

/// An open that never finishes is given up on: the view stops saying it
/// is opening, Ada is muted again, and the host never heard unmuted.
#[test]
fn an_open_that_never_finishes_is_given_up_on() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let muted = JoinOptions {
        muted: Some(true),
        ..JoinOptions::default()
    };
    let ada = join(&main, &r, 0, None, None, muted);
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    until("Bob to see Ada", || bob.sees(&ada).is_some());

    ada.media.set_muted(false);
    let opening = ada.media.use_microphone_within(
        std::future::pending::<Result<Microphone, DeviceProblem>>(),
        Duration::from_millis(300),
    );
    assert_eq!(ada.view().me.microphone, MicrophoneState::Opening);
    assert_eq!(drive(opening), Err(DeviceProblem::TimedOut));
    let me = ada.view().me;
    assert_eq!(me.microphone, MicrophoneState::Missing);
    assert!(me.muted);
    pump_for(SETTLE);
    assert!(bob.sees(&ada).is_some_and(|p| p.muted));
}

/// Unplug fake device `id`: an open microphone on it ends.
fn unplug(id: &str) {
    DEVICES
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .as_ref()
        .expect("the fake devices are installed")
        .remove(id);
}
