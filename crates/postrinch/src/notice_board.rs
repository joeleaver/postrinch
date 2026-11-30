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
//! - What a success said stays until the next notice, or until the person
//!   starts something else on the board.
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

/// Something the window tells the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub trouble: bool,
}

/// What an attempt is at: an action, and one thing it acts on.
type Subject = (&'static str, String);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Trouble,
    UnderWay,
    Said,
}

/// A notice standing, and what it is about.
#[derive(Debug)]
struct Standing {
    attempt: u64,
    about: Vec<Subject>,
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
}

impl Ledger {
    fn shown(&self) -> Option<Notice> {
        self.standing.last().map(|s| Notice {
            text: s.text.clone(),
            trouble: s.kind == Kind::Trouble,
        })
    }

    fn drop_said(&mut self) {
        self.standing.retain(|s| s.kind != Kind::Said);
    }

    /// Take down what attempts up to `attempt` said of `about`.
    fn settle(&mut self, attempt: u64, about: &[Subject]) {
        for s in self.standing.iter_mut().filter(|s| s.attempt <= attempt) {
            s.about.retain(|subject| !about.contains(subject));
        }
        self.standing.retain(|s| !s.about.is_empty());
    }

    fn put(&mut self, attempt: u64, about: Vec<Subject>, kind: Kind, text: String) {
        self.drop_said();
        self.standing.push(Standing {
            attempt,
            about,
            kind,
            text,
        });
    }

    /// Whether an attempt after `attempt` has answered for `subject`.
    fn overtaken(&self, attempt: u64, subject: &Subject) -> bool {
        self.succeeded.get(subject).is_some_and(|n| *n > attempt)
            || self.standing.iter().any(|s| {
                s.attempt > attempt && s.kind == Kind::Trouble && s.about.contains(subject)
            })
    }

    fn failed(&mut self, attempt: u64, mut about: Vec<Subject>, text: String) {
        self.withdraw(attempt);
        about.retain(|subject| !self.overtaken(attempt, subject));
        if about.is_empty() {
            return;
        }
        self.settle(attempt, &about);
        self.put(attempt, about, Kind::Trouble, text);
    }

    fn succeeded(&mut self, attempt: u64, about: Vec<Subject>, text: Option<String>) {
        self.withdraw(attempt);
        self.settle(attempt, &about);
        for subject in &about {
            let newest = self.succeeded.entry(subject.clone()).or_default();
            *newest = attempt.max(*newest);
        }
        if let Some(text) = text {
            self.put(attempt, about, Kind::Said, text);
        }
        let oldest = live().iter().next().copied();
        self.succeeded
            .retain(|_, n| oldest.is_some_and(|oldest| oldest < *n));
    }

    /// Take down what `attempt` said while it was under way.
    fn withdraw(&mut self, attempt: u64) {
        self.standing
            .retain(|s| s.attempt != attempt || s.kind != Kind::UnderWay);
    }
}

/// Where the window tells one kind of notice. `Copy`, like the window's
/// state; attempts can be started from any thread.
#[derive(Clone, Copy)]
pub struct NoticeBoard(Signal<Ledger>);

impl NoticeBoard {
    pub fn new() -> Self {
        Self(Signal::new(Ledger::default()))
    }

    /// The notice to show: the newest standing.
    pub fn shown(self) -> Option<Notice> {
        self.0.with(Ledger::shown)
    }

    /// The person starts something: what the last success said goes.
    pub fn drop_said(self) {
        self.0.update_send(Ledger::drop_said);
    }

    /// The person starts `action` on `object`.
    pub fn start(self, action: &'static str, object: impl Into<String>) -> Attempt {
        self.start_each(action, [object.into()])
    }

    /// The person starts `action` on several objects at once. Its failure
    /// goes once the action succeeded on every one of them.
    pub fn start_each(
        self,
        action: &'static str,
        objects: impl IntoIterator<Item = String>,
    ) -> Attempt {
        self.drop_said();
        self.attempt(action, objects)
    }

    /// Postrinch starts `action` on `object` of itself: a load, a rule.
    pub fn start_unasked(self, action: &'static str, object: impl Into<String>) -> Attempt {
        self.attempt(action, [object.into()])
    }

    fn attempt(self, action: &'static str, objects: impl IntoIterator<Item = String>) -> Attempt {
        // Numbered under the lock, so no later number is ever live, nor
        // succeeds, before this one is live.
        let mut live = live();
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        live.insert(number);
        Attempt {
            board: self,
            number,
            about: objects.into_iter().map(|o| (action, o)).collect(),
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
#[must_use = "an attempt is given its outcome when it ends"]
pub struct Attempt {
    board: NoticeBoard,
    number: u64,
    about: Vec<Subject>,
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
        self.end(move |ledger, number, about| ledger.succeeded(number, about, Some(text)));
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
    fn end(mut self, end: impl FnOnce(&mut Ledger, u64, Vec<Subject>) + Send + 'static) {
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
