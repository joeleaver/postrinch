//! What the window shows of a call: a snapshot of it, taken whenever
//! [`CallMedia::on_change`](super::CallMedia::on_change) says it changed.

use postrinch_ofscp::ofscp_core::Actor;
use postrinch_ofscp::ofscp_core::wire::{CallTopology, SessionId};
use postrinch_social::CallEnd;
use rinch_rtc::media::{MediaTrack, RemoteTrack};

/// A call as the window shows it.
#[derive(Debug, Clone)]
pub struct CallView {
    /// How media travels: a peer connection with each participant
    /// (`mesh`), or one with the host's forwarding unit (`sfu`, §9.4).
    pub topology: CallTopology,
    /// Oneself.
    pub me: SelfView,
    /// Everyone else, in the order they joined.
    pub participants: Vec<ParticipantView>,
    /// The call's line to its host: up, down for now, or over.
    pub line: Line,
    /// The media link with the host's forwarding unit, in an `sfu` call;
    /// `None` in `mesh`, where each participant has a link of their own.
    pub sfu: Option<Link>,
    /// What to tell the person once (a camera refused, say), newest last.
    /// [`CallMedia::dismiss`](super::CallMedia::dismiss) clears them.
    pub notices: Vec<Notice>,
}

/// Oneself in the call: what one asked for, applied here at once and
/// sent to the host (§9.5), with what a moderator set.
#[derive(Debug, Clone, PartialEq)]
pub struct SelfView {
    pub session: SessionId,
    /// Sending no microphone audio, by one's own choice.
    pub muted: bool,
    /// Playing no one's audio (and muted with it).
    pub deafened: bool,
    /// Whether undeafening leaves one muted, as one was before deafening;
    /// while not deafened, the same as `muted`.
    pub muted_before_deafening: bool,
    /// One's microphone: none, one opening, or one open.
    pub microphone: MicrophoneState,
    /// Sending the camera.
    pub camera: CameraState,
    /// Sharing one's screen.
    pub screen: CameraState,
    /// Muted by a moderator: no microphone audio leaves, whatever `muted`
    /// says.
    pub server_muted: bool,
    /// Deafened by a moderator: nothing plays and nothing is sent.
    pub server_deafened: bool,
    /// Whether the microphone hears one speaking now (and it is on).
    pub speaking: bool,
}

/// One's microphone in the call. `muted` is what one asked for; while
/// none is open the host is told muted whatever it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicrophoneState {
    /// None: joined with none, or the one asked for would not open.
    Missing,
    /// One is opening (the one in use, if any, stays until it is open).
    Opening,
    Open,
}

/// One's camera in the call, or one's screen share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CameraState {
    Off,
    /// Asked for: the host's yes comes before a frame is sent (§9.5).
    Starting,
    On,
}

/// Another participant, as heard and seen here.
#[derive(Debug, Clone)]
pub struct ParticipantView {
    pub session: SessionId,
    pub user: Actor,
    /// Not heard: muted by themselves or a moderator, or their microphone
    /// sends nothing.
    pub muted: bool,
    pub deafened: bool,
    /// Sending their camera, as they say.
    pub camera: bool,
    pub server_muted: bool,
    pub server_deafened: bool,
    /// Speaking now, from the sound that arrives (§9.5 *Left to clients*).
    pub speaking: bool,
    /// Their camera, once frames of it arrive: what a `MediaView` shows.
    pub video: Option<MediaTrack>,
    /// Sharing their screen, as they say.
    pub screen: bool,
    /// Their shared screen, once its track arrives: told apart from their
    /// camera by its `tracks` label (§9.4).
    pub screen_video: Option<MediaTrack>,
    /// Their microphone's track, for a volume of their own
    /// (`RemoteTrack::set_volume`).
    pub audio: Option<RemoteTrack>,
    /// How their media gets here: their own peer connection in `mesh`,
    /// the forwarding unit's in `sfu`.
    pub link: Link,
}

/// The state of a peer connection, as the window words it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// Being set up for the first time.
    Connecting,
    Connected,
    /// Lost, and being brought back (an ICE restart or a new connection,
    /// §9.3).
    Reconnecting,
}

/// The call's line to its host (§9.3).
#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Up,
    /// Dropped: the media goes on while it comes back.
    Down,
    /// Over, and why.
    Ended(CallEnd),
}

/// Something that happened to one's own state that the person should
/// hear about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    /// The camera wasn't turned on: the call shows as many cameras and
    /// screens as it may (`limits.maxVideoTracks`, `video_limit`, §9.5).
    VideoLimit,
    /// The camera was turned off: the host holds it off since the line
    /// came back as a new participation, or since a move (past the
    /// call's `maxVideoTracks`, or not joined with, §9.5).
    CameraStopped,
    /// The screen wasn't shared: the call shows as many cameras and
    /// screens as it may (`video_limit`, §9.5).
    ScreenLimit,
    /// Sharing stopped: the host holds the share off since the line came
    /// back as a new participation, or since a move.
    ScreenStopped,
    /// The microphone in use went away (unplugged): one is muted, and
    /// heard by nobody until another is chosen.
    MicrophoneLost,
    /// A change to one's state wasn't taken by the host, in words to show.
    NotSaved(String),
    /// Sound or video could not be sent or played on a connection: a
    /// codec that failed, or a track rinch-rtc could not add, in its words.
    MediaFailed(String),
}
