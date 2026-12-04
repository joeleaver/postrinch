//! Asking a side for the page older than what is kept of it.

use std::sync::Arc;

use postrinch_ofscp::Identity;
use postrinch_ofscp::http::{Client, Direction, PageRequest};
use postrinch_ofscp::ofscp_core::wire::{MessagesPage, TimelineItem};
use postrinch_store::Mark;

use super::Tried;
use super::sides::{At, Side, Target};
use crate::outbox::outcome::is_not_found;
use crate::paging::{CAME_BACK, MAX_WALK_PAGES, PAGE_LIMIT, Walked, endless};
use crate::sync::message::{self, Held, held_by};
use crate::{Social, SocialError, SocialResult};

/// A page to keep.
pub(super) struct Found {
    pub(super) side: Side,
    /// Its messages, oldest first.
    pub(super) held: Vec<Held>,
    /// Where the page after it starts; `None` at the beginning.
    pub(super) next: Option<String>,
    /// When the side had no run, and this is its newest page: the
    /// cursor of its newest message, where live events resume from if
    /// nothing says so yet.
    pub(super) first: Option<Option<String>>,
    /// Its messages newest first, as the provider has them.
    pub(super) marks: Vec<Mark>,
}

/// What asking a side came to.
pub(super) enum Reached {
    Page(Box<Found>),
    /// The provider knows nothing of the conversation.
    Nothing,
}

impl Social {
    /// The page of `side` older than what is kept of it.
    ///
    /// Where no cursor says where that is, or the provider no longer takes
    /// the one kept, it is found again from the bottom of the run, walking
    /// back from the newest page. A side with no run gets its newest page;
    /// one begun by pages with no messages, the page below those.
    pub(super) async fn page_of(
        &self,
        identity: &Arc<Identity>,
        at: &At,
        side: &Side,
        tried: &mut Tried,
    ) -> SocialResult<Reached> {
        let asking = Asking::new(self, identity, at, side);
        if let Some(cursor) = side.asked.older() {
            let request = PageRequest::after(cursor.to_owned(), Direction::Backward);
            match asking.fetch(&request).await {
                Err(error) if is_bad_request(&error) => {
                    tracing::info!(provider = %side.holder, place = %at.place.id, %error, "where scrolling back got to is found again");
                }
                page => {
                    let page = page?;
                    tried.asked(&side.holder, cursor);
                    let next = page.page.next_cursor;
                    // One this ask went on from already goes round: it is
                    // no end of the place's history.
                    if next
                        .as_ref()
                        .is_some_and(|next| tried.came_back(&side.holder, next))
                    {
                        let holder = side.holder.to_string();
                        return Err(endless(&holder, &at.place.id, CAME_BACK));
                    }
                    let marks = asking.marks(&page.items);
                    return Ok(Reached::Page(Box::new(Found {
                        marks,
                        side: side.clone(),
                        held: held_by(&side.holder, page.items),
                        next,
                        first: None,
                    })));
                }
            }
        }
        if let Some(run) = side.asked.run() {
            return Ok(Reached::Page(Box::new(asking.below(run.bottom()).await?)));
        }
        match asking.fetch(&PageRequest::newest()).await {
            // A conversation neither has written in is not there yet.
            Err(error)
                if is_not_found(&error)
                    && !side.has_messages
                    && matches!(at.target, Target::Conversation(_)) =>
            {
                Ok(Reached::Nothing)
            }
            page => {
                let page = page?;
                let marks = asking.marks(&page.items);
                Ok(Reached::Page(Box::new(Found {
                    marks,
                    side: side.clone(),
                    held: held_by(&side.holder, page.items),
                    next: page.page.next_cursor,
                    first: Some(page.page.prev_cursor),
                })))
            }
        }
    }
}

/// Asking one side of a place.
pub(super) struct Asking<'a> {
    social: &'a Social,
    pub(super) identity: &'a Identity,
    client: Client,
    pub(super) at: &'a At,
    pub(super) side: &'a Side,
}

impl<'a> Asking<'a> {
    /// `identity` asking `side` of `at`.
    pub(super) fn new(
        social: &'a Social,
        identity: &'a Arc<Identity>,
        at: &'a At,
        side: &'a Side,
    ) -> Self {
        Self {
            social,
            identity,
            client: social.client(identity, &side.holder),
            at,
            side,
        }
    }
}

impl Asking<'_> {
    pub(super) async fn fetch(&self, request: &PageRequest) -> SocialResult<MessagesPage> {
        let found = match &self.at.target {
            Target::Channel(c) => self.client.messages(&c.group, &c.channel, request).await,
            Target::Conversation(dm) => self.client.dm_messages(dm, request).await,
        };
        self.social
            .checked(self.identity, &self.client, found)
            .await
    }

    /// `items`, newest first, as marks.
    fn marks(&self, items: &[TimelineItem]) -> Vec<Mark> {
        let reader = self.at.reader(self.identity.actor());
        message::marks(&reader, &self.side.holder, items)
    }

    /// What is just below `bottom`, the run's, found by walking back from
    /// the newest page as far as the first that has it, or a message older
    /// than it where the provider no longer does.
    ///
    /// Messages on the way are in the run, or in a gap above it, which a
    /// backfill is to fill: they are left.
    async fn below(&self, bottom: &Mark) -> SocialResult<Found> {
        // Newest first.
        let mut below: Vec<(Mark, Held)> = Vec::new();
        let holder = self.side.holder.to_string();
        let mut walked = Walked::new(&holder, &self.at.place.id, MAX_WALK_PAGES);
        let mut request = PageRequest::newest().limit(PAGE_LIMIT);
        loop {
            let MessagesPage { items, page } = self.fetch(&request).await?;
            let mut passed = false;
            // In the provider's own order, which says which of two messages
            // made in the same second is below the other.
            let marks = self.marks(&items);
            for (mark, held) in marks
                .into_iter()
                .zip(newest_first(&self.side.holder, items))
            {
                if mark.id == bottom.id {
                    below.clear();
                    passed = true;
                } else if mark.at <= bottom.at {
                    passed |= mark.at < bottom.at;
                    below.push((mark, held));
                }
            }
            match page.next_cursor {
                Some(next) if !passed => {
                    // One that goes round, or on for ever, is no end of it.
                    walked.follow(&next)?;
                    request = PageRequest::after(next, Direction::Backward).limit(PAGE_LIMIT);
                }
                // Where the walk stops, a cursor given before says nothing
                // of what is below.
                next => {
                    let next = next.filter(|next| !walked.followed(next));
                    let (marks, mut held): (Vec<_>, Vec<_>) = below.into_iter().unzip();
                    held.reverse();
                    return Ok(Found {
                        marks,
                        side: self.side.clone(),
                        held,
                        next,
                        first: None,
                    });
                }
            }
        }
    }
}

/// `items`, messages newest first, as [`held_by`] gives them but in the
/// order they came.
fn newest_first(
    holder: &postrinch_ofscp::ofscp_core::Authority,
    items: Vec<TimelineItem>,
) -> Vec<Held> {
    let order: Vec<String> = items
        .iter()
        .filter_map(|item| match item {
            TimelineItem::Message(message) => Some(message.id.to_string()),
            TimelineItem::Reaction(_) => None,
        })
        .collect();
    let mut held = held_by(holder, items);
    held.sort_by_key(|h| order.iter().position(|id| id == h.message.id.as_str()));
    held
}

/// Whether `error` is a `400`: the cursor is none the provider takes.
fn is_bad_request(error: &SocialError) -> bool {
    matches!(error, SocialError::Transport(postrinch_ofscp::Error::Problem(p)) if p.status == 400)
}
