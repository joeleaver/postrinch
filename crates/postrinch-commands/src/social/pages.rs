//! Pages of messages: a place's, or a view's, its places merged by when
//! each message was made (docs/ofscp.md "Organizing", "Reading"). Listed
//! are the messages that begin what is kept of a thread: those that answer
//! none, and replies whose thread begins further back than what is kept
//! ([`SocialItem::apart`]). Other replies are their thread's
//! ([`super::threads`]), but for Mentions, which lists every message that
//! mentions the person. A view whose replies show in the stream lists
//! every message at its own time, each reply quoting what it answers
//! ([`super::quotes`]). Newest first, a page at a time, each page going on
//! from the oldest instant of the one before. A page holds whole instants:
//! where its count ends among messages made in one instant, it goes on to
//! the last of them, as which of them comes first can change between pages
//! (a page sync keeps puts them in its provider's order, social/ties.rs in
//! postrinch-store), and a cursor among them would then skip or repeat
//! some.

use std::collections::{HashMap, HashSet};

use postrinch_store::{
    PlaceKind, PlaceRef, SocialMessage, SocialPlace, SocialReplies, social_account_key,
};
use serde::{Deserialize, Serialize};

use super::filters::Filter;
use super::overlay::{PlaceOutbox, SocialItem, client_ids};
use super::views_built_in::BuiltInView;
use crate::{CommandError, CommandResult, Commands};

/// A page of messages, newest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SocialPage {
    pub items: Vec<SocialItem>,
    /// Where the next older page starts; `None` when this is the last.
    pub older: Option<SocialCursor>,
}

/// How a list shows replies, beyond what every list does.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SocialListing {
    /// Replies to go on listing by themselves, whatever they answer: those
    /// a list showed so, which stay where they are while it is read once
    /// what they answer comes.
    pub apart: Vec<SocialMessageRef>,
    /// Only posts, articles and memos, whatever else the view's filters
    /// let through: a view read as a list with a reader lists its posts
    /// (docs/ofscp.md "Reading").
    pub posts: bool,
    /// Where replies show: in their threads, or each at its own time with
    /// what it answers quoted over it ([`SocialItem::quote`]).
    pub replies: SocialReplies,
}

/// A message, by its account, place and id.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SocialMessageRef {
    pub account: String,
    pub place: String,
    pub id: String,
}

/// Where a page starts: with the messages made before this instant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SocialCursor {
    /// When the oldest messages of the page before were made.
    pub created: i64,
}

impl SocialCursor {
    /// From the messages made at `created` on back, those made at that
    /// very time among them: where a list reads a place again once older
    /// messages of it are fetched, the newest of them made at `created`.
    /// Some may belong above the oldest message the list shows (one made
    /// in the same instant, or in another of a view's places), so going
    /// on from that one would leave them out.
    pub fn through(created: i64) -> Self {
        Self {
            created: created.saturating_add(1),
        }
    }
}

impl Commands {
    /// Up to `limit` messages of a view, from just before `before` or from
    /// the newest; of one of its places alone with `tab`, or of all of them
    /// ("All").
    pub fn social_view_page(
        &self,
        view: &str,
        tab: Option<&PlaceRef>,
        before: Option<&SocialCursor>,
        limit: usize,
    ) -> CommandResult<SocialPage> {
        self.social_view_page_listed(view, tab, before, limit, &SocialListing::default())
    }

    /// [`Commands::social_view_page`], with replies listed as `listing`
    /// says.
    pub fn social_view_page_listed(
        &self,
        view: &str,
        tab: Option<&PlaceRef>,
        before: Option<&SocialCursor>,
        limit: usize,
        listing: &SocialListing,
    ) -> CommandResult<SocialPage> {
        check_limit(limit)?;
        let entry = self.social_view(view)?;
        if let Some(kind) = entry.built_in.filter(|k| !k.shows_messages()) {
            return Err(CommandError::Invalid(format!(
                "{} lists {}, not messages.",
                entry.view.name,
                if kind == BuiltInView::Drafts {
                    "drafts"
                } else {
                    "places"
                }
            )));
        }
        let Some(filter) = Filter::of_view(&entry.view.filters)?.listed(listing) else {
            return Ok(nothing());
        };
        let mut places = self.view_places(&entry)?;
        if let Some(tab) = tab {
            // A channel is in a view once, under one of the accounts it
            // is in: a tab naming it under another is that copy's twin.
            places.retain(|p| {
                p.id == tab.id
                    && (p.kind == PlaceKind::Channel
                        || social_account_key(&p.account) == social_account_key(&tab.account))
            });
            if places.is_empty() {
                return Err(CommandError::Invalid(format!(
                    "{} isn't one of {}'s places.",
                    tab.id, entry.view.name
                )));
            }
        }
        let items = if entry.built_in == Some(BuiltInView::Mentions) {
            self.mentions(&places, before, &filter, listing)?
        } else {
            let mut items = Vec::new();
            for place in &places {
                items.extend(self.place_items(place, before, limit, &filter, listing)?);
            }
            items
        };
        Ok(page(items, limit))
    }

    /// Up to `limit` of the messages that begin a place's threads, from
    /// just before `before` or from the newest.
    pub fn social_place_page(
        &self,
        account: &str,
        place: &str,
        before: Option<&SocialCursor>,
        limit: usize,
    ) -> CommandResult<SocialPage> {
        self.social_place_page_listed(account, place, before, limit, &SocialListing::default())
    }

    /// [`Commands::social_place_page`], with replies listed as `listing`
    /// says.
    pub fn social_place_page_listed(
        &self,
        account: &str,
        place: &str,
        before: Option<&SocialCursor>,
        limit: usize,
        listing: &SocialListing,
    ) -> CommandResult<SocialPage> {
        check_limit(limit)?;
        let place = self.check_place(account, place)?;
        let Some(filter) = Filter::default().listed(listing) else {
            return Ok(nothing());
        };
        let items = self.place_items(&place, before, limit, &filter, listing)?;
        Ok(page(items, limit))
    }

    /// Up to `limit + 1` of the messages that begin a place's threads and
    /// that `filter` keeps, older than `before`, newest first: those sync
    /// kept and those being sent, with their pending changes made.
    pub(crate) fn place_items(
        &self,
        place: &SocialPlace,
        before: Option<&SocialCursor>,
        limit: usize,
        filter: &Filter,
        listing: &SocialListing,
    ) -> CommandResult<Vec<SocialItem>> {
        let (account, id) = (social_account_key(&place.account), place.id.as_str());
        let outbox = self.place_outbox(&account, id)?;
        let apart: Vec<&str> = listing
            .apart
            .iter()
            .filter(|m| social_account_key(&m.account) == account && m.place == id)
            .map(|m| m.id.as_str())
            .collect();
        // Those made before the cursor's instant.
        let from = before.map(|c| (c.created, i64::MIN));
        let mut items = Vec::new();
        let mut kept = HashSet::new();
        let stream = listing.replies == SocialReplies::Stream;
        let messages = if stream {
            self.store.newest_social_messages_all(&account, id, from)?
        } else {
            self.store
                .newest_social_messages(&account, id, from, &apart)?
        };
        for message in messages {
            let message = message?;
            kept.extend(client_ids([&message]));
            if before.is_none_or(|c| older(&message, c)) {
                let item = outbox.lay_over(message);
                if filter.keeps(&item.message) {
                    items.push(item);
                }
            }
            // One past the whole instant of the last that fits.
            if items.len() > limit
                && items[items.len() - 1].message.created < items[limit - 1].message.created
            {
                break;
            }
        }
        let queued = if stream {
            outbox.queued_all(&account, id, &kept)
        } else {
            outbox.queued(&account, id, None, &kept)
        };
        items.extend(
            queued
                .into_iter()
                .filter(|item| before.is_none_or(|c| older(&item.message, c)))
                .filter(|item| filter.keeps(&item.message)),
        );
        newest_first(&mut items);
        items.truncate(whole_instants(&items, limit) + 1);
        for item in &mut items {
            if stream {
                self.fill_quote(&outbox, item, |m| filter.keeps(m))?;
            } else {
                self.fill_thread(&outbox, item)?;
                // Listed apart, it stays so once what it answers comes. The
                // oldest of a circle of answers is listed with what it
                // answers here, so it is not apart (postrinch-store's
                // social/cycles.rs).
                let id = item.message.id.as_str();
                item.apart |= item.message.parent.is_some() && apart.contains(&id);
            }
        }
        Ok(items)
    }

    /// The messages of `places` that mention the person and `filter`
    /// keeps, older than `before`, newest first.
    fn mentions(
        &self,
        places: &[SocialPlace],
        before: Option<&SocialCursor>,
        filter: &Filter,
        listing: &SocialListing,
    ) -> CommandResult<Vec<SocialItem>> {
        let wanted: HashSet<(String, &str)> = places
            .iter()
            .map(|p| (social_account_key(&p.account), p.id.as_str()))
            .collect();
        let mut outboxes: HashMap<(String, String), PlaceOutbox> = HashMap::new();
        let mut items = Vec::new();
        for message in self.store.social_mentions(usize::MAX)? {
            let key = (social_account_key(&message.account), message.place.clone());
            if !wanted.contains(&(key.0.clone(), key.1.as_str()))
                || before.is_some_and(|c| !older(&message, c))
            {
                continue;
            }
            let outbox = match outboxes.entry(key) {
                std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
                std::collections::hash_map::Entry::Vacant(v) => {
                    let (account, place) = v.key();
                    let outbox = self.place_outbox(account, place)?;
                    v.insert(outbox)
                }
            };
            let mut item = outbox.lay_over(message);
            if filter.keeps(&item.message) {
                if listing.replies == SocialReplies::Stream {
                    // Mentions lists only those that mention the person.
                    self.fill_quote(outbox, &mut item, |m| m.mentions_me && filter.keeps(m))?;
                } else {
                    self.fill_thread(outbox, &mut item)?;
                }
                items.push(item);
            }
        }
        Ok(items)
    }
}

/// The first `limit` of `items` and the rest of the instant of the last
/// of them, newest first, and where the next page starts when there are
/// more.
fn page(mut items: Vec<SocialItem>, limit: usize) -> SocialPage {
    newest_first(&mut items);
    let end = whole_instants(&items, limit);
    let more = items.len() > end;
    items.truncate(end);
    let older = more
        .then(|| {
            items.last().map(|i| SocialCursor {
                created: i.message.created,
            })
        })
        .flatten();
    SocialPage { items, older }
}

/// How many of `items`, newest first, a page of `limit` holds: `limit`,
/// and those after them made in the same instant as the last of them.
fn whole_instants(items: &[SocialItem], limit: usize) -> usize {
    let Some(last) = limit.checked_sub(1).and_then(|at| items.get(at)) else {
        return items.len().min(limit);
    };
    let created = last.message.created;
    limit
        + items[limit..]
            .iter()
            .take_while(|i| i.message.created == created)
            .count()
}

/// A page of nothing, and nothing older.
fn nothing() -> SocialPage {
    SocialPage {
        items: Vec::new(),
        older: None,
    }
}

/// Sort newest first, in the whole order pages go by.
fn newest_first(items: &mut [SocialItem]) {
    items.sort_by(|a, b| order(&b.message).cmp(&order(&a.message)));
}

/// Where a message comes in the order pages go by, oldest least.
/// The whole order pages, threads and lists of messages go by, oldest
/// least: when each was made, then, of one instant, its place and where it
/// comes among the place's ([`SocialMessage::seq`]).
pub(crate) fn order(m: &SocialMessage) -> (i64, String, &str, i64, &str) {
    (
        m.created,
        social_account_key(&m.account),
        &m.place,
        m.seq,
        &m.id,
    )
}

/// Whether `message` was made before the cursor's instant.
fn older(message: &SocialMessage, c: &SocialCursor) -> bool {
    message.created < c.created
}

/// An error for a page of no messages.
fn check_limit(limit: usize) -> CommandResult<()> {
    if limit == 0 {
        return Err(CommandError::Invalid(
            "Ask for at least one message.".into(),
        ));
    }
    Ok(())
}
