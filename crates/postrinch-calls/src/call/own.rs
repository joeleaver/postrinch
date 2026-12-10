//! One's own state in the call (§9.5): applied here at once, then sent
//! to the host with `call.update`; and what is enforced here, in `mesh`
//! above all, where the host carries no media (§9.5 *Enforcement*). The
//! camera, which waits for the host's yes, is `own_camera.rs`.

use std::rc::Rc;

use postrinch_ofscp::ofscp_core::wire::{CallParticipant, SessionId};
use postrinch_ofscp::ofscp_core::ws::ParticipantLeftReason;
use postrinch_social::{CallEnd, SelfChange};
use rinch_rtc::media::{MediaKind, VadOptions};

use super::bridge::{Leaving, Out, Refusal};
use super::camera::{Answered, Video};
use super::engine::Engine;
use super::own_audio::{OwnAudio, Told};
use super::pair::Work;
use super::remote;
use super::view::{Line, Notice};
use crate::Microphone;

impl Engine {
    /// Mute or unmute, as one asks: the microphone is switched off (it
    /// sends silence) before the host is told. Unmuting while deafened
    /// undeafens. Unmuted with no microphone open, the host is still told
    /// muted until one opens (`own_mic.rs`).
    pub(crate) fn set_muted(&self, muted: bool) {
        if self.ended() {
            return;
        }
        self.own_audio(|a| a.set_muted(muted));
    }

    /// Deafen (nothing plays, and one is muted, §9.5), or undeafen, back
    /// to muted or not as one was before.
    pub(crate) fn set_deafened(&self, deafened: bool) {
        if self.ended() {
            return;
        }
        self.own_audio(|a| a.set_deafened(deafened));
    }

    /// Change one's own audio with `change`, then make the media and the
    /// host match it: what the microphone sends, what plays, and a
    /// `call.update` with whatever the host should now hold differently.
    pub(crate) fn own_audio<R>(&self, change: impl FnOnce(&mut OwnAudio<Microphone>) -> R) -> R {
        let (was, out, now) = {
            let mut st = self.st.borrow_mut();
            let was = st.audio.told();
            let out = change(&mut st.audio);
            (was, out, st.audio.told())
        };
        if self.ended() {
            return out;
        }
        self.apply_audio();
        let update = was.change_to(now);
        if update != SelfChange::default() {
            self.update(update);
        }
        self.changed();
        out
    }

    /// Just joined: tell the host what it admitted differently from
    /// what it should hold, such as unmuted with no microphone open.
    pub(crate) fn told_as_joined(&self) {
        let change = {
            let st = self.st.borrow();
            let held = Told {
                muted: st.me.muted,
                deafened: st.me.deafened,
            };
            held.change_to(st.audio.told())
        };
        if change != SelfChange::default() {
            self.update(change);
        }
    }

    /// Leave the call: the media stops now, and the host is told, ahead
    /// of anything still waiting to be sent.
    pub(crate) fn leave(&self) -> Leaving {
        if self.ended() {
            return Leaving::done();
        }
        let leaving = self.bridge.leave();
        self.end(CallEnd::Left {
            reason: ParticipantLeftReason::Left,
            by: None,
        });
        self.changed();
        leaving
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

    /// The host answered an update. A camera or screen share it said yes
    /// to starts now; a refusal is told.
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
        for video in [Video::Camera, Video::Screen] {
            if !video.asked_on(&change) {
                continue;
            }
            let (flow, asks) = st.flow(video);
            *asks = asks.saturating_sub(1);
            // A later ask is on its way: its answer decides.
            if *asks == 0 {
                match flow.answered(&answer) {
                    Answered::Send => {
                        drop(st);
                        self.attach_all();
                        st = self.st.borrow_mut();
                    }
                    Answered::Refused(notice) => {
                        st.let_go(video);
                        st.notices.push(notice);
                    }
                    Answered::Nothing => {
                        if !st.flow(video).0.sending() {
                            st.let_go(video);
                        }
                    }
                }
            }
        }
        let asked_on = change.camera == Some(true) || change.screen == Some(true);
        match answer {
            Err(Refusal::Other(why)) if !asked_on => {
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
    /// The camera and the screen share only towards off, and only once
    /// their frames have stopped on every connection (§9.5;
    /// `CameraFlow::to_resend`): on waits for the host's yes, asked by the
    /// person again.
    pub(crate) fn resend_own(&self) {
        let change = {
            let st = self.st.borrow();
            let me = &st.me;
            let held = Told {
                muted: me.muted,
                deafened: me.deafened,
            };
            SelfChange {
                camera: st.camera.to_resend(me.camera),
                screen: st.screen.to_resend(me.screen),
                ..held.change_to(st.audio.told())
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
        let Some(mic) = st.audio.mic() else { return };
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
            let mic_on = st.audio.sending() && !me.server_muted && !me.server_deafened;
            if let Some(mic) = st.audio.mic()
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
            (!st.audio.deafened() && !me.server_deafened, silenced)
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
