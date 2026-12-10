//! Turning one's camera, or one's screen share, on and off in the order
//! §9.5 sets: on, the `camera` (or `screen`) flag first and frames only
//! after the host's yes; off, the frames stop first and the flag after.

use postrinch_ofscp::ofscp_core::wire::CallParticipant;
use postrinch_social::SelfChange;

use super::bridge::Refusal;
use super::view::{CameraState as Camera, Notice};

/// One's own video: the camera, or a shared screen. Each has a flag of
/// its own at the host and a section of its own on each connection, and
/// both count towards the call's `maxVideoTracks` (§9.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Video {
    Camera,
    Screen,
}

impl Video {
    /// Its flag, as `p` has it.
    pub(crate) fn flag(self, p: &CallParticipant) -> bool {
        match self {
            Self::Camera => p.camera,
            Self::Screen => p.screen,
        }
    }

    /// The change that sets its flag to `on`.
    pub(crate) fn change(self, on: bool) -> SelfChange {
        match self {
            Self::Camera => SelfChange {
                camera: Some(on),
                ..SelfChange::default()
            },
            Self::Screen => SelfChange {
                screen: Some(on),
                ..SelfChange::default()
            },
        }
    }

    /// Whether `change` asks for it on.
    pub(crate) fn asked_on(self, change: &SelfChange) -> bool {
        match self {
            Self::Camera => change.camera == Some(true),
            Self::Screen => change.screen == Some(true),
        }
    }

    /// What the person is told when the call has no room for it.
    fn no_room(self) -> Notice {
        match self {
            Self::Camera => Notice::VideoLimit,
            Self::Screen => Notice::ScreenLimit,
        }
    }
}

/// Where one's camera (or screen share) stands, and how many turns off
/// are still stopping its frames on the connections (each pair's
/// `Work::Stop`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CameraFlow {
    video: Video,
    state: Camera,
    stopping: u32,
}

/// What turning the camera on comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum On {
    /// Ask the host (`camera: true`) and wait.
    Ask,
    /// It is asked for or on already: only the device changes.
    Switch,
    /// Not asked: tell the person why.
    Refused(Notice),
}

/// What turning it off comes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Off {
    /// Stop sending, then tell the host (`camera: false`).
    StopThenTell,
    /// Nothing was sent yet: tell the host, whose yes to the earlier ask
    /// (answered in order) is then passed over.
    Tell,
    /// It was off.
    Nothing,
}

/// What the host's answer to `camera: true` comes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Answered {
    /// Start sending.
    Send,
    /// Turned off since, or the host left the flag off: nothing to do.
    Nothing,
    /// Refused: tell the person.
    Refused(Notice),
}

impl CameraFlow {
    /// The camera's, off.
    pub(crate) fn off() -> Self {
        Self::off_for(Video::Camera)
    }

    /// `video`'s, off.
    pub(crate) fn off_for(video: Video) -> Self {
        Self {
            video,
            state: Camera::Off,
            stopping: 0,
        }
    }

    pub(crate) fn state(self) -> Camera {
        self.state
    }

    pub(crate) fn sending(self) -> bool {
        self.state == Camera::On
    }

    /// On from the start: the host admitted it with the join (§9.5). What
    /// is still stopping from before keeps stopping.
    pub(crate) fn admitted(&mut self) {
        self.state = Camera::On;
    }

    /// Turn it on, where `room` says whether the call has a video track
    /// to spare (`maxVideoTracks`).
    pub(crate) fn turn_on(&mut self, room: bool) -> On {
        match self.state {
            Camera::On | Camera::Starting => On::Switch,
            Camera::Off if !room => On::Refused(self.video.no_room()),
            Camera::Off => {
                self.state = Camera::Starting;
                On::Ask
            }
        }
    }

    /// The host answered `camera: true` (or `screen: true`) with `answer`.
    pub(crate) fn answered(&mut self, answer: &Result<CallParticipant, Refusal>) -> Answered {
        if self.state != Camera::Starting {
            return Answered::Nothing;
        }
        match answer {
            Ok(me) if self.video.flag(me) => {
                self.state = Camera::On;
                Answered::Send
            }
            Ok(_) => {
                self.state = Camera::Off;
                Answered::Nothing
            }
            Err(Refusal::VideoLimit) => {
                self.state = Camera::Off;
                Answered::Refused(self.video.no_room())
            }
            Err(Refusal::Down(why) | Refusal::Other(why)) => {
                self.state = Camera::Off;
                Answered::Refused(Notice::NotSaved(why.clone()))
            }
        }
    }

    /// Turn it off. Off from sending, its frames are stopping until
    /// [`stopped`](Self::stopped) says they have.
    pub(crate) fn turn_off(&mut self) -> Off {
        let was = std::mem::replace(&mut self.state, Camera::Off);
        match was {
            Camera::On => {
                self.stopping += 1;
                Off::StopThenTell
            }
            Camera::Starting => Off::Tell,
            Camera::Off => Off::Nothing,
        }
    }

    /// Turned off while sending, without stopping frames on the
    /// connections first: the host holds it off already (§9.5), so no
    /// flag waits on the stop.
    pub(crate) fn held_off(&mut self) {
        self.state = Camera::Off;
    }

    /// One turn off's frames have stopped on every connection. Whether to
    /// tell the host `camera: false` now: it is still off, and no other
    /// turn off is still stopping frames (its own end tells it then).
    pub(crate) fn stopped(&mut self) -> bool {
        self.stopping = self.stopping.saturating_sub(1);
        self.stopping == 0 && self.state == Camera::Off
    }

    /// What to send again once the line is back (§9.3), where `held` is
    /// the flag the host holds: `false` if the host still holds it on
    /// and the camera is off with its frames stopped. While they are still
    /// stopping, the stop's own end tells the host (§9.5: frames stop
    /// first). On is never sent again: it waits for the person.
    pub(crate) fn to_resend(self, held: bool) -> Option<bool> {
        (held && self.state == Camera::Off && self.stopping == 0).then_some(false)
    }
}

/// Whether one more `video` keeps the call within `max` cameras and
/// screens (§9.5 *Video caps*), counting everyone's flags but one's own
/// `video`, which is what is asked for.
pub(crate) fn room_for<'a>(
    video: Video,
    everyone: impl IntoIterator<Item = &'a CallParticipant>,
    me: &CallParticipant,
    max: u32,
) -> bool {
    let others: usize = everyone
        .into_iter()
        .filter(|p| p.session != me.session)
        .map(|p| usize::from(p.camera) + usize::from(p.screen))
        .sum();
    let mine = match video {
        Video::Camera => usize::from(me.screen),
        Video::Screen => usize::from(me.camera),
    };
    others + mine < max as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(session: &str, camera: bool, screen: bool) -> CallParticipant {
        serde_json::from_value(serde_json::json!({
            "session": session,
            "user": format!("user-{session}@example.test"),
            "role": "participant",
            "joinedAt": "2026-12-09T10:00:00Z",
            "muted": false,
            "deafened": false,
            "camera": camera,
            "screen": screen,
            "serverMuted": false,
            "serverDeafened": false,
        }))
        .unwrap()
    }

    #[test]
    fn on_asks_first_and_sends_after_the_host_s_yes() {
        let mut flow = CameraFlow::off();
        assert_eq!(flow.turn_on(true), On::Ask);
        assert_eq!(flow.state(), Camera::Starting);
        assert!(!flow.sending());
        assert_eq!(flow.turn_on(true), On::Switch);
        assert_eq!(flow.answered(&Ok(person("a", true, false))), Answered::Send);
        assert!(flow.sending());
        assert_eq!(flow.turn_off(), Off::StopThenTell);
        assert_eq!(flow.state(), Camera::Off);
        assert_eq!(flow.turn_off(), Off::Nothing);
    }

    #[test]
    fn a_refusal_or_a_flag_left_off_sends_nothing() {
        let mut flow = CameraFlow::off();
        flow.turn_on(true);
        let refused = flow.answered(&Err(Refusal::VideoLimit));
        assert_eq!(refused, Answered::Refused(Notice::VideoLimit));
        assert_eq!(flow.state(), Camera::Off);
        flow.turn_on(true);
        let failed = flow.answered(&Err(Refusal::Other("no".into())));
        assert_eq!(failed, Answered::Refused(Notice::NotSaved("no".into())));
        flow.turn_on(true);
        let down = flow.answered(&Err(Refusal::Down("down".into())));
        assert_eq!(down, Answered::Refused(Notice::NotSaved("down".into())));
        flow.turn_on(true);
        assert_eq!(
            flow.answered(&Ok(person("a", false, false))),
            Answered::Nothing
        );
        assert_eq!(flow.state(), Camera::Off);
    }

    #[test]
    fn turned_off_before_the_yes_it_stays_off() {
        let mut flow = CameraFlow::off();
        flow.turn_on(true);
        assert_eq!(flow.turn_off(), Off::Tell);
        assert_eq!(
            flow.answered(&Ok(person("a", true, false))),
            Answered::Nothing
        );
        assert!(!flow.sending());
    }

    #[test]
    fn no_room_is_refused_here_without_asking() {
        let mut flow = CameraFlow::off();
        assert_eq!(flow.turn_on(false), On::Refused(Notice::VideoLimit));
        assert_eq!(flow.state(), Camera::Off);
    }

    fn sending() -> CameraFlow {
        let mut flow = CameraFlow::off();
        flow.turn_on(true);
        flow.answered(&Ok(person("a", true, false)));
        flow
    }

    #[test]
    fn while_frames_are_stopping_nothing_is_sent_again() {
        let mut flow = sending();
        assert_eq!(flow.turn_off(), Off::StopThenTell);
        // The line came back before every connection stopped the frames:
        // the host still holds the camera on, and is not told yet.
        assert_eq!(flow.to_resend(true), None);
        assert!(flow.stopped());
        assert_eq!(flow.to_resend(true), Some(false));
        assert_eq!(flow.to_resend(false), None);
    }

    #[test]
    fn only_the_last_of_two_stops_tells_the_host() {
        let mut flow = sending();
        flow.turn_off();
        // On again, admitted, and off again before the first stop ended.
        flow.turn_on(true);
        flow.answered(&Ok(person("a", true, false)));
        flow.turn_off();
        assert!(!flow.stopped());
        assert_eq!(flow.to_resend(true), None);
        assert!(flow.stopped());
    }

    #[test]
    fn a_stop_that_ends_after_the_camera_is_asked_for_again_tells_nothing() {
        let mut flow = sending();
        flow.turn_off();
        assert_eq!(flow.turn_on(true), On::Ask);
        assert!(!flow.stopped());
        assert_eq!(flow.to_resend(true), None);
    }

    #[test]
    fn room_counts_everyone_else_s_cameras_and_screens_and_one_s_own_screen() {
        let me = person("me", false, false);
        let others = [person("a", true, false), person("b", true, true)];
        let everyone: Vec<_> = others.iter().chain([&me]).cloned().collect();
        assert!(room_for(Video::Camera, &everyone, &me, 4));
        assert!(!room_for(Video::Camera, &everyone, &me, 3));
        let sharing = person("me", false, true);
        let everyone: Vec<_> = others.iter().chain([&sharing]).cloned().collect();
        assert!(!room_for(Video::Camera, &everyone, &sharing, 4));
    }

    #[test]
    fn room_for_a_screen_counts_one_s_own_camera_and_not_one_s_own_screen() {
        let others = [person("a", true, false), person("b", false, true)];
        let filming = person("me", true, true);
        let everyone: Vec<_> = others.iter().chain([&filming]).cloned().collect();
        assert!(room_for(Video::Screen, &everyone, &filming, 4));
        assert!(!room_for(Video::Screen, &everyone, &filming, 3));
    }

    #[test]
    fn a_screen_is_sent_on_the_screen_flag_and_refused_in_its_own_words() {
        let mut flow = CameraFlow::off_for(Video::Screen);
        assert_eq!(flow.turn_on(false), On::Refused(Notice::ScreenLimit));
        assert_eq!(flow.turn_on(true), On::Ask);
        // The camera's flag is not the screen's yes.
        assert_eq!(
            flow.answered(&Ok(person("a", true, false))),
            Answered::Nothing
        );
        flow.turn_on(true);
        assert_eq!(flow.answered(&Ok(person("a", false, true))), Answered::Send);
        flow.turn_off();
        flow.turn_on(true);
        let refused = flow.answered(&Err(Refusal::VideoLimit));
        assert_eq!(refused, Answered::Refused(Notice::ScreenLimit));
    }
}
