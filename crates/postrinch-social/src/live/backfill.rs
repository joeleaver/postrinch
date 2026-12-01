//! A place's backfill over REST (§7.2): what a resume could not replay
//! (`truncated`), or everything since the newest page for a place that
//! had no cursor.
//!
//! It reads pages newest first until it reaches the place's run, what was
//! here with no gap before ([`postrinch_store::Run`]), and then keeps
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
use postrinch_store::{NewestPage, Side, Stamp, Store, StoreResult, social_account_key};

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
    /// Nothing is missing, and what comes follows on from what has the
    /// stamp. Or there is nothing to follow on from, and what comes is no
    /// more than a stray: the place is gone, or nothing says what is here
    /// of it.
    Whole(Option<Stamp>),
    /// The place is out of reach, and what it missed with it. Trying again
    /// by itself would go on for ever: it waits for the next refresh, or
    /// connection, and until then nothing moves where it resumes from.
    Gone,
}

/// Backfill `scope`, which is subscribed, with a gap before that.
pub(crate) async fn backfill(cx: &Context, scope: &Scope) -> SocialResult<Filled> {
    let (account, place) = (cx.actor(), scope.place().to_owned());
    let sent = matches!(scope, Scope::Sent { .. });
    let found = cx
        .social
        .blocking(move |store| {
            let Some(mut kept) = store.social_place(&account, &place)? else {
                return Ok(None);
            };
            if kept.cursors.side_mut(sent).named(Stamp::fresh()) {
                let named = store.change_social_place(&account, &place, |p| {
                    p.cursors.side_mut(sent).named(Stamp::fresh());
                })?;
                let Some(named) = named else {
                    return Ok(None);
                };
                kept = named;
            }
            let ids: HashSet<String> = store
                .social_place_message_ids(&account, &place)?
                .into_iter()
                .map(|(_, id)| id)
                .collect();
            Ok(Some((kept, ids)))
        })
        .await?;
    let Some((kept, mut had)) = found else {
        return Ok(Filled::Whole(None));
    };
    // Only this provider's messages tell where its pages reach: in a
    // conversation the other provider's are another set (§7.4).
    let host = reader_host(cx, scope);
    had.retain(|id| held_at(&host, id) == cx.authority);
    let before = kept.cursors.side(sent).clone();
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
            // Its run says what is here whatever comes, and is let go of.
            if before.run().is_some() {
                return Ok(Filled::Gone);
            }
            // A conversation nothing was written in yet, it seems.
            // Subscribed before this was asked, it has all from its first
            // message on.
            let unwritten =
                matches!(fetched, Fetched::NotThere) && !matches!(scope, Scope::Channel { .. });
            return out_of_reach(cx, scope, host, before, unwritten).await;
        };
        let read = newest_page(&reader, &cx.authority, &page);
        // Where nothing says what is here without a gap, it begins again.
        let met = before
            .run()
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
        return Ok(Filled::Whole(None));
    };
    let (account, place) = (cx.actor(), scope.place().to_owned());
    let joined = cx
        .social
        .blocking(move |store| join(store, &account, &place, sent, &before, walked, &had))
        .await?;
    if joined == Joined::No {
        return Err(SocialError::Task(
            "a place was read again while it was backfilled".to_owned(),
        ));
    }
    tracing::info!(provider = %cx.authority, place = %scope.place(), new, "backfilled");
    Ok(Filled::Whole(match joined {
        Joined::Run(stamp) => Some(stamp),
        Joined::Gone | Joined::No => None,
    }))
}

/// Whether the pages of a walk are part of the side's run now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Joined {
    /// They are, of the side with this stamp.
    Run(Stamp),
    /// The place is gone: nothing of it is missing.
    Gone,
    /// They may no longer be here, or the run may be another, with a gap
    /// between.
    No,
}

/// The pages `walked` were kept: from the newest down to the run, as it was
/// `before`, or the newest one where there was none. `had` was here then.
fn join(
    store: &Store,
    account: &str,
    place: &str,
    sent: bool,
    before: &Side,
    walked: NewestPage,
    had: &HashSet<String>,
) -> StoreResult<Joined> {
    let mut joined = Joined::Gone;
    store.change_social_place_by_messages(account, place, |p, here| {
        // Each provider's cursors are its own: in a conversation, the
        // messages the person sent are another provider's pages.
        let side = p.cursors.side_mut(sent);
        let kept = |id: &str| had.contains(id);
        // Not those forgotten with the place, which was kept again since.
        let joins = walked.is_here(here) && side.walked(before, walked, Stamp::fresh(), kept);
        joined = if joins {
            Joined::Run(side.stamp())
        } else {
            Joined::No
        };
    })?;
    Ok(joined)
}

/// The place was out of reach, asked when the side was `before`. Or the
/// conversation may be `unwritten`: it is, at this provider, if it is still
/// as it was, with none of its messages here.
async fn out_of_reach(
    cx: &Context,
    scope: &Scope,
    host: Authority,
    before: Side,
    unwritten: bool,
) -> SocialResult<Filled> {
    let sent = matches!(scope, Scope::Sent { .. });
    let (account, place) = (cx.actor(), scope.place().to_owned());
    let holder = cx.authority.clone();
    cx.social
        .blocking(move |store| {
            let mut filled = Filled::Whole(None);
            store.change_social_place_by_messages(&account, &place, |p, here| {
                let here = here.iter().any(|id| held_at(&host, id) == holder);
                let side = p.cursors.side_mut(sent);
                if unwritten && side.not_there(&before, here) {
                    filled = Filled::Whole(Some(side.stamp()));
                    return;
                }
                side.refused(Stamp::fresh());
                if side.is_known() {
                    filled = Filled::Gone;
                }
            })?;
            Ok(filled)
        })
        .await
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
            let side = || kept().side(false).clone();
            let join = |before: &Side, page: NewestPage| {
                super::join(&store, ADA, PLACE, false, before, page, &had).unwrap()
            };
            let begin = || {
                let page = put(&store, &[1]);
                assert!(matches!(join(&side(), page), Joined::Run(_)));
            };
            if begun {
                begin();
            }
            let before = side();
            // The walk's oldest page was kept, then the place left and
            // joined again, with the same run, and the walk's newest kept.
            let mut walked = put(&store, &[3, 2, 1]);
            store.remove_social_place(ADA, PLACE).unwrap();
            store.put_social_place(&place()).unwrap();
            if begun {
                begin();
            }
            let newest = put(&store, &[5, 4]).marks;
            walked.marks.splice(0..0, newest);
            let now = kept();
            assert_eq!(join(&before, walked.clone()), Joined::No, "begun: {begun}");
            assert_eq!(kept(), now);
            // Kept whole, it is.
            put(&store, &[3, 2, 1]);
            let joined = join(&before, walked.clone());
            assert_eq!(joined, Joined::Run(side().stamp()));
            assert!(side().is_complete());
            store.remove_social_place(ADA, PLACE).unwrap();
            assert_eq!(join(&before, walked), Joined::Gone);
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
