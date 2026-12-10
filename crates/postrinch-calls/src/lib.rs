//! Postrinch's calls, below the window, on rinch-rtc.
//!
//! - [`devices`]: the microphones, cameras and speakers a call uses. It
//!   lists them, opens the microphone (with echo cancellation and noise
//!   suppression) and the camera, measures the microphone's level for a
//!   meter, chooses where the call plays, and says in plain terms why a
//!   device would not open. What the person chose is a [`DeviceChoice`],
//!   which the window keeps with its other settings.
//!
//! - [`call`]: a joined call's media: its peer connections with the
//!   other participants (`mesh`) or the host's forwarding unit (`sfu`),
//!   one's own microphone, camera, mute and deafen, and who is heard
//!   speaking, as a [`CallMedia`] the window shows through its
//!   [`CallView`]. Video is H.264 and VP8, both built in.
//!
//! Everything here runs on the window's thread, as rinch-rtc's media does:
//! tracks are `!Send`, and their callbacks come on that thread.

pub mod call;
pub mod devices;
/// Hooks for this crate's own tests, behind the `testing` feature, which
/// only they turn on: a release has none of them.
#[cfg(feature = "testing")]
#[doc(hidden)]
pub mod testing;

pub use call::{
    CallMedia, CallView, CameraState, Leaving, Line, Link, MicrophoneState, MuteDeafen, Notice,
    ParticipantView, SelfView,
};
pub use devices::{
    Camera, Device, DeviceChoice, DeviceLists, DeviceProblem, LevelMeter, Microphone, Picked,
    Screen, list, lit, on_devices_changed, on_speaker_lost, pick, set_speaker,
};
/// What shows a camera: `MediaView { track: camera.view(), mirrored: true }`
/// for a preview of oneself.
pub use rinch_rtc::media::{MediaTrack, MediaView, VideoSourceOptions, VideoSourceWriter};
