//! The forwarding unit sending the client another participant's voice,
//! and the exchange of offers that adds it (`sfu`'s tests). Apart from
//! `host`, which `calls_h264` uses for video alone.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use postrinch_ofscp::ofscp_core::wire::{SessionId, Signal, TrackLabel, TrackSource};
use rinch_rtc::Description;
use rinch_rtc::media::{AudioSourceOptions, Direction, LocalTrack, MediaKind};

use crate::harness::{drive, tone, until};
use crate::host::Host;

/// A voice the unit forwards: fed while this lives.
pub struct Voice {
    /// The track sent, kept: a sender holds its track weakly.
    _track: LocalTrack,
    /// Feeds the track while set.
    feeding: Arc<AtomicBool>,
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.feeding.store(false, Ordering::SeqCst);
    }
}

impl Host<'_> {
    /// Start forwarding `whose` voice (a tone of our own), and make the
    /// offer that adds it; not sent yet. The voice is fed while the
    /// returned [`Voice`] lives.
    pub fn forward_voice_of(&self, whose: &SessionId) -> (Signal, Voice) {
        let (track, writer) =
            LocalTrack::audio_source(AudioSourceOptions::default()).expect("a voice to forward");
        let feeding = Arc::new(AtomicBool::new(true));
        let feed = feeding.clone();
        std::thread::spawn(move || {
            let mut t = 0u64;
            while feed.load(Ordering::SeqCst) {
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
        self.holding.set(true);
        let offer = drive(self.peer.create_offer()).expect("the host's offer");
        let mid = t.mid().expect("the section has a mid once offered");
        *self.forwarded.borrow_mut() = Some(TrackLabel {
            mid,
            source: TrackSource::Microphone,
            session: Some(whose.clone()),
        });
        let offer = Signal::Offer {
            sdp: offer.sdp,
            tracks: self.labels(),
        };
        let voice = Voice {
            _track: track,
            feeding,
        };
        (offer, voice)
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
}
