//! A call's line: the socket a participation lives on (§9.3), opened to
//! the call's host for this call alone, and the task that reads it.
//!
//! The task applies what the host tells of the call to the [`Model`] the
//! [`super::CallHandle`] reads, and tells it as [`CallNews`]. When the
//! socket drops, the host suspends the participation for its grace (§9.3,
//! at most 30 seconds); the task reconnects and joins again with
//! `resume`, which keeps the session, its state and its role.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use postrinch_ofscp::http::Client;
use postrinch_ofscp::ofscp_core::wire::{
    CallParticipant, CallScope, CallSession, IceServer, SessionId,
};
use postrinch_ofscp::ofscp_core::ws::{
    CallJoin, CallRef, CallTarget, Command, Event, ParticipantLeftReason,
};
use postrinch_ofscp::ws::{self, Connection, Events, Incoming, RequestError, WsOptions};
use postrinch_sync_core::Backoff;
use tokio::sync::{mpsc, watch};
use tokio::time::Instant;

use super::model::{CallEnd, CallNews, Model, Step};
use super::{JoinOptions, socket_error};
use crate::{SocialError, SocialResult, said};

/// The most grace a host gives a dropped participation (§9.3): past it,
/// there is nothing to come back to.
const COMEBACK: Duration = Duration::from_secs(30);

/// Where and how a line joins.
pub(crate) struct Dial {
    pub client: Client,
    pub options: WsOptions,
    pub target: CallTarget,
    pub join: JoinOptions,
    pub first_backoff: Duration,
    pub max_backoff: Duration,
}

impl Dial {
    fn authority(&self) -> String {
        self.client.provider().endpoint().authority().to_string()
    }
}

/// What the line and its handles share.
pub(crate) struct Shared {
    pub model: Model,
    pub ice: Vec<IceServer>,
    pub phase: Phase,
}

/// Where the line is.
pub(crate) enum Phase {
    /// In the call, on this connection.
    Live(Connection),
    /// The connection dropped; coming back.
    Reconnecting,
    /// The participation is over.
    Over,
}

/// What the handles ask of the task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stop {
    /// Keep on.
    Go,
    /// Leave the call: no handle is left, or one asked while the line was
    /// reconnecting.
    Leave,
    /// A handle left the call on the line's connection already.
    Left,
}

/// Open a line to `dial`'s host and join; the shared state, and the news.
pub(crate) async fn open(
    dial: Dial,
) -> SocialResult<(
    Arc<Mutex<Shared>>,
    watch::Sender<Stop>,
    mpsc::UnboundedReceiver<CallNews>,
)> {
    let (conn, mut events) = connect(&dial).await?;
    let session = match join(&dial, &conn, &mut events, dial.join, None).await {
        Ok(session) => session,
        Err(error) => {
            conn.close().await;
            return Err(error);
        }
    };
    let shared = Arc::new(Mutex::new(Shared {
        model: Model::of(&session),
        ice: session.ice_servers,
        phase: Phase::Live(conn.clone()),
    }));
    let (news, told) = mpsc::unbounded_channel();
    let (stop_tx, stop) = watch::channel(Stop::Go);
    let line = Line {
        dial,
        shared: shared.clone(),
        news,
        stop,
    };
    tokio::spawn(line.run(conn, events));
    Ok((shared, stop_tx, told))
}

async fn connect(dial: &Dial) -> SocialResult<(Connection, Events)> {
    ws::connect(&dial.client, dial.options.clone())
        .await
        .map_err(|source| SocialError::CallConnect {
            provider: dial.authority(),
            source: Box::new(source),
        })
}

/// Send `call.join` on `conn` and read its events up to the join's own
/// acknowledgement among them: the host acknowledges first and tells the
/// call's events after (§9.3), so whatever came before it is not of this
/// participation.
async fn join(
    dial: &Dial,
    conn: &Connection,
    events: &mut Events,
    options: JoinOptions,
    resume: Option<SessionId>,
) -> SocialResult<CallSession> {
    let sent = options.as_sent();
    let command = Command::CallJoin(CallJoin {
        target: dial.target.clone(),
        muted: sent.muted,
        deafened: sent.deafened,
        camera: sent.camera,
        video: sent.video,
        resume,
    });
    let reply = conn
        .request(command)
        .await
        .map_err(|error| socket_error(&dial.authority(), error))?;
    let Event::CallJoined(session) = reply.body else {
        let kind = reply.body.kind().to_owned();
        return Err(SocialError::Socket(RequestError::Unexpected(kind)));
    };
    loop {
        match events.recv().await {
            Some(Incoming::Event(envelope)) => {
                if matches!(envelope.body, Event::CallJoined(_)) {
                    return Ok(session);
                }
            }
            Some(Incoming::Closed(reason)) => {
                return Err(SocialError::Socket(RequestError::Closed(reason)));
            }
            None => {
                let reason = conn.close_reason().unwrap_or(ws::CloseReason::Client);
                return Err(SocialError::Socket(RequestError::Closed(reason)));
            }
        }
    }
}

/// How serving a connection ended.
enum Served {
    /// A handle asked the line to stop.
    Stopped(Stop),
    /// The participation is over.
    Over(CallEnd),
    /// The connection dropped, and may be come back to.
    Dropped(String),
}

struct Line {
    dial: Dial,
    shared: Arc<Mutex<Shared>>,
    news: mpsc::UnboundedSender<CallNews>,
    stop: watch::Receiver<Stop>,
}

impl Line {
    async fn run(mut self, mut conn: Connection, mut events: Events) {
        loop {
            let end = match self.serve(&conn, &mut events).await {
                Served::Stopped(how) => {
                    if how == Stop::Leave {
                        let call = self.lock().model.call.id.clone();
                        // Best effort: a participation not left is ended
                        // by its grace once the socket closes (§9.3).
                        let _ = conn.request(Command::CallLeave(CallRef { call })).await;
                    }
                    CallEnd::Left {
                        reason: ParticipantLeftReason::Left,
                        by: None,
                    }
                }
                Served::Over(end) => end,
                Served::Dropped(reason) => {
                    self.lock().phase = Phase::Reconnecting;
                    self.tell(CallNews::Dropped { reason });
                    match self.come_back().await {
                        Ok((back, back_events)) => {
                            conn = back;
                            events = back_events;
                            continue;
                        }
                        Err(end) => end,
                    }
                }
            };
            self.lock().phase = Phase::Over;
            conn.close().await;
            self.tell(CallNews::Ended(end));
            return;
        }
    }

    /// Read `conn` until the participation ends, it drops, or a handle
    /// stops the line.
    async fn serve(&mut self, conn: &Connection, events: &mut Events) -> Served {
        loop {
            tokio::select! {
                changed = self.stop.changed() => {
                    let how = match changed {
                        Ok(()) => *self.stop.borrow_and_update(),
                        Err(_) => Stop::Leave,
                    };
                    if how != Stop::Go {
                        return Served::Stopped(how);
                    }
                }
                incoming = events.recv() => match incoming {
                    Some(Incoming::Event(envelope)) => {
                        if let Some(served) = self.event(envelope.body) {
                            return served;
                        }
                    }
                    Some(Incoming::Closed(reason)) => return dropped(reason),
                    None => return dropped(conn.close_reason().unwrap_or(ws::CloseReason::Client)),
                },
            }
        }
    }

    /// Apply one event of the call's host; what ends the serving, if it
    /// does.
    fn event(&mut self, event: Event) -> Option<Served> {
        let step = match event {
            Event::CallParticipant(change) => self.lock().model.participant(change),
            Event::CallEnded(ended) => self.lock().model.ended(ended),
            Event::CallSignal(signal) if signal.call == self.lock().model.call.id => {
                Step::Tell(CallNews::Signal {
                    from: signal.from,
                    from_user: signal.from_user,
                    signal: signal.signal,
                })
            }
            Event::CallUpdated(updated) => {
                self.own(updated.participant);
                Step::Nothing
            }
            // The acknowledgement of a handle's `call.leave` (§9.3).
            Event::CallLeft(left) if left.call == self.lock().model.call.id => {
                Step::Over(CallEnd::Left {
                    reason: ParticipantLeftReason::Left,
                    by: None,
                })
            }
            Event::CallMoved(session) => {
                self.moved(&session);
                Step::Tell(CallNews::Moved(Box::new(session)))
            }
            // A refused signal: no answer acknowledges a signal, so its
            // refusal comes without a command waiting for it (§9.4).
            Event::Error(refusal) => {
                let error = socket_error(
                    &self.dial.authority(),
                    RequestError::Rejected(Box::new(refusal)),
                );
                Step::Tell(CallNews::SignalRefused(said(&error)))
            }
            _ => Step::Nothing,
        };
        match step {
            Step::Nothing | Step::Moving => None,
            Step::Tell(news) => {
                self.tell(news);
                None
            }
            Step::Over(end) => Some(Served::Over(end)),
        }
    }

    /// Keep this participant's state as its host answered an update.
    fn own(&self, participant: CallParticipant) {
        self.lock().model.own(participant);
    }

    /// A moderator moved this participant to another call channel (§9.6):
    /// it is that call's now, and a resume joins that call.
    fn moved(&mut self, session: &CallSession) {
        if let CallScope::Channel {
            group_id,
            channel_id,
        } = &session.call.scope
        {
            self.dial.target = CallTarget::Channel {
                group_id: group_id.clone(),
                channel_id: channel_id.clone(),
            };
        }
        let mut shared = self.lock();
        shared.model = Model::of(session);
        shared.ice = session.ice_servers.clone();
    }

    /// Reconnect and resume the participation (§9.3 *Reconnecting*),
    /// trying until the most grace a host gives has passed. The connection
    /// back, or how the participation ended.
    async fn come_back(&mut self) -> Result<(Connection, Events), CallEnd> {
        let given_up = Instant::now() + COMEBACK;
        let mut backoff = Backoff::with(self.dial.first_backoff, self.dial.max_backoff);
        let mut last = String::from("the connection dropped");
        loop {
            let wait = backoff.next_delay();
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
            let (conn, mut events) = match connect(&self.dial).await {
                Ok(pair) => pair,
                Err(error) => {
                    last = error.to_string();
                    continue;
                }
            };
            let (old, options) = {
                let shared = self.lock();
                (shared.model.session.clone(), rejoin_options(&shared.model))
            };
            match join(&self.dial, &conn, &mut events, options, Some(old.clone())).await {
                Ok(session) => {
                    let kept = session.session == old;
                    {
                        let mut shared = self.lock();
                        shared.model = Model::of(&session);
                        shared.ice = session.ice_servers.clone();
                        shared.phase = Phase::Live(conn.clone());
                    }
                    self.tell(CallNews::Resumed {
                        session: session.session,
                        kept,
                    });
                    return Ok((conn, events));
                }
                // Gone or refused: the call ended meanwhile, or is full.
                Err(error @ SocialError::Transport(_)) => {
                    conn.close().await;
                    return Err(CallEnd::Lost(said(&error)));
                }
                Err(error) => {
                    conn.close().await;
                    last = error.to_string();
                }
            }
        }
    }

    fn tell(&self, news: CallNews) {
        // Nobody reading is no reason to stop: the handles may still act.
        let _ = self.news.send(news);
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Shared> {
        self.shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// How a dropped connection ends the serving: one closed for good (a
/// revoked key, §7.1) is not come back to.
fn dropped(reason: ws::CloseReason) -> Served {
    if reason.may_reconnect() {
        Served::Dropped(reason.to_string())
    } else {
        Served::Over(CallEnd::Lost(format!(
            "The call's provider closed the connection: {reason}."
        )))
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
