//! A place's history as scrolling back fetches it (docs/ofscp.md,
//! "Storage"): what of it is here, and pages older than that kept.

use std::cmp::Reverse;
use std::collections::HashSet;

use super::messages::{MESSAGE, order_of};
use super::ties::Arrival;
use super::{KEY, MessagePut, SocialMessage, SocialPlace, scoped};
use crate::keys::SEP;
use crate::{Store, StoreError, StoreResult};

/// A message of an older page, to keep.
#[derive(Debug, Clone, PartialEq)]
pub struct OlderMessage {
    pub message: SocialMessage,
    /// The text full-text search finds it by.
    pub search_text: String,
}

/// An older page as kept.
#[derive(Debug, Clone, PartialEq)]
pub struct OlderKept {
    /// The place, as it is now.
    pub place: SocialPlace,
    /// What was done with each of the page's messages, in its order.
    pub put: Vec<OlderPut>,
}

/// What became of one message of an older page.
#[derive(Debug, Clone, PartialEq)]
pub struct OlderPut {
    /// The message, as it is now kept.
    pub message: SocialMessage,
    /// Whether it was not here before.
    pub new: bool,
    pub put: MessagePut,
}

impl Store {
    /// When each message of a place was made, and its id, replies among
    /// them: newest first, those of one instant as [`SocialMessage::seq`]
    /// orders them.
    pub fn social_place_message_ids(
        &self,
        account: &str,
        place: &str,
    ) -> StoreResult<Vec<(i64, String)>> {
        let place = scoped(account, place);
        let prefix = format!("{place}{SEP}");
        let mut found = Vec::new();
        for scalars in self.social_where(MESSAGE, "place", &place)? {
            let key = scalars.str(KEY)?;
            let id = key.strip_prefix(&prefix).ok_or_else(|| {
                StoreError::corrupt(MESSAGE, scalars.id(), format!("key {key:?}"))
            })?;
            found.push((order_of(&scalars)?, id.to_owned()));
        }
        found.sort_by_key(|f| Reverse(f.0));
        Ok(found
            .into_iter()
            .map(|((created, _), id)| (created, id))
            .collect())
    }

    /// [`Store::change_social_place`], `change` being given the ids of the
    /// place's messages that are here: pages kept before are still here
    /// when it says how far they reach, unless the place was forgotten with
    /// them meanwhile, and kept again.
    pub fn change_social_place_by_messages(
        &self,
        account: &str,
        id: &str,
        change: impl FnOnce(&mut SocialPlace, &HashSet<String>),
    ) -> StoreResult<Option<SocialPlace>> {
        self.social_locked(|| {
            let Some(mut place) = self.social_place(account, id)? else {
                return Ok(None);
            };
            let here = self.social_place_message_ids(account, id)?;
            change(&mut place, &here.into_iter().map(|(_, id)| id).collect());
            self.write_social_place(&place)?;
            Ok(Some(place))
        })
    }

    /// Keep a page of older messages of a place, with no other change to a
    /// social object in between: its messages, then the place as `change`
    /// leaves it (where the page after this one starts). Nothing is kept,
    /// and `None` given, when the place is not here, or `change` says the
    /// place is no longer as the page was fetched for.
    ///
    /// `merge` says what to keep of a message already here, given as kept
    /// and as the page has it; `None` leaves it as it is. `page` is newest
    /// first, in its provider's order: those of it made in one instant are
    /// kept in that order, and among the others of that instant as
    /// [`Store::order_ties`] puts them, `ours` saying which messages kept
    /// here, by id, are of the timeline the page is of. A queued post the
    /// page has the copy of is settled, as
    /// [`Store::put_social_message`] does. Interrupted part-way, the place
    /// still says where the page starts: it is fetched again, and keeping
    /// it finishes what was left. `ours`, `change` and `merge` must not call the
    /// store: the social lock is held while they run.
    pub fn keep_older_social_messages(
        &self,
        account: &str,
        place: &str,
        page: Vec<OlderMessage>,
        ours: &dyn Fn(&str) -> bool,
        merge: impl Fn(&SocialMessage, OlderMessage) -> Option<OlderMessage>,
        change: impl FnOnce(&mut SocialPlace) -> bool,
    ) -> StoreResult<Option<OlderKept>> {
        self.social_locked(|| {
            let Some(mut kept) = self.social_place(account, place)? else {
                return Ok(None);
            };
            if !change(&mut kept) {
                return Ok(None);
            }
            let mut put = Vec::with_capacity(page.len());
            let order: Vec<(i64, String)> = page
                .iter()
                .rev()
                .map(|o| (o.message.created, o.message.id.clone()))
                .collect();
            for older in page {
                let here = self.social_message(account, place, &older.message.id)?;
                let new = here.is_none();
                let older = match &here {
                    Some(here) => merge(here, older),
                    None => Some(older),
                };
                let changed = match &older {
                    Some(o) => {
                        self.write_social_message(&o.message, &o.search_text, Arrival::Oldest)?
                    }
                    None => false,
                };
                let Some(message) = older.map(|o| o.message).or(here) else {
                    continue;
                };
                // Even when it is left as it is: a put interrupted before
                // this left the post queued.
                let settled = self.settle_own_post(&message)?;
                put.push(OlderPut {
                    message,
                    new,
                    put: MessagePut { changed, settled },
                });
            }
            let moved = self.order_ties(account, place, &order, ours)?;
            for older in &mut put {
                if let Some(seq) = moved.get(&older.message.id) {
                    older.message.seq = *seq;
                }
            }
            self.write_social_place(&kept)?;
            Ok(Some(OlderKept { place: kept, put }))
        })
    }
}
