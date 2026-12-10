//! The microphone control while a microphone opens (case 5 of
//! `call_audio_tests.rs`): the mockup has no such state, so the pill
//! says "Opening…" beside the microphone, and its title says so; a press
//! meanwhile still mutes or unmutes, as it shows.

use postrinch_calls::MicrophoneState;
use postrinch_commands::CallPowers;

use super::call_visual_window::OnStandup;
use super::social_visual_checks::*;
use crate::call_act::Act;
use crate::call_test_views::standup;

fn microphone(on: &mut OnStandup, muted: bool, state: MicrophoneState) {
    on.w.state.social.call.view.update(|v| {
        if let Some(v) = v {
            v.me.muted = muted;
            v.me.microphone = state;
        }
    });
    on.w.app.settle();
}

fn mute_title(on: &OnStandup) -> String {
    on.w.app
        .attribute(".cctl-main", "title")
        .expect("the microphone button has a title")
}

fn opening_shown(on: &OnStandup) -> bool {
    on.w.app.bounds(".cctl-opening").width > 0.0
}

#[test]
fn the_microphone_control_shows_it_opening_and_a_press_counts() {
    let mut on = OnStandup::open(CallPowers::default());
    on.in_call(&standup(), 10);
    assert!(!opening_shown(&on), "nothing opening");

    // Unmuted with the microphone opening: marked, and Mute still mutes.
    microphone(&mut on, false, MicrophoneState::Opening);
    let note = reads_at(&on.w.app, ".cctl-opening", "Opening\u{2026}");
    let bar = seen_at(&on.w.app, ".cctl-bar");
    within(note, bar, "the opening note");
    assert_eq!(mute_title(&on), "Mute (the microphone is opening)");
    on.w.app.click_on(".cctl-main");
    on.w.app.settle();
    assert_eq!(on.acts(), [Act::Mute(true)]);

    // Muted meanwhile: still marked, and the press unmutes.
    microphone(&mut on, true, MicrophoneState::Opening);
    assert!(opening_shown(&on));
    assert_eq!(mute_title(&on), "Unmute (the microphone is opening)");
    on.w.app.click_on(".cctl-main");
    on.w.app.settle();
    assert_eq!(on.acts(), [Act::Mute(false)]);

    // Open: the mark goes.
    microphone(&mut on, false, MicrophoneState::Open);
    assert!(!opening_shown(&on));
    assert_eq!(mute_title(&on), "Mute");
}
