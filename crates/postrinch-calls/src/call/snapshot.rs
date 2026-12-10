//! The engine's state as a [`CallView`].

use postrinch_ofscp::ofscp_core::wire::{CallParticipant, SignalPeer, TrackSource};
use rinch_rtc::media::{MediaKind, MediaTrack};

use super::engine::Engine;
use super::remote::{self, Heard};
use super::view::{CallView, Link, ParticipantView, SelfView};

impl Engine {
    pub(crate) fn view(&self) -> CallView {
        let st = self.st.borrow();
        let sfu_pair = st.pairs.get(&SignalPeer::Sfu).cloned();
        let sfu_heard = sfu_pair
            .as_ref()
            .map(|p| remote::heard(p))
            .unwrap_or_default();
        let participants = st
            .people
            .iter()
            .map(|p| {
                let (heard, link) = match &sfu_pair {
                    Some(pair) => {
                        let theirs = sfu_heard
                            .iter()
                            .filter(|h| h.owner.as_ref() == Some(&p.session));
                        (theirs.map(copy).collect(), pair.link())
                    }
                    None => match st.pairs.get(&SignalPeer::Session(p.session.clone())) {
                        Some(pair) => (remote::heard(pair), pair.link()),
                        None => (Vec::new(), Link::Connecting),
                    },
                };
                participant(p, &heard, link)
            })
            .collect();
        let me = &st.me;
        let mic_on = st.audio.mic().is_some_and(|m| m.is_on());
        CallView {
            topology: st.topology.clone(),
            me: SelfView {
                session: me.session.clone(),
                muted: st.audio.muted(),
                deafened: st.audio.deafened(),
                muted_before_deafening: st.audio.wants().muted_before_deafening(),
                microphone: st.audio.microphone(),
                camera: st.camera.state(),
                screen: st.screen.state(),
                server_muted: me.server_muted,
                server_deafened: me.server_deafened,
                speaking: mic_on && st.speaking.get(),
            },
            participants,
            line: st.line.clone(),
            sfu: sfu_pair.map(|p| p.link()),
            notices: st.notices.clone(),
        }
    }
}

fn copy(h: &Heard) -> Heard {
    Heard {
        owner: h.owner.clone(),
        source: h.source,
        track: h.track.clone(),
        speaking: h.speaking,
        muted: h.muted,
    }
}

/// Participant `p` with the tracks of theirs that arrived.
fn participant(p: &CallParticipant, heard: &[Heard], link: Link) -> ParticipantView {
    let voice = heard
        .iter()
        .find(|h| h.source == TrackSource::Microphone && h.track.kind() == MediaKind::Audio);
    let camera = heard
        .iter()
        .find(|h| h.source == TrackSource::Camera && h.track.kind() == MediaKind::Video);
    let screen = heard
        .iter()
        .find(|h| h.source == TrackSource::Screen && h.track.kind() == MediaKind::Video);
    let silent = voice.is_some_and(|v| v.muted);
    ParticipantView {
        session: p.session.clone(),
        user: p.user.clone(),
        muted: p.muted || p.server_muted || p.server_deafened || silent,
        deafened: p.deafened,
        camera: p.camera,
        server_muted: p.server_muted,
        server_deafened: p.server_deafened,
        // Not played, so not shown speaking either.
        speaking: !(p.server_muted || p.server_deafened)
            && heard
                .iter()
                .any(|h| h.speaking && h.track.kind() == MediaKind::Audio),
        video: camera.map(|c| MediaTrack::Remote(c.track.clone())),
        screen: p.screen,
        screen_video: screen.map(|s| MediaTrack::Remote(s.track.clone())),
        audio: voice.map(|v| v.track.clone()),
        link,
    }
}
