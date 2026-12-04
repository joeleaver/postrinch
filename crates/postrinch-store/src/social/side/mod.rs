//! How far one provider's side of a place has been read, and the one owner
//! of what says so (docs/ofscp.md, "A place's run").
//!
//! What ids are here does not say it. A post of the person's own is kept
//! from its provider's answer, whatever was missed before it; a newest
//! page is kept above what was missed; an edit may be of a message never
//! read. So a [`Side`] says what is here with no gap (its [`Run`]), where
//! the page below it starts, and where events resume from: together, as
//! what one may say follows from the others. It is changed only by what
//! happened (its methods), and each says by itself whether that counts:
//!
//! - **A page** is asked for at some time, and kept later. It begins a run
//!   only where the side still has the [`Stamp`] it had then; over a run,
//!   it has to have a message in common with it.
//! - **An event** counts only if it follows on: it came from a subscription
//!   that was without a gap when the side had the stamp it has now. Any
//!   other message is a stray: shown as any is, and part of nothing here.
//! - **Where events resume from** is set by what sets the run's top, and
//!   never where nothing says that all before it was read.
//! - **A subscription** with a gap before it has a read close that. Where
//!   the read is refused, nothing follows on: what is known stays as it is,
//!   and no event moves it past what was missed.
//!
//! It is pure: which messages are here, and fresh stamps, are given to it.

mod cursors;
mod run;
mod stored;

use std::hash::{BuildHasher, Hasher, RandomState};

use serde::{Deserialize, Serialize};

pub use cursors::PlaceCursors;
pub use run::{Mark, NewestPage, Run};
pub(crate) use stored::FlatCursors;

/// Names a stretch of a side's life in which what is learned of it adds up.
/// It has another once something may have been missed that nothing known
/// of it would show. Every side of a place just kept has the same, until
/// a subscription could follow on from it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Stamp(u64);

impl Stamp {
    /// One no side has had: a place left and kept again must not be taken
    /// for the one it was.
    pub fn fresh() -> Self {
        // Seeded at random.
        Self(RandomState::new().build_hasher().finish())
    }
}

/// Where scrolling back goes on from, below a run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
enum Below {
    /// At this cursor.
    At(String),
    /// Nothing says: it is found from the run's bottom.
    Lost,
    /// Nothing is below.
    End,
}

impl Below {
    /// What a page's next cursor says.
    fn of(next: Option<String>) -> Self {
        next.map_or(Self::End, Self::At)
    }
}

/// What is known of a side.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
enum State {
    /// Nothing: reading it begins from its newest page.
    #[default]
    Unknown,
    /// The provider knows nothing of it: nothing was written yet, or it is
    /// out of reach for now, which a `404` does not tell apart.
    NotThere,
    /// It was read, and had no messages as far as that went.
    Empty {
        /// Where the page below starts; `None` when there is none.
        older: Option<String>,
        /// Where events resume from.
        resume: Option<String>,
    },
    /// These messages are here, and all between them.
    Run {
        run: Run,
        below: Below,
        /// Where events resume from: every message up to there is in the
        /// run, or below it.
        resume: Option<String>,
    },
}

/// What a live event says to a side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideEvent {
    /// The stamp of the side its subscription follows on from; `None` when
    /// something may be missing before it.
    pub follows: Option<Stamp>,
    /// Its cursor.
    pub cursor: Option<String>,
    pub of: EventOf,
}

/// What an event is of, to a side.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventOf {
    /// A message of this side, which is now here; `changed` is whether it
    /// may be an older one, edited or deleted.
    Message { mark: Mark, changed: bool },
    /// A message of this side that is not here, and is not kept for it.
    Missing,
    /// Something else: a message of another side, or the delete of one
    /// that is here.
    Other,
}

/// One provider's side of a place.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Side {
    stamp: Stamp,
    state: State,
}

/// What it says.
impl Side {
    /// What a subscription with no gap follows on from, for as long as the
    /// side has it.
    pub fn stamp(&self) -> Stamp {
        self.stamp
    }

    /// Where events resume from.
    pub fn resume(&self) -> Option<&str> {
        match &self.state {
            State::Run { resume, .. } | State::Empty { resume, .. } => resume.as_deref(),
            State::Unknown | State::NotThere => None,
        }
    }

    /// Where the page below what was read starts.
    pub fn older(&self) -> Option<&str> {
        match &self.state {
            State::Run {
                below: Below::At(at),
                ..
            } => Some(at),
            State::Empty { older, .. } => older.as_deref(),
            _ => None,
        }
    }

    /// Whether the beginning of it is here, and all from there on.
    pub fn is_complete(&self) -> bool {
        match &self.state {
            State::Run { below, .. } => *below == Below::End,
            State::Empty { older, .. } => older.is_none(),
            State::NotThere => true,
            State::Unknown => false,
        }
    }

    /// What is here of it with no gap. Where there is none, reading it
    /// begins from its newest page.
    pub fn run(&self) -> Option<&Run> {
        match &self.state {
            State::Run { run, .. } => Some(run),
            _ => None,
        }
    }

    /// Whether anything is known of it, were it only that it is empty.
    pub fn is_known(&self) -> bool {
        self.state != State::Unknown
    }

    /// Whether a message made at `created` is below its run, where
    /// scrolling back would come to it.
    pub fn is_below(&self, created: i64) -> bool {
        !self.is_complete() && self.run().is_some_and(|run| created < run.bottom().at)
    }
}

/// What happens to it.
impl Side {
    /// A subscription's read is to be asked for, and has to be told from one
    /// of the place left and kept again meanwhile. Whether that changed it.
    pub fn named(&mut self, fresh: Stamp) -> bool {
        let unnamed = self.stamp == Stamp::default();
        if unnamed {
            self.stamp = fresh;
        }
        unnamed
    }

    /// A read that was to close the gap before a subscription was answered
    /// that it is out of reach. What is known stays as it is; but with no
    /// run to tell the gap by, no page asked for before this counts.
    pub fn refused(&mut self, fresh: Stamp) {
        if self.run().is_none() {
            self.stamp = fresh;
        }
    }

    /// Its messages are no longer here: nothing is known of it.
    pub fn forgotten(&mut self, fresh: Stamp) {
        self.stamp = fresh;
        self.state = State::Unknown;
    }

    /// Its run, if it has one, is not to be trusted (store format 9): what
    /// is known of it goes, and reading it begins again from its newest
    /// page. What it knows without a run (that it is empty, or not there)
    /// stays, as does a side with no run, stamp and all. Whether it had one.
    pub fn run_forgotten(&mut self, fresh: Stamp) -> bool {
        let had = self.run().is_some();
        if had {
            self.forgotten(fresh);
        }
        had
    }

    /// The provider answered that it knows no such conversation, asked when
    /// this was `asked`. Whether that counts: not when a message of it is
    /// `here`, or it was read before, as it says where events resume from.
    /// Then a subscription from before the asking follows on.
    pub fn not_there(&mut self, asked: &Side, here: bool) -> bool {
        let counts = self.begins(asked) && self.resume().is_none() && !here;
        if counts {
            self.state = State::NotThere;
        }
        counts
    }

    /// Its newest page, asked for when this was `asked`, begins a run.
    /// Whether it did.
    pub fn begin(&mut self, asked: &Side, page: NewestPage, fresh: Stamp) -> bool {
        if !self.begins(asked) {
            return false;
        }
        // What followed on from its not being there missed what the page
        // has.
        if self.state == State::NotThere {
            self.stamp = fresh;
        }
        self.named(fresh);
        let before = self.resume().map(str::to_owned);
        let resume = page.resume.or(before);
        self.read(&page.marks, page.next, resume);
        true
    }

    /// Whether what was asked for when this was `asked` may begin a run.
    fn begins(&self, asked: &Side) -> bool {
        self.run().is_none() && self.stamp == asked.stamp
    }

    /// `marks` are what is here, with the next page below at `next`.
    fn read(&mut self, marks: &[Mark], next: Option<String>, resume: Option<String>) {
        self.state = match Run::of(marks) {
            Some(run) => State::Run {
                run,
                below: Below::of(next),
                resume,
            },
            None => State::Empty {
                older: next,
                resume,
            },
        };
    }

    /// Its newest page, asked for when this was `asked`, is kept; `kept`
    /// says which messages were here before. Whether it is part of the run:
    /// it began it, or joined it. Apart from the run (above a gap, or, read
    /// before the run was begun, below one) it changes nothing, so that
    /// events do not resume above the gap, and scrolling back does not
    /// start there.
    pub fn newest(
        &mut self,
        asked: &Side,
        page: NewestPage,
        fresh: Stamp,
        kept: impl Fn(&str) -> bool,
    ) -> bool {
        let State::Run { run, resume, .. } = &mut self.state else {
            return self.begin(asked, page, fresh);
        };
        if !run.joins(&page.marks, kept) {
            return false;
        }
        if resume.is_none() {
            resume.clone_from(&page.resume);
        }
        self.join(&page);
        true
    }

    /// Every page from the newest down to the run, as it was `asked`, is
    /// kept, as `walk`; where there was none, the newest. Whether it is now
    /// part of the run: not when that is another by now, with a gap
    /// between, as for a place left and joined again. If it is, a
    /// subscription from before the asking follows on.
    pub fn walked(
        &mut self,
        asked: &Side,
        walk: NewestPage,
        fresh: Stamp,
        kept: impl Fn(&str) -> bool,
    ) -> bool {
        if asked.run().is_none() {
            return self.newest(asked, walk, fresh, kept);
        }
        let State::Run { run, resume, .. } = &mut self.state else {
            return false;
        };
        // The same run has only grown since. (Where the provider no longer
        // has any of it, a walk to the side's first message has none in
        // common with it.)
        if self.stamp != asked.stamp && !run.joins(&walk.marks, kept) {
            return false;
        }
        if walk.resume.is_some() {
            resume.clone_from(&walk.resume);
        }
        self.join(&walk);
        true
    }

    /// `page`, between which and the run nothing is missing, is part of it.
    fn join(&mut self, page: &NewestPage) {
        if let State::Run { run, below, .. } = &mut self.state {
            run.raise_to(&page.marks);
            if page.next.is_none() {
                *below = Below::End;
                run.end_at(&page.marks);
            }
        }
    }

    /// The page below what was read when this was `asked` is kept: `marks`,
    /// newest first, with the next at `next`. Below no messages, it is the
    /// run. Whether it still is below what was read.
    pub fn paged(&mut self, asked: &Side, marks: &[Mark], next: Option<String>) -> bool {
        match (&mut self.state, &asked.state) {
            (
                State::Run { run, below, .. },
                State::Run {
                    run: was,
                    below: from,
                    ..
                },
            ) if run.bottom() == was.bottom() && below == from => {
                run.lower_to(marks);
                *below = Below::of(next);
                true
            }
            (State::Empty { older, resume }, State::Empty { older: from, .. })
                if older == from && self.stamp == asked.stamp =>
            {
                let resume = resume.take();
                self.read(marks, next, resume);
                true
            }
            _ => false,
        }
    }

    /// A live event came.
    pub fn event(&mut self, event: SideEvent, fresh: Stamp) {
        let SideEvent {
            follows,
            cursor,
            of,
        } = event;
        // One that does not follow on says nothing of what is before it.
        let cursor = cursor.filter(|_| follows == Some(self.stamp));
        match (&mut self.state, cursor, of) {
            (State::Run { run, resume, .. }, Some(cursor), of) => {
                *resume = Some(cursor);
                if let EventOf::Message { mark, changed } = &of {
                    run.came(mark, *changed);
                }
            }
            // Only what begins the run says where to resume from: an event
            // of another side does not, nor, where messages may be below,
            // one that may be of those.
            (State::Empty { older, .. }, Some(cursor), EventOf::Message { mark, changed })
                if !changed || older.is_none() =>
            {
                let below = Below::of(older.take());
                self.started(mark, below, cursor);
            }
            // Messages may be below it, if it was out of reach.
            (
                State::NotThere,
                Some(cursor),
                EventOf::Message {
                    mark,
                    changed: false,
                },
            ) => {
                self.started(mark, Below::Lost, cursor);
            }
            // Out of reach is what it was: what else is there is not known.
            (State::NotThere, _, EventOf::Message { .. } | EventOf::Missing) => {
                self.forgotten(fresh);
            }
            _ => {}
        }
    }

    /// `mark`, which came at `cursor`, begins the run.
    fn started(&mut self, mark: Mark, below: Below, cursor: String) {
        self.state = State::Run {
            run: Run::only(mark),
            below,
            resume: Some(cursor),
        };
    }
}

/// What tests make of it.
#[cfg(any(test, feature = "faults"))]
impl Side {
    /// Scrolling back goes on from `cursor`, or, with none, nothing says
    /// from where.
    pub fn set_older(&mut self, cursor: Option<&str>) {
        let State::Run { below, .. } = &mut self.state else {
            panic!("there is no run to scroll back from");
        };
        *below = cursor.map_or(Below::Lost, |at| Below::At(at.to_owned()));
    }

    /// Nothing says where events resume from.
    pub fn lose_resume(&mut self) {
        if let State::Run { resume, .. } | State::Empty { resume, .. } = &mut self.state {
            *resume = None;
        }
    }
}

#[cfg(test)]
mod probe;
#[cfg(test)]
mod tests;
