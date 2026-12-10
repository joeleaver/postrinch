//! Camera video with the codecs built in (H.264 and VP8): a drawn camera
//! reaches the far side in `mesh` and the forwarding unit in `sfu`, and a
//! camera turned off while it is being put on a connection stops before
//! the host hears `camera: false` (§9.5), and is released.

use postrinch_calls::CameraState;
use postrinch_ofscp_fake::CallHosting;
use postrinch_social::JoinOptions;
use rinch_rtc::media::MediaTrack;

use crate::drawn::{self, Seen};
use crate::harness::{init, mic, pump, pump_for, until};
use crate::host::Host;
use crate::room::{Client, all_hear, join, join_bare, room};

/// Enough decoded frames to say the camera flows, not one that slipped
/// through.
const FLOWING: u64 = 10;

#[test]
fn a_camera_reaches_the_other_participant_in_mesh() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);

    let (camera, _feed) = drawn::camera();
    ada.media.set_camera(Some(camera));
    until("the host to admit Ada's camera", || {
        ada.view().me.camera == CameraState::On
    });
    let seen = video_of(&bob, &ada);
    until("Ada's drawn frames to be decoded at Bob's", || {
        seen.frames() >= FLOWING && seen.looks_drawn()
    });
    assert!(bob.sees(&ada).is_some_and(|p| p.camera));
}

#[test]
fn a_camera_reaches_the_forwarding_unit_in_sfu() {
    let main = init();
    let r = room(&main, CallHosting::sfu(), &["ada", "bob"]);
    let (_bob, _bob_news) = join_bare(&main, &r, 1);
    let inbox = r.provider.sfu_inbox();
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let mut host = Host::new(
        &r.provider,
        inbox,
        ada.handle.call().id,
        ada.handle.session(),
    );
    host.serve_until("the unit to hear Ada", |h| h.hears_client());

    let (camera, _feed) = drawn::camera();
    ada.media.set_camera(Some(camera));
    host.serve_until("Ada's drawn frames to be decoded at the unit", |h| {
        h.client_video()
            .is_some_and(|seen| seen.frames() >= FLOWING && seen.looks_drawn())
    });
    assert_eq!(ada.view().me.camera, CameraState::On);
}

#[test]
fn a_camera_turned_off_while_it_is_being_attached_stops_before_the_flag() {
    let main = init();
    let r = room(&main, CallHosting::mesh(), &["ada", "bob"]);
    let ada = join(&main, &r, 0, Some(mic(0)), None, JoinOptions::default());
    let bob = join(&main, &r, 1, Some(mic(1)), None, JoinOptions::default());
    all_hear(&[&ada, &bob]);

    // The host's yes puts the camera on Ada's connection with Bob: one
    // turn of the main thread starts that attach, which then waits on
    // rinch-rtc for the camera's section. The camera goes off meanwhile.
    let (camera, feed) = drawn::camera();
    ada.media.set_camera(Some(camera));
    until("the host to admit Ada's camera", || {
        ada.view().me.camera == CameraState::On
    });
    assert!(ada.handle.me().is_some_and(|me| me.camera));
    pump();
    ada.media.set_camera(None);
    assert_eq!(ada.view().me.camera, CameraState::Off);

    // `camera: false` is answered (the handle holds the answer) only
    // after the host has it, and it goes only after the frames stopped:
    // by then nothing holds the camera, and it takes no more frames.
    until("the host to take Ada's camera: false", || {
        ada.handle.me().is_some_and(|me| !me.camera)
    });
    assert!(
        feed.released(),
        "the camera was still held when the host heard it was off"
    );
    let taken = feed.taken();
    pump_for(std::time::Duration::from_secs(1));
    assert_eq!(feed.taken(), taken, "the camera took frames after the flag");
    until("Bob to see Ada's camera off", || {
        bob.sees(&ada).is_some_and(|p| !p.camera)
    });
    all_hear(&[&ada, &bob]);
}

/// `whose` camera as `at` receives it, once its track has arrived.
fn video_of(at: &Client, whose: &Client) -> Seen {
    let mut seen = None;
    until("the camera's track to arrive", || {
        if let Some(MediaTrack::Remote(track)) = at.sees(whose).and_then(|p| p.video) {
            seen = Some(Seen::watch(&track));
        }
        seen.is_some()
    });
    seen.expect("watched")
}
