//! Channel history, posts, edits, deletes and reactions over REST (§7.1,
//! §7.2). A post here follows the same order of checks and idempotency as
//! the WebSocket's `message.create`.

use std::sync::Arc;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{get, put};
use axum::{Extension, Router};
use ofscp_core::LocalId;
use ofscp_core::wire::{
    MessageCreate, MessageUpdate, Page, Paged, ReactionPut, ReferenceKind, TimelineItem,
};

use super::RequestBody;
use super::groups::id;
use super::params::Params;
use super::respond::{Caller, Reply, body, json, no_content, ok, optional_body};
use crate::inner::Inner;
use crate::ops::Made;
use crate::ops::messages::{self, check_readable};
use crate::ops::paging::{self, Key};
use crate::problem::{Outcome, Problem};
use crate::state::timeline::{PageQuery, Stored};

const MESSAGE: &str = "/api/groups/{group}/channels/{channel}/messages/{message}";

pub(super) fn routes() -> Router<Arc<Inner>> {
    Router::new()
        .route(
            "/api/groups/{group}/channels/{channel}/messages",
            get(history).post(post),
        )
        .route(MESSAGE, axum::routing::patch(edit).delete(remove))
        .route(&format!("{MESSAGE}/replies"), get(replies))
        .route(&format!("{MESSAGE}/reactions"), get(reactions))
        .route(
            &format!("{MESSAGE}/reactions/{{key}}"),
            put(react).delete(unreact),
        )
}

type Ids3 = (String, String, String);
type Ids4 = (String, String, String, String);

/// A page of a channel's messages that `keep` selects, as `TimelineItem`s.
fn timeline_page(
    inner: &Inner,
    caller: &Caller,
    group: &str,
    channel: &str,
    query: &PageQuery,
    keep: impl Fn(&Stored) -> bool,
) -> Reply {
    ok(&timeline_items(inner, caller, group, channel, query, keep)?)
}

fn timeline_items(
    inner: &Inner,
    caller: &Caller,
    group: &str,
    channel: &str,
    query: &PageQuery,
    keep: impl Fn(&Stored) -> bool,
) -> Outcome<Paged<TimelineItem>> {
    let (gid, cid) = (id(group)?, id(channel)?);
    let mut state = inner.state.lock().unwrap();
    check_readable(&mut state, &gid, &cid, caller.viewer())?;
    let c = state.channels.get(&cid).expect("checked readable");
    let mut page = c.timeline.page(query, keep)?;
    let left_out = inner.faults.lock().unwrap().leave_out_newest;
    c.timeline.leave_out_newest(&mut page, left_out);
    Ok(Paged {
        items: page
            .items
            .into_iter()
            .map(|m| TimelineItem::Message(Box::new(m)))
            .collect(),
        page: page.page,
    })
}

async fn history(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path((g, c)): Path<(String, String)>,
    params: Params,
) -> Reply {
    let query = params.page(50)?;
    let endless = inner.faults.lock().unwrap().endless_pages;
    let Some(cursors) = endless else {
        return timeline_page(&inner, &caller, &g, &c, &query, |_| true);
    };
    // Pages without end (`Faults::endless_pages`), past the newest.
    let round = |n: usize| Some(format!("round-{}", n.checked_rem(cursors).unwrap_or(0)));
    let Some(cursor) = &query.cursor else {
        let mut newest = timeline_items(&inner, &caller, &g, &c, &query, |_| true)?;
        newest.page.next_cursor = round(0);
        return ok(&newest);
    };
    let at = cursor
        .strip_prefix("round-")
        .and_then(|n| n.parse::<usize>().ok());
    let at = at.ok_or_else(|| Problem::bad_request("the cursor is not from this timeline"))?;
    let (gid, cid) = (id(&g)?, id(&c)?);
    check_readable(
        &mut inner.state.lock().unwrap(),
        &gid,
        &cid,
        caller.viewer(),
    )?;
    ok(&Paged::<TimelineItem> {
        items: Vec::new(),
        page: Page {
            next_cursor: round(at.wrapping_add(1)),
            prev_cursor: None,
        },
    })
}

/// `POST …/messages` (§7.1 *Sending messages*): `201` with a new
/// message, `200` with the one an earlier send of its `clientMessageId`
/// made.
async fn post(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Extension(RequestBody(bytes)): Extension<RequestBody>,
    Path((g, c)): Path<(String, String)>,
) -> Reply {
    let author = caller.signed()?.clone();
    let create: MessageCreate = body(&bytes)?;
    match messages::create(&inner, &author, &id(&g)?, &id(&c)?, create, None)? {
        Made::New(m) => Ok(json(StatusCode::CREATED, &m)),
        Made::Existing(m) => ok(&m),
    }
}

async fn replies(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path((g, c, m)): Path<Ids3>,
    params: Params,
) -> Reply {
    let parent = id(&m)?;
    {
        let (gid, cid) = (id(&g)?, id(&c)?);
        let mut state = inner.state.lock().unwrap();
        check_readable(&mut state, &gid, &cid, caller.viewer())?;
        if state
            .channels
            .get(&cid)
            .and_then(|c| c.timeline.get(&parent))
            .is_none()
        {
            return Err(Problem::not_found("no such message"));
        }
    }
    let is_reply = move |s: &Stored| {
        s.message
            .reference
            .as_ref()
            .is_some_and(|r| r.kind == ReferenceKind::Reply && r.id == parent)
    };
    timeline_page(&inner, &caller, &g, &c, &params.page(50)?, is_reply)
}

async fn edit(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Extension(RequestBody(bytes)): Extension<RequestBody>,
    Path((g, c, m)): Path<Ids3>,
) -> Reply {
    let actor = caller.signed()?.clone();
    let update: MessageUpdate = body(&bytes)?;
    ok(&messages::update(
        &inner,
        &actor,
        &id(&g)?,
        &id(&c)?,
        &id(&m)?,
        update,
        None,
    )?)
}

async fn remove(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path((g, c, m)): Path<Ids3>,
) -> Reply {
    let actor = caller.signed()?.clone();
    messages::delete(&inner, &actor, &id(&g)?, &id(&c)?, &id(&m)?, None)?;
    no_content()
}

async fn reactions(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path((g, c, m)): Path<Ids3>,
    params: Params,
) -> Reply {
    let (gid, cid, mid) = (id(&g)?, id(&c)?, id(&m)?);
    let mut state = inner.state.lock().unwrap();
    check_readable(&mut state, &gid, &cid, caller.viewer())?;
    let stored = state
        .channels
        .get(&cid)
        .and_then(|c| c.timeline.get(&mid))
        .ok_or_else(|| Problem::not_found("no such message"))?;
    let tag = format!("rct-{}", mid.as_str());
    ok(&paging::page(
        stored.reactions.iter().cloned(),
        &params.page(50)?,
        &tag,
        |r| Key::made(&r.id),
    )?)
}

async fn react(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Extension(RequestBody(bytes)): Extension<RequestBody>,
    Path((g, c, m, key)): Path<Ids4>,
) -> Reply {
    let actor = caller.signed()?.clone();
    let looks: ReactionPut = optional_body(&bytes)?;
    let (gid, cid, mid): (LocalId, LocalId, LocalId) = (id(&g)?, id(&c)?, id(&m)?);
    match messages::react(
        &inner,
        &actor,
        &gid,
        &cid,
        &mid,
        messages::NewReaction {
            key: &key,
            unicode: looks.unicode,
            image: looks.image,
        },
        None,
    )? {
        Made::New(r) => Ok(json(StatusCode::CREATED, &r)),
        Made::Existing(r) => ok(&r),
    }
}

async fn unreact(
    State(inner): State<Arc<Inner>>,
    Extension(caller): Extension<Caller>,
    Path((g, c, m, key)): Path<Ids4>,
) -> Reply {
    let actor = caller.signed()?.clone();
    messages::unreact(&inner, &actor, &id(&g)?, &id(&c)?, &id(&m)?, &key, None)?;
    no_content()
}
