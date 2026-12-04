//! Reading a place through its timeline (social/timeline.rs): a page of
//! what begins its threads, or of all its messages, its unread count, its
//! newest message, read once from the database and then from what is kept.

use std::collections::HashMap;
use std::sync::Arc;

use super::cycles::circle_heads;
use super::messages::{MESSAGE, message_key};
use super::timeline::{At, SocialUnread, Timeline};
use super::{KEY, SocialMessage, scoped};
use crate::codec::Fields;
use crate::{Store, StoreResult};

/// The messages that begin what a place keeps of its threads, or all of
/// them, newest first, each read as it is reached
/// ([`Store::newest_social_messages`],
/// [`Store::newest_social_messages_all`]). One whose content is not here
/// yet (a put was interrupted, and its repeat finishes it), or that left
/// the place since its order was read, is passed over.
pub struct NewestMessages<'a> {
    store: &'a Store,
    timeline: Arc<Timeline>,
    /// Whether it walks all of the place's messages, not only those that
    /// begin its threads.
    every: bool,
    /// The messages below this index in the walked order are still to
    /// come.
    next: usize,
    /// Replies listed too, whatever they answer, oldest first; those below
    /// `next_extra` are still to come.
    extra: Vec<At>,
    next_extra: usize,
}

impl Iterator for NewestMessages<'_> {
    type Item = StoreResult<SocialMessage>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let walked = if self.every {
                all_of(&self.timeline)
            } else {
                &self.timeline.order
            };
            let order = self.next.checked_sub(1).map(|i| &walked[i]);
            let extra = self.next_extra.checked_sub(1).map(|i| &self.extra[i]);
            let key = match (order, extra) {
                (None, None) => return None,
                (Some(o), Some(e)) if e > o => {
                    self.next_extra -= 1;
                    &e.key
                }
                (Some(o), _) => {
                    self.next -= 1;
                    &o.key
                }
                (None, Some(e)) => {
                    self.next_extra -= 1;
                    &e.key
                }
            };
            let found = match self.store.find(MESSAGE, KEY, key) {
                Ok(found) => found,
                Err(error) => return Some(Err(error)),
            };
            let Some(scalars) = found else { continue };
            match self.store.decode_social_message(&scalars) {
                Ok(Some(message)) => return Some(Ok(message)),
                Ok(None) => {}
                Err(error) => return Some(Err(error)),
            }
        }
    }
}

impl Store {
    /// The messages that begin what a place keeps of its threads, and the
    /// replies `apart` names by id whatever they answer (a list goes on
    /// showing by themselves those it showed so, once what they answer
    /// comes), newest first, from just before `before` (the `created` and
    /// `seq` of the oldest one shown) or from the newest. What each says is
    /// read only as the walk reaches it.
    pub fn newest_social_messages(
        &self,
        account: &str,
        place: &str,
        before: Option<(i64, i64)>,
        apart: &[&str],
    ) -> StoreResult<NewestMessages<'_>> {
        let timeline = self.timeline(&scoped(account, place), false)?;
        let is_before = |at: &At| before.is_none_or(|b| (at.created, at.seq) < b);
        let next = timeline.order.partition_point(&is_before);
        let mut extra = Vec::new();
        for id in apart {
            let key = message_key(account, place, id);
            let Some(scalars) = self.find(MESSAGE, KEY, &key)? else {
                continue;
            };
            let at = at_of(&scalars)?;
            if is_before(&at) && timeline.order.binary_search(&at).is_err() {
                extra.push(at);
            }
        }
        extra.sort_unstable();
        extra.dedup();
        Ok(NewestMessages {
            store: self,
            next_extra: extra.len(),
            extra,
            timeline,
            every: false,
            next,
        })
    }

    /// All of a place's messages, replies among them, newest first, from
    /// just before `before` (the `created` and `seq` of the oldest one
    /// shown) or from the newest: for a stream that shows each reply at
    /// its own time. What each says is read only as the walk reaches it.
    pub fn newest_social_messages_all(
        &self,
        account: &str,
        place: &str,
        before: Option<(i64, i64)>,
    ) -> StoreResult<NewestMessages<'_>> {
        let timeline = self.timeline(&scoped(account, place), true)?;
        let next =
            all_of(&timeline).partition_point(|at| before.is_none_or(|b| (at.created, at.seq) < b));
        Ok(NewestMessages {
            store: self,
            next_extra: 0,
            extra: Vec::new(),
            timeline,
            every: true,
            next,
        })
    }

    /// How many of a place's messages, replies among them, are unread.
    pub fn social_unread(&self, account: &str, place: &str) -> StoreResult<SocialUnread> {
        let timeline = self.timeline(&scoped(account, place), false)?;
        Ok(SocialUnread {
            unread: timeline.unread.len(),
            mentions: timeline
                .unread
                .values()
                .filter(|u| u.facts.mentions_me)
                .count(),
        })
    }

    /// A place's newest message, replies among them; `None` when it has
    /// none, or when the newest has no content yet (a put was interrupted,
    /// and its repeat finishes it).
    pub fn social_last_message(
        &self,
        account: &str,
        place: &str,
    ) -> StoreResult<Option<SocialMessage>> {
        let timeline = self.timeline(&scoped(account, place), false)?;
        let Some(newest) = &timeline.newest else {
            return Ok(None);
        };
        match self.find(MESSAGE, KEY, &newest.key)? {
            Some(scalars) => self.decode_social_message(&scalars),
            None => Ok(None),
        }
    }

    /// The timeline of the place whose key is `place`, read once and kept;
    /// holding all its messages when `every` asks for them.
    pub(super) fn timeline(&self, place: &str, every: bool) -> StoreResult<Arc<Timeline>> {
        let epoch = match self.timelines.cached(place, every) {
            Ok(timeline) => return Ok(timeline),
            Err(epoch) => epoch,
        };
        let mut timeline = Timeline::default();
        // By key: where each comes, and what it answers.
        let mut parents = HashMap::new();
        for scalars in self.social_where(MESSAGE, "place", place)? {
            let key = scalars.str(KEY)?;
            if scalars.bool("unread")? {
                timeline
                    .unread
                    .insert(key.clone(), self.unread_of(&scalars)?);
            }
            let at = at_of(&scalars)?;
            if timeline.newest.as_ref().is_none_or(|newest| *newest < at) {
                timeline.newest = Some(at.clone());
            }
            parents.insert(key, (at, scalars.opt_str("parent")?));
        }
        let mut all = Vec::new();
        for (at, parent) in parents.values() {
            if every {
                all.push(at.clone());
            }
            if parent.as_ref().is_none_or(|p| !parents.contains_key(p)) {
                timeline.order.push(at.clone());
            }
        }
        // And the oldest of each circle of replies (social/cycles.rs).
        timeline.order.extend(circle_heads(&parents));
        timeline.order.sort_unstable();
        if every {
            all.sort_unstable();
            timeline.every = Some(all);
        }
        Ok(self.timelines.keep(place, epoch, timeline))
    }
}

/// All the messages of a timeline read for them ([`Store::timeline`] with
/// `every`), which always holds them.
fn all_of(timeline: &Timeline) -> &[At] {
    timeline
        .every
        .as_deref()
        .expect("a timeline read for all its messages holds them")
}

/// Where the message of `scalars` comes in its place's order.
pub(super) fn at_of(scalars: &Fields) -> StoreResult<At> {
    Ok(At {
        created: scalars.datetime("created")?,
        seq: scalars.i64("seq")?,
        key: scalars.str(KEY)?,
    })
}
