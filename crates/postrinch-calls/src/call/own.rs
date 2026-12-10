//! One's own state in the call (§9.5): applied here at once, then sent
//! to the host with `call.update`; and what is enforced here, in `mesh`
//! above all, where the host carries no media (§9.5 *Enforcement*). The
//! camera, which waits for the host's yes, is `own_camera.rs`.

use std::rc::Rc;

use postrinch_ofscp::ofscp_core::wire::{CallParticipant, SessionId};
use postrinch_ofscp::ofscp_core::ws::ParticipantLeftReason;
use postrinch_social::{CallEnd, SelfChange};
use rinch_rtc::media::{MediaKind, VadOptions};

use super::bridge::{Out, Refusal};
use super::camera::Answered;
use super::engine::Engine;
use super::pair::Work;
use super::remote;
use super::view::{Line, Notice};
use crate::Microphone;

impl Engine {
    /// Mute or unmute: the microphone is switched off (it sends silence)
    /// before the host is told. Unmuting while deafened undeafens.
    pub(crate) fn set_muted(&self, muted: bool) {
        if self.ended() {
            return;
        }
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
        if self.ended() {
            return;
        }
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

    /// Use `mic` from now on, on every connection, without renegotiating
    /// where one was sent before (§9.4: `replaceTrack`). Once the call is
    /// over it is not kept: dropped here, the device closes.
    pub(crate) fn switch_microphone(self: &Rc<Self>, mic: Microphone) {
        if self.ended() {
            return;
        }
        self.st.borrow_mut().mic = Some(mic);
        self.listen_to_mic();
        self.apply_audio();
        self.attach_all();
        self.changed();
    }

    /// Leave the call: the media stops now, and the host is told.
    pub(crate) fn leave(&self) {
        if self.ended() {
            return;
        }
        self.send(Out::Leave);
        self.end(CallEnd::Left {
            reason: ParticipantLeftReason::Left,
            by: None,
        });
        self.changed();
    }

    /// A connection's sound or video failed (rinch-rtc's `on_error`): the
    /// person is told, once for the same failure until it is dismissed.
    pub(crate) fn media_failed(&self, why: String) {
        if self.ended() {
            return;
        }
        let notice = Notice::MediaFailed(why);
        {
            let mut st = self.st.borrow_mut();
            if st.notices.contains(&notice) {
                return;
            }
            st.notices.push(notice);
        }
        self.changed();
    }

    pub(crate) fn dismiss(&self) {
        self.st.borrow_mut().notices.clear();
        self.changed();
    }

    pub(crate) fn update(&self, change: SelfChange) {
        self.send(Out::Update(change));
    }

    pub(crate) fn attach_all(&self) {
        for pair in self.pairs() {
            pair.push(Work::Attach);
        }
    }

    /// The host answered an update. A camera it said yes to starts now;
    /// a refusal is told.
    ///
    /// Mute and deafen are never put back: they hold here whatever the
    /// answer (§9.5 *Enforcement*), and one the host did not get because
    /// the line was down is sent again once it is back. Nor is the answer
    /// taken as oneself: it reaches this thread by another way than the
    /// news, and may overtake news sent before it (`bridge.rs`), such as a
    /// moderator's `serverMuted`. Oneself is the news's.
    pub(crate) fn updated(
        self: &Rc<Self>,
        change: SelfChange,
        answer: Result<CallParticipant, Refusal>,
    ) {
        let mut st = self.st.borrow_mut();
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
            Err(Refusal::Other(why)) if change.camera != Some(true) => {
                st.notices.push(Notice::NotSaved(why));
            }
            // The line came back before this answer did: what the host
            // missed goes now (it went at the resume if this came first).
            Err(Refusal::Down(_)) if st.line == Line::Up => {
                drop(st);
                self.resend_own();
            }
            _ => {}
        }
    }

    /// The line is back (§9.3): send what one set of one's own state that
    /// the host does not hold, as a change made while the line was down.
    /// The camera only towards off, and only once its frames have stopped
    /// on every connection (§9.5; `CameraFlow::to_resend`): on waits for
    /// the host's yes, asked by the person again.
    pub(crate) fn resend_own(&self) {
        let change = {
            let st = self.st.borrow();
            let me = &st.me;
            let differs = |want: bool, held: bool| (want != held).then_some(want);
            SelfChange {
                muted: differs(st.muted, me.muted),
                deafened: differs(st.deafened, me.deafened),
                camera: st.camera.to_resend(me.camera),
                screen: None,
            }
        };
        if change != SelfChange::default() {
            self.update(change);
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
