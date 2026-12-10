//! A call's media between real rinch-rtc peers on loopback, its signals
//! carried by the fake provider (`postrinch-ofscp-fake`) and the social
//! engine, as between real clients.

/// The video codec this program's peers negotiate: VP8, which rinch-rtc
/// offers first. `calls_h264` runs the video tests again with H.264.
const VIDEO_CODEC: &str = "VP8";

mod drawn;
mod failures;
mod forward;
mod harness;
mod host;
mod mesh;
mod mic_lost;
mod own_mic;
mod playback;
mod relayed;
mod resume;
mod room;
mod screen;
mod sfu;
mod sound;
mod state;
mod video;
