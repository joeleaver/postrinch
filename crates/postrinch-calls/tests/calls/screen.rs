//! Sharing one's screen, a drawn one standing in for what the system's
//! picker gives: it reaches the far side told apart from the camera, in
//! §9.5's order both ways (the host's yes before a frame, the frames
//! stopped before `screen: false`), its section ends at the far side when
//! it stops, and no share is held once it stopped, was refused, or the
//! call was given up.

use std::time::Duration;

use postrinch_calls::{CameraState, Line, Notice, Screen};
use postrinch_ofscp::ofscp_core::wire::CallLimits;
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::{CallEnd, JoinOptions, SelfChange};
use rinch_rtc::media::MediaTrack;

use crate::drawn::{self, Feed, Seen};
use crate::failures::{back, drop_line, quick_room};
use crate::harness::{init, mic, pump_for, until};
use crate::room::{Client, all_hear, join, join_bare, room};

/// A drawn screen, fed as the drawn camera is.
fn screen() -> (Screen, Feed) {
    let (screen, writer) = Screen::drawn(drawn::options()).expect("a drawn screen");
    let feed = drawn::feed(screen.track(), writer);
    (screen, feed)
}

/// `whose` shared screen as `at` receives it, once its track has arrived.
fn screen_of(at: &Client, whose: &Client) -> Seen {
    let mut seen = None;
    until("the screen's track to arrive", || {
        if let Some(MediaTrack::Remote(track)) = at.sees(whose).and_then(|p| p.screen_video) {
            seen = Some(Seen::watch(&track));
        }
        seen.is_some()
    });
    seen.expect("watched")
}

/// That nothing holds the share any more, and it takes no frames.
#[track_caller]
fn assert_released(feed: &Feed) {
    until("the share to be let go", || feed.released());
    let taken = feed.taken();
    pump_for(Duration::from_millis(500));
    assert_eq!(feed.taken(), taken, "the share took frames once let go");
}

#[test]
fn a_shared_screen_reaches_the_other_participant_apart_from_the_camera() {
    let main = init();
    let r = quick_room(&main);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);

    // Held where the share would be put on Ada's connection. Asked with
    // her line to the host down, no yes can come (§9.5): her connection
    // to Bob is still up, and nothing may be put on it.
    let hold = postrinch_calls::testing::hold_video_attach();
    drop_line(&r, &ada);
    let (unasked, unasked_feed) = screen();
    ada.media.set_screen(Some(unasked));
    pump_for(Duration::from_millis(600));
    assert!(!hold.reached(), "the share was sent before the host's yes");
    assert_eq!(ada.view().me.screen, CameraState::Off, "no yes: not shared");
    assert_released(&unasked_feed);
    back(&r);
    until("Ada's line to come back", || ada.view().line == Line::Up);

    // Asked again with the line up: by the time it is put on the
    // connection, the host has said yes.
    let (shared, _feed) = screen();
    ada.media.set_screen(Some(shared));
    assert_eq!(ada.view().me.screen, CameraState::Starting);
    until("Ada's share to be put on her connection", || hold.reached());
    assert!(
        ada.handle.me().is_some_and(|me| me.screen),
        "the share was sent before the host's yes"
    );
    hold.release();

    let seen = screen_of(&bob, &ada);
    until("Ada's drawn screen to be decoded at Bob's", || {
        seen.frames() >= 10 && seen.looks_drawn()
    });
    let ada_at_bob = bob.sees(&ada).expect("Bob sees Ada");
    assert!(ada_at_bob.screen);
    assert!(
        ada_at_bob.video.is_none() && !ada_at_bob.camera,
        "the screen was taken for Ada's camera"
    );
    assert_eq!(ada.view().me.screen, CameraState::On);
    assert_eq!(ada.view().me.camera, CameraState::Off);
}

#[test]
fn stopping_a_share_stops_its_frames_before_the_flag_and_ends_it_at_the_far_side() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);

    // Stopped while the share is being put on the connection: the stop
    // waits behind that attach, and the flag waits for the stop.
    let hold = postrinch_calls::testing::hold_video_attach();
    let (shared, feed) = screen();
    ada.media.set_screen(Some(shared));
    until("Ada's share to be put on her connection", || hold.reached());
    ada.media.set_screen(None);
    assert_eq!(ada.view().me.screen, CameraState::Off);
    pump_for(Duration::from_millis(300));
    assert!(
        ada.handle.me().is_some_and(|me| me.screen),
        "the host heard the share was off before its frames stopped"
    );
    hold.release();

    until("the host to take Ada's screen: false", || {
        ada.handle.me().is_some_and(|me| !me.screen)
    });
    assert!(
        feed.released(),
        "the share was still held when the host heard it was off"
    );
    assert_released(&feed);
    until("Bob to see Ada's share gone", || {
        bob.sees(&ada)
            .is_some_and(|p| !p.screen && p.screen_video.is_none())
    });
    all_hear(&[&ada, &bob]);
}

#[test]
fn the_system_s_stop_sharing_ends_the_share_in_the_call() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);

    let (shared, feed) = screen();
    let track = shared.track().clone();
    ada.media.set_screen(Some(shared));
    let seen = screen_of(&bob, &ada);
    until("Ada's screen to reach Bob", || seen.frames() >= 5);

    // The desktop's own "Stop sharing" ends the track.
    track.stop();
    drop(track);
    until("Ada's share to be off", || {
        ada.view().me.screen == CameraState::Off
    });
    until("the host to take Ada's screen: false", || {
        ada.handle.me().is_some_and(|me| !me.screen)
    });
    // The section was stopped and renegotiated: Bob's track ended, rather
    // than staying on his screen frozen.
    until("Bob's track of Ada's screen to end", || {
        bob.sees(&ada).is_some_and(|p| p.screen_video.is_none())
    });
    assert_released(&feed);
    all_hear(&[&ada, &bob]);
}

#[test]
fn a_share_the_host_refuses_for_room_is_never_sent_and_is_let_go() {
    let main = init();
    let hosting = CallHosting {
        limits: CallLimits {
            max_participants: 8,
            max_video_tracks: 1,
        },
        ..CallHosting::mesh()
    };
    let r = room(&main, hosting, &["ada", "bob"]);
    // Bob, with no media of his own, is in first: Ada, the newcomer,
    // offers him a connection her share could go on.
    let (bob, _bob_news) = join_bare(&main, &r, 1);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    until("Ada to see Bob", || ada.view().participants.len() == 1);

    // Bob takes the call's one video track. Ada's window thread has not
    // heard it yet when she shares, so only the host can refuse.
    let bob_camera = SelfChange {
        camera: Some(true),
        ..SelfChange::default()
    };
    main.run(bob.update(bob_camera))
        .expect("Bob's camera admitted");
    let hold = postrinch_calls::testing::hold_video_attach();
    let (shared, feed) = screen();
    ada.media.set_screen(Some(shared));
    assert_eq!(ada.view().me.screen, CameraState::Starting);
    until("the host to refuse Ada's share", || {
        ada.view().notices.contains(&Notice::ScreenLimit)
    });
    assert_eq!(ada.view().me.screen, CameraState::Off);
    assert!(ada.handle.me().is_some_and(|me| !me.screen));
    assert_released(&feed);
    assert!(!hold.reached(), "a refused share was put on a connection");
}

#[test]
fn a_share_is_let_go_when_the_call_is_given_up() {
    let main = init();
    let r = quick_room(&main);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);

    let (shared, feed) = screen();
    ada.media.set_screen(Some(shared));
    until("Ada's share to be on", || {
        ada.view().me.screen == CameraState::On
    });
    drop_line(&r, &ada);
    until("Ada's line to give up", || {
        matches!(ada.view().line, Line::Ended(CallEnd::Lost(_)))
    });
    assert_released(&feed);
    assert_eq!(ada.view().me.screen, CameraState::Off);
}
