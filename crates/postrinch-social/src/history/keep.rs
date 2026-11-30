//! Keeping an older page.

use postrinch_ofscp::ofscp_core::Actor;
use postrinch_store::{OlderMessage, Store, StoreError, StoreResult, social_account_key};

use super::OlderPage;
use super::asks::Ask;
use super::pages::Found;
use super::sides::At;
use super::watched::{Change, Watched};
use crate::Social;
use crate::live::apply::{self, Arrival};
use crate::live::{LiveEvent, Walk};
use crate::sync::message::{self, Reader};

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
    } = found;
    let (account, place) = (me.to_string(), at.place.id.as_str());
    let reader = at.reader(me);
    // Messages scrolled back to are read, but for those of a place seen
    // for the first time that are after where the person read it up to.
    let unread = match (&first, &at.place.read_marker) {
        (Some(_), Some(marker)) => {
            let mut walk = Walk {
                marker: Some(marker.clone()),
                passed_marker: false,
            };
            walk.unread(&held, &social_account_key(&account))
        }
        _ => vec![false; held.len()],
    };
    let newest = held.last().map(|h| h.message.created_at.as_millisecond());
    let page: Vec<OlderMessage> = held
        .iter()
        .zip(unread)
        // Newest first: interrupted, what is here of the page joins what
        // was here before.
        .rev()
        .map(|(held, unread)| {
            let kept = message::keep(&reader, held, unread);
            OlderMessage {
                message: kept.message,
                search_text: kept.search_text,
            }
        })
        .collect();

    let history = ask.history();
    let mut watched = history.watched();
    let kept = store.keep_older_social_messages(
        &account,
        place,
        page,
        |here, paged| {
            Some(OlderMessage {
                message: apply::newer(here, paged.message)?,
                search_text: paged.search_text,
            })
        },
        |p| {
            let (older, complete) = side.cursors(&mut p.cursors);
            if *older != side.older || *complete != side.complete {
                return false;
            }
            *complete = next.is_none();
            *older = next;
            if let Some(first) = first {
                let resume = if side.sent {
                    &mut p.cursors.sent
                } else {
                    &mut p.cursors.live
                };
                if resume.is_none() {
                    *resume = first;
                }
                p.last_activity = p.last_activity.max(newest);
            }
            true
        },
    )?;
    let Some(kept) = kept else {
        return Ok(Kept::GoOn);
    };
    let mut told: Vec<LiveEvent> = kept
        .put
        .iter()
        .filter_map(|put| apply::sent(&put.message, &put.put))
        .collect();
    told.extend(apply_noted(store, &reader, ask, &mut watched)?);
    drop(watched);

    let new = || kept.put.iter().filter(|p| p.new).map(|p| &p.message);
    let page = OlderPage {
        kept: new().count(),
        shown: new().filter(|m| m.parent.is_none()).count(),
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

/// Apply what was noted of messages that are here now. The page is told
/// with it in, so this gives only the posts it settled.
fn apply_noted(
    store: &Store,
    reader: &Reader<'_>,
    ask: &Ask,
    watched: &mut Watched,
) -> StoreResult<Vec<LiveEvent>> {
    let here = |id: &str| store.social_message(&reader.account.to_string(), reader.place, id);
    let noted = watched.take(ask.key(), |id| Ok::<_, StoreError>(here(id)?.is_some()))?;
    let mut told = Vec::new();
    for (id, change) in noted {
        told.extend(match change {
            Change::Edited(edited) => {
                // The page may be the newer of the two.
                let stands =
                    here(&id)?.is_some_and(|m| !m.deleted && apply::edited(&m) <= edited.edited_at);
                if !stands {
                    continue;
                }
                apply::keep_message(store, reader, *edited, None, Arrival::IfKept, watched)?
            }
            Change::Deleted(at) => apply::keep_deleted(store, reader, id, at, None, watched)?,
            Change::Reactions(all) => apply::keep_reactions(store, reader, id, all, watched)?,
        });
    }
    told.retain(|event| matches!(event, LiveEvent::Sent { .. }));
    Ok(told)
}
