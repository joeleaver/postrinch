//! What arrives from the far side: each remote track, whose it is and
//! what it carries (by the `tracks` labels, §9.4), whether it is heard
//! speaking, and whether it plays.

use std::cell::Cell;
use std::rc::Rc;

use postrinch_ofscp::ofscp_core::wire::{SessionId, SignalPeer, TrackSource};
use rinch_rtc::media::{MediaKind, RemoteTrack, VadOptions};

use super::pair::{Arrived, Pair};

/// A remote track arrived on `pair`'s connection.
///
/// Speaking is the track's own voice detection: a level above
/// -45 dBov, held for 300 ms after it falls below (rinch-rtc's
/// `VadOptions`, its defaults). The hold is the hysteresis that keeps a
/// speaking ring from flickering between words; the window hears only
/// when it turns on or off.
pub(crate) fn arrived(pair: &Rc<Pair>, track: RemoteTrack) {
    let speaking = Rc::new(Cell::new(false));
    let muted = Rc::new(Cell::new(track.muted()));
    rinch_core::unowned(|| {
        if track.kind() == MediaKind::Audio {
            track.set_vad(VadOptions::default());
            let (heard, engine) = (speaking.clone(), pair.engine.clone());
            track.on_level(move |level| {
                if heard.replace(level.speaking) != level.speaking
                    && let Some(engine) = engine.upgrade()
                {
                    engine.changed();
                }
            });
        }
        for (now, on) in [(true, true), (false, false)] {
            let (muted, engine) = (muted.clone(), pair.engine.clone());
            let flip = move || {
                if muted.replace(now) != now
                    && let Some(engine) = engine.upgrade()
                {
                    engine.changed();
                }
            };
            if on {
                track.on_mute(flip);
            } else {
                track.on_unmute(flip);
            }
        }
        let (gone, weak) = (track.clone(), Rc::downgrade(pair));
        track.on_ended(move || {
            let Some(pair) = weak.upgrade() else { return };
            pair.arrived.borrow_mut().retain(|a| a.track != gone);
            if let Some(engine) = pair.engine.upgrade() {
                engine.changed();
            }
        });
    });
    pair.arrived.borrow_mut().push(Arrived {
        track,
        speaking,
        muted,
    });
    if let Some(engine) = pair.engine.upgrade() {
        engine.audio_changed();
    }
}

/// A remote track as the window and playback see it.
pub(crate) struct Heard {
    /// Whose it is: the pair's participant in `mesh`, the label's
    /// `session` in `sfu` (`None` for a section the host left unlabelled).
    pub(crate) owner: Option<SessionId>,
    pub(crate) source: TrackSource,
    pub(crate) track: RemoteTrack,
    pub(crate) speaking: bool,
    pub(crate) muted: bool,
}

/// What has arrived on `pair`, with whose each track is. A section the
/// peer did not label is taken by its kind: a microphone's sound or a
/// camera's picture.
pub(crate) fn heard(pair: &Pair) -> Vec<Heard> {
    let labels = pair.labels.borrow();
    pair.arrived
        .borrow()
        .iter()
        .map(|a| {
            let mid = a.track.transceiver().and_then(|t| t.mid());
            let label = mid.and_then(|m| labels.get(&m));
            let owner = match &pair.peer {
                SignalPeer::Session(s) => Some(s.clone()),
                SignalPeer::Sfu => label.and_then(|l| l.session.clone()),
            };
            let source = label.map(|l| l.source).unwrap_or(match a.track.kind() {
                MediaKind::Audio => TrackSource::Microphone,
                MediaKind::Video => TrackSource::Camera,
            });
            Heard {
                owner,
                source,
                track: a.track.clone(),
                speaking: a.speaking.get(),
                muted: a.muted.get(),
            }
        })
        .collect()
}
