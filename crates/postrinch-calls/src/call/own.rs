//! One's own state in the call (§9.5): applied here at once, then sent
//! to the host with `call.update`; and what is enforced here, in `mesh`
//! above all, where the host carries no media (§9.5 *Enforcement*).

use std::rc::Rc;

use postrinch_ofscp::ofscp_core::wire::{CallParticipant, SessionId};
use postrinch_ofscp::ofscp_core::ws::ParticipantLeftReason;
use postrinch_social::{CallEnd, SelfChange};
use rinch_rtc::media::{MediaKind, VadOptions};

use super::bridge::{Out, Refusal};
use super::camera::{Answered, Off, On, room_for_camera};
use super::engine::Engine;
use super::pair::Work;
use super::view::Notice;
use super::{media, remote};
use crate::{Camera, Microphone, video};

impl Engine {
    /// Mute or unmute: the microphone is switched off (it sends silence)
    /// before the host is told. Unmuting while deafened undeafens.
    pub(crate) fn set_muted(&self, muted: bool) {
        {
            let mut st = self.st.borrow_mut();
            st.muted = muted;
            if !muted {
                st.deafened = false;
            }
        }
        self.apply_audio();
        self.update(SelfChange {
            muted: Some(muted),
            ..SelfChange::default()
        });
        self.changed();
    }

    /// Deafen (nothing plays, and one is muted, §9.5), or undeafen, back
    /// to muted or not as one was before.
    pub(crate) fn set_deafened(&self, deafened: bool) {
        let change = {
            let mut st = self.st.borrow_mut();
            if st.deafened == deafened {
                return;
            }
            st.deafened = deafened;
            if deafened {
                st.muted_before_deafening = st.muted;
                st.muted = true;
                SelfChange {
                    deafened: Some(true),
                    ..SelfChange::default()
                }
            } else {
                st.muted = st.muted_before_deafening;
                SelfChange {
                    deafened: Some(false),
                    muted: Some(st.muted),
                    ..SelfChange::default()
                }
            }
        };
        self.apply_audio();
        self.update(change);
        self.changed();
    }

    /// Turn the camera on with `camera` (or switch to it while on), or off
    /// with `None`, in §9.5's order.
    pub(crate) fn set_camera(self: &Rc<Self>, camera: Option<Camera>) {
        match camera {
            Some(camera) => self.camera_on(camera),
            None => self.camera_off(),
        }
        self.changed();
    }

    fn camera_on(self: &Rc<Self>, camera: Camera) {
        let room = {
            let st = self.st.borrow();
            let max = self.handle.call().limits.max_video_tracks;
            room_for_camera(&st.people, &st.me, max)
        };
        let video = video::video_available();
        let mut st = self.st.borrow_mut();
        match st.camera.turn_on(video, room) {
            On::Ask => {
                st.cam = Some(camera);
                st.camera_asks += 1;
                drop(st);
                self.update(SelfChange {
                    camera: Some(true),
                    ..SelfChange::default()
                });
            }
            On::Switch => {
                st.cam = Some(camera);
                let sending = st.camera.sending();
                drop(st);
                if sending {
                    self.attach_all();
                }
            }
            On::Refused(notice) => st.notices.push(notice),
        }
    }

    fn camera_off(self: &Rc<Self>) {
        let off = {
            let mut st = self.st.borrow_mut();
            st.cam = None;
            st.camera.turn_off()
        };
        match off {
            Off::StopThenTell => {
                let stops: Vec<_> = self
                    .pairs()
                    .iter()
                    .filter_map(|p| media::stop_camera(p))
                    .collect();
                let engine = Rc::downgrade(self);
                rinch_core::unowned(|| {
                    rinch_core::spawn_local(async move {
                        for stopped in stops {
                            stopped.await;
                        }
                        let Some(engine) = engine.upgrade() else {
                            return;
                        };
                        engine.update(SelfChange {
                            camera: Some(false),
                            ..SelfChange::default()
                        });
                        for pair in engine.pairs() {
                            pair.push(Work::Offer);
                        }
                    })
                });
            }
            Off::Tell => self.update(SelfChange {
                camera: Some(false),
                ..SelfChange::default()
            }),
            Off::Nothing => {}
        }
    }

    /// Use `mic` from now on, on every connection, without renegotiating
    /// where one was sent before (§9.4: `replaceTrack`).
    pub(crate) fn switch_microphone(self: &Rc<Self>, mic: Microphone) {
        self.st.borrow_mut().mic = Some(mic);
        self.listen_to_mic();
        self.apply_audio();
        self.attach_all();
        self.changed();
    }

    /// Leave the call: the media stops now, and the host is told.
    pub(crate) fn leave(&self) {
        self.send(Out::Leave);
        self.end(CallEnd::Left {
            reason: ParticipantLeftReason::Left,
            by: None,
        });
        self.changed();
    }

    pub(crate) fn dismiss(&self) {
        self.st.borrow_mut().notices.clear();
        self.changed();
    }

    fn update(&self, change: SelfChange) {
        self.st.borrow_mut().updates += 1;
        self.send(Out::Update(change));
    }

    fn attach_all(&self) {
        for pair in self.pairs() {
            pair.push(Work::Attach);
        }
    }

    /// The host answered an update. A camera it said yes to starts now;
    /// a refusal is told, and one's state goes back to what the host
    /// holds once no other update is on its way.
    pub(crate) fn updated(
        self: &Rc<Self>,
        change: SelfChange,
        answer: Result<CallParticipant, Refusal>,
    ) {
        let mut st = self.st.borrow_mut();
        st.updates = st.updates.saturating_sub(1);
        if change.camera == Some(true) {
            st.camera_asks = st.camera_asks.saturating_sub(1);
            // A later ask is on its way: its answer decides.
            if st.camera_asks == 0 {
                match st.camera.answered(&answer) {
                    Answered::Send => {
                        drop(st);
                        self.attach_all();
                        st = self.st.borrow_mut();
                    }
                    Answered::Refused(notice) => {
                        st.cam = None;
                        st.notices.push(notice);
                    }
                    Answered::Nothing => {
                        if !st.camera.sending() {
                            st.cam = None;
                        }
                    }
                }
            }
        }
        match answer {
            Ok(me) => st.me = me,
            Err(refusal) => {
                if change.camera != Some(true)
                    && let Refusal::Other(why) = refusal
                {
                    st.notices.push(Notice::NotSaved(why));
                }
                if st.updates == 0 {
                    st.muted = st.me.muted;
                    st.deafened = st.me.deafened;
                }
            }
        }
        drop(st);
        self.apply_audio();
    }

    /// One's camera as the host has admitted it: on from the join if the
    /// join's `camera` was taken (§9.5 *Video caps*), and off if the host
    /// holds it off (after a resume that kept nothing, or a move).
    pub(crate) fn own_camera_as_admitted(self: &Rc<Self>) {
        let mut st = self.st.borrow_mut();
        if st.camera.state() == super::view::CameraState::Starting {
            return;
        }
        let admitted = st.me.camera;
        if st.camera.sending() && !admitted {
            st.camera.turn_off();
            st.cam = None;
            drop(st);
            self.attach_all();
            return;
        }
        if st.camera.sending() || st.cam.is_none() {
            return;
        }
        if !admitted {
            st.cam = None;
            st.notices.push(Notice::VideoLimit);
        } else if video::video_available() {
            st.camera = super::camera::CameraFlow::on();
        } else {
            st.cam = None;
            st.notices.push(Notice::NoVideo);
            drop(st);
            self.update(SelfChange {
                camera: Some(false),
                ..SelfChange::default()
            });
        }
    }

    /// Follow the microphone's own voice detection, for one's speaking
    /// ring.
    pub(crate) fn listen_to_mic(self: &Rc<Self>) {
        let st = self.st.borrow();
        let Some(mic) = st.mic.as_ref() else { return };
        let (speaking, engine) = (st.speaking.clone(), Rc::downgrade(self));
        rinch_core::unowned(|| {
            mic.track().set_vad(VadOptions::default());
            mic.track().on_level(move |level| {
                if speaking.replace(level.speaking) != level.speaking
                    && let Some(engine) = engine.upgrade()
                {
                    engine.changed();
                }
            });
        });
    }

    /// Playback or ownership changed: apply it and tell the window.
    pub(crate) fn audio_changed(&self) {
        self.apply_audio();
        self.changed();
    }

    /// What is sent and what plays (§9.5 *Enforcement*): the microphone
    /// is on unless one is muted, deafened, or muted or deafened by a
    /// moderator; nothing plays while one is deafened by either; and no
    /// audio plays from a participant a moderator muted or deafened.
    pub(crate) fn apply_audio(&self) {
        let (hear, silenced) = {
            let st = self.st.borrow();
            let me = &st.me;
            let mic_on = !st.muted && !st.deafened && !me.server_muted && !me.server_deafened;
            if let Some(mic) = st.mic.as_ref()
                && mic.is_on() != mic_on
            {
                mic.set_on(mic_on);
            }
            let silenced: Vec<SessionId> = st
                .people
                .iter()
                .filter(|p| p.server_muted || p.server_deafened)
                .map(|p| p.session.clone())
                .collect();
            (!st.deafened && !me.server_deafened, silenced)
        };
        for pair in self.pairs() {
            for heard in remote::heard(&pair) {
                if heard.track.kind() != MediaKind::Audio {
                    continue;
                }
                let theirs_silenced = heard.owner.as_ref().is_some_and(|o| silenced.contains(o));
                heard.track.set_playing(hear && !theirs_silenced);
            }
        }
    }
}
