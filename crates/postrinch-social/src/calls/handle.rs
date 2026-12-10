//! Joining a call, and the handle a participation is acted on with
//! (§9.3–§9.5).

use std::sync::{Arc, Mutex, MutexGuard};

use postrinch_ofscp::ofscp_core::wire::{
    Call, CallParticipant, IceServer, SessionId, Signal, SignalPeer,
};
use postrinch_ofscp::ofscp_core::ws::{
    CallRef, CallSignal, CallTarget, CallUpdate, Command, Event,
};
use postrinch_ofscp::ofscp_core::{Authority, LocalId};
use postrinch_ofscp::ws::{Connection, RequestError, frame_order};
use tokio::sync::{mpsc, watch};

use super::line::{self, Dial, Phase, Shared, Stop};
use super::model::{CallNews, Sent};
use super::place::{Resolved, offered, read_target};
use super::rings::IncomingCall;
use super::{JoinOptions, SelfChange, socket_error};
use crate::{Social, SocialError, SocialResult, parse_actor};

impl Social {
    /// Join the call of `place` as `actor`'s account (§9.3): a call
    /// channel's call, started if none is going; or a private
    /// conversation's direct call, which rings the other person (§9.7)
    /// until they answer or decline, it is cancelled by leaving, or it is
    /// missed.
    ///
    /// The call is joined on a socket of its own to its host. Refusals
    /// come back in words through [`crate::said`]: `call_full`,
    /// `dm_refused`, `dm_request_pending`, `too_many_requests`, … A host
    /// that hosts no calls of this kind is [`SocialError::NoCalls`].
    pub async fn join_call(
        &self,
        actor: &str,
        place: &str,
        options: JoinOptions,
    ) -> SocialResult<(CallHandle, CallEvents)> {
        let resolved = self.resolve_call(actor, place).await?;
        offered(&resolved.place)?;
        self.dial(resolved, options, None).await
    }

    /// Join again the call `call` of `place`, which `actor`'s account was
    /// in until its connection dropped and did not come back
    /// ([`CallEnd::rejoinable`](crate::CallEnd::rejoinable)): as a new
    /// participation, since the old one is over. Only that call is joined:
    /// with none going in `place`, or another, it is
    /// [`SocialError::CallOver`], and a join that came to another call
    /// meanwhile (§9.3) is left at once, as that.
    ///
    /// OFSCP has no join that names its call: `call.join` joins whatever
    /// is going at the target, or starts one (a channel's) or rings (a
    /// private conversation's, with or without `to`, §9.7 *Ringing*) when
    /// nothing is. So the call is read first, and joined only if it is
    /// still the one; if it ends between that read and the join, the join
    /// starts a call in the channel, or rings the other person, before it
    /// is left. Proposed for the spec in joeleaver/re-ofscp#160.
    pub async fn rejoin_call(
        &self,
        actor: &str,
        place: &str,
        call: &str,
        options: JoinOptions,
    ) -> SocialResult<(CallHandle, CallEvents)> {
        let call = LocalId::new(call).map_err(|_| SocialError::NotAnId(call.to_owned()))?;
        let resolved = self.resolve_call(actor, place).await?;
        offered(&resolved.place)?;
        let client = self.client(&resolved.identity, &resolved.host);
        let read = read_target(&client, &resolved.target).await;
        let going = self.checked(&resolved.identity, &client, read).await?;
        if going.is_none_or(|going| going.id != call) {
            return Err(SocialError::CallOver);
        }
        self.dial(resolved, options, Some(call)).await
    }

    /// Answer `ringing`, a direct call ringing `actor`'s account (§9.7
    /// *Answering*): join it at its host, which makes it `active`. A ring
    /// that is over is [`SocialError::CallOver`], and so is a call begun
    /// in the conversation since, which is not the one answered.
    pub async fn answer_call(
        &self,
        actor: &str,
        ringing: &IncomingCall,
        options: JoinOptions,
    ) -> SocialResult<(CallHandle, CallEvents)> {
        let (identity, host, dm_id) = self.ring_parts(actor, ringing).await?;
        let call =
            LocalId::new(&ringing.call).map_err(|_| SocialError::NotAnId(ringing.call.clone()))?;
        let target = CallTarget::Direct { dm_id, to: None };
        let client = self.client(&identity, &host);
        let read = read_target(&client, &target).await;
        let going = self.checked(&identity, &client, read).await?;
        if going.is_none_or(|going| going.id != call) {
            return Err(SocialError::CallOver);
        }
        let resolved = Resolved {
            identity,
            host,
            target,
            place: super::CallPlace {
                host: ringing.host.clone(),
                direct: true,
                calls: None,
            },
        };
        self.dial(resolved, options, Some(call)).await
    }

    /// Decline `ringing` (§9.7 *Ending a ring*): the call ends `declined`
    /// on every device of both people.
    pub async fn decline_call(&self, actor: &str, ringing: &IncomingCall) -> SocialResult<()> {
        let (identity, host, _) = self.ring_parts(actor, ringing).await?;
        let client = self.client(&identity, &host);
        let authority = host.to_string();
        let (conn, _events) = postrinch_ofscp::ws::connect(&client, self.live.options.ws.clone())
            .await
            .map_err(|source| SocialError::CallConnect {
                provider: authority.clone(),
                source: Box::new(source),
            })?;
        let call =
            LocalId::new(&ringing.call).map_err(|_| SocialError::NotAnId(ringing.call.clone()))?;
        let answer = conn
            .request(Command::CallDecline(CallRef { call }))
            .await
            .map_err(|error| socket_error(&authority, error));
        conn.close().await;
        match answer?.body {
            Event::CallDeclined(_) => Ok(()),
            other => Err(SocialError::Socket(RequestError::Unexpected(
                other.kind().to_owned(),
            ))),
        }
    }

    /// The account, host and conversation of a ring.
    async fn ring_parts(
        &self,
        actor: &str,
        ringing: &IncomingCall,
    ) -> SocialResult<(
        Arc<postrinch_ofscp::Identity>,
        Authority,
        postrinch_ofscp::ofscp_core::DmId,
    )> {
        let actor = parse_actor(actor)?;
        let account = self.account(&actor).await?;
        let identity = self.identity(&account).await?;
        let host = Authority::canonicalize(&ringing.host)
            .map_err(|_| SocialError::NotAnId(ringing.host.clone()))?;
        let dm_id = postrinch_ofscp::ofscp_core::DmId::parse(&ringing.dm)
            .map_err(|_| SocialError::NotAnId(ringing.dm.clone()))?;
        Ok((identity, host, dm_id))
    }

    /// Join `resolved`'s call; `expect` is the call a ring answered.
    async fn dial(
        &self,
        resolved: Resolved,
        options: JoinOptions,
        expect: Option<LocalId>,
    ) -> SocialResult<(CallHandle, CallEvents)> {
        let live = &self.live.options;
        let dial = Dial {
            client: self.client(&resolved.identity, &resolved.host),
            options: live.ws.clone(),
            target: resolved.target,
            join: options,
            expect,
            first_backoff: live.first_backoff,
            max_backoff: live.max_backoff,
            comeback: live.call_comeback,
        };
        let (shared, stop, news) = line::open(dial).await?;
        let handle = CallHandle {
            line: Arc::new(Owner {
                shared,
                stop,
                host: resolved.host.to_string(),
            }),
        };
        Ok((handle, CallEvents { news }))
    }
}

/// A participation in a call: what it is in, and what it does there.
/// Clones act on the same participation. When the last is dropped, the
/// call is left.
#[derive(Clone)]
pub struct CallHandle {
    line: Arc<Owner>,
}

/// What the handles share; dropping it stops the line, which leaves.
struct Owner {
    shared: Arc<Mutex<Shared>>,
    stop: watch::Sender<Stop>,
    host: String,
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.stop.send_replace(Stop::Leave);
    }
}

impl CallHandle {
    /// The call as this participant holds it now: the host's snapshot,
    /// with every event since applied (§9.2, §9.8).
    pub fn call(&self) -> Call {
        self.lock().model.call.clone()
    }

    /// This participation's session: the address signals to it use.
    pub fn session(&self) -> SessionId {
        self.lock().model.session.clone()
    }

    /// The STUN and TURN servers for this participation (§9.4).
    pub fn ice_servers(&self) -> Vec<IceServer> {
        self.lock().ice.clone()
    }

    /// This participant, as the call holds it.
    pub fn me(&self) -> Option<CallParticipant> {
        self.lock().model.me().cloned()
    }

    /// The call's host, as a domain.
    pub fn host(&self) -> &str {
        &self.line.host
    }

    /// Whether the participation is over.
    pub fn is_over(&self) -> bool {
        matches!(self.lock().phase, Phase::Over)
    }

    /// Whether the line is reconnecting after a drop.
    pub fn is_reconnecting(&self) -> bool {
        matches!(self.lock().phase, Phase::Reconnecting)
    }

    /// Change one's own state (§9.5 `call.update`), and give it as the
    /// host now holds it. `video_limit` when turning on a camera or
    /// screen would pass the call's `maxVideoTracks`.
    pub async fn update(&self, change: SelfChange) -> SocialResult<CallParticipant> {
        let (conn, call, deafened) = {
            let shared = self.lock();
            let deafened = shared.model.me().is_some_and(|p| p.deafened);
            (live(&shared)?, shared.model.call.id.clone(), deafened)
        };
        let sent = change.as_sent(deafened);
        let command = Command::CallUpdate(CallUpdate {
            call,
            muted: sent.muted,
            deafened: sent.deafened,
            camera: sent.camera,
            screen: sent.screen,
        });
        let reply = conn
            .request(command)
            .await
            .map_err(|error| socket_error(&self.line.host, error))?;
        match reply.body {
            Event::CallUpdated(updated) => {
                let order = (reply.correlation_id.as_deref()).and_then(frame_order);
                let sent = Sent {
                    connection: conn.serial(),
                    order,
                };
                self.lock().model.own(updated.participant.clone(), sent);
                Ok(updated.participant)
            }
            other => Err(SocialError::Socket(RequestError::Unexpected(
                other.kind().to_owned(),
            ))),
        }
    }

    /// Send `signal` to `to`, a session of the call or its forwarding unit
    /// (§9.4). Nothing answers a signal; a refusal comes later as
    /// [`CallNews::SignalRefused`].
    pub async fn signal(&self, to: SignalPeer, signal: Signal) -> SocialResult<()> {
        let (conn, call, id) = {
            let mut shared = self.lock();
            let conn = live(&shared)?;
            // Kept before it goes, so its refusal is known for one.
            let id = conn.next_id();
            shared.signals.sent(id.clone());
            (conn, shared.model.call.id.clone(), id)
        };
        conn.send_as(id, Command::CallSignal(CallSignal { call, to, signal }))
            .await
            .map_err(SocialError::Socket)
    }

    /// Leave the call (§9.3 `call.leave`). Leaving a direct call that
    /// still rings cancels it; leaving an answered one ends it (§9.7).
    ///
    /// While the line is reconnecting, it stops coming back: at once
    /// between tries, or once the try under way returns. A try that came
    /// back to the participation leaves it there and then, so the host
    /// hears the leave rather than wait out its grace; one that did not
    /// leaves the host to end the participation when its grace runs out
    /// (§9.3). Should the connection fail before the host answers, the
    /// line stops coming back the same way. Either way the participation
    /// ends as left by the user ([`CallEnd::Left`](crate::CallEnd::Left),
    /// `left`), whatever the try came to. Only a refusal is an error, and
    /// leaves the line as it is.
    pub async fn leave(&self) -> SocialResult<()> {
        let (conn, call) = {
            let shared = self.lock();
            match &shared.phase {
                Phase::Over => return Ok(()),
                Phase::Reconnecting => {
                    self.line.stop.send_replace(Stop::Leave);
                    return Ok(());
                }
                Phase::Live(conn) => (conn.clone(), shared.model.call.id.clone()),
            }
        };
        match conn.request(Command::CallLeave(CallRef { call })).await {
            Ok(_) => {
                self.line.stop.send_replace(Stop::Left);
                Ok(())
            }
            Err(error @ RequestError::Rejected(_)) => Err(socket_error(&self.line.host, error)),
            Err(_) => {
                self.line.stop.send_replace(Stop::Leave);
                Ok(())
            }
        }
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.line
            .shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// The line's connection, while it is in the call.
fn live(shared: &Shared) -> SocialResult<Connection> {
    match &shared.phase {
        Phase::Live(conn) => Ok(conn.clone()),
        Phase::Reconnecting => Err(SocialError::CallReconnecting),
        Phase::Over => Err(SocialError::CallOver),
    }
}

/// What happens in a call, in order, until [`CallNews::Ended`].
pub struct CallEvents {
    news: mpsc::UnboundedReceiver<CallNews>,
}

impl CallEvents {
    /// The next news; `None` once the participation is over and all of it
    /// was read.
    pub async fn recv(&mut self) -> Option<CallNews> {
        self.news.recv().await
    }

    /// The next news if there is one now.
    pub fn try_recv(&mut self) -> Option<CallNews> {
        self.news.try_recv().ok()
    }
}
