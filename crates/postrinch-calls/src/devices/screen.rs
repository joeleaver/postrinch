//! A shared screen or window: the system's own picker chooses what, and
//! the share is held like a device, released when the last clone drops.

use std::rc::Rc;

use rinch_rtc::media::{
    LocalTrack, MediaTrack, ScreenOptions, VideoSourceOptions, VideoSourceWriter,
};

use super::DeviceProblem;
use super::ended::Ended;

/// A screen or window being shared. Capture stops (the desktop's sharing
/// indicator goes away) when the last clone drops.
#[derive(Clone, Debug)]
pub struct Screen {
    track: LocalTrack,
    ended: Rc<Ended>,
}

impl Screen {
    /// Whether this build can share a screen here: the XDG desktop
    /// portal's picker and PipeWire on Linux, in a build with the
    /// `screen` feature. Not yet on macOS and Windows, where rinch-rtc
    /// cannot capture a screen (joeleaver/rinch#3265).
    pub const SUPPORTED: bool = cfg!(all(target_os = "linux", feature = "screen"));

    /// Open the system's picker and share what the person picks, at most
    /// 1920×1080, 15 frames a second, the pointer drawn. Closing the
    /// picker is [`DeviceProblem::Refused`]: the person cancelled.
    pub async fn open() -> Result<Self, DeviceProblem> {
        let track = LocalTrack::screen(ScreenOptions::default()).await?;
        let ended = Ended::follow(&track);
        Ok(Self { track, ended })
    }

    /// A screen whose pictures Postrinch draws itself, `options` in size
    /// and rate, fed through the returned writer: one with no picker or
    /// capture behind it, sent as a share is.
    pub fn drawn(options: VideoSourceOptions) -> Result<(Self, VideoSourceWriter), DeviceProblem> {
        let (track, writer) = LocalTrack::video_source(options)?;
        let ended = Ended::follow(&track);
        Ok((Self { track, ended }, writer))
    }

    /// Call `ended` when the share ends from outside Postrinch: the person
    /// pressed the desktop's own "Stop sharing", or the window shared
    /// closed. Each registered, through any clone, is called while the
    /// component that registered it is mounted.
    pub fn on_ended(&self, ended: impl FnMut() + 'static) {
        self.ended.add(ended);
    }

    /// Whether it ended already: an `on_ended` registered now would not
    /// be called.
    pub fn ended(&self) -> bool {
        self.track.ended()
    }

    /// Its track, to send in a call. To hear it end, use
    /// [`Self::on_ended`], never the track's own `on_ended` (see
    /// [`Camera::track`](super::Camera::track)).
    pub fn track(&self) -> &LocalTrack {
        &self.track
    }

    /// What a [`MediaView`](rinch_rtc::media::MediaView) shows it with.
    pub fn view(&self) -> MediaTrack {
        MediaTrack::Local(self.track.clone())
    }

    /// Its track's id: the same for every clone, and for no other share
    /// opened in this run.
    pub fn id(&self) -> String {
        self.track.id()
    }
}

/// The same share opened once: clones of one open are equal.
impl PartialEq for Screen {
    fn eq(&self, other: &Self) -> bool {
        self.id() == other.id()
    }
}
