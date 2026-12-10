//! The call REST routes (§9.2, §9.6): the snapshot reads and the channel
//! call's moderation. A fake that hosts no calls answers each `404`, as a
//! provider serving none of them would.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::routing::{get, patch, post};
use axum::{Extension, Router};
use ofscp_core::wire::{CallSnapshot, ChannelType};
use ofscp_core::{Actor, LocalId};
use percent_encoding::percent_decode_str;

use super::{CallHosting, moderate};
use crate::http::RequestBody;
use crate::http::respond::{Caller, Reply, body, no_content, ok};
use crate::inner::Inner;
use crate::ops::dms::parse_dm;
use crate::problem::{Outcome, Problem};

pub(crate) fn routes() -> Router<Arc<Inner>> {
    let channel = "/api/groups/{group}/channels/{channel}/call";
    Router::new()
        .route(channel, get(channel_call))
        .route(&format!("{channel}/end"), post(end))
        .route(
            &format!("{channel}/participants/{{user}}"),
            patch(set_flags).delete(remove),
        )
        .route(
            &format!("{channel}/participants/{{user}}/move"),
            post(move_to),
        )
        .route("/api/dms/{dm}/call", get(direct_call))
}

/// How calls are hosted; `404` when they are not.
fn hosting(inner: &Inner) -> Outcome<CallHosting> {
    inner
        .settings()
        .calls
        .ok_or_else(|| Problem::not_found("this provider hosts no calls"))
}

fn id(raw: &str) -> Outcome<LocalId> {
    LocalId::new(raw).map_err(|_| Problem::not_found("no such object"))
}

/// A `{userRef}` (§2.2): an actor, or a handle of this provider.
fn user_ref(inner: &Inner, raw: &str) -> Outcome<Actor> {
    let decoded = percent_decode_str(raw).decode_utf8_lossy();
    let parsed = if decoded.contains('@') {
        Actor::canonicalize(&decoded)
    } else {
        Actor::new(&decoded, inner.authority.clone())
    };
    parsed.map_err(|_| Problem::not_found("not a participant of this call"))
}

/// `GET …/channels/{channelId}/call`: the call, or `{"state":"inactive"}`.
/// An anonymous-reader route (§4.5).
async fn channel_call(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path((g, c)): Path<(String, String)>,
) -> Reply {
    hosting(&inner)?;
    let (group, channel) = (id(&g)?, id(&c)?);
    let state = inner.state.lock().unwrap();
    let (_, rec) = state
        .channel(&group, &channel)
        .filter(|(g, c)| {
            c.channel.kind == ChannelType::Call && g.can_read(&c.channel, caller.viewer())
        })
        .ok_or_else(|| Problem::not_found("no such call channel"))?;
    let snapshot = match &rec.going {
        Some(call) => CallSnapshot::Call(Box::new(call.clone())),
        None => CallSnapshot::Inactive,
    };
    ok(&snapshot)
}

/// `GET /api/dms/{dmId}/call`: its two parties only (§9.7).
async fn direct_call(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path(raw): Path<String>,
) -> Reply {
    hosting(&inner)?;
    let actor = caller.signed()?;
    let dm = parse_dm(&raw)?;
    let state = inner.state.lock().unwrap();
    let call = state
        .calls
        .direct
        .get(&dm)
        .filter(|d| d.caller == *actor || d.callee == *actor)
        .map(|d| d.call.clone())
        .ok_or_else(|| Problem::not_found("no call in that conversation"))?;
    ok(&call)
}

async fn set_flags(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path((g, c, u)): Path<(String, String, String)>,
    Extension(RequestBody(bytes)): Extension<RequestBody>,
) -> Reply {
    hosting(&inner)?;
    let actor = caller.signed()?;
    let (group, channel, user) = (id(&g)?, id(&c)?, user_ref(&inner, &u)?);
    let change = body(&bytes)?;
    ok(&moderate::set_flags(
        &inner, actor, &group, &channel, &user, change,
    )?)
}

async fn remove(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path((g, c, u)): Path<(String, String, String)>,
) -> Reply {
    hosting(&inner)?;
    let actor = caller.signed()?;
    let (group, channel, user) = (id(&g)?, id(&c)?, user_ref(&inner, &u)?);
    moderate::remove(&inner, actor, &group, &channel, &user)?;
    no_content()
}

async fn move_to(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path((g, c, u)): Path<(String, String, String)>,
    Extension(RequestBody(bytes)): Extension<RequestBody>,
) -> Reply {
    let hosted = hosting(&inner)?;
    let actor = caller.signed()?;
    let (group, channel, user) = (id(&g)?, id(&c)?, user_ref(&inner, &u)?);
    let to = body(&bytes)?;
    let moved = moderate::move_to(&inner, &hosted, actor, &group, &channel, &user, to)?;
    ok(&moved)
}

async fn end(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path((g, c)): Path<(String, String)>,
) -> Reply {
    hosting(&inner)?;
    let actor = caller.signed()?;
    let (group, channel) = (id(&g)?, id(&c)?);
    moderate::end(&inner, actor, &group, &channel)?;
    no_content()
}
