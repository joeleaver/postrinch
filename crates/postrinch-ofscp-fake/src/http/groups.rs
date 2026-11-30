//! Groups, channels and membership (§5.5, §5.7). Groups and channels are
//! seeded by the test (`FakeProvider::create_group`…), not created over
//! REST.

use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Extension, Router};
use bytes::Bytes;
use ofscp_core::wire::{
    Channel, ChannelsResponse, GroupPointer, JoinPolicy, JoinRequest, JoinRequestState, Member,
    Membership,
};
use ofscp_core::ws::{Event, Unsubscribed};
use ofscp_core::{Actor, LocalId};

use super::me::{group_uri, groups_updated};
use super::respond::{Caller, Reply, body, json, no_content, ok, page_query};
use crate::inner::Inner;
use crate::ops::paging::{self, Key};
use crate::problem::{Outcome, Problem};
use crate::state::State as Store;
use crate::state::groups::{GroupRec, OWNER};

pub(super) fn routes() -> Router<Arc<Inner>> {
    Router::new()
        .route("/api/groups/{group}", get(group))
        .route("/api/groups/{group}/channels", get(channels))
        .route("/api/groups/{group}/channels/{channel}", get(channel))
        .route("/api/groups/{group}/members", get(members))
        .route("/api/groups/{group}/join", post(join))
        .route("/api/groups/{group}/leave", post(leave))
}

pub(crate) fn id(raw: &str) -> Outcome<LocalId> {
    LocalId::new(raw).map_err(|_| Problem::not_found("no such object"))
}

/// Group `group`, if `viewer` may read it: `404` when there is none, and
/// `403` when its tier keeps the viewer out (§5.5, §11.3 condition 1).
fn viewable<'s>(
    state: &'s Store,
    group: &LocalId,
    viewer: Option<&Actor>,
) -> Outcome<&'s GroupRec> {
    let g = state
        .groups
        .get(group)
        .ok_or_else(|| Problem::not_found("no such group"))?;
    if !g.can_view(viewer) {
        return Err(Problem::forbidden("this group is for its members"));
    }
    Ok(g)
}

async fn group(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path(raw): Path<String>,
) -> Reply {
    let gid = id(&raw)?;
    let omit = inner.faults.lock().unwrap().omit_membership;
    let state = inner.state.lock().unwrap();
    let g = viewable(&state, &gid, caller.viewer())?;
    let mut group = g.group.clone();
    group.membership = caller
        .viewer()
        .filter(|_| !omit)
        .and_then(|a| g.members.get(a))
        .map(|m| Membership {
            role: m.role.clone(),
            joined_at: m.joined_at,
            display_name_override: m.display_name_override.clone(),
        });
    ok(&group)
}

/// The channels of `group` that `viewer` can read.
pub(crate) fn readable_channels(
    state: &Store,
    group: &LocalId,
    viewer: Option<&Actor>,
) -> Vec<Channel> {
    let Some(g) = state.groups.get(group) else {
        return Vec::new();
    };
    state
        .channels
        .values()
        .filter(|c| c.channel.group_id == *group && g.can_read(&c.channel, viewer))
        .map(|c| c.channel.clone())
        .collect()
}

async fn channels(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path(raw): Path<String>,
) -> Reply {
    let gid = id(&raw)?;
    let state = inner.state.lock().unwrap();
    viewable(&state, &gid, caller.viewer())?;
    ok(&ChannelsResponse {
        items: readable_channels(&state, &gid, caller.viewer()),
    })
}

async fn channel(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path((g, c)): Path<(String, String)>,
) -> Reply {
    let (gid, cid) = (id(&g)?, id(&c)?);
    let state = inner.state.lock().unwrap();
    let found = readable_channels(&state, &gid, caller.viewer())
        .into_iter()
        .find(|ch| ch.id == cid);
    found.map_or_else(|| Err(Problem::not_found("no such channel")), |ch| ok(&ch))
}

async fn members(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path(raw): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> Reply {
    let gid = id(&raw)?;
    let state = inner.state.lock().unwrap();
    let g = viewable(&state, &gid, caller.viewer())?;
    ok(&paging::page(
        g.members.values().cloned(),
        &page_query(&params, 50),
        &format!("mem-{}", gid.as_str()),
        |m: &Member| Key::time(m.joined_at, m.user.to_string()),
    )?)
}

/// A join's body (§5.7, as re-ofscp#43 settled it): none, or an object
/// whose `message`, if it has one, is a string. A `null` message is not
/// one.
fn join_message(bytes: &Bytes) -> Outcome<Option<String>> {
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok(None);
    }
    let serde_json::Value::Object(fields) = body(bytes)? else {
        return Err(Problem::bad_request("the body is an object"));
    };
    match fields.get("message") {
        None => Ok(None),
        Some(serde_json::Value::String(message)) => Ok(Some(message.clone())),
        Some(_) => Err(Problem::bad_request("`message` is a string")),
    }
}

async fn join(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path(raw): Path<String>,
    bytes: Bytes,
) -> Reply {
    let actor = caller.signed()?.clone();
    let gid = id(&raw)?;
    let message = join_message(&bytes)?;
    let now = inner.now();
    let mut state = inner.state.lock().unwrap();
    let request_id = state.ids.next("jrq_");
    let g = state
        .groups
        .get_mut(&gid)
        .ok_or_else(|| Problem::not_found("no such group"))?;
    if let Some(m) = g.members.get(&actor) {
        return ok(m);
    }
    if inner.faults.lock().unwrap().refuse_joins {
        return Err(Problem::forbidden(
            "fault: joins are refused (refuse_joins)",
        ));
    }
    // Whether the caller may read the group does not matter: a `private`
    // one takes members by invite, any other as its `joinPolicy` says (§11).
    match g.effective_policy() {
        JoinPolicy::Open => {}
        JoinPolicy::Request => {
            // One pending request per person: asking again answers it,
            // unchanged (§5.7).
            let pending = g
                .requests
                .iter()
                .find(|r| r.user == actor && r.state == JoinRequestState::Pending);
            if let Some(request) = pending {
                return Ok(json(StatusCode::ACCEPTED, request));
            }
            let request = JoinRequest {
                id: request_id,
                group_id: gid.clone(),
                user: actor.clone(),
                state: JoinRequestState::Pending,
                message,
                requested_at: now,
            };
            g.requests.push(request.clone());
            return Ok(json(StatusCode::ACCEPTED, &request));
        }
        _ => return Err(Problem::forbidden("joining this group needs an invite")),
    }
    let member = admit(&inner, &mut state, &gid, &actor, "member");
    drop(state);
    announce_member(&inner, &gid, &member);
    Ok(json(StatusCode::CREATED, &member))
}

/// Make `actor` a member of `group` with `role`. The group exists. Once
/// the state's lock is let go, [`announce_member`] tells the actor's
/// devices.
pub(crate) fn admit(
    inner: &Inner,
    state: &mut Store,
    group: &LocalId,
    actor: &Actor,
    role: &str,
) -> Member {
    let g = state.groups.get_mut(group).expect("the group exists");
    let member = Member {
        user: actor.clone(),
        role: role.to_owned(),
        display_name_override: None,
        joined_at: inner.now(),
    };
    g.members.insert(actor.clone(), member.clone());
    member
}

/// Tell a local member's devices their group list changed (§5.7 *My
/// groups*); a remote member's home learns of it from their client.
pub(crate) fn announce_member(inner: &Inner, group: &LocalId, member: &Member) {
    if member.user.is_local_to(&inner.authority) {
        let entry = GroupPointer {
            group: group_uri(inner, group),
            role: Some(member.role.clone()),
            updated_at: member.joined_at,
        };
        groups_updated(inner, &member.user, vec![entry], Vec::new());
    }
}

async fn leave(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path(raw): Path<String>,
) -> Reply {
    let actor = caller.signed()?.clone();
    let gid = id(&raw)?;
    let mut state = inner.state.lock().unwrap();
    let before = readable_channels(&state, &gid, Some(&actor));
    let g = state
        .groups
        .get_mut(&gid)
        .filter(|g| g.is_member(Some(&actor)))
        .ok_or_else(|| Problem::not_found("not a member of that group"))?;
    if g.role_of(Some(&actor)).is_some_and(|r| r == OWNER) {
        return Err(Problem::conflict(
            "the owner must transfer ownership before leaving",
        ));
    }
    g.members.remove(&actor);
    let after = readable_channels(&state, &gid, Some(&actor));
    drop(state);
    lost_access(&inner, &actor, &before, &after);
    if actor.is_local_to(&inner.authority) {
        groups_updated(&inner, &actor, Vec::new(), vec![group_uri(&inner, &gid)]);
    }
    no_content()
}

/// End the subscriptions to channels `actor` could read before and no
/// longer can (§7.1 *Losing access*).
pub(crate) fn lost_access(inner: &Inner, actor: &Actor, before: &[Channel], after: &[Channel]) {
    for c in before
        .iter()
        .filter(|c| !after.iter().any(|a| a.id == c.id))
    {
        let notice = Event::Unsubscribed(Unsubscribed {
            channels: vec![c.id.clone()],
            reason: Some("access_revoked".to_owned()),
        });
        inner.hub.revoke_access(actor, c.id.as_str(), &notice);
    }
}
