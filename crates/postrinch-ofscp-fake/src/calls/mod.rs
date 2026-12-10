//! Calls (§9).
//!
//! By default the fake is like a provider that hosts none: it does not
//! advertise `capabilities.calls`, answers every call command as an
//! unsupported standard command (`bad_request`), and serves none of the
//! call REST routes (§9.1). A test may still seed a call channel's call
//! ([`seeded`]), which its subscribers are told of as §9.8 says.
//!
//! [`FakeProvider::host_calls`] makes it a host, as the spec has one:
//!
//! - discovery advertises the topology chosen, with its caps, and direct
//!   calls with their `ringSeconds` when switched on (§9.1);
//! - `call.join` starts or joins a channel's call, or rings or answers a
//!   direct call, in the order of checks §9.3 gives, one call per actor;
//!   `resume` rebinds a participation that is suspended or still bound
//!   ([`join`]);
//! - `call.signal` is relayed to the one connection of the session named,
//!   with `from` and `fromUser` (a test may watch or hold these,
//!   [`FakeProvider::mesh_signals`], [`FakeProvider::hold_mesh_signals`]),
//!   or, in `sfu`, handed to the test's
//!   forwarding unit ([`FakeProvider::sfu_inbox`]), which answers with
//!   [`FakeProvider::signal_from_sfu`] ([`commands`]);
//! - `call.update`, `call.leave` and `call.decline`, with the video cap
//!   (§9.5) and the ends of §9.3 and §9.7 ([`commands`], [`direct`]);
//! - a connection that ends suspends its participations, ended
//!   `disconnected` after the grace ([`suspend`]);
//! - the snapshot reads and moderation routes of §9.2 and §9.6
//!   ([`routes`], [`moderate`]).
//!
//! Every change is told as §9.8 says ([`book`]). The fake keeps no
//! blocking or DM consent (§6.8, §6.9), so a ring is never refused for
//! them, and it rate-limits nothing (§9.9).

pub(crate) mod book;
mod commands;
mod direct;
mod enter;
mod join;
mod moderate;
mod relay;
pub(crate) mod routes;
mod seeded;
mod suspend;

use std::time::Duration;

use ofscp_core::wire::{
    CallLimits, CallTopology, CallsCapabilities, IceServer, IceUrls, SessionId, SfuCaps, Signal,
    SignalPeer, TopologyCaps,
};
use ofscp_core::ws::{CallSignalEvent, Event};
use ofscp_core::{Actor, LocalId};
use tokio::sync::mpsc;

pub(crate) use commands::handle;
pub(crate) use direct::ring_on_authenticate;
pub use relay::MeshSignal;
pub(crate) use relay::Relay;
pub(crate) use suspend::disconnected;

use crate::provider::FakeProvider;
use crate::ws::hub::Outgoing;
use book::call_at;

/// How a fake hosts calls ([`FakeProvider::host_calls`]).
#[derive(Debug, Clone)]
pub struct CallHosting {
    /// The one topology the host gives every call, and advertises (§9.4).
    pub topology: CallTopology,
    /// That topology's caps (§9.1): `maxParticipants` and
    /// `maxVideoTracks`.
    pub limits: CallLimits,
    /// `sfu.simulcast`, for an `sfu` host.
    pub simulcast: bool,
    /// Whether direct calls are hosted (`directCalls`, §9.7).
    pub direct_calls: bool,
    /// `ringSeconds`: how long a direct call rings before it is missed.
    pub ring_seconds: u32,
    /// How long a participation whose connection ended stays suspended
    /// before it ends `disconnected` (§9.3: at most 30 s).
    pub grace: Duration,
    /// The `iceServers` every call session carries (§9.4).
    pub ice_servers: Vec<IceServer>,
}

impl CallHosting {
    /// A mesh host, at the caps §9.1 recommends at most (8 participants,
    /// 4 video tracks), with direct calls ringing 45 s and a 15 s grace.
    pub fn mesh() -> Self {
        Self {
            topology: CallTopology::Mesh,
            limits: CallLimits {
                max_participants: 8,
                max_video_tracks: 4,
            },
            simulcast: false,
            direct_calls: true,
            ring_seconds: 45,
            grace: Duration::from_secs(15),
            ice_servers: ice_servers(),
        }
    }

    /// An `sfu` host: 50 participants, 25 video tracks, simulcast.
    pub fn sfu() -> Self {
        Self {
            topology: CallTopology::Sfu,
            limits: CallLimits {
                max_participants: 50,
                max_video_tracks: 25,
            },
            simulcast: true,
            ..Self::mesh()
        }
    }

    /// What discovery advertises (§9.1).
    pub(crate) fn capabilities(&self) -> CallsCapabilities {
        let caps = TopologyCaps {
            max_participants: self.limits.max_participants,
            max_video_tracks: self.limits.max_video_tracks,
        };
        let sfu = SfuCaps {
            max_participants: self.limits.max_participants,
            max_video_tracks: self.limits.max_video_tracks,
            simulcast: Some(self.simulcast),
        };
        let mesh = self.topology == CallTopology::Mesh;
        CallsCapabilities {
            mesh: mesh.then_some(caps),
            sfu: (!mesh).then_some(sfu),
            direct_calls: Some(self.direct_calls),
            ring_seconds: self.direct_calls.then_some(self.ring_seconds),
        }
    }
}

/// A STUN server, and a TURN server whose credential is a secret (§9.4).
fn ice_servers() -> Vec<IceServer> {
    vec![
        IceServer {
            urls: IceUrls::One("stun:stun.fake.test:3478".to_owned()),
            username: None,
            credential: None,
        },
        IceServer {
            urls: IceUrls::Many(vec![
                "turn:turn.fake.test:3478?transport=udp".to_owned(),
                "turns:turn.fake.test:443?transport=tcp".to_owned(),
            ]),
            username: Some("fake-turn-user".to_owned()),
            credential: Some("fake-turn-secret".to_owned()),
        },
    ]
}

/// A signal a participant of an `sfu` call sent to `"sfu"` (§9.4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SfuSignal {
    /// The call.
    pub call: LocalId,
    /// The sender's session.
    pub from: SessionId,
    /// Who sent it.
    pub from_user: Actor,
    /// What it carries.
    pub signal: Signal,
}

impl FakeProvider {
    /// Host calls as `hosting` says, from now on.
    pub fn host_calls(&self, hosting: CallHosting) {
        self.inner.settings.lock().unwrap().calls = Some(hosting);
    }

    /// The forwarding unit's inbox: every signal sent to `"sfu"` from now
    /// on, until the next call. Before one is taken, such signals are
    /// dropped, as a unit that is not answering would.
    pub fn sfu_inbox(&self) -> mpsc::UnboundedReceiver<SfuSignal> {
        let (tx, rx) = mpsc::unbounded_channel();
        *self.inner.sfu.lock().unwrap() = Some(tx);
        rx
    }

    /// Send `signal` from the forwarding unit to `to`, of the `sfu` call
    /// `call`, with `from: "sfu"` (§9.4). Whether it was delivered: not to
    /// a session that is not in that call, or is suspended.
    pub fn signal_from_sfu(&self, call: &LocalId, to: &SessionId, signal: Signal) -> bool {
        let state = self.inner.state.lock().unwrap();
        let Some(place) = book::place_of(&state, call) else {
            return false;
        };
        let in_sfu = call_at(&state, &place).is_some_and(|c| {
            c.topology == CallTopology::Sfu && c.participants.iter().any(|p| &p.session == to)
        });
        let conn = state.calls.seats.get(to).and_then(|s| s.conn);
        let (true, Some(conn)) = (in_sfu, conn) else {
            return false;
        };
        let event = Event::CallSignal(CallSignalEvent {
            call: call.clone(),
            from: SignalPeer::Sfu,
            from_user: None,
            signal,
        });
        self.inner.hub.send(conn, Outgoing::event(event, None));
        true
    }

    /// The sessions of `call` and who each is, in `joinedAt` order; empty
    /// when it is not going.
    pub fn call_sessions(&self, call: &LocalId) -> Vec<(SessionId, Actor)> {
        let state = self.inner.state.lock().unwrap();
        book::place_of(&state, call)
            .and_then(|place| call_at(&state, &place).cloned())
            .map(|c| {
                c.participants
                    .into_iter()
                    .map(|p| (p.session, p.user))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Close, with `code`, the one connection `session` is bound to, as
    /// that device's network failing would: its other sockets, and every
    /// other device's, stay open. Whether `session` was bound to one.
    pub fn close_call_connection(&self, session: &SessionId, code: u16) -> bool {
        let state = self.inner.state.lock().unwrap();
        let Some(conn) = state.calls.seats.get(session).and_then(|s| s.conn) else {
            return false;
        };
        self.inner.hub.send(conn, Outgoing::Close(code));
        true
    }

    /// Whether `session` is suspended: in a call, bound to no connection
    /// (§9.3).
    pub fn is_suspended(&self, session: &SessionId) -> bool {
        let state = self.inner.state.lock().unwrap();
        state
            .calls
            .seats
            .get(session)
            .is_some_and(|s| s.conn.is_none())
    }
}
