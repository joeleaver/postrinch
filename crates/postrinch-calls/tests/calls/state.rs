//! One's own state (§9.5): applied here, sent to the host, and seen by
//! the others as state and as sound.

use postrinch_calls::{Camera, CameraState, Notice, video};
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::{JoinOptions, Moderation, SelfChange};
use rinch_rtc::media::VideoSourceOptions;

use crate::harness::{init, mic, until};
use crate::room::{all_hear, join, room};

#[test]
fn mute_deafen_and_camera_reach_the_far_side() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);

    // Muted: the microphone sends silence, and the flag reaches Bob.
    ada.media.set_muted(true);
    assert!(ada.view().me.muted);
    until("Bob to see Ada muted and silent", || {
        bob.sees(&ada).is_some_and(|p| p.muted && !p.speaking)
    });
    assert!(!ada.view().me.speaking);
    ada.media.set_muted(false);
    until("Bob to hear Ada again", || {
        bob.sees(&ada).is_some_and(|p| !p.muted) && bob.hears(&ada)
    });

    // Deafened: muted with it, and back to unmuted after.
    ada.media.set_deafened(true);
    let me = ada.view().me;
    assert!(me.deafened && me.muted);
    until("Bob to see Ada deafened", || {
        bob.sees(&ada)
            .is_some_and(|p| p.deafened && p.muted && !p.speaking)
    });
    ada.media.set_deafened(false);
    assert!(!ada.view().me.muted);
    until("Bob to hear Ada undeafened", || {
        bob.sees(&ada).is_some_and(|p| !p.deafened) && bob.hears(&ada)
    });

    // This build has no video codec loaded: the camera is not turned
    // on, the view says why, and nothing is asked of the host.
    assert!(!video::video_available());
    let (camera, _frames) = Camera::drawn(VideoSourceOptions::default()).expect("a drawn camera");
    ada.media.set_camera(Some(camera));
    let view = ada.view();
    assert_eq!(view.me.camera, CameraState::Off);
    assert_eq!(view.notices, vec![Notice::NoVideo]);
    ada.media.dismiss();
    assert!(ada.view().notices.is_empty());

    // Bob's camera flag, as a client with video sets it, shows here.
    let on = SelfChange {
        camera: Some(true),
        ..SelfChange::default()
    };
    let set = main.run(bob.handle.update(on));
    set.expect("the host takes Bob's camera");
    until("Ada to see Bob's camera on", || bob_camera(&ada, &bob));
    assert!(ada.sees(&bob).is_some_and(|p| p.video.is_none()));
    assert!(
        !ada.view()
            .participants
            .iter()
            .any(|p| p.session == ada.handle.session())
    );
}

fn bob_camera(ada: &crate::room::Client, bob: &crate::room::Client) -> bool {
    ada.sees(bob).is_some_and(|p| p.camera)
}

#[test]
fn a_moderator_s_mute_is_enforced_where_it_lands() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);

    // Ada owns the group and mutes Bob: in `mesh`, Bob's own client stops
    // his audio, and Ada's shows him muted and not speaking (§9.5
    // *Enforcement*; that hers plays none of his is `playback.rs`).
    let (moderator, place, user) = (&r.people[0], &r.voice, &r.people[1]);
    let mute = r
        .social
        .moderate_call(moderator, place, user, Moderation::ServerMute(true));
    main.run(mute).expect("Ada mutes Bob");
    until("Bob's microphone to stop, and Ada to see it", || {
        bob.view().me.server_muted
            && !bob.view().me.speaking
            && ada
                .sees(&bob)
                .is_some_and(|p| p.server_muted && p.muted && !p.speaking)
    });
    // Bob's own choice is untouched.
    assert!(!bob.view().me.muted);

    let unmute = r
        .social
        .moderate_call(moderator, place, user, Moderation::ServerMute(false));
    main.run(unmute).expect("Ada unmutes Bob");
    until("Ada to hear Bob again", || {
        ada.sees(&bob).is_some_and(|p| !p.server_muted) && ada.hears(&bob)
    });
}
