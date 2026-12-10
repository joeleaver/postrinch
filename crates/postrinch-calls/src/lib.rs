//! Postrinch's calls, below the window, on rinch-rtc.
//!
//! - [`devices`]: the microphones, cameras and speakers a call uses. It
//!   lists them, opens the microphone (with echo cancellation and noise
//!   suppression) and the camera, measures the microphone's level for a
//!   meter, chooses where the call plays, and says in plain terms why a
//!   device would not open. What the person chose is a [`DeviceChoice`],
//!   which the window keeps with its other settings.
//!
//! Everything here runs on the window's thread, as rinch-rtc's media does:
//! tracks are `!Send`, and their callbacks come on that thread.

pub mod devices;

pub use devices::{
    Camera, Device, DeviceChoice, DeviceLists, DeviceProblem, LevelMeter, Microphone, Picked, list,
    lit, on_devices_changed, on_speaker_lost, pick, set_speaker,
};
/// What shows a camera: `MediaView { track: camera.view(), mirrored: true }`
/// for a preview of oneself.
pub use rinch_rtc::media::{MediaTrack, MediaView};
