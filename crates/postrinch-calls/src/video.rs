//! Whether this build can send video, and the codec that lets it.
//!
//! Postrinch builds rinch-rtc with `media-cisco-openh264`: no video codec
//! is built in (no VP8, no H.264), and H.264 comes from Cisco's own
//! OpenH264 binary, whose licence covers the codec's patents, loaded at
//! run time with [`load_h264`]. Until then a peer connection offers and
//! accepts no video at all: a video section can't even be offered (its
//! sender has no codec), so a call sends no camera, and a camera offered
//! by the far side is refused section by section while the call's sound
//! goes on. rinch-rtc does not say whether a video codec is there, so this
//! module remembers whether loading one succeeded.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::DeviceProblem;

static H264: AtomicBool = AtomicBool::new(false);

/// Load Cisco's OpenH264 library from `path`, giving calls H.264 video
/// (§9.4 *Codecs*). Loading the same file again changes nothing; another
/// file after the first is refused.
pub fn load_h264(path: impl AsRef<Path>) -> Result<(), DeviceProblem> {
    rinch_rtc::media::load_openh264(path)?;
    H264.store(true, Ordering::Release);
    Ok(())
}

/// Whether a call can send video: a codec has been loaded. A camera is
/// not offered to a call before.
pub fn video_available() -> bool {
    H264.load(Ordering::Acquire)
}
