//! The calls tests' video (`calls/video.rs`) again, with H.264: every
//! peer here offers and accepts H.264 alone (`rinch_rtc::testing::h264_only`,
//! set by the harness before each test's peers exist). Between two
//! rinch-rtc peers VP8 is otherwise always chosen, so without this program
//! nothing would show that the OpenH264 built into Postrinch encodes and
//! decodes. The flag is process-wide, hence a test program of its own.
//!
//! The modules are the `calls` program's own, not copies: those video
//! needs, and no more (the forwarding unit's voice is in `forward`, which
//! only `calls` includes).

/// The video codec this program's peers negotiate.
const VIDEO_CODEC: &str = "H264";

#[path = "../calls/drawn.rs"]
mod drawn;
#[path = "../calls/harness.rs"]
mod harness;
#[path = "../calls/host.rs"]
mod host;
#[path = "../calls/room.rs"]
mod room;
#[path = "../calls/video.rs"]
mod video;
