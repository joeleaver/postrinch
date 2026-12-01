//! Random lives of a side: a provider's timeline, a session following it,
//! and reads of it that are answered late, or that it is out of reach. What
//! the side says has to hold after every step, and, once the faults stop,
//! everything has to be reached.

use std::collections::{HashSet, VecDeque};

use super::*;

const SEEDS: u64 = 4000;
const STEPS: usize = 120;

/// Random numbers, the same for the same seed (splitmix64).
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % n as u64) as usize
    }

    fn one_in(&mut self, n: usize) -> bool {
        self.below(n) == 0
    }
}

/// A live event: its place in the stream is its cursor.
#[derive(Debug, Clone)]
struct Happened {
    /// The message, and whether it was edited; `None` for another side's.
    message: Option<(usize, bool)>,
}

#[derive(Debug)]
struct Message {
    purged: bool,
    /// Its event's place in the stream.
    event: usize,
}

/// The provider: messages by number, three to a second.
#[derive(Debug, Default)]
struct Provider {
    messages: Vec<Message>,
    events: Vec<Happened>,
}

fn id(number: usize) -> String {
    format!("m{number}")
}

fn number(id: &str) -> usize {
    id[1..].parse().unwrap()
}

fn mark(number: usize) -> Mark {
    Mark {
        at: (number / 3) as i64,
        id: id(number),
    }
}

impl Provider {
    fn post(&mut self) -> usize {
        let event = self.events.len();
        let number = self.messages.len();
        let purged = false;
        self.messages.push(Message { purged, event });
        let message = Some((number, false));
        self.events.push(Happened { message });
        number
    }

    /// The page of the newest messages before `before`.
    fn page(&self, before: usize, size: usize) -> NewestPage {
        let mut there = (0..before).rev().filter(|&n| !self.messages[n].purged);
        let numbers: Vec<usize> = there.by_ref().take(size).collect();
        let more = there.next().is_some();
        NewestPage {
            resume: numbers.first().map(|&n| self.cursor(n)),
            next: numbers.last().filter(|_| more).map(|n| n.to_string()),
            marks: numbers.into_iter().map(mark).collect(),
        }
    }

    fn cursor(&self, number: usize) -> String {
        self.messages[number].event.to_string()
    }
}

/// What a read asked for, and is yet to be given.
#[derive(Debug, Clone)]
enum Read {
    /// Sync's, which keeps what it reads, part of the run or not.
    Sync,
    /// Scrolling back from nothing, or from below the run.
    Scroll,
    /// A session's, down to the run.
    Walk { session: usize, walk: NewestPage },
}

#[derive(Debug, Clone)]
struct Held {
    read: Read,
    asked: Side,
    /// `None` when it is out of reach.
    page: Option<NewestPage>,
}

#[derive(Debug)]
struct Session {
    number: usize,
    events: VecDeque<usize>,
    follows: Option<Stamp>,
}

#[derive(Debug)]
struct World {
    rng: Rng,
    provider: Provider,
    side: Side,
    here: HashSet<String>,
    session: Option<Session>,
    sessions: usize,
    held: Vec<Held>,
    hidden: bool,
    /// A conversation's `404` may say that nothing was written yet.
    conversation: bool,
    stamps: u64,
    size: usize,
}

impl std::fmt::Debug for Rng {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Rng")
    }
}

impl World {
    fn new(seed: u64) -> Self {
        let mut rng = Rng(seed);
        Self {
            size: 1 + rng.below(3),
            conversation: rng.one_in(2),
            rng,
            provider: Provider::default(),
            side: Side::default(),
            here: HashSet::new(),
            session: None,
            sessions: 0,
            held: Vec::new(),
            hidden: false,
            stamps: 0,
        }
    }

    fn fresh(&mut self) -> Stamp {
        self.stamps += 1;
        Stamp(self.stamps)
    }

    fn step(&mut self) {
        match self.rng.below(20) {
            0..=3 => self.post(),
            4 => self.edit(),
            5 if self.rng.one_in(3) => self.purge(),
            6 => self.happen(Happened { message: None }),
            7 => self.connect(),
            8 if self.rng.one_in(2) => self.session = None,
            9..=10 => self.ask(Read::Sync),
            11 => self.scroll(),
            12 if self.rng.one_in(2) => self.hidden = !self.hidden,
            13 if self.rng.one_in(10) => self.forget(),
            14..=16 => self.deliver(),
            17..=19 => self.answer(),
            _ => {}
        }
    }

    fn happen(&mut self, event: Happened) {
        self.provider.events.push(event);
        self.stream();
    }

    /// A subscription is given what happens, in order.
    fn stream(&mut self) {
        let last = self.provider.events.len() - 1;
        if let Some(session) = &mut self.session {
            session.events.push_back(last);
        }
    }

    fn post(&mut self) {
        let number = self.provider.post();
        self.stream();
        // One of the person's own, kept from the answer to it.
        if self.rng.one_in(4) {
            self.here.insert(id(number));
        }
    }

    fn pick(&mut self) -> Option<usize> {
        let count = self.provider.messages.len();
        let n = (count > 0).then(|| self.rng.below(count))?;
        (!self.provider.messages[n].purged).then_some(n)
    }

    fn edit(&mut self) {
        if let Some(number) = self.pick() {
            let message = Some((number, true));
            self.happen(Happened { message });
        }
    }

    /// The provider no longer has it, and nobody is told.
    fn purge(&mut self) {
        if let Some(number) = self.pick() {
            self.provider.messages[number].purged = true;
        }
    }

    /// The place is left and kept again, or its messages are forgotten.
    fn forget(&mut self) {
        self.here.clear();
        if self.rng.one_in(2) {
            self.side = Side::default();
        } else {
            let fresh = self.fresh();
            self.side.forgotten(fresh);
        }
    }

    fn connect(&mut self) {
        self.sessions += 1;
        let from = self.side.resume().map(|at| at.parse::<usize>().unwrap());
        let whole = from.is_some() && !self.rng.one_in(4);
        let missed = from
            .filter(|_| whole)
            .map_or(0..0, |at| at + 1..self.provider.events.len());
        self.session = Some(Session {
            number: self.sessions,
            events: missed.collect(),
            follows: whole.then(|| self.side.stamp()),
        });
        if !whole {
            let fresh = self.fresh();
            self.side.named(fresh);
            let walk = NewestPage {
                marks: Vec::new(),
                resume: None,
                next: None,
            };
            let session = self.sessions;
            self.ask(Read::Walk { session, walk });
        }
    }

    /// Ask for the newest page.
    fn ask(&mut self, read: Read) {
        let newest = self.provider.messages.len();
        self.ask_below(read, newest, self.side.clone());
    }

    fn ask_below(&mut self, read: Read, before: usize, asked: Side) {
        let page = (!self.hidden).then(|| self.provider.page(before, self.size));
        self.held.push(Held { read, asked, page });
    }

    fn scroll(&mut self) {
        let asked = self.side.clone();
        if asked.is_complete() {
            return;
        }
        let bottom = asked.run().map(|run| number(&run.bottom().id));
        let from = asked.older().map(|at| at.parse().unwrap()).or(bottom);
        match from {
            Some(before) => self.ask_below(Read::Scroll, before, asked),
            None => self.ask(Read::Scroll),
        }
    }

    /// A read held is answered, not always the one that was asked first.
    fn answer(&mut self) {
        if self.held.is_empty() {
            return;
        }
        let first = self.rng.below(self.held.len());
        let held = self.held.remove(first);
        match (held.page, held.read) {
            (None, read) => self.refused(&held.asked, &read),
            (Some(page), Read::Sync) => {
                let fresh = self.fresh();
                let here = self.here.clone();
                let kept = |id: &str| here.contains(id);
                self.side.newest(&held.asked, page.clone(), fresh, kept);
                self.keep(&page);
            }
            (Some(page), Read::Scroll) => self.scrolled(&held.asked, &page),
            (Some(page), Read::Walk { session, walk }) => {
                self.walked(held.asked, page, session, walk);
            }
        }
    }

    fn keep(&mut self, page: &NewestPage) {
        self.here.extend(page.marks.iter().map(|m| m.id.clone()));
    }

    fn scrolled(&mut self, asked: &Side, page: &NewestPage) {
        let below = asked.run().is_some() || asked.older().is_some();
        let fresh = self.fresh();
        let counts = if below {
            self.side.paged(asked, &page.marks, page.next.clone())
        } else {
            self.side.begin(asked, page.clone(), fresh)
        };
        if counts {
            self.keep(page);
        }
    }

    fn walked(&mut self, asked: Side, page: NewestPage, session: usize, walk: NewestPage) {
        let here = self.here.clone();
        let kept = |id: &str| here.contains(id);
        let met = asked.run().is_none_or(|run| run.meets(&page.marks, kept));
        let mut marks = walk.marks;
        marks.extend(page.marks.iter().cloned());
        let walk = NewestPage {
            marks,
            resume: walk.resume.or(page.resume.clone()),
            next: page.next.clone(),
        };
        if let (false, Some(next)) = (met, &page.next) {
            let before = next.parse().unwrap();
            self.keep(&page);
            self.ask_below(Read::Walk { session, walk }, before, asked);
            return;
        }
        // Forgotten meanwhile, what was kept of the walk before is gone.
        if !walk.is_here(
            &here
                .iter()
                .cloned()
                .chain(page.marks.iter().map(|m| m.id.clone()))
                .collect(),
        ) {
            return;
        }
        let fresh = self.fresh();
        let counts = self.side.walked(&asked, walk, fresh, kept);
        self.keep(&page);
        self.follow(session, counts);
    }

    /// The session `number` follows on from the side, if what it read is
    /// all of it.
    fn follow(&mut self, number: usize, counts: bool) {
        let stamp = self.side.stamp();
        if let Some(session) = self.session.as_mut().filter(|s| s.number == number) {
            session.follows = counts.then_some(stamp);
        }
    }

    fn refused(&mut self, asked: &Side, read: &Read) {
        let here = !self.here.is_empty();
        let counts =
            self.conversation && !matches!(read, Read::Sync) && self.side.not_there(asked, here);
        if let Read::Walk { session, .. } = read {
            if !counts {
                let fresh = self.fresh();
                self.side.refused(fresh);
            }
            self.follow(*session, counts);
        }
    }

    /// The session's next event comes.
    fn deliver(&mut self) {
        let Some(session) = &mut self.session else {
            return;
        };
        let Some(at) = session.events.pop_front() else {
            return;
        };
        let follows = session.follows;
        let message = self.provider.events[at].message;
        // An edit of one that is not here may be left for scrolling back.
        let left = message.is_some_and(|(number, changed)| {
            changed && !self.here.contains(&id(number)) && self.rng.one_in(2)
        });
        if let Some((number, _)) = message.filter(|_| !left) {
            self.here.insert(id(number));
        }
        let event = SideEvent {
            follows,
            cursor: Some(at.to_string()),
            of: match message {
                None => EventOf::Other,
                Some(_) if left => EventOf::Missing,
                Some((number, changed)) => EventOf::Message {
                    mark: mark(number),
                    changed,
                },
            },
        };
        let fresh = self.fresh();
        self.side.event(event, fresh);
        let there = self.side.state != State::NotThere;
        assert!(there || !left, "one of it is missing");
    }

    /// Of the messages numbered `numbers`, those that are missing.
    fn missing(&self, numbers: std::ops::Range<usize>) -> Vec<usize> {
        let missing =
            |n: &usize| !self.provider.messages[*n].purged && !self.here.contains(&id(*n));
        numbers.filter(missing).collect()
    }

    /// What the side says is so.
    fn check(&self) {
        let all = self.provider.messages.len();
        let events = self.side.resume().map(|at| at.parse::<usize>().unwrap());
        let resumed = events.map_or(0, |at| {
            self.provider.messages.partition_point(|m| m.event <= at)
        });
        let Some(run) = self.side.run() else {
            match self.side.older() {
                Some(older) => {
                    let older = older.parse().unwrap();
                    assert!(self.missing(older..resumed.max(older)).is_empty());
                }
                None => assert!(self.missing(0..resumed).is_empty(), "resumes past"),
            }
            return;
        };
        let (bottom, top) = (number(&run.bottom().id), number(&run.top().id));
        // Within a second the top may be taken for less than it is.
        let order = |number| mark(number).at;
        assert!(order(bottom) <= order(top) && top < all, "upside down");
        assert!(self.missing(bottom..top + 1).is_empty(), "in the run");
        assert!(
            self.missing(bottom..resumed.max(bottom)).is_empty(),
            "resumes past"
        );
        if self.side.is_complete() {
            assert!(self.missing(0..bottom).is_empty(), "below, complete");
        }
        if let Some(older) = self.side.older() {
            let older = older.parse::<usize>().unwrap();
            assert!(
                self.missing(older.min(bottom)..bottom).is_empty(),
                "between"
            );
        }
    }

    /// Nothing is out of reach any more, and everything is read.
    fn settle(&mut self) {
        self.hidden = false;
        self.held.clear();
        self.post();
        self.connect();
        for _ in 0..1000 {
            self.answer();
            self.deliver();
            self.check();
            if self.held.is_empty() && self.side.is_complete() {
                break;
            }
            if self.held.is_empty() {
                self.scroll();
            }
        }
        while self.session.as_ref().is_some_and(|s| !s.events.is_empty()) {
            self.deliver();
            self.check();
        }
        let all = self.provider.messages.len();
        assert!(self.missing(0..all).is_empty(), "never reached");
    }
}

#[test]
fn whatever_happens_the_side_says_what_is_so_and_all_is_reached() {
    for seed in 0..SEEDS {
        let mut world = World::new(seed);
        let lived = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            for _ in 0..STEPS {
                world.step();
                world.check();
            }
            world.settle();
        }));
        assert!(lived.is_ok(), "seed {seed}: {world:#?}");
    }
}
