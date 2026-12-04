//! What a stream needs of a place, held in memory beside the database for
//! the places whose streams are read: the messages that begin what it
//! keeps of its threads in order (those that answer none, those that
//! answer one not here: social/threads.rs, and the oldest of each circle
//! of replies: social/cycles.rs), so that a page of a long place reads
//! that page and not the whole place; which of its messages are unread,
//! so that its counts read none; and, once a stream that shows replies at
//! their own time reads it, all of its messages in order.
//!
//! The database can find a place's messages, but not in order, nor count
//! them: each read decodes every one, which for a place of thousands is
//! tens of milliseconds, and a stream is loaded again on every message that
//! comes. So a place's [`Timeline`] is read once, when first wanted, and
//! kept: every write of a message goes through [`Store`]'s social message
//! methods, which change it as they change the message, or let it go when
//! a message leaves the place, changes its place in it, or is what a reply
//! that began a thread answers. The store is
//! opened by one process at a time, so nothing writes behind them. What is
//! kept is weighed in messages, not places ([`HELD`]): the least recently
//! read places are let go of beyond that.
//!
//! A read and a write may cross: each change of a place is counted, and an
//! order read while one was made is used for that read but not kept.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use super::unread_facts::Unread;

/// How much is kept of the places read: so many entries, one for each
/// message that begins a thread and one for each unread message, and one
/// for each message of a place read with replies at their own time
/// ([`Timeline::weight`]).
///
/// Weighed by messages, not places, because a view's tally, which the
/// sidebar reads for every view on every load, reads every place a view
/// shows, and the views together show every place: were fewer places kept
/// than the person has, the least recently read would always be the next
/// wanted, and every load would read every place afresh. Measured
/// (tests/timeline_cost.rs, a release build on tmpfs): a place of 10,000
/// messages, all unread, takes 365 ms to read and holds 4.6 MB, 243 bytes
/// an entry; kept, its count takes 22 µs. With 100 places of 200 unread
/// each, a count of 64 places kept had every load of the tallies take 4.7 s
/// (social_tally_time in postrinch-commands). 200,000 entries is at most
/// some 49 MB, every message unread, and far less as most are read (a read
/// message that answers another holds nothing): room for a few hundred
/// busy places, as many as a person reads.
const HELD: usize = 200_000;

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
    pub(super) order: Vec<At>,
    /// All of its messages, replies among them, oldest first: read only
    /// for a stream that shows replies at their own time
    /// ([`Store::newest_social_messages_all`]), as most places are read
    /// only for their threads and tallies, and this weighs a message each.
    pub(super) every: Option<Vec<At>>,
    /// Its unread messages, replies among them, by key, each with what
    /// a view's tally asks of it (social/unread_facts.rs).
    pub(super) unread: HashMap<String, Unread>,
    /// Its newest message, replies among them.
    pub(super) newest: Option<At>,
}

#[cfg(test)]
impl Timeline {
    /// Roughly how many bytes it holds on the heap: what HELD is weighed
    /// by (tests/timeline_cost.rs).
    pub(super) fn heap_bytes(&self) -> usize {
        use std::mem::size_of;
        let at = |at: &At| at.key.capacity();
        let opt = |s: &Option<String>| s.as_ref().map_or(0, String::capacity);
        let order =
            self.order.capacity() * size_of::<At>() + self.order.iter().map(at).sum::<usize>();
        // A hash table's slot is its key, its value and a control byte.
        let slots = self.unread.capacity() * (size_of::<String>() + size_of::<Unread>() + 1);
        let unread: usize = self
            .unread
            .iter()
            .map(|(key, u)| {
                let f = &u.facts;
                key.capacity()
                    + f.id.capacity()
                    + f.author.capacity()
                    + f.kind.capacity()
                    + opt(&f.parent)
            })
            .sum();
        let every = self.every.as_ref().map_or(0, |every| {
            every.capacity() * size_of::<At>() + every.iter().map(at).sum::<usize>()
        });
        order + every + slots + unread + self.newest.as_ref().map_or(0, at)
    }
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
    /// By place key.
    places: HashMap<String, Kept>,
    /// What they weigh together ([`Timeline::weight`]).
    weight: usize,
    /// How many times each place changed, by place key.
    changes: HashMap<String, u64>,
    /// How many times every place was let go of at once.
    all: u64,
    /// Counts reads, to let go of the least recently read.
    clock: u64,
}

/// A place's timeline, kept.
struct Kept {
    timeline: Arc<Timeline>,
    /// When it was last read.
    used: u64,
    /// What it weighed when last changed ([`Timeline::weight`]).
    weight: usize,
}

/// What a place had become when its timeline was read: one is kept only
/// if nothing changed the place meanwhile.
#[derive(PartialEq, Eq, Clone, Copy)]
pub(super) struct Epoch(u64, u64);

impl Timeline {
    /// What it weighs against [`HELD`]: an entry for each message that
    /// begins a thread and each that is unread, and for each message when
    /// it holds them all.
    fn weight(&self) -> usize {
        self.order.len() + self.unread.len() + self.every.as_ref().map_or(0, Vec::len)
    }
}

impl Held {
    fn epoch(&self, place: &str) -> Epoch {
        Epoch(self.all, self.changes.get(place).copied().unwrap_or(0))
    }

    /// `place` changed: a timeline read of it before is not kept. Its
    /// timeline, if kept, is given to `change` (which copies it only to
    /// change it, being shared with reads: `Arc::make_mut`).
    fn changed(&mut self, place: &str, change: impl FnOnce(&mut Arc<Timeline>)) {
        *self.changes.entry(place.to_owned()).or_default() += 1;
        if let Some(kept) = self.places.get_mut(place) {
            change(&mut kept.timeline);
            let weight = kept.timeline.weight();
            self.weight = self.weight - kept.weight + weight;
            kept.weight = weight;
        }
    }

    /// Let go of `place`'s timeline.
    fn remove(&mut self, place: &str) {
        if let Some(kept) = self.places.remove(place) {
            self.weight -= kept.weight;
        }
    }
}

impl Timelines {
    fn held(&self) -> std::sync::MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The timeline of `place` if it is kept, holding all its messages
    /// when `every` asks for them, or what the place has become.
    pub(super) fn cached(&self, place: &str, every: bool) -> Result<Arc<Timeline>, Epoch> {
        let mut held = self.held();
        held.clock += 1;
        let now = held.clock;
        match held.places.get_mut(place) {
            Some(kept) if !every || kept.timeline.every.is_some() => {
                kept.used = now;
                Ok(Arc::clone(&kept.timeline))
            }
            _ => Err(held.epoch(place)),
        }
    }

    /// Keep `timeline`, read of `place` as it was at `epoch`, unless the
    /// place changed since, letting go of the least recently read others
    /// while what is kept weighs more than [`HELD`]. One read as it is,
    /// holding all its messages, is not given up for one that doesn't (two
    /// reads crossing).
    pub(super) fn keep(&self, place: &str, epoch: Epoch, timeline: Timeline) -> Arc<Timeline> {
        let timeline = Arc::new(timeline);
        let mut held = self.held();
        if held.epoch(place) != epoch {
            return timeline;
        }
        let fuller = held
            .places
            .get(place)
            .is_some_and(|kept| kept.timeline.every.is_some() && timeline.every.is_none());
        if fuller {
            return timeline;
        }
        held.remove(place);
        let kept = Kept {
            timeline: Arc::clone(&timeline),
            used: held.clock,
            weight: timeline.weight(),
        };
        held.weight += kept.weight;
        held.places.insert(place.to_owned(), kept);
        while held.weight > HELD {
            let oldest = held
                .places
                .iter()
                .filter(|(other, _)| *other != place)
                .min_by_key(|(_, kept)| kept.used)
                .map(|(other, _)| other.clone());
            match oldest {
                Some(oldest) => held.remove(&oldest),
                // It weighs more than HELD alone: it is kept all the same,
                // as what was just read is what is wanted next.
                None => break,
            }
        }
        timeline
    }

    /// A message of `place` was kept for the first time, at `at`; whether
    /// it `begins` what is kept of its thread.
    pub(super) fn added(&self, place: &str, at: At, begins: bool) {
        self.held().changed(place, |timeline| {
            // The timeline may have been read with it already.
            let missing = match timeline.order.binary_search(&at) {
                Err(i) if begins => Some(i),
                _ => None,
            };
            let newer = timeline.newest.as_ref().is_none_or(|newest| *newest < at);
            let unheld = timeline
                .every
                .as_ref()
                .and_then(|every| every.binary_search(&at).err());
            if missing.is_none() && !newer && unheld.is_none() {
                return;
            }
            let timeline = Arc::make_mut(timeline);
            if let Some(i) = missing {
                timeline.order.insert(i, at.clone());
            }
            if let (Some(i), Some(every)) = (unheld, timeline.every.as_mut()) {
                every.insert(i, at.clone());
            }
            if newer {
                timeline.newest = Some(at);
            }
        });
    }

    /// A message of `place`, by key, is now unread (with what is kept of
    /// it), or read (`None`).
    pub(super) fn unread(&self, place: &str, key: &str, unread: Option<Unread>) {
        self.held().changed(place, |timeline| {
            if timeline.unread.get(key) == unread.as_ref() {
                return;
            }
            let timeline = Arc::make_mut(timeline);
            match unread {
                Some(unread) => timeline.unread.insert(key.to_owned(), unread),
                None => timeline.unread.remove(key),
            };
        });
    }

    /// `place` changed otherwise: its timeline is read again when wanted.
    pub(super) fn forget(&self, place: &str) {
        let mut held = self.held();
        held.changed(place, |_| {});
        held.remove(place);
    }

    /// Every place changed.
    pub(super) fn forget_all(&self) {
        let mut held = self.held();
        held.all += 1;
        held.places.clear();
        held.weight = 0;
    }
}

#[cfg(test)]
mod tests {
    //! The epoch guard in [`Timelines::keep`]: a timeline read while its
    //! place changed is used for that read, never kept. (What a read after
    //! each write finds is tested through the store, in tests/timeline.rs.)

    use super::*;

    const PLACE: &str = "ada\u{1f}general";

    fn at(created: i64) -> At {
        At {
            created,
            seq: 0,
            key: format!("{PLACE}\u{1f}m{created}"),
        }
    }

    /// A timeline as one read of `PLACE` found it, with one message.
    fn read() -> Timeline {
        Timeline {
            order: vec![at(1)],
            newest: Some(at(1)),
            ..Timeline::default()
        }
    }

    /// What has become of `PLACE` before a read of it, which is not kept.
    fn before_reading(timelines: &Timelines) -> Epoch {
        match timelines.cached(PLACE, false) {
            Ok(_) => panic!("{PLACE} is kept already"),
            Err(epoch) => epoch,
        }
    }

    fn kept(timelines: &Timelines) -> bool {
        timelines.cached(PLACE, false).is_ok()
    }

    #[test]
    fn a_timeline_read_while_nothing_changed_is_kept() {
        let timelines = Timelines::default();
        let epoch = before_reading(&timelines);
        timelines.keep(PLACE, epoch, read());
        assert!(kept(&timelines));
    }

    #[test]
    fn crossing_reads_keep_the_one_holding_all_its_messages() {
        let timelines = Timelines::default();
        let epoch = before_reading(&timelines);
        let all = Timeline {
            every: Some(vec![at(1)]),
            ..read()
        };
        timelines.keep(PLACE, epoch, all);
        timelines.keep(PLACE, epoch, read());
        assert!(
            timelines.cached(PLACE, true).is_ok(),
            "still holds them all"
        );
    }

    #[test]
    fn a_timeline_read_while_its_place_changed_is_not_kept() {
        let changes: [&dyn Fn(&Timelines); 4] = [
            &|t| t.added(PLACE, at(2), true),
            &|t| t.unread(PLACE, &at(1).key, None),
            &|t| t.forget(PLACE),
            &|t| t.forget_all(),
        ];
        for (i, change) in changes.into_iter().enumerate() {
            let timelines = Timelines::default();
            let epoch = before_reading(&timelines);
            // A write lands between the read's start and its keeping: what
            // it read may be from before the write.
            change(&timelines);
            let used = timelines.keep(PLACE, epoch, read());
            assert_eq!(used.order, [at(1)], "change {i}: the read is still used");
            assert!(!kept(&timelines), "change {i}: kept a stale timeline");
        }
    }

    /// A timeline weighing `weight` ([`Timeline::weight`]).
    fn weighing(weight: usize) -> Timeline {
        Timeline {
            order: vec![at(1); weight],
            ..Timeline::default()
        }
    }

    /// Keep `timeline` as `place`'s, read now.
    fn keep(timelines: &Timelines, place: &str, timeline: Timeline) {
        let Err(epoch) = timelines.cached(place, false) else {
            panic!("{place} is kept already");
        };
        timelines.keep(place, epoch, timeline);
    }

    #[test]
    fn the_least_recently_read_go_once_more_than_held_is_kept() {
        let timelines = Timelines::default();
        let third = HELD / 3;
        keep(&timelines, "a", weighing(third));
        keep(&timelines, "b", weighing(third));
        keep(&timelines, "c", weighing(third));
        // "a" is read again: "b" is now the least recently read.
        assert!(timelines.cached("a", false).is_ok());
        keep(&timelines, "d", weighing(third));
        let held = |place: &str| timelines.cached(place, false).is_ok();
        assert!(held("a") && !held("b") && held("c") && held("d"));
        assert_eq!(timelines.held().weight, 3 * third);
        // What changes weighs as it then is.
        let facts = crate::social::SocialUnreadFacts {
            id: "m".into(),
            author: "bob@far.example".into(),
            kind: "message".into(),
            created: 1,
            seq: 0,
            parent: None,
            deleted: false,
            mentions_me: false,
        };
        let unread = Unread { facts, whole: true };
        timelines.unread("a", "a\u{1f}m", Some(unread));
        assert_eq!(timelines.held().weight, 3 * third + 1);
        // One weighing more than all is kept alone.
        keep(&timelines, "e", weighing(HELD + 1));
        assert!(!held("a") && !held("c") && !held("d") && held("e"));
        assert_eq!(timelines.held().weight, HELD + 1);
        timelines.forget("e");
        assert_eq!(timelines.held().weight, 0);
    }

    #[test]
    fn another_place_changing_does_not_stop_one_being_kept() {
        let timelines = Timelines::default();
        let epoch = before_reading(&timelines);
        timelines.forget("ada\u{1f}other");
        timelines.keep(PLACE, epoch, read());
        assert!(kept(&timelines));
    }
}
