//! A joined call's media (§9.3–§9.5): what turns a [`CallHandle`] into
//! sound and pictures between its participants, on rinch-rtc.
//!
//! [`CallMedia::start`] takes the handle and news of a call just joined
//! (`Social::join_call` or `answer_call`) and keeps the call's peer
//! connections from then on:
//!
//! - **`mesh`**: one connection with each other participant. The newcomer
//!   offers to everyone in its snapshot; the earlier joiner of a pair is
//!   polite in collisions (§9.4 *Who offers*, *Renegotiation*). A
//!   participant who leaves, or is missing from a snapshot, has its
//!   connection closed, and a signal from a session that is not a
//!   participant is not answered (§9.5 *Ended sessions*).
//! - **`sfu`**: one connection with the host's forwarding unit, `"sfu"`.
//!   The client makes the first offer and is polite; it answers the host's
//!   offers, and each track it receives is someone's by the `session` of
//!   its section's label (§9.4 *SFU*).
//! - **Negotiation** is perfect negotiation, with §9.3's rules on initial
//!   offers and on answers from a new connection (`negotiate.rs`). After
//!   one's own resume each pair is led back to one connection (an ICE
//!   restart on a stable one, a new connection otherwise); after a peer's,
//!   it follows. A connection whose ICE fails restarts ICE.
//! - **Tracks**: the microphone (opened with echo cancellation,
//!   [`Microphone::open`]) and, while on, the camera and a shared screen,
//!   each labelled in `tracks` (§9.4). The camera goes out only after the
//!   host's yes to `camera: true`, and stops before `camera: false`; a
//!   screen the same with `screen` (§9.5), on a section of its own that
//!   is stopped for good when the share stops, so the far side's track
//!   ends. Switching a device replaces the track without renegotiating.
//! - **One's own state**: mute and deafen apply here at once, then go to
//!   the host, and are never undone by its answer. What one asked for is
//!   kept apart from the microphone (none, opening, open), and what is
//!   sent and told follows from both (`own_audio.rs`): the host is never
//!   told unmuted while no microphone is open, a microphone that finishes
//!   opening never undoes a mute or deafen pressed meanwhile, and only
//!   the one asked for last is used (`own_mic.rs`); what it missed while
//!   the line was down goes once it is back. The camera waits for the
//!   host's yes. A moderator's `serverMuted` and `serverDeafened`, read
//!   from the call's news alone, are enforced here, as `mesh` needs (§9.5
//!   *Enforcement*).
//! - **What the window shows** is a [`CallView`], taken again whenever
//!   [`CallMedia::on_change`] says the call changed.
//!
//! Where the call's sound plays is the devices' business
//! ([`crate::set_speaker`]).
//!
//! ## Threads
//!
//! The engine lives on the window's thread, as rinch-rtc's peers and
//! tracks do; the call's socket lives on sync's tokio runtime. A task
//! there reads the news and hands each piece to the window's thread with
//! rinch's `run_on_main_thread`; what the engine sends goes back through
//! one ordered channel to a task holding the handle (`bridge.rs`).

mod bridge;
mod camera;
mod engine;
mod ice;
mod media;
mod mute_deafen;
mod negotiate;
mod own;
mod own_audio;
mod own_camera;
mod own_mic;
mod own_screen;
mod pair;
mod remote;
mod sdp;
mod snapshot;
mod view;

use std::rc::Rc;

use postrinch_social::{CallEvents, CallHandle};

pub use bridge::Leaving;
pub use mute_deafen::MuteDeafen;
pub use view::{
    CallView, CameraState, Line, Link, MicrophoneState, Notice, ParticipantView, SelfView,
};

use std::future::Future;
use std::time::Duration;

use crate::{Camera, DeviceProblem, Microphone, Screen};
use engine::Engine;

/// How long a microphone is waited for to open, in the call, before it is
/// given up on: long enough for the system to ask the person's leave.
pub const OPEN_WAIT: Duration = Duration::from_secs(30);

/// A joined call's media, on the window's thread. Dropping it closes the
/// call's connections and leaves the call.
pub struct CallMedia {
    engine: Rc<Engine>,
}

impl CallMedia {
    /// Start the media of the call `handle` joined, reading its `events`
    /// on `runtime` (sync's, where the handle's socket lives). `microphone`
    /// is what one is heard through (`None`: one only listens); `camera`
    /// is sent if the join asked for it and the host admitted it (§9.5
    /// *Video caps*). Joined deafened, `muted_before_deafening` is the
    /// mute undeafening goes back to, as one was before deafening ahead
    /// of a call joined again; `None`: muted, as the join said. `None` if
    /// the handle's call no longer holds this participation (it is over).
    /// Call on the window's thread.
    pub fn start(
        handle: CallHandle,
        events: CallEvents,
        runtime: &tokio::runtime::Handle,
        microphone: Option<Microphone>,
        camera: Option<Camera>,
        muted_before_deafening: Option<bool>,
    ) -> Option<Self> {
        let engine = Engine::start(
            handle,
            events,
            runtime,
            microphone,
            camera,
            muted_before_deafening,
        )?;
        Some(Self { engine })
    }

    /// The call as it stands.
    pub fn view(&self) -> CallView {
        self.engine.view()
    }

    /// Call `changed` whenever the view changes: someone joins, speaks,
    /// connects, or a state changes. It may read the view and act.
    pub fn on_change(&self, changed: impl FnMut() + 'static) {
        self.engine.on_change(Box::new(changed));
    }

    /// Mute or unmute oneself, as one asks. Unmuting while deafened
    /// undeafens. Unmuted with no microphone open, the view says so, and
    /// the host is told muted until one opens
    /// ([`open_microphone`](Self::open_microphone)).
    pub fn set_muted(&self, muted: bool) {
        self.engine.set_muted(muted);
    }

    /// Deafen (play no one, and mute oneself) or undeafen, back to muted
    /// or not as one was before.
    pub fn set_deafened(&self, deafened: bool) {
        self.engine.set_deafened(deafened);
    }

    /// Turn the camera on with `camera`, or switch to it while on; or off
    /// with `None`. A camera the call has no room for is not turned on:
    /// the view says why ([`Notice::VideoLimit`]).
    pub fn set_camera(&self, camera: Option<Camera>) {
        self.engine.set_camera(camera);
    }

    /// Share `screen` ([`Screen::open`]), or stop sharing with `None`, in
    /// §9.5's order: the host's yes to `screen: true` comes before a frame
    /// is sent, and the frames stop before `screen: false` goes. A share
    /// the call has no room for is not sent: the view says why
    /// ([`Notice::ScreenLimit`]). A share ended from the system's own
    /// controls stops the same way, by itself. Ending the call, or leaving
    /// it, lets the share go.
    pub fn set_screen(&self, screen: Option<Screen>) {
        self.engine.set_screen(screen);
    }

    /// Be heard through `microphone`, open already, from now on. It
    /// supersedes any microphone still opening.
    pub fn switch_microphone(&self, microphone: Microphone) {
        self.engine.switch_microphone(microphone);
    }

    /// Open microphone `id` (`None`: the system default) and be heard
    /// through it once it is open, as muted or not as one is *then*
    /// ([`use_microphone`](Self::use_microphone)).
    pub fn open_microphone(
        &self,
        id: Option<String>,
    ) -> impl Future<Output = Result<(), DeviceProblem>> + 'static {
        self.use_microphone(async move { Microphone::open(id.as_deref()).await })
    }

    /// Be heard through the microphone `opening` opens, once it has. The
    /// view shows it opening meanwhile ([`MicrophoneState::Opening`]).
    /// Only the microphone asked for last is ever put in use: one asked
    /// for before it, or opened after the call, is let go. Nothing one
    /// asked meanwhile is undone: muted or deafened meanwhile, one stays
    /// so.
    ///
    /// Comes to an error only when the microphone asked for last would
    /// not open, or hadn't after [`OPEN_WAIT`]
    /// ([`DeviceProblem::TimedOut`]); with none in use, one is muted
    /// again, and the view no longer says it is opening.
    pub fn use_microphone(
        &self,
        opening: impl Future<Output = Result<Microphone, DeviceProblem>> + 'static,
    ) -> impl Future<Output = Result<(), DeviceProblem>> + 'static {
        self.use_microphone_within(opening, OPEN_WAIT)
    }

    /// [`use_microphone`](Self::use_microphone), giving up on the open
    /// after `wait` rather than [`OPEN_WAIT`].
    pub fn use_microphone_within(
        &self,
        opening: impl Future<Output = Result<Microphone, DeviceProblem>> + 'static,
        wait: Duration,
    ) -> impl Future<Output = Result<(), DeviceProblem>> + 'static {
        self.engine.use_microphone(opening, wait)
    }

    /// Whether one has a microphone in the call: `false` when it was
    /// joined with none, until one is opened or switched to.
    pub fn has_microphone(&self) -> bool {
        self.engine.st.borrow().audio.mic().is_some()
    }

    /// Clear the view's notices, once shown.
    pub fn dismiss(&self) {
        self.engine.dismiss();
    }

    /// Leave the call: the media stops now, and the host is told at once,
    /// ahead of anything still waiting to be sent. Await
    /// [`Leaving::heard`] to know the host heard (it stops waiting after
    /// two seconds).
    pub fn leave(&self) -> Leaving {
        self.engine.leave()
    }
}
