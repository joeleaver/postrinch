//! One's own microphone, camera and shared screen on a pair's connection:
//! switched with `replace_track`, which needs no renegotiation (§9.4), and
//! added or taken off with one.

use std::rc::Rc;

use postrinch_ofscp::ofscp_core::wire::{SignalPeer, TrackSource};
use rinch_rtc::RtcError;
use rinch_rtc::media::{Direction, LocalTrack, MediaKind, Transceiver};

use super::camera::Video;
use super::pair::{Pair, transceiver};

/// Put one's microphone, camera and shared screen, as the engine has them
/// now, on the pair's connection. Whether a renegotiation is due: a section that
/// starts or stops sending.
///
/// The camera is asked for again after each wait on rinch-rtc: turned off
/// meanwhile, it comes off again here rather than being left on the
/// connection (the stop queued behind this attach takes it off too).
pub(crate) async fn attach(pair: &Rc<Pair>) -> bool {
    let Some((mic, camera)) = own_tracks(pair) else {
        return false;
    };
    let (generation, pc, mic_tx, camera_tx) = {
        let talk = pair.talk.borrow();
        let Some(c) = talk.conn.as_ref() else {
            // No connection yet: the next one is made with them.
            return false;
        };
        (c.generation, c.pc.clone(), c.mic.clone(), c.camera.clone())
    };
    let mut renegotiate = false;
    if mic.is_some() && mic_tx.direction() == Direction::RecvOnly {
        mic_tx.set_direction(Direction::SendRecv);
        renegotiate = true;
    }
    replace(&mic_tx, mic.as_ref()).await;
    // The camera as it is after that wait.
    let camera = camera.filter(|_| camera_on(pair));
    match (camera, camera_tx) {
        (Some(track), Some(t)) => {
            if !sends(t.direction()) {
                t.set_direction(Direction::SendRecv);
                renegotiate = true;
            }
            replace(&t, Some(&track)).await;
            #[cfg(feature = "testing")]
            crate::testing::video_attached().await;
            take_off_if_off(pair, Video::Camera, &t).await;
        }
        (Some(track), None) => {
            let t = match reusable(pair, &pc, &mic_tx) {
                Some(t) => {
                    t.set_direction(Direction::SendRecv);
                    replace(&t, Some(&track)).await;
                    Some(t)
                }
                None => transceiver(&pc, MediaKind::Video, Some(&track), Direction::SendRecv).await,
            };
            if let Some(t) = t.as_ref() {
                #[cfg(feature = "testing")]
                crate::testing::video_attached().await;
                take_off_if_off(pair, Video::Camera, t).await;
            }
            if pair.current(generation)
                && let Some(conn) = pair.talk.borrow_mut().conn.as_mut()
            {
                conn.camera = t;
            }
            renegotiate = true;
        }
        (None, Some(t)) if t.sender().track().is_some() => {
            if let Err(e) = stop(Video::Camera, &t).await {
                tracing::debug!(error = %e, "a call's camera could not be taken off");
            }
            renegotiate = true;
        }
        (None, _) => {}
    }
    renegotiate |= attach_screen(pair, generation, &pc).await;
    renegotiate && pair.current(generation)
}

/// Put one's shared screen on the connection of `generation`, as the
/// engine has it after the waits before; or take it off, the share
/// stopped. Whether a renegotiation is due.
///
/// A share goes on a section of its own that only sends, and a share that
/// stops stops its section for good, so the far side's track ends once
/// the next offer is applied: the share's frames simply stopping would
/// leave it frozen there.
async fn attach_screen(pair: &Rc<Pair>, generation: u64, pc: &rinch_rtc::Peer) -> bool {
    let on = own_video(pair, Video::Screen);
    let had = pair
        .talk
        .borrow()
        .conn
        .as_ref()
        .and_then(|c| c.screen.clone());
    match (on, had) {
        (Some(track), Some(t)) => {
            replace(&t, Some(&track)).await;
            take_off_if_off(pair, Video::Screen, &t).await;
            false
        }
        (Some(track), None) => {
            let t = transceiver(pc, MediaKind::Video, Some(&track), Direction::SendOnly).await;
            if let Some(t) = t.as_ref() {
                #[cfg(feature = "testing")]
                crate::testing::video_attached().await;
                take_off_if_off(pair, Video::Screen, t).await;
            }
            if pair.current(generation)
                && let Some(conn) = pair.talk.borrow_mut().conn.as_mut()
            {
                conn.screen = t.filter(|t| t.direction() != Direction::Inactive);
            }
            true
        }
        (None, Some(_)) => {
            stop_video(pair, Video::Screen).await;
            true
        }
        (None, None) => false,
    }
}

/// One's microphone and camera as the engine has them now; `None` once
/// the engine is gone.
fn own_tracks(pair: &Pair) -> Option<(Option<LocalTrack>, Option<LocalTrack>)> {
    let engine = pair.engine.upgrade()?;
    Some((engine.mic_track(), engine.camera_track()))
}

/// One's `video` track while it may be sent now.
fn own_video(pair: &Pair, video: Video) -> Option<LocalTrack> {
    pair.engine.upgrade()?.video_track(video)
}

/// Whether one's camera may be sent now.
fn camera_on(pair: &Pair) -> bool {
    own_video(pair, Video::Camera).is_some()
}

/// `video` was turned off while it was being put on `t`: take it off.
async fn take_off_if_off(pair: &Pair, video: Video, t: &Transceiver) {
    if own_video(pair, video).is_none()
        && t.sender().track().is_some()
        && let Err(e) = stop(video, t).await
    {
        tracing::debug!(error = %e, ?video, "a call's video could not be taken off");
    }
}

/// Stop sending `video` on the pair's connection, for §9.5's order: the
/// frames stop before the flag goes false. A step of the pair's work
/// (`Work::Stop`), so no attach before it is still putting the video on;
/// a renegotiation then takes the section's new direction to the peer. A
/// share's section is stopped for good, and the next share gets a new
/// one.
pub(crate) async fn stop_video(pair: &Pair, video: Video) {
    let t = pair.talk.borrow().conn.as_ref().and_then(|c| match video {
        Video::Camera => c.camera.clone(),
        Video::Screen => c.screen.clone(),
    });
    let Some(t) = t else {
        return;
    };
    if video == Video::Screen
        && let Some(conn) = pair.talk.borrow_mut().conn.as_mut()
    {
        conn.screen = None;
    }
    if t.sender().track().is_none() && video == Video::Camera {
        return;
    }
    if let Err(e) = stop(video, &t).await {
        tracing::debug!(error = %e, ?video, "a call's video could not be taken off");
    }
}

/// Send nothing on `t`. The camera's section goes on receiving: the
/// peer's camera may still come on it in `mesh`. A share's is stopped for
/// good once its frames have.
async fn stop(video: Video, t: &Transceiver) -> Result<(), RtcError> {
    if video == Video::Camera {
        t.set_direction(Direction::RecvOnly);
    }
    let stopped = t.sender().replace_track(None).await;
    if video == Video::Screen {
        t.stop();
    }
    stopped
}

/// Make `t` send `track`, unless it does already.
async fn replace(t: &Transceiver, track: Option<&LocalTrack>) {
    let now = t.sender().track().map(|t| t.id());
    if now == track.map(LocalTrack::id) {
        return;
    }
    if let Err(e) = t.sender().replace_track(track).await {
        tracing::warn!(error = %e, "a call's track could not be switched");
    }
}

fn sends(direction: Direction) -> bool {
    matches!(direction, Direction::SendRecv | Direction::SendOnly)
}

/// In `mesh`, a video section the peer's offer made (its camera's) that
/// sends nothing yet: one's camera joins it rather than adding a section
/// (§9.3 on a transceiver JSEP attaches). Not in `sfu`, where the host's
/// sections carry others' cameras; nor a section the peer labelled as its
/// screen's, which it stops for good when its share ends.
fn reusable(pair: &Pair, pc: &rinch_rtc::Peer, mic: &Transceiver) -> Option<Transceiver> {
    if pair.peer == SignalPeer::Sfu {
        return None;
    }
    let mic_mid = mic.mid();
    let labels = pair.labels.borrow();
    let screens = |mid: &Option<String>| {
        mid.as_ref()
            .and_then(|m| labels.get(m))
            .is_some_and(|l| l.source == TrackSource::Screen)
    };
    pc.transceivers().into_iter().find(|t| {
        t.kind() == MediaKind::Video
            && t.mid().is_some()
            && t.mid() != mic_mid
            && !screens(&t.mid())
            && t.direction() == Direction::RecvOnly
            && t.sender().track().is_none()
    })
}
