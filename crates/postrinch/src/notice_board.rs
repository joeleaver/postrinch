//! What the window tells the person of how their actions went: the title
//! bar's errors and Settings' notices, each a [`NoticeBoard`].
//!
//! A notice belongs to what raised it, an action and the objects it acted
//! on, and one rule says how long each kind stays:
//!
//! - An error stays until the same action on the same object succeeds. No
//!   other action takes it away, and no time does. Errors raised after it
//!   show over it; it shows again as they go.
//! - What an action under way asks of the person ("Finish signing in in
//!   your browser.") stays until that attempt ends, or a later one of the
//!   same action answers.
//! - An error, or what is asked of the person, about a thing that is gone
//!   (an account removed, a conversation no longer on screen) goes with it.
//! - What a success said stays until the next notice, or until the person
//!   starts something else on the board.
//! - A success's caveat ("... could not be told to forget its key") stays
//!   until the person starts something else on the board. What comes of
//!   itself meanwhile only covers it: it shows again after. No thing being
//!   gone takes it away, as it can be about a removal.
//!
//! A caller keeps to the rule by taking an [`Attempt`] when it starts and
//! giving it the outcome, from whichever thread it ends on. Attempts are
//! numbered as they start, so one that ends after a later one of the same
//! action does not undo what the later one said: its failure is not told
//! once a later attempt has answered, and its success leaves a later
//! attempt's error standing.

use std::collections::{BTreeSet, HashMap};
use std::fmt::Display;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use rinch::prelude::*;

use crate::notice_object::{Object, Thing};

/// Something the window tells the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub trouble: bool,
}

/// What an attempt is at: an action, and the name of an object of it.
type Subject = (&'static str, String);

/// A subject, and the things it goes with.
#[derive(Debug, Clone)]
struct About {
    subject: Subject,
    of: Vec<Thing>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Trouble,
    UnderWay,
    Said,
    /// A success's caveat. `back`: the person starting something uncovered
    /// it, so the next start takes it even if it is covered again.
    Caveat {
        back: bool,
    },
}

/// A notice standing, and what it is about.
#[derive(Debug)]
struct Standing {
    attempt: u64,
    about: Vec<About>,
    kind: Kind,
    text: String,
}

/// Every notice standing, the newest last.
#[derive(Debug, Default)]
struct Ledger {
    standing: Vec<Standing>,
    /// The newest attempt at each subject that succeeded, kept while an
    /// earlier attempt may still end.
    succeeded: HashMap<Subject, u64>,
    /// When each thing was last gone, as a number among the attempts; kept
    /// as long.
    gone: HashMap<Thing, u64>,
}

impl Ledger {
    fn shown(&self) -> Option<Notice> {
        self.standing.last().map(|s| Notice {
            text: s.text.clone(),
            trouble: matches!(s.kind, Kind::Trouble | Kind::Caveat { .. }),
        })
    }

    fn drop_said(&mut self) {
        self.standing.retain(|s| s.kind != Kind::Said);
    }

    /// The person starts something: a caveat they saw goes, and what a
    /// success said. A caveat those words covered comes back, once.
    fn person_starts(&mut self) {
        let caveat = |s: &mut Standing| matches!(s.kind, Kind::Caveat { .. });
        self.standing.pop_if(caveat);
        self.drop_said();
        self.standing
            .pop_if(|s| s.kind == Kind::Caveat { back: true });
        if let Some(uncovered) = self.standing.last_mut()
            && let Kind::Caveat { back } = &mut uncovered.kind
        {
            *back = true;
        }
    }

    /// `thing` is gone, at `number` among the attempts: errors about it
    /// go, and what earlier attempts at it asked of the person.
    fn gone(&mut self, number: u64, thing: Thing) {
        for s in &mut self.standing {
            if matches!(s.kind, Kind::Trouble | Kind::UnderWay) && s.attempt < number {
                s.about.retain(|a| !a.of.contains(&thing));
            }
        }
        self.standing.retain(|s| !s.about.is_empty());
        self.gone.insert(thing, number);
        self.prune();
    }

    /// `thing` is there, or on screen, again: what earlier attempts at it
    /// come to is told.
    fn here(&mut self, thing: &Thing) {
        self.gone.remove(thing);
    }

    /// Forget what no attempt still to end can come before.
    fn prune(&mut self) {
        let oldest = live().iter().next().copied();
        let matters = |n: &u64| oldest.is_some_and(|oldest| oldest < *n);
        self.succeeded.retain(|_, n| matters(n));
        self.gone.retain(|_, n| matters(n));
    }

    /// Take down what attempts up to `attempt` said of `about`.
    fn settle(&mut self, attempt: u64, about: &[About]) {
        for s in self.standing.iter_mut().filter(|s| s.attempt <= attempt) {
            s.about
                .retain(|old| about.iter().all(|new| new.subject != old.subject));
        }
        self.standing.retain(|s| !s.about.is_empty());
    }

    fn put(&mut self, attempt: u64, about: Vec<About>, kind: Kind, text: String) {
        self.drop_said();
        self.standing.push(Standing {
            attempt,
            about,
            kind,
            text,
        });
    }

    /// Whether an attempt after `attempt` has answered for `about`, or it
    /// is gone since.
    fn overtaken(&self, attempt: u64, about: &About) -> bool {
        let subject = &about.subject;
        about
            .of
            .iter()
            .any(|thing| self.gone.get(thing).is_some_and(|n| *n > attempt))
            || self.succeeded.get(subject).is_some_and(|n| *n > attempt)
            || self.standing.iter().any(|s| {
                s.attempt > attempt
                    && s.kind == Kind::Trouble
                    && s.about.iter().any(|a| a.subject == *subject)
            })
    }

    fn failed(&mut self, attempt: u64, mut about: Vec<About>, text: String) {
        self.withdraw(attempt);
        about.retain(|a| !self.overtaken(attempt, a));
        if about.is_empty() {
            return;
        }
        self.settle(attempt, &about);
        self.put(attempt, about, Kind::Trouble, text);
    }

    fn succeeded(&mut self, attempt: u64, about: Vec<About>, words: Option<(Kind, String)>) {
        self.withdraw(attempt);
        self.settle(attempt, &about);
        for About { subject, .. } in &about {
            let newest = self.succeeded.entry(subject.clone()).or_default();
            *newest = attempt.max(*newest);
        }
        if let Some((kind, text)) = words {
            self.put(attempt, about, kind, text);
        }
        self.prune();
    }

    /// Take down what `attempt` said while it was under way.
    fn withdraw(&mut self, attempt: u64) {
        self.standing
            .retain(|s| s.attempt != attempt || s.kind != Kind::UnderWay);
    }
}

/// Where the window tells one kind of notice. `Copy`, like the window's
/// state; attempts can be started from any thread.
#[derive(Debug, Clone, Copy)]
pub struct NoticeBoard(Signal<Ledger>);

impl NoticeBoard {
    pub fn new() -> Self {
        Self(Signal::new(Ledger::default()))
    }

    /// The notice to show: the newest standing.
    pub fn shown(self) -> Option<Notice> {
        self.0.with(Ledger::shown)
    }

    /// The person starts something: what the last success said goes, its
    /// caveat too.
    pub fn drop_said(self) {
        self.0.update_send(Ledger::person_starts);
    }

    /// `thing` is gone: errors about it go, and attempts already started
    /// tell none of it any more.
    pub fn gone(self, thing: Thing) {
        let number = {
            let _live = live();
            NEXT.fetch_add(1, Ordering::Relaxed)
        };
        self.0.update_send(move |ledger| ledger.gone(number, thing));
    }

    /// `thing` is there. If it was gone before, attempts that started
    /// before then are told of again.
    pub fn here(self, thing: Thing) {
        self.0.update_send(move |ledger| ledger.here(&thing));
    }

    /// The person starts `action` on `object`.
    pub fn start(self, action: &'static str, object: impl Into<Object>) -> Attempt {
        self.drop_said();
        self.start_unasked(action, object)
    }

    /// Postrinch starts `action` on `object` of itself: a load, a rule.
    /// What the last success said stays.
    pub fn start_unasked(self, action: &'static str, object: impl Into<Object>) -> Attempt {
        self.start_each_unasked(action, [object.into()])
    }

    /// [`start_unasked`](Self::start_unasked) on several objects at once.
    /// A failure goes once the action succeeded on every one of them.
    pub fn start_each_unasked(
        self,
        action: &'static str,
        objects: impl IntoIterator<Item = Object>,
    ) -> Attempt {
        // Numbered under the lock, so no later number is ever live, nor
        // succeeds, before this one is live.
        let mut live = live();
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        live.insert(number);
        Attempt {
            board: self,
            number,
            about: objects
                .into_iter()
                .map(|o| About {
                    subject: (action, o.name),
                    of: o.of,
                })
                .collect(),
            under_way: false,
        }
    }
}

static NEXT: AtomicU64 = AtomicU64::new(1);

/// The attempts still to end, on every board.
static LIVE: Mutex<BTreeSet<u64>> = Mutex::new(BTreeSet::new());

fn live() -> MutexGuard<'static, BTreeSet<u64>> {
    LIVE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One attempt at an action, ended by its outcome. Dropped without one
/// (the person cancelled it, or it was said elsewhere, as in a dialog), it
/// leaves earlier errors standing and takes down only what it said itself
/// while it was under way.
#[derive(Debug)]
#[must_use = "an attempt is given its outcome when it ends"]
pub struct Attempt {
    board: NoticeBoard,
    number: u64,
    about: Vec<About>,
    /// It told something while under way.
    under_way: bool,
}

impl Attempt {
    /// Tell what is asked of the person while this is under way.
    pub fn under_way(&mut self, text: impl Into<String>) {
        self.under_way = true;
        let (number, about, text) = (self.number, self.about.clone(), text.into());
        self.board
            .0
            .update_send(move |ledger| ledger.put(number, about, Kind::UnderWay, text));
    }

    /// It failed, for the reason given.
    pub fn failed(self, why: impl Display) {
        let why = why.to_string();
        self.end(move |ledger, number, about| ledger.failed(number, about, why));
    }

    /// It succeeded, with nothing to say.
    pub fn done(self) {
        self.end(|ledger, number, about| ledger.succeeded(number, about, None));
    }

    /// It succeeded, and says so.
    pub fn said(self, text: impl Into<String>) {
        let text = text.into();
        self.end(move |ledger, number, about| {
            ledger.succeeded(number, about, Some((Kind::Said, text)))
        });
    }

    /// It succeeded, but for what `caveat` says the person has to know.
    pub fn done_but(self, caveat: impl Into<String>) {
        let words = Some((Kind::Caveat { back: false }, caveat.into()));
        self.end(move |ledger, number, about| ledger.succeeded(number, about, words));
    }

    /// It ended as `notice` says: trouble is a failure.
    pub fn told(self, notice: Notice) {
        if notice.trouble {
            self.failed(notice.text);
        } else {
            self.said(notice.text);
        }
    }

    /// It ended with `result`; what it made, unless it failed.
    pub fn ended<T>(self, result: Result<T, impl Display>) -> Option<T> {
        match result {
            Ok(made) => {
                self.done();
                Some(made)
            }
            Err(e) => {
                self.failed(e);
                None
            }
        }
    }

    /// Put its end in the ledger. The attempt goes along, and is live until
    /// it is there.
    fn end(mut self, end: impl FnOnce(&mut Ledger, u64, Vec<About>) + Send + 'static) {
        self.under_way = false;
        let ledger = self.board.0;
        ledger.update_send(move |ledger| {
            let about = std::mem::take(&mut self.about);
            end(ledger, self.number, about);
        });
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        live().remove(&self.number);
        if self.under_way {
            let number = self.number;
            self.board
                .0
                .update_send(move |ledger| ledger.withdraw(number));
        }
    }
}

#[cfg(test)]
#[path = "notice_board_tests.rs"]
mod tests;
