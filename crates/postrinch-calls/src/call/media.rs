//! One's own microphone and camera on a pair's connection: switched with
//! `replace_track`, which needs no renegotiation (§9.4), and added or
//! taken off with one.

use std::rc::Rc;

use postrinch_ofscp::ofscp_core::wire::SignalPeer;
use rinch_rtc::RtcError;
use rinch_rtc::media::{Direction, LocalTrack, MediaKind, Transceiver};

use super::pair::{Pair, transceiver};

/// Put one's microphone and camera, as the engine has them now, on the
/// pair's connection. Whether a renegotiation is due: a section that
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
            crate::testing::camera_attached().await;
            take_off_if_off(pair, &t).await;
        }
        (Some(track), None) => {
            let t = match reusable(pair, &pc, &mic_tx) {
                Some(t) => {
                    t.set_direction(Direction::SendRecv);
                    replace(&t, Some(&track)).await;
                    Some(t)
                }
                None => transceiver(&pc, MediaKind::Video, Some(&track)).await,
            };
            if let Some(t) = t.as_ref() {
                #[cfg(feature = "testing")]
                crate::testing::camera_attached().await;
                take_off_if_off(pair, t).await;
            }
            if pair.current(generation)
                && let Some(conn) = pair.talk.borrow_mut().conn.as_mut()
            {
                conn.camera = t;
            }
            renegotiate = true;
        }
        (None, Some(t)) if t.sender().track().is_some() => {
            if let Err(e) = stop(&t).await {
                tracing::debug!(error = %e, "a call's camera could not be taken off");
            }
            renegotiate = true;
        }
        (None, _) => {}
    }
    renegotiate && pair.current(generation)
}

/// One's microphone and camera as the engine has them now; `None` once
/// the engine is gone.
fn own_tracks(pair: &Pair) -> Option<(Option<LocalTrack>, Option<LocalTrack>)> {
    let engine = pair.engine.upgrade()?;
    Some((engine.mic_track(), engine.camera_track()))
}

/// Whether one's camera may be sent now.
fn camera_on(pair: &Pair) -> bool {
    own_tracks(pair).is_some_and(|(_, camera)| camera.is_some())
}

/// The camera was turned off while it was being put on `t`: take it off.
async fn take_off_if_off(pair: &Pair, t: &Transceiver) {
    if !camera_on(pair)
        && t.sender().track().is_some()
        && let Err(e) = stop(t).await
    {
        tracing::debug!(error = %e, "a call's camera could not be taken off");
    }
}

/// Stop sending the camera on the pair's connection, for §9.5's order:
/// the frames stop before the flag goes false. A step of the pair's work
/// (`Work::StopCamera`), so no attach before it is still putting the
/// camera on; a renegotiation then takes the section's new direction to
/// the peer.
pub(crate) async fn stop_camera(pair: &Pair) {
    let Some(t) = pair
        .talk
        .borrow()
        .conn
        .as_ref()
        .and_then(|c| c.camera.clone())
    else {
        return;
    };
    if t.sender().track().is_none() {
        return;
    }
    if let Err(e) = stop(&t).await {
        tracing::debug!(error = %e, "a call's camera could not be taken off");
    }
}

/// Send nothing on `t`, and only receive on it: the peer's camera may
/// still come on the section in `mesh`.
async fn stop(t: &Transceiver) -> Result<(), RtcError> {
    t.set_direction(Direction::RecvOnly);
    t.sender().replace_track(None).await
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
/// sections carry others' cameras.
fn reusable(pair: &Pair, pc: &rinch_rtc::Peer, mic: &Transceiver) -> Option<Transceiver> {
    if pair.peer == SignalPeer::Sfu {
        return None;
    }
    let mic_mid = mic.mid();
    pc.transceivers().into_iter().find(|t| {
        t.kind() == MediaKind::Video
            && t.mid().is_some()
            && t.mid() != mic_mid
            && t.direction() == Direction::RecvOnly
            && t.sender().track().is_none()
    })
}
