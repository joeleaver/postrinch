//! A place's backfill over REST (§7.2): what a resume could not replay
//! (`truncated`), or everything since the newest page for a place that
//! had no cursor.
//!
//! It reads pages newest first until it reaches the place's run, what was
//! here with no gap before ([`postrinch_store::Reach`]), and then keeps
//! them, the oldest page first: everything from the newest message back to
//! the run is part of it, and history older than it is left to scrolling.
//! Other messages that are here, such as a post sent from here since, are
//! passed. A place with no run begins from its newest page, as on the
//! first sync. The place resumes from the newest message afterwards.
//!
//! A walk that fails part-way keeps nothing, and the place waits for the
//! next try: nothing may come after the gap with a cursor that is past it.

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
use crate::refused;
use crate::sync::message::{Held, Kept, Reader, held_by, keep};
use crate::sync::pages::newest_page;
use crate::uris::parse_dm_message_url;
use crate::{SocialError, SocialResult};

/// What a backfill came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Filled {
    /// Nothing is missing.
    Whole,
    /// The place is out of reach, and what it missed with it. Trying again
    /// by itself would go on for ever: it waits for the next refresh, or
    /// connection, and until then nothing moves where it resumes from.
    Gone,
}

/// Backfill `scope`.
pub(crate) async fn backfill(cx: &Context, scope: &Scope) -> SocialResult<Filled> {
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
    let Some((mut kept, mut had)) = found else {
        return Ok(Filled::Whole);
    };
    // Only this provider's messages tell where its pages reach: in a
    // conversation the other provider's are another set (§7.4).
    let host = reader_host(cx, scope);
    had.retain(|id| held_at(&host, id) == cx.authority);
    let sent = matches!(scope, Scope::Sent { .. });
    // Where nothing says what is here without a gap, it begins again.
    let run = kept.cursors.reach_of(sent).cloned();
    let run = run.filter(|run| run.top.is_some());
    let client = cx.client();
    let me = social_account_key(&cx.actor());
    let mut walk = Walk {
        marker: kept.read_marker.clone(),
        passed_marker: false,
    };
    let reader = Reader {
        account: cx.identity.actor(),
        place: scope.place(),
        host: &host,
    };
    let mut request = PageRequest::newest();
    let mut newest = None;
    let mut asked = HashSet::new();
    let (mut pages, mut oldest, mut reached_start) = (Vec::new(), None, false);
    loop {
        let fetched = fetch(cx, &client, scope, &request).await?;
        let Fetched::Page(page) = fetched else {
            if newest.is_some() {
                return Err(SocialError::Task(
                    "a place went out of reach while it was backfilled".to_owned(),
                ));
            }
            let side = kept.cursors.side(sent);
            let waits = run.is_some() || side.resume.is_some();
            if waits {
                return Ok(Filled::Gone);
            }
            // Subscribed before this was asked, it has all from its first
            // message on.
            let conversation = !matches!(scope, Scope::Channel { .. });
            if matches!(fetched, Fetched::NotThere) && conversation && had.is_empty() {
                begin_empty(cx, scope).await?;
            }
            return Ok(Filled::Whole);
        };
        let read = newest_page(&reader, &cx.authority, &page);
        let met = run
            .as_ref()
            .is_none_or(|run| run.meets(&read.marks, |id| had.contains(id)));
        oldest = read.marks.last().cloned().or(oldest);
        let MessagesPage { items, .. } = *page;
        let held = held_by(&cx.authority, items);
        let unread = walk.unread(&held, &me);
        let kept_page: Vec<Kept> = held
            .iter()
            .zip(unread)
            .map(|(h, unread)| keep(&reader, h, unread))
            .collect();
        pages.push(kept_page);
        // A cursor given before goes round in a circle: that is the end.
        let next = read.next.clone().filter(|next| asked.insert(next.clone()));
        newest.get_or_insert(read);
        let Some(next) = next else {
            reached_start = true;
            break;
        };
        if met {
            break;
        }
        request = PageRequest::after(next, Direction::Backward);
    }
    let mut new = 0;
    for page in pages.into_iter().rev() {
        new += keep_page(cx, &had, page).await?;
    }
    let (account, place, begins) = (cx.actor(), scope.place().to_owned(), run.is_none());
    let mut stands = true;
    let stands = cx
        .social
        .blocking(move |store| {
            let changed = store.change_social_place(&account, &place, |p| {
                // Each provider's cursors are its own: in a conversation, the
                // messages the person sent are another provider's pages.
                let mut side = p.cursors.side(sent);
                let Some(page) = newest else { return };
                if !begins {
                    let oldest = reached_start.then_some(oldest.as_ref());
                    stands = side.filled(page, oldest);
                } else if side.has_run() {
                    // A sync or an ask has begun it meanwhile.
                    side.newest(page, |id| had.contains(id));
                    stands = side.resume.is_some();
                } else {
                    if page.resume.is_some() {
                        side.resume.clone_from(&page.resume);
                    }
                    side.begin(page);
                }
            })?;
            Ok(changed.is_none() || stands)
        })
        .await?;
    if !stands {
        return Err(SocialError::Task(
            "a place was read again while it was backfilled".to_owned(),
        ));
    }
    tracing::info!(provider = %cx.authority, place = %scope.place(), new, "backfilled");
    Ok(Filled::Whole)
}

/// Remember that a conversation is one nothing was written in yet, at this
/// provider.
async fn begin_empty(cx: &Context, scope: &Scope) -> SocialResult<()> {
    let sent = matches!(scope, Scope::Sent { .. });
    let (account, place) = (cx.actor(), scope.place().to_owned());
    cx.social
        .blocking(move |store| {
            store.change_social_place(&account, &place, |p| {
                let mut side = p.cursors.side(sent);
                if !side.has_run() {
                    side.nothing_there();
                }
            })
        })
        .await?;
    Ok(())
}

/// What asking for a page came to. What is kept of a place out of reach
/// stays, and the next refresh decides whether it goes.
enum Fetched {
    Page(Box<MessagesPage>),
    /// `404`.
    NotThere,
    /// `403`.
    Refused,
}

/// One page of `scope`.
async fn fetch(
    cx: &Context,
    client: &Client,
    scope: &Scope,
    request: &PageRequest,
) -> SocialResult<Fetched> {
    let result = match scope {
        Scope::Channel { group, channel, .. } => client.messages(group, channel, request).await,
        Scope::Conversation { dm, .. } | Scope::Sent { dm, .. } => {
            client.dm_messages(dm, request).await
        }
    };
    match result {
        Err(error) if refused::is_out_of_reach(&error) => {
            tracing::info!(provider = %cx.authority, place = %scope.place(), %error, "cannot backfill");
            Ok(
                if matches!(&error, postrinch_ofscp::Error::Problem(p) if p.status == 404) {
                    Fetched::NotThere
                } else {
                    Fetched::Refused
                },
            )
        }
        result => Ok(Fetched::Page(Box::new(cx.checked(client, result).await?))),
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
            let keeping = history.keeping();
            let (mut newest, mut sent) = (None, Vec::new());
            for k in &page {
                let put = apply::put_paged(store, k, &keeping)?;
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
