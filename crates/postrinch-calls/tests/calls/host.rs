//! A stand-in for an `sfu` call's forwarding unit: a rinch-rtc peer on
//! the test's main thread, reading what clients send to `"sfu"` from the
//! fake provider's inbox and answering through it (§9.4 *SFU*).
//!
//! Forwarding another participant's voice to the client is in `forward`,
//! apart, since `calls_h264` uses the unit for video alone.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use postrinch_ofscp::ofscp_core::LocalId;
use postrinch_ofscp::ofscp_core::wire::{
    IceCandidate as WireCandidate, SessionId, Signal, TrackLabel,
};
use postrinch_ofscp_fake::{FakeProvider, SfuSignal};
use rinch_rtc::media::{Direction, MediaKind, VadOptions};
use rinch_rtc::{Description, IceCandidate, Peer, RtcConfig};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::drawn::Seen;
use crate::harness::{drive, pump, until};

pub struct Host<'a> {
    provider: &'a FakeProvider,
    pub(crate) call: LocalId,
    pub(crate) client: SessionId,
    pub(crate) peer: Peer,
    pub(crate) inbox: UnboundedReceiver<SfuSignal>,
    /// Candidates gathered, not yet sent.
    gathered: Rc<RefCell<Vec<Option<IceCandidate>>>>,
    /// Whether the client's microphone is heard speaking.
    hears: Rc<Cell<bool>>,
    /// The client's camera, once its track has arrived.
    video: Rc<RefCell<Option<Seen>>>,
    /// Whether an offer of ours is made and not sent: its candidates wait
    /// for it.
    pub(crate) holding: Cell<bool>,
    /// The section forwarding another participant's voice, once added.
    pub(crate) forwarded: RefCell<Option<TrackLabel>>,
}

impl<'a> Host<'a> {
    /// The unit for `client`'s connection in `call`, reading `inbox`
    /// (the provider's `sfu_inbox`, taken before the client joined).
    pub fn new(
        provider: &'a FakeProvider,
        inbox: UnboundedReceiver<SfuSignal>,
        call: LocalId,
        client: SessionId,
    ) -> Self {
        let peer = Peer::new(RtcConfig::default()).expect("the host's peer");
        // A section ready to take the client's audio section, as the
        // client keeps one (`Conn::settle` in the engine): on one that
        // webrtc-rs makes while answering an offer that only receives, the
        // client's track does not surface once the client starts sending
        // (joeleaver/rinch#3276); and rinch-rtc's native backend makes no
        // section at all when asked for one that only receives
        // (joeleaver/rinch#1992).
        peer.add_transceiver(MediaKind::Audio, Direction::SendRecv)
            .expect("a section for the client's voice");
        let gathered = Rc::new(RefCell::new(Vec::new()));
        let hears = Rc::new(Cell::new(false));
        let into = gathered.clone();
        peer.on_ice_candidate(move |c| into.borrow_mut().push(c));
        let heard = hears.clone();
        let video = Rc::new(RefCell::new(None));
        let camera = video.clone();
        peer.on_track(move |track| match track.kind() {
            MediaKind::Audio => {
                track.set_vad(VadOptions::default());
                let heard = heard.clone();
                track.on_level(move |level| heard.set(level.speaking));
            }
            MediaKind::Video => *camera.borrow_mut() = Some(Seen::watch(&track)),
        });
        Self {
            inbox,
            holding: Cell::new(false),
            provider,
            call,
            client,
            peer,
            gathered,
            hears,
            video,
            forwarded: RefCell::new(None),
        }
    }

    /// Whether the client's voice reaches the unit.
    pub fn hears_client(&self) -> bool {
        self.hears.get()
    }

    /// The client's camera as the unit decodes it, once it has arrived.
    pub fn client_video(&self) -> Option<Seen> {
        self.video.borrow().clone()
    }

    /// Serve the client until `done` holds: answer its offers, apply its
    /// answers and candidates, send ours.
    #[track_caller]
    pub fn serve_until(&mut self, what: &str, mut done: impl FnMut(&Self) -> bool) {
        until(what, || {
            self.flush();
            while let Ok(signal) = self.inbox.try_recv() {
                match signal.signal {
                    Signal::Offer { sdp, .. } => self.answer(sdp),
                    other => self.apply(other),
                }
            }
            done(self)
        });
    }

    /// Answer `offer`, sending nothing of our own yet.
    pub fn answer(&self, offer: String) {
        drive(self.peer.set_remote_description(Description::offer(offer)))
            .expect("the offer applies");
        let answer = drive(self.peer.create_answer()).expect("an answer");
        self.send(Signal::Answer {
            sdp: answer.sdp,
            tracks: self.labels(),
        });
        self.flush();
    }

    /// Send `signal` to the client, as the unit.
    pub fn send(&self, signal: Signal) {
        if matches!(signal, Signal::Offer { .. }) {
            self.holding.set(false);
        }
        assert!(
            self.provider
                .signal_from_sfu(&self.call, &self.client, signal),
            "the client is in the call"
        );
    }

    pub(crate) fn apply(&self, signal: Signal) {
        if let Signal::Ice { candidate } = signal {
            self.peer.add_ice_candidate(from_wire(candidate));
        }
    }

    pub(crate) fn labels(&self) -> Vec<TrackLabel> {
        self.forwarded.borrow().iter().cloned().collect()
    }

    pub(crate) fn flush(&self) {
        pump();
        if self.holding.get() {
            return;
        }
        let gathered: Vec<_> = self.gathered.borrow_mut().drain(..).collect();
        for c in gathered {
            self.send(Signal::Ice {
                candidate: to_wire(c),
            });
        }
    }
}

impl Drop for Host<'_> {
    fn drop(&mut self) {
        self.peer.close();
    }
}

fn from_wire(c: WireCandidate) -> Option<IceCandidate> {
    (!c.is_end()).then(|| IceCandidate {
        candidate: c.candidate,
        sdp_mid: c.sdp_mid,
        sdp_m_line_index: c.sdp_m_line_index.and_then(|i| u16::try_from(i).ok()),
    })
}

fn to_wire(c: Option<IceCandidate>) -> WireCandidate {
    let c = c.unwrap_or(IceCandidate {
        candidate: String::new(),
        sdp_mid: None,
        sdp_m_line_index: None,
    });
    WireCandidate {
        candidate: c.candidate,
        sdp_mid: c.sdp_mid,
        sdp_m_line_index: c.sdp_m_line_index.map(u32::from),
        username_fragment: None,
    }
}
