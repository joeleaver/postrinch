use postrinch_calls::CameraState;

use super::*;
use crate::call_test_views::{Person, call, crowd, standup};

fn laid(view: &postrinch_calls::CallView, choices: &Choices) -> Stage {
    stage(&Seen::of(view).0, choices)
}

#[test]
fn with_every_camera_off_it_is_a_voice_call_oneself_last() {
    let s = laid(&call(&standup()), &Choices::default());
    assert_eq!(s.layout, Layout::Voice);
    assert_eq!(s.keys(), ["mira", "tomas", "ada", "me"]);
    assert_eq!(s.columns, 2, "four in two rows of two");
    let mira = s.tile("mira").unwrap();
    assert!(mira.speaking && !mira.muted && !mira.me);
    assert_eq!(mira.user, "mira@forumall.example");
    let ada = s.tile("ada").unwrap();
    assert!(ada.muted && ada.deafened);
    assert!(s.tile("me").unwrap().me);
}

#[test]
fn a_moderators_mute_shows_as_muted() {
    let mut view = call(&[Person::new("tomas@sonic.example")]);
    view.participants[0].server_muted = true;
    view.me.server_deafened = true;
    let s = laid(&view, &Choices::default());
    let tomas = s.tile("tomas").unwrap();
    assert!(tomas.muted && tomas.server_muted && !tomas.deafened);
    let me = s.tile("me").unwrap();
    assert!(me.deafened && me.server_deafened);
}

#[test]
fn a_camera_on_makes_a_grid_up_to_six() {
    let mut people = standup();
    people[0] = people[0].clone().camera();
    let s = laid(&call(&people), &Choices::default());
    assert_eq!((s.layout, s.columns), (Layout::Grid, 2));
    let s = laid(&call(&crowd(5)), &Choices::default());
    assert_eq!((s.layout, s.columns), (Layout::Grid, 3), "six in 3 by 2");
    // One's own camera on makes it video too.
    let mut view = call(&standup());
    view.me.camera = CameraState::On;
    assert_eq!(laid(&view, &Choices::default()).layout, Layout::Grid);
}

#[test]
fn from_seven_the_speaker_takes_the_stage_and_the_rest_a_strip() {
    let mut people = crowd(8);
    people[0] = people[0].clone().speaking();
    let s = laid(&call(&people), &Choices::default());
    assert_eq!(s.layout, Layout::Speaker);
    assert_eq!(s.focus.as_deref(), Some("kenji"));
    assert_eq!(s.strip, ["mira", "tomas", "ada", "ines", "me"]);
    assert_eq!(s.more, ["luis", "noor", "sam"], "the mockup's +3");
}

#[test]
fn the_speaker_is_who_is_pinned_then_who_speaks_then_who_spoke_last() {
    let people = crowd(7);
    let mut choices = Choices::default();
    let s = laid(&call(&people), &choices);
    assert_eq!(s.focus.as_deref(), Some("kenji"), "nobody spoke: the first");
    choices.last_spoke = Some("ada".into());
    assert_eq!(laid(&call(&people), &choices).focus.as_deref(), Some("ada"));
    let mut speaking = people.clone();
    speaking[4] = speaking[4].clone().speaking();
    let s = laid(&call(&speaking), &choices);
    assert_eq!(s.focus.as_deref(), Some("ines"));
    choices.pinned = Some("tomas".into());
    let s = laid(&call(&speaking), &choices);
    assert_eq!(s.focus.as_deref(), Some("tomas"));
    assert!(!s.strip.contains(&"tomas".to_owned()));
    // Someone pinned who left: the pin no longer holds.
    choices.pinned = Some("gone".into());
    assert_eq!(
        laid(&call(&speaking), &choices).focus.as_deref(),
        Some("ines")
    );
}

#[test]
fn the_layout_button_chooses_between_grid_and_speaker() {
    let mut choices = Choices {
        chosen: Some(Layout::Grid),
        ..Choices::default()
    };
    let s = laid(&call(&crowd(8)), &choices);
    assert_eq!((s.layout, s.columns), (Layout::Grid, 3));
    choices.chosen = Some(Layout::Speaker);
    assert_eq!(laid(&call(&crowd(2)), &choices).layout, Layout::Speaker);
    // A voice call has no layouts to choose.
    assert_eq!(laid(&call(&standup()), &choices).layout, Layout::Voice);
}

#[test]
fn the_call_runs_in_minutes_and_seconds() {
    assert_eq!(running(0), "0:00");
    assert_eq!(running(245), "4:05");
    assert_eq!(running(16 * 60 + 2), "16:02");
    assert_eq!(running(3727), "1:02:07");
    assert_eq!(running(-5), "0:00");
}

#[test]
fn a_peer_reconnecting_in_a_mesh_shows_so_and_a_drop_of_ones_own_line_too() {
    let people = vec![
        Person::new("mira@forumall.example")
            .speaking()
            .reconnecting(),
        Person::new("tomas@sonic.example"),
    ];
    let mut view = call(&people);
    let (seen, _) = Seen::of(&view);
    assert!(!seen.down);
    let s = stage(&seen, &Choices::default());
    let mira = s.tile("mira").unwrap();
    assert!(mira.reconnecting && !mira.speaking, "dimmed, not ringed");
    assert!(!s.tile("tomas").unwrap().reconnecting);

    view.line = postrinch_calls::Line::Down;
    assert!(Seen::of(&view).0.down, "one's own line down");

    // In sfu every link is the forwarding unit's: one person's drop
    // can't be told apart, so nobody is dimmed.
    view.topology = postrinch_ofscp::ofscp_core::wire::CallTopology::Sfu;
    assert!(!Seen::of(&view).0.others[0].reconnecting);
}
