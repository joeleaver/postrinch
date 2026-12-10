//! What the hosted-call tests share: a fake that hosts calls quickly
//! (short grace and ring), call commands from JSON, and waits for the
//! event a test is after.

use std::time::Duration;

use ofscp_core::wire::{CallSession, SessionId};
use ofscp_core::ws::{
    CallParticipantEvent, Command, Envelope, Event, ParticipantChange, ParticipantLeftReason,
    WsError,
};
use ofscp_core::{Actor, LocalId};
use postrinch_ofscp_fake::{CallHosting, FakeProvider};
use serde_json::{Value, json};

use crate::common::{User, Ws, user};

/// The grace a dropped participation has here.
pub const GRACE: Duration = Duration::from_millis(400);

/// A mesh host with a short grace and a one-second ring.
pub fn quick(hosting: CallHosting) -> CallHosting {
    CallHosting {
        grace: GRACE,
        ring_seconds: 1,
        ..hosting
    }
}

/// A fake hosting calls as `hosting` says, with users ann (the group's
/// owner) and bob (a member), a group and two call channels.
pub struct Room {
    pub p: FakeProvider,
    pub ann: User,
    pub bob: User,
    pub group: LocalId,
    pub voice: LocalId,
    pub lounge: LocalId,
}

pub async fn room(hosting: CallHosting) -> Room {
    let p = FakeProvider::start().await.unwrap();
    p.host_calls(quick(hosting));
    let ann = user(&p, "ann");
    let bob = user(&p, "bob");
    let group = p.create_group(&ann.actor, "Team");
    p.add_member(&group, &bob.actor, "member");
    let voice = p.create_call_channel(&group, "voice");
    let lounge = p.create_call_channel(&group, "lounge");
    Room {
        p,
        ann,
        bob,
        group,
        voice,
        lounge,
    }
}

/// A command from its type and JSON `data`.
pub fn cmd(kind: &str, data: Value) -> Command {
    let text = json!({"id": "x", "type": kind, "data": data}).to_string();
    Envelope::<Command>::decode(&text).unwrap().body
}

pub fn join(group: &LocalId, channel: &LocalId) -> Command {
    cmd("call.join", json!({"groupId": group, "channelId": channel}))
}

/// The first event `pick` takes, skipping the others.
pub async fn until<T>(ws: &mut Ws, mut pick: impl FnMut(Event) -> Option<T>) -> T {
    loop {
        if let Some(t) = pick(ws.event().await.body) {
            return t;
        }
    }
}

/// The answer to command `id`: its acknowledgement, or its error.
pub async fn answer(ws: &mut Ws, id: &str) -> Result<Event, Box<WsError>> {
    loop {
        let e = ws.event().await;
        if e.correlation_id.as_deref() == Some(id) {
            return match e.body {
                Event::Error(err) => Err(Box::new(err)),
                other => Ok(other),
            };
        }
    }
}

/// Send `command` and take its answer.
pub async fn ask(ws: &mut Ws, command: Command) -> Result<Event, Box<WsError>> {
    let id = ws.send(command).await;
    answer(ws, &id).await
}

/// Join with `command`; the call session.
pub async fn joined(ws: &mut Ws, command: Command) -> CallSession {
    match ask(ws, command).await {
        Ok(Event::CallJoined(s)) => s,
        other => panic!("expected call.joined, got {other:?}"),
    }
}

/// The error code `command` is refused with.
pub async fn refused(ws: &mut Ws, command: Command) -> (String, u16) {
    match ask(ws, command).await {
        Err(e) => (e.code.as_str().to_owned(), e.status),
        Ok(other) => panic!("expected a refusal, got {other:?}"),
    }
}

/// The next `call.participant` with `change`.
pub async fn participant(ws: &mut Ws, change: ParticipantChange) -> CallParticipantEvent {
    until(ws, |e| match e {
        Event::CallParticipant(p) if p.state == change => Some(p),
        _ => None,
    })
    .await
}

/// The next `left`, with its reason.
pub async fn left(ws: &mut Ws) -> (SessionId, ParticipantLeftReason) {
    let p = participant(ws, ParticipantChange::Left).await;
    (
        p.participant.session,
        p.reason.expect("a left has a reason"),
    )
}

/// The session of `who` in `session`'s call snapshot.
pub fn session_of(session: &CallSession, who: &Actor) -> SessionId {
    session
        .call
        .participants
        .iter()
        .find(|p| p.user == *who)
        .map(|p| p.session.clone())
        .expect("in the call")
}
