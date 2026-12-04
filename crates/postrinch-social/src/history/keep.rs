//! Keeping an older page.

use postrinch_ofscp::ofscp_core::Actor;
use postrinch_store::{NewestPage, OlderMessage, Stamp, Store, StoreResult, social_account_key};

use super::OlderPage;
use super::asks::Ask;
use super::pages::Found;
use super::sides::At;
use crate::Social;
use crate::live::apply;
use crate::live::{LiveEvent, Walk};
use crate::mine::Mine;
use crate::sync::message;

/// What keeping a page came to.
pub(super) enum Kept {
    /// What the ask came to: told, and said to those waiting.
    Page(OlderPage),
    /// The ask goes on: nothing of the page was new here, and more may be
    /// there; or the place changed meanwhile, and is looked at again.
    GoOn,
}

/// Keep `found`, the page of `at` asked for, with what happened to its
/// messages while it was on its way. It is told from here, so that an ask
/// no one waits for any more tells what it kept.
pub(super) fn keep(
    social: &Social,
    store: &Store,
    me: &Actor,
    at: At,
    found: Found,
    ask: &mut Ask,
) -> StoreResult<Kept> {
    let Found {
        side,
        held,
        next,
        first,
        marks,
    } = found;
    let (account, place) = (me.to_string(), at.place.id.as_str());
    let reader = at.reader(me);
    // Messages scrolled back to are read, but for those of a place's
    // newest page that are after where the person read it up to: all of
    // them where it has no read marker, as nothing of it was read (as a
    // live message there is unread).
    let unread = match &first {
        Some(_) => {
            let mut walk = Walk {
                marker: at.place.read_marker.clone(),
                passed_marker: false,
            };
            walk.unread(&held, &Mine::of(store, &account)?)
        }
        None => vec![false; held.len()],
    };
    let newest = held.last().map(|h| h.message.created_at.as_millisecond());
    let history = ask.history();
    let keeping = history.keeping();
    // What was noted of them is written with them.
    let page: Vec<OlderMessage> = held
        .into_iter()
        .zip(unread)
        // Newest first: interrupted, what is here of the page joins what
        // was here before.
        .rev()
        .map(|(held, unread)| {
            let id = message::kept_id(&reader, &held.holder, held.message.id.as_str());
            let held = keeping.with_noted(ask.key(), &id, held);
            let kept = message::keep(&reader, &held, unread);
            OlderMessage {
                message: kept.message,
                search_text: kept.search_text,
            }
        })
        .collect();
    let ours = message::of_holder(reader.host, &side.holder);
    let kept = store.keep_older_social_messages(
        &account,
        place,
        page,
        &ours,
        |here, paged| {
            Some(OlderMessage {
                message: apply::newer(here, paged.message)?,
                search_text: paged.search_text,
            })
        },
        |p| {
            let now = p.cursors.side_mut(side.sent);
            if let Some(resume) = first {
                let page = NewestPage {
                    marks,
                    resume,
                    next,
                };
                if !now.begin(&side.asked, page, Stamp::fresh()) {
                    return false;
                }
                p.last_activity = p.last_activity.max(newest);
                true
            } else {
                now.paged(&side.asked, &marks, next)
            }
        },
    )?;
    let Some(kept) = kept else {
        return Ok(Kept::GoOn);
    };
    drop(keeping);
    let mut told: Vec<LiveEvent> = kept
        .put
        .iter()
        .filter_map(|put| apply::sent(&put.message, &put.put))
        .collect();

    let new = || kept.put.iter().filter(|p| p.new).map(|p| &p.message);
    // Listed are those that begin what is kept of a thread: a reply whose
    // parent is older still is listed too, and the oldest of a circle of
    // answers.
    let (key, mut shown) = (social_account_key(&account), 0);
    for m in new() {
        let root = store.social_thread_root(&key, place, &m.id)?;
        shown += usize::from(root.is_some_and(|root| root.id == m.id));
    }
    let page = OlderPage {
        kept: new().count(),
        shown,
        newest: new().map(|m| m.created).max(),
        more: At::read(store, me, place)?.is_some_and(|at| at.has_older()),
    };
    let goes_on = page.kept == 0 && page.more;
    if !goes_on || kept.put.iter().any(|p| p.put.changed) {
        told.push(LiveEvent::Older {
            account: kept.place.account.clone(),
            place: place.to_owned(),
            page,
        });
    }
    if !goes_on {
        ask.finish(page);
    }
    for event in told {
        social.live.tell(event);
    }
    Ok(if goes_on {
        Kept::GoOn
    } else {
        Kept::Page(page)
    })
}
