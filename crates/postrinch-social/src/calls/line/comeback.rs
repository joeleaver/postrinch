//! Coming back after the line's connection dropped (§9.3 *Reconnecting*).
//!
//! The host suspends a dropped participation for its grace, at most 30
//! seconds: the line reconnects and joins again with `resume`, which
//! keeps the session, its state and its role. But a resume naming a
//! session that has ended joins anew (§9.3), and joining anew would ring
//! the other person of a direct call again (§9.7), or start a call in a
//! channel whose call is over. So the line comes back only to the call it
//! was in:
//!
//! - it reads that call over REST first, and ends the participation when
//!   the call is over (another may be going in its place), or, for a
//!   direct call, when its session is no longer in it (it ran past its
//!   grace, or another device took the call over);
//! - should the join still come to another call (the call ended between
//!   the read and the join), it leaves that one at once.
//!
//! In a channel's call that goes on, a session that ran past its grace,
//! or was removed while the line was away, joins the call anew
//! (`Resumed { kept: false }`): the call does not say which it was.

use std::time::Duration;

use postrinch_ofscp::ofscp_core::wire::{Call, ErrorCode, SessionId};
use postrinch_ofscp::ofscp_core::ws::{CallTarget, ParticipantLeftReason};
use postrinch_ofscp::ws::{Connection, Events};
use postrinch_sync_core::Backoff;
use tokio::time::Instant;

use super::{Line, Phase, Stop, connect, join, leave};
use crate::calls::JoinOptions;
use crate::calls::model::{CallEnd, CallNews, Model};
use crate::calls::place::read_target;
use crate::{SocialError, said};

/// The most grace a host gives a dropped participation (§9.3): past it,
/// there is nothing to come back to.
const COMEBACK: Duration = Duration::from_secs(30);

/// How the participation ends when its call ended while the line was
/// away.
pub(crate) const ENDED_MEANWHILE: &str = "The call ended while its connection was down.";

/// How a direct call's participation ends when the call went on without
/// it.
pub(crate) const WENT_ON: &str = "The call went on without this device: its place in it ended, or moved to another device, while the connection was down.";

/// How one try at coming back went.
enum Attempt {
    /// In the call again, on this connection.
    Back(Connection, Events),
    /// There is nothing to come back to.
    Over(CallEnd),
    /// Not this time: why, and how long the host asked to be left alone.
    Again {
        why: String,
        after: Option<Duration>,
    },
}

impl Line {
    /// Reconnect and resume the participation, trying until the most
    /// grace a host gives has passed. The connection back, or how the
    /// participation ended.
    pub(super) async fn come_back(&mut self) -> Result<(Connection, Events), CallEnd> {
        let given_up = Instant::now() + COMEBACK;
        let mut backoff = Backoff::with(self.dial.first_backoff, self.dial.max_backoff);
        let mut last = String::from("the connection dropped");
        let mut wait = backoff.next_delay();
        loop {
            if Instant::now() + wait > given_up {
                return Err(CallEnd::Lost(format!(
                    "The call's connection did not come back ({last})."
                )));
            }
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                changed = self.stop.changed() => {
                    let how = changed.map(|()| *self.stop.borrow_and_update()).unwrap_or(Stop::Leave);
                    if how != Stop::Go {
                        return Err(CallEnd::Left { reason: ParticipantLeftReason::Left, by: None });
                    }
                }
            }
            match self.attempt().await {
                Attempt::Back(conn, events) => return Ok((conn, events)),
                Attempt::Over(end) => return Err(end),
                Attempt::Again { why, after } => {
                    last = why;
                    wait = backoff.next_delay().max(after.unwrap_or_default());
                }
            }
        }
    }

    /// Read the call, then reconnect and resume it if it is still there
    /// to resume.
    async fn attempt(&mut self) -> Attempt {
        let (call, old, options) = {
            let shared = self.lock();
            let model = &shared.model;
            (
                model.call.id.clone(),
                model.session.clone(),
                rejoin_options(model),
            )
        };
        let direct = matches!(self.dial.target, CallTarget::Direct { .. });
        match read_target(&self.dial.client, &self.dial.target).await {
            Ok(Some(going)) if going.id == call => {
                if direct && !holds(&going, &old) {
                    return Attempt::Over(CallEnd::Lost(WENT_ON.into()));
                }
            }
            Ok(_) => return Attempt::Over(CallEnd::Lost(ENDED_MEANWHILE.into())),
            Err(error) => return judged(SocialError::Transport(error)),
        }
        let (conn, mut events) = match connect(&self.dial).await {
            Ok(pair) => pair,
            Err(error) => {
                return Attempt::Again {
                    why: error.to_string(),
                    after: None,
                };
            }
        };
        match join(&self.dial, &conn, &mut events, options, Some(old.clone())).await {
            Ok(session) if session.call.id != call => {
                leave(&conn, session.call.id).await;
                conn.close().await;
                Attempt::Over(CallEnd::Lost(ENDED_MEANWHILE.into()))
            }
            Ok(session) => {
                let kept = session.session == old;
                {
                    let mut shared = self.lock();
                    shared.model = Model::of(&session);
                    shared.ice = session.ice_servers.clone();
                    shared.phase = Phase::Live(conn.clone());
                    shared.signals.clear();
                }
                self.tell(CallNews::Resumed {
                    session: session.session,
                    kept,
                });
                Attempt::Back(conn, events)
            }
            Err(error) => {
                conn.close().await;
                judged(error)
            }
        }
    }
}

/// Whether `call` still holds the participation `session`, suspended or
/// not (§9.3).
fn holds(call: &Call, session: &SessionId) -> bool {
    call.participants.iter().any(|p| p.session == *session)
}

/// What a failed read or join means for coming back. A host busy or
/// unavailable for now (`too_many_requests`, `service_unavailable`) is
/// tried again, no sooner than its `retryAfter`; a refusal of what was
/// asked ends it; anything else (the host not reached, failing) is tried
/// again.
fn judged(error: SocialError) -> Attempt {
    if let SocialError::Transport(transport) = &error
        && let Some(problem) = transport.problem()
    {
        let busy =
            problem.is(&ErrorCode::TooManyRequests) || problem.is(&ErrorCode::ServiceUnavailable);
        if busy {
            return Attempt::Again {
                why: said(&error),
                after: problem.retry_after,
            };
        }
        if problem.is_refusal() {
            return Attempt::Over(CallEnd::Lost(said(&error)));
        }
    }
    Attempt::Again {
        why: error.to_string(),
        after: None,
    }
}

/// Join again as one stands: should the host not resume the
/// participation, the new one starts in the same state (§9.3).
fn rejoin_options(model: &Model) -> JoinOptions {
    let me = model.me();
    JoinOptions {
        muted: me.map(|p| p.muted),
        deafened: me.map(|p| p.deafened),
        camera: me.map(|p| p.camera),
        video: None,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use postrinch_ofscp::ofscp_core::ws::WsError;
    use postrinch_ofscp::ws::RequestError;

    use super::*;
    use crate::calls::socket_error;

    fn refused(code: ErrorCode, status: u16, retry_after: Option<u64>) -> SocialError {
        let error = WsError {
            code,
            message: "no".into(),
            status,
            details: retry_after.map(|s| serde_json::json!({ "retryAfter": s })),
        };
        socket_error("b.example", RequestError::Rejected(Box::new(error)))
    }

    #[test]
    fn a_busy_host_is_tried_again_after_it_asks() {
        let busy = refused(ErrorCode::TooManyRequests, 429, Some(3));
        assert!(matches!(
            judged(busy),
            Attempt::Again { after: Some(after), .. } if after == Duration::from_secs(3)
        ));
        let away = refused(ErrorCode::ServiceUnavailable, 503, None);
        assert!(matches!(judged(away), Attempt::Again { after: None, .. }));
    }

    #[test]
    fn a_refusal_ends_coming_back_and_a_lost_socket_does_not() {
        let full = refused(ErrorCode::CallFull, 409, None);
        assert!(matches!(judged(full), Attempt::Over(CallEnd::Lost(_))));
        let gone = SocialError::Socket(RequestError::TimedOut);
        assert!(matches!(judged(gone), Attempt::Again { .. }));
    }
}
