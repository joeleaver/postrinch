//! Asking a side for the page older than what is kept of it.

use std::collections::HashSet;
use std::sync::Arc;

use postrinch_ofscp::Identity;
use postrinch_ofscp::http::{Client, Direction, PageRequest};
use postrinch_ofscp::ofscp_core::wire::{MessagesPage, TimelineItem};

use super::Tried;
use super::sides::{At, Side, Target};
use crate::outbox::outcome::is_not_found;
use crate::sync::message::{Held, held_by, kept_id};
use crate::{Social, SocialError, SocialResult};

/// A page to keep.
pub(super) struct Found {
    pub(super) side: Side,
    /// Its messages, oldest first.
    pub(super) held: Vec<Held>,
    /// Where the page after it starts; `None` at the beginning.
    pub(super) next: Option<String>,
    /// When nothing was kept of the side, and this is its newest page: the
    /// cursor of its newest message, where live events resume from if
    /// nothing says so yet.
    pub(super) first: Option<Option<String>>,
}

/// What asking a side came to.
pub(super) enum Reached {
    Page(Found),
    /// The provider knows nothing of the conversation.
    Nothing,
}

impl Social {
    /// The page of `side` older than what is kept of it.
    ///
    /// Where no cursor says where that is, or the provider no longer takes
    /// the one kept, it is found again from what is kept, walking back from
    /// the newest page. A side nothing is kept of gets its newest page.
    pub(super) async fn page_of(
        &self,
        identity: &Arc<Identity>,
        at: &At,
        side: &Side,
        tried: &mut Tried,
    ) -> SocialResult<Reached> {
        let asking = Asking {
            social: self,
            identity,
            client: self.client(identity, &side.holder),
            at,
            side,
        };
        if let Some(cursor) = &side.older {
            let request = PageRequest::after(cursor.clone(), Direction::Backward);
            match asking.fetch(&request).await {
                Err(error) if is_bad_request(&error) => {
                    tracing::info!(provider = %side.holder, place = %at.place.id, %error, "where scrolling back got to is found again");
                }
                page => {
                    let page = page?;
                    tried.cursors.push(cursor.clone());
                    let next = page.page.next_cursor;
                    return Ok(Reached::Page(Found {
                        side: side.clone(),
                        held: held_by(&side.holder, page.items),
                        next: next.filter(|next| !tried.cursors.contains(next)),
                        first: None,
                    }));
                }
            }
        }
        if !side.held.is_empty() {
            return Ok(Reached::Page(asking.below_kept().await?));
        }
        match asking.fetch(&PageRequest::newest()).await {
            // A conversation neither has written in is not there yet.
            Err(error) if is_not_found(&error) && matches!(at.target, Target::Conversation(_)) => {
                tried.empty.push(side.holder.clone());
                Ok(Reached::Nothing)
            }
            page => {
                let page = page?;
                Ok(Reached::Page(Found {
                    side: side.clone(),
                    held: held_by(&side.holder, page.items),
                    next: page.page.next_cursor,
                    first: Some(page.page.prev_cursor),
                }))
            }
        }
    }
}

/// Asking one side of a place.
struct Asking<'a> {
    social: &'a Social,
    identity: &'a Identity,
    client: Client,
    at: &'a At,
    side: &'a Side,
}

impl Asking<'_> {
    async fn fetch(&self, request: &PageRequest) -> SocialResult<MessagesPage> {
        let found = match &self.at.target {
            Target::Channel(c) => self.client.messages(&c.group, &c.channel, request).await,
            Target::Conversation(dm) => self.client.dm_messages(dm, request).await,
        };
        self.social
            .checked(self.identity, &self.client, found)
            .await
    }

    /// What is just below the oldest message kept, found by walking back
    /// from the newest page as far as the first with a message older than
    /// all that are kept.
    ///
    /// Messages on the way that are not kept, and are above one that is,
    /// are in a gap, which a backfill is to fill: they are left to it.
    async fn below_kept(&self) -> SocialResult<Found> {
        let kept: HashSet<&str> = self.side.held.iter().map(|(_, id)| id.as_str()).collect();
        let oldest = self.side.oldest().unwrap_or(i64::MAX);
        let reader = self.at.reader(self.identity.actor());
        // Newest first.
        let mut below: Vec<Held> = Vec::new();
        let mut asked = HashSet::new();
        let mut request = PageRequest::newest().limit(100);
        loop {
            let MessagesPage { items, page } = self.fetch(&request).await?;
            let mut passed = false;
            // In the provider's own order, which says which of two messages
            // made in the same instant is below the other.
            for held in newest_first(&self.side.holder, items) {
                let created = held.message.created_at.as_millisecond();
                let id = kept_id(&reader, &self.side.holder, held.message.id.as_str());
                if kept.contains(id.as_str()) {
                    below.clear();
                } else if created <= oldest {
                    passed |= created < oldest;
                    below.push(held);
                }
            }
            // A cursor given before goes round in a circle.
            let next = page.next_cursor.filter(|next| asked.insert(next.clone()));
            match next {
                Some(next) if !passed => {
                    request = PageRequest::after(next, Direction::Backward).limit(100);
                }
                next => {
                    below.reverse();
                    return Ok(Found {
                        side: self.side.clone(),
                        held: below,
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
