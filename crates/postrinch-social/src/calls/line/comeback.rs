//! Coming back after the line's connection dropped (§9.3 *Reconnecting*).
//!
//! The host suspends a dropped participation for its grace, at most 30
//! seconds, and a `call.join` with `resume` naming its session takes it
//! back. But a `resume` naming a session that has ended is ignored, and the
//! join proceeds as a new one (§9.3): it would start a call in an empty
//! channel, ring the other person of a direct call again (§9.7), answer a
//! ring that is not this call, switch out the user's other device that took
//! the call over (*One call at a time*), or put back a user a moderator
//! removed (§9.6). So the line comes back to the participation it held and
//! to nothing else. Each try, until a minute has passed
//! ([`crate::LiveOptions::call_comeback`]):
//!
//! 1. connects and authenticates, so that the read and the join below
//!    follow each other at once;
//! 2. reads the call at its target over REST, and joins only when that is
//!    the call it was in and the call still holds its session. Otherwise
//!    the participation ends [`CallEnd::NotBack`]: the call ended (none, or another
//!    one, is going); the user is in it under another session (another
//!    device took it over: `Elsewhere`); or neither (removed, past the
//!    host's grace, moved, or switched to another call: `Out`)
//!    (`rule::before`);
//! 3. joins with `resume`, and checks what that came to (`rule::after`).
//!    The call can still change between the read and the join: a join that
//!    came to another call is left at once (`CallEnded`), and so is a new
//!    session in a channel's call (`Out`). A new session in the same direct
//!    call is kept (`Resumed { kept: false }`): there only another device
//!    of the user's ends the session while the call goes on, the join took
//!    the call back from it, and leaving would end the call for the other
//!    person too.
//!
//! A host busy or unavailable for now (`too_many_requests`,
//! `service_unavailable`) is tried again, no sooner than its `retryAfter`,
//! and so is a host not reached. A channel's call read answered
//! `not_found` means the channel is gone, or the user may no longer see it
//! (§10): the user is out of the call (`Out`), which may go on for those
//! who still see it. Any other refusal ends the participation
//! [`CallEnd::Lost`], and so does a host not reached in time.
//!
//! A Leave pressed while a try is under way is acted on once the try
//! returns: a participation it came back to is left again, without telling
//! the window it resumed, and whatever the try came to, the participation
//! ends as the user's own leave.
//!
//! What is left of the race in step 3 cannot be closed by a client: OFSCP
//! §9.3 has no join that only resumes and refuses to join anew (proposed
//! in joeleaver/re-ofscp#158).

mod rule;

use std::time::Duration;

use postrinch_ofscp::ofscp_core::wire::{CallSession, ErrorCode};
use postrinch_ofscp::ofscp_core::ws::{CallTarget, ParticipantLeftReason};
use postrinch_ofscp::ws::{Connection, Events};
use postrinch_sync_core::Backoff;
use tokio::time::Instant;

use self::rule::{After, Before, Held, after, before};
use super::{Line, Phase, Stop, connect, join, leave};
use crate::calls::JoinOptions;
use crate::calls::model::{CallEnd, CallNews, Model, NotBack};
use crate::calls::place::read_target;
use crate::{SocialError, said};

/// How one try at coming back went.
enum Attempt {
    /// In the call again, on this connection: as `session`, `kept` when
    /// the host resumed the session held.
    Back {
        conn: Connection,
        events: Events,
        session: Box<CallSession>,
        kept: bool,
    },
    /// There is nothing to come back to.
    Over(CallEnd),
    /// Not this time: why, and how long the host asked to be left alone.
    Again {
        why: String,
        after: Option<Duration>,
    },
}

impl Line {
    /// Reconnect and resume the participation, trying for the line's
    /// [`Dial::comeback`](super::Dial::comeback). The connection back, or
    /// how the participation ended.
    pub(super) async fn come_back(&mut self) -> Result<(Connection, Events), CallEnd> {
        let given_up = Instant::now() + self.dial.comeback;
        let mut backoff = Backoff::with(self.dial.first_backoff, self.dial.max_backoff);
        let mut last = String::from("the connection dropped");
        let mut wait = backoff.next_delay();
        loop {
            if Instant::now() + wait > given_up {
                tracing::info!(provider = %self.dial.authority(), %last, "the call's line did not come back");
                return Err(CallEnd::Lost(format!(
                    "{} isn't answering.",
                    self.dial.authority()
                )));
            }
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                changed = self.stop.changed() => {
                    let how = changed.map(|()| *self.stop.borrow_and_update()).unwrap_or(Stop::Leave);
                    if how != Stop::Go {
                        return Err(left_by_hand());
                    }
                }
            }
            match self.attempt().await {
                Attempt::Back {
                    conn,
                    events,
                    session,
                    kept,
                } => {
                    if self.back(&conn, &session) {
                        self.tell(CallNews::Resumed {
                            session: session.session,
                            kept,
                        });
                        return Ok((conn, events));
                    }
                    // Leave was pressed while the try was under way.
                    leave(&conn, session.call.id).await;
                    conn.close().await;
                    return Err(left_by_hand());
                }
                Attempt::Over(_) | Attempt::Again { .. } if stopping(&mut self.stop) => {
                    return Err(left_by_hand());
                }
                Attempt::Over(end) => return Err(end),
                Attempt::Again { why, after } => {
                    last = why;
                    wait = backoff.next_delay().max(after.unwrap_or_default());
                }
            }
        }
    }

    /// Take the line back to `conn` in `session`, unless a handle asked it
    /// to stop meanwhile; whether it did. A handle asks under the same
    /// lock, so a Leave pressed after this finds the line live, and leaves
    /// on `conn`.
    fn back(&mut self, conn: &Connection, session: &CallSession) -> bool {
        let mut shared = self
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if stopping(&mut self.stop) {
            return false;
        }
        shared.model = Model::of(session, conn.serial());
        shared.ice = session.ice_servers.clone();
        shared.phase = Phase::Live(conn.clone());
        shared.signals.clear();
        true
    }

    /// One try: connect, read the call, and resume it if it is still
    /// there to resume (the module's steps).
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
        let user = self.dial.client.identity().actor().clone();
        let held = Held {
            call: &call,
            session: &old,
            user: &user,
            direct: matches!(self.dial.target, CallTarget::Direct { .. }),
        };
        let (conn, mut events) = match connect(&self.dial).await {
            Ok(pair) => pair,
            Err(error) => {
                return Attempt::Again {
                    why: error.to_string(),
                    after: None,
                };
            }
        };
        let read = match read_target(&self.dial.client, &self.dial.target).await {
            Ok(read) => read,
            Err(error) => {
                conn.close().await;
                return read_failed(SocialError::Transport(error), held.direct);
            }
        };
        if let Before::End(why) = before(read.as_ref(), &held) {
            conn.close().await;
            return Attempt::Over(CallEnd::NotBack(why));
        }
        let session = match join(&self.dial, &conn, &mut events, options, Some(old.clone())).await {
            Ok(session) => session,
            Err(error) => {
                conn.close().await;
                return judged(error);
            }
        };
        match after(&session, &held) {
            After::Leave(why) => {
                leave(&conn, session.call.id).await;
                conn.close().await;
                Attempt::Over(CallEnd::NotBack(why))
            }
            After::Back { kept } => Attempt::Back {
                conn,
                events,
                session: Box::new(session),
                kept,
            },
        }
    }
}

/// Whether `stop` asks the line to stop: a handle pressed Leave, or none
/// is left.
fn stopping(stop: &mut tokio::sync::watch::Receiver<Stop>) -> bool {
    match stop.has_changed() {
        Ok(_) => *stop.borrow_and_update() != Stop::Go,
        Err(_) => true,
    }
}

/// How a participation ends when the user leaves it.
fn left_by_hand() -> CallEnd {
    CallEnd::Left {
        reason: ParticipantLeftReason::Left,
        by: None,
    }
}

/// What a failed read of the call means for coming back. A channel's read
/// answered `not_found` says the channel is gone or no longer visible to
/// the user (§10): the user is out of its call, which goes on for those
/// who see it, if any, and can't join it again. (A direct call's `not_found` is already read as no
/// call.) Otherwise as [`judged`].
fn read_failed(error: SocialError, direct: bool) -> Attempt {
    if !direct
        && let SocialError::Transport(transport) = &error
        && transport
            .problem()
            .is_some_and(|p| p.is(&ErrorCode::NotFound))
    {
        return Attempt::Over(CallEnd::NotBack(NotBack::NoAccess));
    }
    judged(error)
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
