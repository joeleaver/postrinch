//! A place's backfill over REST (§7.2): what a resume could not replay
//! (`truncated`), or everything since the newest page for a place that
//! had no cursor.
//!
//! It reads pages newest first until it reaches a message already kept,
//! so the place has no gap: everything from the newest message back to
//! what was here is kept, and history older than that is left to
//! scrolling. A place with nothing kept gets its newest page, as on the
//! first sync. The place resumes from the newest message afterwards.
//!
//! Nothing is kept until the walk has got there, and then the oldest page
//! first. Kept as it went, what a walk that failed part-way had kept would
//! be taken by the next try for what was here before, and the rest of the
//! gap never read. Scrolling back ([`crate::history`]) starts below what
//! was here, so a gap is never part of it.

use std::collections::HashSet;
use std::sync::Arc;

use postrinch_ofscp::http::{Client, Direction, PageRequest};
use postrinch_ofscp::ofscp_core::Authority;
use postrinch_ofscp::ofscp_core::wire::MessagesPage;
use postrinch_store::social_account_key;

use super::apply;
use super::session::Context;
use super::subscribe::Scope;
use super::{LiveEvent, MessageChange};
use crate::SocialResult;
use crate::refused;
use crate::sync::message::{Held, Kept, Reader, held_by, keep};
use crate::uris::parse_dm_message_url;

/// Backfill `scope`; how many messages were new.
pub(crate) async fn backfill(cx: &Context, scope: &Scope) -> SocialResult<usize> {
    let (account, place) = (cx.actor(), scope.place().to_owned());
    let found = cx
        .social
        .blocking(move |store| {
            let Some(kept) = store.social_place(&account, &place)? else {
                return Ok(None);
            };
            let ids: HashSet<String> = store
                .social_place_message_ids(&account, &place)?
                .into_iter()
                .map(|(_, id)| id)
                .collect();
            Ok(Some((kept, ids)))
        })
        .await?;
    let Some((kept, mut had)) = found else {
        return Ok(0);
    };
    // Only this provider's messages tell where its pages reach: in a
    // conversation the other provider's are another set (§7.4), and
    // walking back to one of those would never end.
    let host = reader_host(cx, scope);
    had.retain(|id| held_at(&host, id) == cx.authority);
    let client = cx.client();
    let me = social_account_key(&cx.actor());
    let mut walk = Walk {
        marker: kept.read_marker.clone(),
        passed_marker: false,
    };
    let mut request = PageRequest::newest();
    let (mut live, mut first_older, mut reached_start) = (None, None, false);
    let mut first = true;
    let mut pages = Vec::new();
    loop {
        // Out of reach, wherever the walk got to: the gap stays open.
        let Some(page) = fetch(cx, &client, scope, &request).await? else {
            return Ok(0);
        };
        let next = page.page.next_cursor.clone();
        if first {
            live = page.page.prev_cursor.clone();
            first_older = next.clone();
        }
        let held = held_by(&cx.authority, page.items);
        let unread = walk.unread(&held, &me);
        let reader = Reader {
            account: cx.identity.actor(),
            place: scope.place(),
            host: &host,
        };
        let kept_page: Vec<Kept> = held
            .iter()
            .zip(unread)
            .map(|(h, unread)| keep(&reader, h, unread))
            .collect();
        // Compared by the key each is kept under, which names the
        // provider holding it: a private conversation keeps the other
        // side's messages under their URL there, and this provider's
        // pages are never matched against them.
        let known = kept_page.iter().any(|k| had.contains(&k.message.id));
        pages.push(kept_page);
        first = false;
        let Some(next) = next else {
            reached_start = true;
            break;
        };
        if known || had.is_empty() {
            break;
        }
        request = PageRequest::after(next, Direction::Backward);
    }
    let mut new = 0;
    for page in pages.into_iter().rev() {
        new += keep_page(cx, &had, page).await?;
    }
    let (account, place, first_seen) = (cx.actor(), scope.place().to_owned(), had.is_empty());
    let sent = matches!(scope, Scope::Sent { .. });
    cx.social
        .blocking(move |store| {
            store.change_social_place(&account, &place, |p| {
                // Each provider's cursors are its own: in a conversation, the
                // messages the person sent are another provider's pages.
                let c = &mut p.cursors;
                let (cursor, older, complete) = if sent {
                    (&mut c.sent, &mut c.older_sent, &mut c.sent_complete)
                } else {
                    (&mut c.live, &mut c.older, &mut c.complete)
                };
                if live.is_some() {
                    *cursor = live;
                }
                if first_seen && older.is_none() && !*complete {
                    *complete = first_older.is_none();
                    *older = first_older;
                } else if reached_start {
                    *complete = true;
                    *older = None;
                }
            })
        })
        .await?;
    tracing::info!(provider = %cx.authority, place = %scope.place(), new, "backfilled");
    Ok(new)
}

/// One page of `scope`, `None` when it is out of reach (`403`, `404`):
/// what is kept stays, and the next refresh decides whether it goes.
async fn fetch(
    cx: &Context,
    client: &Client,
    scope: &Scope,
    request: &PageRequest,
) -> SocialResult<Option<MessagesPage>> {
    let result = match scope {
        Scope::Channel { group, channel, .. } => client.messages(group, channel, request).await,
        Scope::Conversation { dm, .. } | Scope::Sent { dm, .. } => {
            client.dm_messages(dm, request).await
        }
    };
    match result {
        Err(error) if refused::is_out_of_reach(&error) => {
            tracing::info!(provider = %cx.authority, place = %scope.place(), %error, "cannot backfill");
            Ok(None)
        }
        result => cx.checked(client, result).await.map(Some),
    }
}

/// The provider `scope`'s messages are kept against ([`Reader::host`]):
/// the session's, except for the messages the person sent in a
/// conversation, which is home's place.
fn reader_host(cx: &Context, scope: &Scope) -> Authority {
    match scope {
        Scope::Sent { .. } => cx.identity.actor().domain().clone(),
        Scope::Channel { .. } | Scope::Conversation { .. } => cx.authority.clone(),
    }
}

/// The provider holding the message kept as `id` in a place kept against
/// `host`: the one its URL names for a message of a conversation held at
/// the other person's provider, else `host`.
pub(crate) fn held_at(host: &Authority, id: &str) -> Authority {
    parse_dm_message_url(id).map_or_else(|| host.clone(), |(holder, _)| holder)
}

/// Keep a page; how many of its messages were new. Each new one is told.
async fn keep_page(cx: &Context, had: &HashSet<String>, page: Vec<Kept>) -> SocialResult<usize> {
    let mut told: Vec<LiveEvent> = page
        .iter()
        .filter(|k| !had.contains(&k.message.id))
        .map(|k| LiveEvent::Message {
            account: k.message.account.clone(),
            place: k.message.place.clone(),
            id: k.message.id.clone(),
            change: MessageChange::New,
            unread: k.message.unread,
            mentions_me: k.message.mentions_me,
        })
        .collect();
    let (account, place) = (cx.actor(), page.first().map(|k| k.message.place.clone()));
    let history = Arc::clone(&cx.social.history);
    let sent = cx
        .social
        .blocking(move |store| {
            let mut events = history.watched();
            let (mut newest, mut sent) = (None, Vec::new());
            for k in &page {
                let put = apply::put_paged(store, k, &mut events)?;
                sent.extend(apply::sent(&k.message, &put));
                newest = newest.max(Some(k.message.created));
            }
            if let Some(place) = place {
                store.change_social_place(&account, &place, |p| {
                    p.last_activity = p.last_activity.max(newest);
                })?;
            }
            Ok(sent)
        })
        .await?;
    let count = told.len();
    told.extend(sent);
    for event in told {
        cx.tell(event);
    }
    Ok(count)
}

/// Which messages are unread, walking a place from its newest message
/// back: those after the read marker, unless the person wrote them.
pub(crate) struct Walk {
    pub(crate) marker: Option<String>,
    /// Whether the marker's message was passed: everything older is read.
    pub(crate) passed_marker: bool,
}

impl Walk {
    /// Whether each of a page's messages (oldest first) is unread.
    pub(crate) fn unread(&mut self, held: &[Held], me: &str) -> Vec<bool> {
        let mut unread = vec![false; held.len()];
        for (i, h) in held.iter().enumerate().rev() {
            if self.marker.as_deref() == Some(h.message.id.as_str()) {
                self.passed_marker = true;
            }
            let mine = social_account_key(&h.message.author.to_string()) == me;
            unread[i] = !self.passed_marker && !mine;
        }
        unread
    }
}

#[cfg(test)]
mod tests {
    use postrinch_ofscp::ofscp_core::Authority;
    use postrinch_ofscp::ofscp_core::wire::Message;
    use serde_json::json;

    use super::*;

    fn held(id: &str, author: &str) -> Held {
        let message: Message = serde_json::from_value(json!({
            "id": id, "type": "message", "author": author,
            "createdAt": "2026-01-01T00:00:00Z",
            "content": { "text": "hi", "mime": "text/plain" },
        }))
        .unwrap();
        Held {
            holder: Authority::canonicalize("a.example").unwrap(),
            message,
            reactions: Vec::new(),
        }
    }

    #[test]
    fn what_is_after_the_marker_is_unread_across_pages() {
        let mut walk = Walk {
            marker: Some("m2".into()),
            passed_marker: false,
        };
        let me = "ada@a.example";
        let newest = [held("m3", "bob@a.example"), held("m4", "ada@a.example")];
        assert_eq!(walk.unread(&newest, me), [true, false]);
        let older = [held("m1", "bob@a.example"), held("m2", "bob@a.example")];
        assert_eq!(walk.unread(&older, me), [false, false]);
    }

    #[test]
    fn without_a_marker_everything_from_others_is_unread() {
        let mut walk = Walk {
            marker: None,
            passed_marker: false,
        };
        let page = [held("m1", "bob@a.example"), held("m2", "ada@a.example")];
        assert_eq!(walk.unread(&page, "ada@a.example"), [true, false]);
    }
}
