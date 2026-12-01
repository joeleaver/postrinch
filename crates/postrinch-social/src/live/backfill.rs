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
use postrinch_store::{NewestPage, Reach, Store, StoreResult, social_account_key};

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
    /// Nothing is missing; or nothing says what is here, and reading it
    /// begins from its newest page.
    Whole,
    /// The place is out of reach, and what it missed with it. Trying again
    /// by itself would go on for ever: it waits for the next refresh, or
    /// connection, and until then nothing moves where it resumes from.
    Gone,
}

/// Backfill `scope`.
pub(crate) async fn backfill(cx: &Context, scope: &Scope) -> SocialResult<Filled> {
    let (account, place) = (cx.actor(), scope.place().to_owned());
    let sent = matches!(scope, Scope::Sent { .. });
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
        return Ok(Filled::Whole);
    };
    // Only this provider's messages tell where its pages reach: in a
    // conversation the other provider's are another set (§7.4).
    let host = reader_host(cx, scope);
    had.retain(|id| held_at(&host, id) == cx.authority);
    // Where nothing says what is here without a gap, it begins again.
    let reach = kept.cursors.reach_of(sent).cloned();
    let run = reach.clone().filter(|run| run.top.is_some());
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
    let mut walked: Option<NewestPage> = None;
    let mut asked = HashSet::new();
    let mut pages = Vec::new();
    loop {
        let fetched = fetch(cx, &client, scope, &request).await?;
        let Fetched::Page(page) = fetched else {
            if walked.is_some() {
                return Err(SocialError::Task(
                    "a place went out of reach while it was backfilled".to_owned(),
                ));
            }
            let resumes = kept.cursors.resume_of(sent).is_some();
            // A conversation nothing was written in yet, it seems.
            // Subscribed before this was asked, it has all from its first
            // message on; below that, scrolling back looks
            // ([`postrinch_store::PlaceSide::arrived`]).
            let unwritten = matches!(fetched, Fetched::NotThere)
                && !matches!(scope, Scope::Channel { .. })
                && had.is_empty()
                && run.is_none()
                && !resumes;
            if unwritten {
                begin_empty(cx, scope, reach).await?;
                return Ok(Filled::Whole);
            }
            // An event would go on with what is known of the place, even
            // that it is empty, or where it resumes from, past what is
            // missing. Where nothing is known it is no more than a stray.
            return Ok(if reach.is_some() || resumes {
                Filled::Gone
            } else {
                Filled::Whole
            });
        };
        let read = newest_page(&reader, &cx.authority, &page);
        let met = run
            .as_ref()
            .is_none_or(|run| run.meets(&read.marks, |id| had.contains(id)));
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
        if let Some(walked) = &mut walked {
            walked.marks.extend(read.marks);
            walked.next.clone_from(&next);
        } else {
            let next = next.clone();
            walked = Some(NewestPage { next, ..read });
        }
        let Some(next) = next.filter(|_| !met) else {
            break;
        };
        request = PageRequest::after(next, Direction::Backward);
    }
    let mut new = 0;
    for page in pages.into_iter().rev() {
        new += keep_page(cx, &had, page).await?;
    }
    let Some(walked) = walked else {
        return Ok(Filled::Whole);
    };
    let (account, place) = (cx.actor(), scope.place().to_owned());
    let stands = cx
        .social
        .blocking(move |store| join(store, &account, &place, sent, walked, run, &had))
        .await?;
    if !stands {
        return Err(SocialError::Task(
            "a place was read again while it was backfilled".to_owned(),
        ));
    }
    tracing::info!(provider = %cx.authority, place = %scope.place(), new, "backfilled");
    Ok(Filled::Whole)
}

/// The pages `walked` were kept: from the newest down to `run`, as it was,
/// or the newest one where there was none. `had` was here before. Whether
/// they are part of the run now: they may no longer be here, or the run may
/// be another, with a gap between. A place that is gone has nothing missing.
fn join(
    store: &Store,
    account: &str,
    place: &str,
    sent: bool,
    walked: NewestPage,
    run: Option<Reach>,
    had: &HashSet<String>,
) -> StoreResult<bool> {
    let mut stands = true;
    store.change_social_place_by_messages(account, place, |p, here| {
        // Forgotten with the place, which was kept again since.
        if !walked.is_here(here) {
            stands = false;
            return;
        }
        // Each provider's cursors are its own: in a conversation, the
        // messages the person sent are another provider's pages.
        let mut side = p.cursors.side(sent);
        let kept = |id: &str| had.contains(id);
        stands = if let Some(run) = run {
            side.filled(walked, &run, kept)
        } else {
            // Begun, unless a sync or an ask has done so meanwhile.
            if !side.has_run() && walked.resume.is_some() {
                side.resume.clone_from(&walked.resume);
            }
            side.newest(walked, kept)
        };
    })?;
    Ok(stands)
}

/// Remember that a conversation is one nothing was written in yet, at this
/// provider, if what is known of it is still `reach`.
async fn begin_empty(cx: &Context, scope: &Scope, reach: Option<Reach>) -> SocialResult<()> {
    let sent = matches!(scope, Scope::Sent { .. });
    let (account, place) = (cx.actor(), scope.place().to_owned());
    cx.social
        .blocking(move |store| {
            store.change_social_place(&account, &place, |p| {
                let mut side = p.cursors.side(sent);
                if *side.reach == reach {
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
    use postrinch_store::{Mark, PlaceCursors, PlaceKind, SocialMessage, SocialPlace};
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

    const ADA: &str = "ada@a.example";
    const PLACE: &str = "https://a.example/api/groups/g1/channels/c1";

    fn place() -> SocialPlace {
        SocialPlace {
            account: ADA.into(),
            id: PLACE.into(),
            kind: PlaceKind::Channel,
            group: None,
            object: json!({}),
            followed: true,
            muted: false,
            notices: None,
            read_marker: None,
            last_activity: None,
            cursors: PlaceCursors::default(),
        }
    }

    /// Keep the messages made at the times `at`, as pages are.
    fn put(store: &Store, at: &[i64]) -> NewestPage {
        for at in at {
            let m = SocialMessage {
                account: ADA.into(),
                place: PLACE.into(),
                id: format!("m{at}"),
                parent: None,
                author: "bob@a.example".into(),
                kind: "message".into(),
                created: *at,
                unread: false,
                mentions_me: false,
                deleted: false,
                message: json!({}),
                reactions: Vec::new(),
            };
            store.put_social_message(&m, "").unwrap();
        }
        let mark = |at: &i64| Mark {
            at: *at,
            id: format!("m{at}"),
        };
        NewestPage {
            marks: at.iter().map(mark).collect(),
            resume: Some("resume".into()),
            next: None,
        }
    }

    #[test]
    fn pages_gone_with_their_place_are_not_part_of_its_run() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("store")).unwrap();
        let kept = || store.social_place(ADA, PLACE).unwrap().unwrap().cursors;
        for begun in [false, true] {
            store.put_social_place(&place()).unwrap();
            let had = HashSet::from(["m1".to_owned()]);
            let begin = || {
                let page = put(&store, &[1]);
                let begins = join(&store, ADA, PLACE, false, page, None, &had);
                assert!(begins.unwrap());
                kept().reach.unwrap()
            };
            let run = begun.then(begin);
            // The walk's oldest page was kept, then the place left and
            // joined again, with the same run, and the walk's newest kept.
            let mut walked = put(&store, &[3, 2]);
            store.remove_social_place(ADA, PLACE).unwrap();
            store.put_social_place(&place()).unwrap();
            if begun {
                begin();
            }
            let newest = put(&store, &[5, 4]).marks;
            walked.marks.splice(0..0, newest);
            let before = kept();
            let joins = |run| join(&store, ADA, PLACE, false, walked.clone(), run, &had);
            assert!(!joins(run.clone()).unwrap(), "begun: {begun}");
            assert_eq!(kept(), before);
            // Kept whole, it is.
            put(&store, &[3, 2]);
            assert!(joins(run).unwrap());
            assert!(kept().complete);
            store.remove_social_place(ADA, PLACE).unwrap();
            assert!(joins(None).unwrap(), "nothing is missing of none");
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
