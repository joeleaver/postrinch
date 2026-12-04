//! What a stream needs of a place, held in memory beside the database for
//! the places whose streams are read: the messages that begin what it
//! keeps of its threads in order (those that answer none, those that
//! answer one not here: social/threads.rs, and the oldest of each circle
//! of replies: social/cycles.rs), and all of its messages in order for a
//! stream that shows replies at their own time, so that a page of a long
//! place reads that page and not the whole place; and which of its
//! messages are unread, so that its counts read none.
//!
//! The database can find a place's messages, but not in order, nor count
//! them: each read decodes every one, which for a place of thousands is
//! tens of milliseconds, and a stream is loaded again on every message that
//! comes. So a place's [`Timeline`] is read once, when first wanted, and
//! kept: every write of a message goes through [`Store`]'s social message
//! methods, which change it as they change the message, or let it go when
//! a message leaves the place, changes its place in it, or is what a reply
//! that began a thread answers. The store is
//! opened by one process at a time, so nothing writes behind them. Only the
//! last [`HELD`] places read are kept.
//!
//! A read and a write may cross: each change of a place is counted, and an
//! order read while one was made is used for that read but not kept.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::cycles::circle_heads;
use super::messages::{MESSAGE, message_key};
use super::{KEY, SocialMessage, scoped};
use crate::codec::Fields;
use crate::{Store, StoreResult};

/// How many places' timelines are kept.
const HELD: usize = 64;

/// Where a message comes in its place's order, oldest least.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct At {
    pub(super) created: i64,
    /// Its place among those made in the same instant (social/ties.rs).
    pub(super) seq: i64,
    /// Its key (`message_key`).
    pub(super) key: String,
}

/// What is kept of a place.
#[derive(Debug, Clone, Default)]
pub(super) struct Timeline {
    /// The messages that begin what it keeps of its threads, oldest
    /// first.
    order: Vec<At>,
    /// All of its messages, replies among them, oldest first.
    every: Vec<At>,
    /// Its unread messages, replies among them, by key: whether each
    /// mentions the person.
    unread: HashMap<String, bool>,
}

/// How many of a place's messages are unread.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SocialUnread {
    pub unread: usize,
    /// How many of those mention the person.
    pub mentions: usize,
}

/// The places' timelines kept (see the module's documentation).
#[derive(Default)]
pub(crate) struct Timelines(Mutex<Held>);

#[derive(Default)]
struct Held {
    /// By place key: the timeline, and when it was last read.
    places: HashMap<String, (Arc<Timeline>, u64)>,
    /// How many times each place changed, by place key.
    changes: HashMap<String, u64>,
    /// How many times every place was let go of at once.
    all: u64,
    /// Counts reads, to let go of the least recently read.
    clock: u64,
}

/// What a place had become when its timeline was read: one is kept only
/// if nothing changed the place meanwhile.
#[derive(PartialEq, Eq, Clone, Copy)]
struct Epoch(u64, u64);

impl Held {
    fn epoch(&self, place: &str) -> Epoch {
        Epoch(self.all, self.changes.get(place).copied().unwrap_or(0))
    }

    fn changed(&mut self, place: &str) {
        *self.changes.entry(place.to_owned()).or_default() += 1;
    }
}

impl Timelines {
    fn held(&self) -> std::sync::MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The timeline of `place` if it is kept, or what the place has become.
    fn cached(&self, place: &str) -> Result<Arc<Timeline>, Epoch> {
        let mut held = self.held();
        held.clock += 1;
        let now = held.clock;
        match held.places.get_mut(place) {
            Some((timeline, used)) => {
                *used = now;
                Ok(Arc::clone(timeline))
            }
            None => Err(held.epoch(place)),
        }
    }

    /// Keep `timeline`, read of `place` as it was at `epoch`, unless the
    /// place changed since.
    fn keep(&self, place: &str, epoch: Epoch, timeline: Timeline) -> Arc<Timeline> {
        let timeline = Arc::new(timeline);
        let mut held = self.held();
        if held.epoch(place) != epoch {
            return timeline;
        }
        if held.places.len() >= HELD {
            let oldest = held
                .places
                .iter()
                .min_by_key(|(_, (_, used))| *used)
                .map(|(place, _)| place.clone());
            if let Some(oldest) = oldest {
                held.places.remove(&oldest);
            }
        }
        let now = held.clock;
        held.places
            .insert(place.to_owned(), (Arc::clone(&timeline), now));
        timeline
    }

    /// A message of `place` was kept for the first time; `begins` when it
    /// begins what is kept of its thread.
    pub(super) fn added(&self, place: &str, at: At, begins: bool) {
        let mut held = self.held();
        held.changed(place);
        if let Some((timeline, _)) = held.places.get_mut(place) {
            // The timeline may have been read with it already.
            if begins && let Err(i) = timeline.order.binary_search(&at) {
                Arc::make_mut(timeline).order.insert(i, at.clone());
            }
            if let Err(i) = timeline.every.binary_search(&at) {
                Arc::make_mut(timeline).every.insert(i, at);
            }
        }
    }

    /// A message of `place`, by key, is now unread (whether it mentions the
    /// person), or read (`None`).
    pub(super) fn unread(&self, place: &str, key: &str, unread: Option<bool>) {
        let mut held = self.held();
        held.changed(place);
        if let Some((timeline, _)) = held.places.get_mut(place)
            && timeline.unread.get(key).copied() != unread
        {
            let timeline = Arc::make_mut(timeline);
            match unread {
                Some(mentions) => timeline.unread.insert(key.to_owned(), mentions),
                None => timeline.unread.remove(key),
            };
        }
    }

    /// `place` changed otherwise: its timeline is read again when wanted.
    pub(super) fn forget(&self, place: &str) {
        let mut held = self.held();
        held.changed(place);
        held.places.remove(place);
    }

    /// Every place changed.
    pub(super) fn forget_all(&self) {
        let mut held = self.held();
        held.all += 1;
        held.places.clear();
    }
}

/// The messages that begin what a place keeps of its threads, or all of
/// them, newest first, each read as it is reached
/// ([`Store::newest_social_messages`], [`Store::newest_social_messages_all`]).
/// One whose content is not here yet
/// (a put was interrupted, and its repeat finishes it), or that left the
/// place since its order was read, is passed over.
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
                &self.timeline.every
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
        let timeline = self.timeline(&scoped(account, place))?;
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
        let timeline = self.timeline(&scoped(account, place))?;
        let next = timeline
            .every
            .partition_point(|at| before.is_none_or(|b| (at.created, at.seq) < b));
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
        let timeline = self.timeline(&scoped(account, place))?;
        Ok(SocialUnread {
            unread: timeline.unread.len(),
            mentions: timeline.unread.values().filter(|m| **m).count(),
        })
    }

    /// The timeline of the place whose key is `place`, read once and kept.
    fn timeline(&self, place: &str) -> StoreResult<Arc<Timeline>> {
        let epoch = match self.timelines.cached(place) {
            Ok(timeline) => return Ok(timeline),
            Err(epoch) => epoch,
        };
        let mut timeline = Timeline::default();
        // By key: where each comes, and what it answers.
        let mut parents = HashMap::new();
        for scalars in self.social_where(MESSAGE, "place", place)? {
            let key = scalars.str(KEY)?;
            if scalars.bool("unread")? {
                let mentions = scalars.bool("mentions_me")?;
                timeline.unread.insert(key.clone(), mentions);
            }
            parents.insert(key, (at_of(&scalars)?, scalars.opt_str("parent")?));
        }
        for (at, parent) in parents.values() {
            timeline.every.push(at.clone());
            if parent.as_ref().is_none_or(|p| !parents.contains_key(p)) {
                timeline.order.push(at.clone());
            }
        }
        // And the oldest of each circle of replies (social/cycles.rs).
        timeline.order.extend(circle_heads(&parents));
        timeline.order.sort_unstable();
        timeline.every.sort_unstable();
        Ok(self.timelines.keep(place, epoch, timeline))
    }
}

/// Where the message of `scalars` comes in its place's order.
pub(super) fn at_of(scalars: &Fields) -> StoreResult<At> {
    Ok(At {
        created: scalars.datetime("created")?,
        seq: scalars.i64("seq")?,
        key: scalars.str(KEY)?,
    })
}
