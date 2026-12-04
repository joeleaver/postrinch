//! Scrolling back: a place's older pages, fetched from the provider
//! holding them when the list showing the place runs out (docs/ofscp.md,
//! Decision 8 and "Scrolling back").
//!
//! A place keeps, for each provider holding messages of it ([`sides`]),
//! its run, the messages here with no gap between them
//! ([`postrinch_store::Run`]), and the cursor of the page below it, or
//! that there is none.
//! One ask ([`Social::fetch_older`]) fetches the page at the cursor
//! ([`pages`]) and keeps its messages and the next cursor in one step
//! ([`keep`]); asks for a place take turns, and one that waited for
//! another's takes its answer ([`asks`]). What is kept only grows
//! downwards from there: live events and backfills are above it, and the
//! cursor they resume from is not touched. Messages scrolled back to are
//! no news: they are not unread, and only
//! [`LiveEvent::Older`](crate::LiveEvent::Older) tells them.
//!
//! An event about a message that is not here (an edit, a delete, a
//! reaction) is dropped when no page is on its way, as the page will have
//! it; while one is, it is noted, and kept with the page, in its write
//! ([`watched`]).
//!
//! Replies are messages of their place's timeline, after what they answer
//! (§7.2), so a thread is whole once what it answers is here: threads have
//! no paging of their own.

mod asks;
mod keep;
mod pages;
mod reread;
mod sides;
mod watched;

use std::sync::{Arc, Mutex, MutexGuard};

use postrinch_ofscp::Identity;
use postrinch_ofscp::ofscp_core::{Actor, Authority};
use postrinch_store::{SocialPlace, social_account_key};

use crate::live::held_at;
use crate::{Social, SocialError, SocialResult, parse_actor};
use asks::{Ask, Asks, Turn};
use keep::Kept;
use pages::Reached;
use sides::{At, Side};
use watched::Watched;
pub(crate) use watched::{Change, Keeping};

/// How many pages one ask fetches at most, while they bring nothing new:
/// what it got to is kept, and the next ask goes on from it.
const MAX_PAGES: usize = 20;

/// What fetching a place's older messages came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OlderPage {
    /// How many messages were kept that were not here.
    pub kept: usize,
    /// How many of them begin what is kept of a thread (they answer none,
    /// or one older still, or are the oldest of a circle of answers), and
    /// so are in the place's list. A
    /// page may hold replies alone: then, while there is
    /// [`more`](Self::more), the next is asked for.
    pub shown: usize,
    /// When the newest of them was made: a list that shows older messages
    /// than this reads again from it.
    pub newest: Option<i64>,
    /// Whether older messages may still be at the provider; `false` when
    /// the beginning of the place's history is here.
    pub more: bool,
}

/// Pages of older messages on their way.
#[derive(Default)]
pub(crate) struct History {
    asks: Asks,
    /// Held while what an event or a page says is kept.
    turn: Mutex<()>,
    watched: Mutex<Watched>,
    reread: reread::Reread,
}

impl History {
    /// Wait for the right to keep what an event or a page says, and have
    /// it while what is given is held: over the look at what is here and
    /// the write that follows from it. An event so comes either before a
    /// page is kept, and is noted, or after, and changes it. Not to be
    /// taken on an async thread: a page's writes take their time.
    pub(crate) fn keeping(&self) -> Keeping<'_> {
        Keeping {
            _turn: self.turn.lock().unwrap_or_else(|p| p.into_inner()),
            watched: &self.watched,
        }
    }

    /// The places with a page on its way, held for a moment only.
    fn watched(&self) -> MutexGuard<'_, Watched> {
        self.watched.lock().unwrap_or_else(|p| p.into_inner())
    }
}

impl Social {
    /// Whether messages of `place` older than those kept may be at its
    /// provider: what a list asks before it fetches them, with no request.
    /// The beginning of a place's history, once reached, is remembered.
    pub async fn has_older(&self, actor: &str, place: &str) -> SocialResult<bool> {
        Ok(self.older_below(actor, place).await?.is_some())
    }

    /// The time below which messages of `place` may be missing here: when
    /// the oldest of those here with no gap was made, or, in a conversation
    /// held by two providers, the oldest of the side that goes back the
    /// least far. `None` when the beginning of its history is here, and
    /// [`i64::MAX`] when nothing is, or nothing says how far it goes. A list
    /// of several places asks for the older messages of
    /// this one before it shows any of another's below this time.
    pub async fn older_below(&self, actor: &str, place: &str) -> SocialResult<Option<i64>> {
        let actor = parse_actor(actor)?;
        let at = self.at(&actor, place).await?;
        Ok(at.older_below())
    }

    /// Fetch the messages of `place`, a channel or a private conversation,
    /// older than those kept, a page of them, and keep them. They are told
    /// as [`crate::LiveEvent::Older`], and this says what they came to.
    ///
    /// Whether the account is live makes no difference. One ask runs for a
    /// place at a time, and one made meanwhile gives what that one came
    /// to. A failure leaves the store as it was:
    /// [`SocialError::worth_retrying`] says whether to offer it again.
    pub async fn fetch_older(&self, actor: &str, place: &str) -> SocialResult<OlderPage> {
        let actor = parse_actor(actor)?;
        let key = (social_account_key(&actor.to_string()), place.to_owned());
        let mut ask = match Ask::turn(&self.history, key).await {
            Turn::Joined(page) => return Ok(page),
            Turn::Mine(ask) => ask,
        };
        let account = self.account(&actor).await?;
        let mut identity: Option<Arc<Identity>> = None;
        let mut tried = Tried::default();
        for _ in 0..MAX_PAGES {
            let at = self.at(&actor, place).await?;
            let Some(side) = at.next_side() else {
                return Ok(ask.finish_empty(false));
            };
            let identity = match &identity {
                Some(identity) => Arc::clone(identity),
                None => Arc::clone(identity.insert(self.identity(&account).await?)),
            };
            // From here on, what happens to messages the page may have is
            // noted.
            ask.watch();
            let found = match self.page_of(&identity, &at, &side, &mut tried).await? {
                Reached::Page(found) => *found,
                Reached::Nothing => {
                    self.nothing_there(&at, side).await?;
                    continue;
                }
            };
            let (social, me) = (self.clone(), actor.clone());
            // The turn goes with the write: given up on, this one still
            // finishes before the next begins.
            let (back, kept) = self
                .blocking(move |store| {
                    let kept = keep::keep(&social, store, &me, at, found, &mut ask)?;
                    Ok((ask, kept))
                })
                .await?;
            if let Kept::Page(page) = kept {
                return Ok(page);
            }
            ask = back;
        }
        // All of it was here already: the next ask goes on from there.
        Ok(ask.finish_empty(true))
    }

    /// Remember that the provider of `side` holds nothing of the
    /// conversation, if it is as it was when that was asked. (It changes
    /// with the first message there.)
    async fn nothing_there(&self, at: &At, side: Side) -> SocialResult<()> {
        let (account, place) = (at.place.account.clone(), at.place.id.clone());
        let host = at.host.clone();
        self.blocking(move |store| {
            store.change_social_place_by_messages(&account, &place, |p, here| {
                let here = here.iter().any(|id| held_at(&host, id) == side.holder);
                p.cursors.side_mut(side.sent).not_there(&side.asked, here);
            })
        })
        .await?;
        Ok(())
    }

    /// How far back what is kept of `actor`'s `place` goes.
    async fn at(&self, actor: &Actor, place: &str) -> SocialResult<At> {
        let (me, id) = (actor.clone(), place.to_owned());
        if let Some(at) = self
            .blocking(move |store| At::read(store, &me, &id))
            .await?
        {
            return Ok(at);
        }
        self.account(actor).await?;
        Err(SocialError::NoPlace {
            actor: actor.to_string(),
            place: place.to_owned(),
        })
    }
}

/// What one ask found out on its way.
#[derive(Default)]
struct Tried {
    /// The cursors it asked with, each with the provider that gave it: one
    /// that provider gives again goes round in a circle, and the ask fails.
    /// Cursors are each provider's own (§7.2), so another provider's that
    /// reads the same is a different one.
    cursors: Vec<(Authority, String)>,
}

impl Tried {
    /// `holder`'s `cursor` was asked with.
    fn asked(&mut self, holder: &Authority, cursor: &str) {
        self.cursors.push((holder.clone(), cursor.to_owned()));
    }

    /// Whether `holder` gave `cursor` to this ask already.
    fn came_back(&self, holder: &Authority, cursor: &str) -> bool {
        self.cursors.iter().any(|(h, c)| h == holder && c == cursor)
    }
}

/// [`Social::older_below`] of `place` as it was read, from its cursors
/// alone, with no store read: what it says is always of those cursors, as
/// a list that read the place earlier needs. `None` for a place whose
/// messages can't be asked for, or of an account that isn't one.
pub fn older_below(place: &SocialPlace) -> Option<Option<i64>> {
    let me = parse_actor(&place.account).ok()?;
    sides::older_below(place, &me)
}

#[cfg(test)]
mod tried_tests {
    use super::*;

    fn host(name: &str) -> Authority {
        Authority::canonicalize(name).unwrap()
    }

    /// Two providers of a conversation may write the same cursor; only the
    /// one that gave it giving it again goes round.
    #[test]
    fn a_cursor_comes_back_only_from_the_provider_that_gave_it() {
        let (a, b) = (host("a.example"), host("b.example"));
        let mut tried = Tried::default();
        tried.asked(&a, "100");
        assert!(tried.came_back(&a, "100"));
        assert!(!tried.came_back(&b, "100"));
        assert!(!tried.came_back(&a, "200"));
    }
}
