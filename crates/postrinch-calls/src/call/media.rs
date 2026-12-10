//! One's own microphone and camera on a pair's connection: switched with
//! `replace_track`, which needs no renegotiation (§9.4), and added or
//! taken off with one.

use std::future::Future;
use std::rc::Rc;

use postrinch_ofscp::ofscp_core::wire::SignalPeer;
use rinch_rtc::RtcError;
use rinch_rtc::media::{Direction, LocalTrack, MediaKind, Transceiver};

use super::pair::{Pair, transceiver};

/// Put one's microphone and camera, as the engine has them now, on the
/// pair's connection. Whether a renegotiation is due: a section that
/// starts or stops sending.
pub(crate) async fn attach(pair: &Rc<Pair>) -> bool {
    let Some(engine) = pair.engine.upgrade() else {
        return false;
    };
    let (mic, camera) = (engine.mic_track(), engine.camera_track());
    drop(engine);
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
    match (camera, camera_tx) {
        (Some(track), Some(t)) => {
            if !sends(t.direction()) {
                t.set_direction(Direction::SendRecv);
                renegotiate = true;
            }
            replace(&t, Some(&track)).await;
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

/// Stop sending the camera on the pair's connection, for §9.5's order:
/// the frames stop before the flag goes false. The future is done when
/// they have; a renegotiation then takes the section's new direction to
/// the peer.
pub(crate) fn stop_camera(pair: &Pair) -> Option<impl Future<Output = ()> + use<>> {
    let t = pair.talk.borrow().conn.as_ref()?.camera.clone()?;
    t.sender().track()?;
    Some(async move {
        if let Err(e) = stop(&t).await {
            tracing::debug!(error = %e, "a call's camera could not be taken off");
        }
    })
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
