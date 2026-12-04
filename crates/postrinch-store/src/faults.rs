//! Write failures a test can program (feature `faults`, for the tests of
//! crates that use the store): the next so many creates or updates of a
//! type fail, or every write from some write on, as a full or failing disk,
//! or the process dying there, would fail them. Never built into the app.
//!
//! The store's own tests can also hold a write where it is, to read while
//! it waits ([`Store::hold_create`]), or do something in the middle of a
//! garbage collection ([`Store::while_collecting`]).

use std::sync::Mutex;
#[cfg(test)]
use std::sync::{Arc, Condvar};
#[cfg(test)]
use std::time::Duration;

use crate::{Store, StoreError, StoreResult};

/// The failures waiting.
#[derive(Debug, Default)]
pub(crate) struct Faults {
    /// By type: how many updates of it fail next.
    pending: Mutex<Vec<(String, usize)>>,
    /// By type: how many creates of it fail next.
    pending_creates: Mutex<Vec<(String, usize)>>,
    /// Creates to hold, each once, by type.
    #[cfg(test)]
    holds: Mutex<Vec<Arc<Hold>>>,
    /// Done once by the next garbage collection, between its first look
    /// at the files held and what refers to them.
    #[cfg(test)]
    collecting: Mutex<Option<Then>>,
    /// How many writes are still made before all fail.
    left: Mutex<Option<usize>>,
}

impl Faults {
    /// Fails this write of `type_name`, of whichever kind, once no more
    /// are to be made.
    pub(crate) fn write(&self, type_name: &str) -> StoreResult<()> {
        let mut left = self.left.lock().unwrap_or_else(|e| e.into_inner());
        match left.as_mut() {
            None => Ok(()),
            Some(0) => Err(failure(type_name)),
            Some(left) => {
                *left -= 1;
                Ok(())
            }
        }
    }

    /// Fails this update of `type_name` if one is programmed.
    pub(crate) fn check(&self, type_name: &str) -> StoreResult<()> {
        take_one(&self.pending, type_name)
    }

    /// Holds this create of `type_name` if a test holds it, then fails it
    /// if a failure is programmed.
    pub(crate) fn check_create(&self, type_name: &str) -> StoreResult<()> {
        #[cfg(test)]
        {
            let mut holds = self.holds.lock().unwrap_or_else(|e| e.into_inner());
            let at = holds.iter().position(|h| h.type_name == type_name);
            let hold = at.map(|at| holds.remove(at));
            drop(holds);
            if let Some(hold) = hold {
                hold.stop_here();
            }
        }
        take_one(&self.pending_creates, type_name)
    }
}

/// Something a test does in the middle of a collection.
#[cfg(test)]
pub(crate) struct Then(Box<dyn FnOnce() + Send>);

#[cfg(test)]
impl std::fmt::Debug for Then {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Then")
    }
}

#[cfg(test)]
impl Faults {
    /// What a test asked the collection under way to do, done now.
    pub(crate) fn collecting(&self) {
        let then = self
            .collecting
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(Then(then)) = then {
            then();
        }
    }
}

/// Fails this write of `type_name` if one of `pending` is programmed for
/// it, and counts it.
fn take_one(pending: &Mutex<Vec<(String, usize)>>, type_name: &str) -> StoreResult<()> {
    let mut pending = pending.lock().unwrap_or_else(|e| e.into_inner());
    let Some(at) = pending.iter().position(|(t, _)| t == type_name) else {
        return Ok(());
    };
    pending[at].1 -= 1;
    if pending[at].1 == 0 {
        pending.remove(at);
    }
    Err(failure(type_name))
}

/// How long a held write, or a test waiting for one, waits before it
/// gives up: a test that went wrong fails rather than hangs.
#[cfg(test)]
const PATIENCE: Duration = Duration::from_secs(30);

/// A create a test stops before it is made ([`Store::hold_create`]).
#[cfg(test)]
#[derive(Debug)]
pub(crate) struct Hold {
    type_name: String,
    /// Whether the write has reached the hold, and whether it may go on.
    state: Mutex<(bool, bool)>,
    changed: Condvar,
}

#[cfg(test)]
impl Hold {
    /// The writer's side: says it is here and waits to be let go.
    fn stop_here(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.0 = true;
        self.changed.notify_all();
        let (state, waited) = self
            .changed
            .wait_timeout_while(state, PATIENCE, |s| !s.1)
            .unwrap_or_else(|e| e.into_inner());
        assert!(
            state.1,
            "a held {} was never let go: {waited:?}",
            self.type_name
        );
    }

    /// Lets the write go on.
    fn release(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.1 = true;
        self.changed.notify_all();
    }
}

/// The test's side of a [`Hold`]. Dropping it lets the write go on, so a
/// test that fails while it holds one leaves no writer waiting.
#[cfg(test)]
#[derive(Debug)]
pub(crate) struct Held(Arc<Hold>);

#[cfg(test)]
impl Held {
    /// Waits until the write is held here.
    pub(crate) fn reached(&self) {
        let state = self.0.state.lock().unwrap_or_else(|e| e.into_inner());
        let (state, _) = self
            .0
            .changed
            .wait_timeout_while(state, PATIENCE, |s| !s.0)
            .unwrap_or_else(|e| e.into_inner());
        assert!(state.0, "no create of {} came", self.0.type_name);
    }
}

#[cfg(test)]
impl Drop for Held {
    fn drop(&mut self) {
        self.0.release();
    }
}

fn failure(type_name: &str) -> StoreError {
    StoreError::Io(std::io::Error::other(format!(
        "a programmed failure to write {type_name}"
    )))
}

impl Store {
    /// Makes every create, update and delete of an object fail once `left`
    /// more were made, until this is called again; `None` fails none.
    pub fn fail_writes_after(&self, left: Option<usize>) {
        *self.faults.left.lock().unwrap_or_else(|e| e.into_inner()) = left;
    }

    /// Makes the next `times` updates of objects of `type_name` (as
    /// `"Outgoing"`) fail, without writing anything.
    pub fn fail_updates(&self, type_name: &str, times: usize) {
        program(&self.faults.pending, type_name, times);
    }

    /// Makes the next `times` creates of objects of `type_name` (as
    /// `"MessageContent"`) fail, without writing anything.
    pub fn fail_creates(&self, type_name: &str, times: usize) {
        program(&self.faults.pending_creates, type_name, times);
    }

    /// Stops the next create of an object of `type_name` before it is
    /// made, until what this returns is dropped. Whichever create of that
    /// type comes next is the one held, from whatever thread.
    #[cfg(test)]
    pub(crate) fn hold_create(&self, type_name: &str) -> Held {
        let hold = Arc::new(Hold {
            type_name: type_name.to_owned(),
            state: Mutex::new((false, false)),
            changed: Condvar::new(),
        });
        let mut holds = self.faults.holds.lock().unwrap_or_else(|e| e.into_inner());
        holds.push(hold.clone());
        Held(hold)
    }
}

#[cfg(test)]
impl Store {
    /// Do `then` in the middle of the next garbage collection: after it
    /// first looks at the files held, before it reads what refers to them.
    pub(crate) fn while_collecting(&self, then: impl FnOnce() + Send + 'static) {
        *self
            .faults
            .collecting
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(Then(Box::new(then)));
    }
}

/// Programs `times` failures of `type_name` in `pending`, in place of any
/// already there.
fn program(pending: &Mutex<Vec<(String, usize)>>, type_name: &str, times: usize) {
    let mut pending = pending.lock().unwrap_or_else(|e| e.into_inner());
    pending.retain(|(t, _)| t != type_name);
    if times > 0 {
        pending.push((type_name.to_owned(), times));
    }
}
