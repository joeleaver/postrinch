//! A stand-in for an `sfu` call's forwarding unit: a rinch-rtc peer on
//! the test's main thread, reading what clients send to `"sfu"` from the
//! fake provider's inbox and answering through it (§9.4 *SFU*).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use postrinch_ofscp::ofscp_core::LocalId;
use postrinch_ofscp::ofscp_core::wire::{
    IceCandidate as WireCandidate, SessionId, Signal, TrackLabel, TrackSource,
};
use postrinch_ofscp_fake::{FakeProvider, SfuSignal};
use rinch_rtc::media::{AudioSourceOptions, Direction, LocalTrack, MediaKind, VadOptions};
use rinch_rtc::{Description, IceCandidate, Peer, RtcConfig};
use tokio::sync::mpsc::UnboundedReceiver;

use crate::drawn::Seen;
use crate::harness::{drive, pump, tone, until};

pub struct Host<'a> {
    provider: &'a FakeProvider,
    call: LocalId,
    client: SessionId,
    peer: Peer,
    inbox: UnboundedReceiver<SfuSignal>,
    /// Candidates gathered, not yet sent.
    gathered: Rc<RefCell<Vec<Option<IceCandidate>>>>,
    /// Whether the client's microphone is heard speaking.
    hears: Rc<Cell<bool>>,
    /// The client's camera, once its track has arrived.
    video: Rc<RefCell<Option<Seen>>>,
    /// Whether an offer of ours is made and not sent: its candidates wait
    /// for it.
    holding: Cell<bool>,
    /// The section forwarding another participant's voice, once added.
    forwarded: RefCell<Option<TrackLabel>>,
    /// The voice forwarded, kept: a sender holds its track weakly.
    voice: RefCell<Option<LocalTrack>>,
    /// Feeds the voice forwarded for another participant, while set.
    feeding: Arc<AtomicBool>,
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
            voice: RefCell::new(None),
            feeding: Arc::new(AtomicBool::new(false)),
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

    /// The next signal the client sent, waiting for it.
    #[track_caller]
    pub fn next(&mut self) -> Signal {
        let mut got = None;
        until("a signal to the forwarding unit", || {
            self.flush();
            got = self.inbox.try_recv().ok();
            got.is_some()
        });
        let signal = got.unwrap();
        assert_eq!(signal.call, self.call);
        assert_eq!(signal.from, self.client);
        signal.signal
    }

    /// The next offer the client sent, applying candidates before it.
    #[track_caller]
    pub fn next_offer(&mut self) -> String {
        loop {
            match self.next() {
                Signal::Offer { sdp, .. } => return sdp,
                other => self.apply(other),
            }
        }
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

    /// Start forwarding `whose` voice (a tone of our own), and make the
    /// offer that adds it; not sent yet.
    pub fn forward_voice_of(&self, whose: &SessionId) -> Signal {
        let (track, writer) =
            LocalTrack::audio_source(AudioSourceOptions::default()).expect("a voice to forward");
        self.feeding.store(true, Ordering::SeqCst);
        let feeding = self.feeding.clone();
        std::thread::spawn(move || {
            let mut t = 0u64;
            while feeding.load(Ordering::SeqCst) {
                let block: Vec<f32> = (0..480)
                    .map(|_| {
                        t += 1;
                        tone(3, t)
                    })
                    .collect();
                writer.push(&block);
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        let t = self
            .peer
            .add_transceiver(MediaKind::Audio, Direction::SendOnly)
            .expect("a section for the voice");
        drive(t.sender().replace_track(Some(&track))).expect("the voice is sent");
        *self.voice.borrow_mut() = Some(track);
        self.holding.set(true);
        let offer = drive(self.peer.create_offer()).expect("the host's offer");
        let mid = t.mid().expect("the section has a mid once offered");
        *self.forwarded.borrow_mut() = Some(TrackLabel {
            mid,
            source: TrackSource::Microphone,
            session: Some(whose.clone()),
        });
        Signal::Offer {
            sdp: offer.sdp,
            tracks: self.labels(),
        }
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

    /// Wait for the client's answer to our offer, and apply it.
    #[track_caller]
    pub fn take_answer(&mut self) {
        loop {
            match self.next() {
                Signal::Answer { sdp, .. } => {
                    drive(self.peer.set_remote_description(Description::answer(sdp)))
                        .expect("the answer applies");
                    return;
                }
                Signal::Offer { .. } => {
                    // Ours crossed the client's: the unit is impolite and
                    // ignores it (§9.4 *SFU*); the client rolls back.
                }
                other => self.apply(other),
            }
        }
    }

    fn apply(&self, signal: Signal) {
        if let Signal::Ice { candidate } = signal {
            self.peer.add_ice_candidate(from_wire(candidate));
        }
    }

    fn labels(&self) -> Vec<TrackLabel> {
        self.forwarded.borrow().iter().cloned().collect()
    }

    fn flush(&self) {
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
        self.feeding.store(false, Ordering::SeqCst);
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
