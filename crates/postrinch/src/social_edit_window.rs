//! When ✎ goes: a message's provider takes edits to it until the time its
//! `permissions.editUntil` gives (§7.1; re-ofscp: an hour for a chat line,
//! a day for a memo, no end for an article). The pencil is offered while
//! that time is ahead, and goes when it passes, with nothing else changing
//! in the window: one thread per window waits for the next edit window
//! shown to close and ticks [`EditWindows::shut`] when it does.

use std::collections::BTreeSet;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use rinch::prelude::*;
use rinch::untracked;

/// The edit windows of the messages shown, and when each closes.
#[derive(Clone, Copy)]
pub struct EditWindows {
    /// Ticks each time an edit window armed here closes.
    pub shut: Signal<u64>,
    /// What tells the thread waiting for them of another one; none until
    /// the first is armed.
    worker: Signal<Option<Sender<i64>>>,
}

impl Default for EditWindows {
    fn default() -> Self {
        Self::new()
    }
}

impl EditWindows {
    pub fn new() -> Self {
        Self {
            shut: Signal::new(0),
            worker: Signal::new(None),
        }
    }

    /// Whether an edit window ending at `until_ms` (milliseconds since the
    /// epoch; `None` for one with no end) is open now. Read in a memo, it
    /// runs the memo again once the window closes.
    pub fn open(self, until_ms: Option<i64>) -> bool {
        self.shut.get();
        let Some(until) = until_ms else {
            return true;
        };
        if until <= now_ms() {
            return false;
        }
        self.arm(until);
        true
    }

    /// Have [`Self::shut`] tick at `until`.
    fn arm(self, until: i64) {
        if let Some(worker) = untracked(|| self.worker.get())
            && worker.send(until).is_ok()
        {
            return;
        }
        let (tell, told) = mpsc::channel();
        let shut = self.shut;
        let started = std::thread::Builder::new()
            .name("edit-windows".into())
            .spawn(move || wait_for_windows(told, now_ms, || shut.update_send(|n| *n += 1)));
        match started {
            Ok(_) => {
                // The thread is waiting for it: the send cannot fail.
                let _ = tell.send(until);
                self.worker.set(Some(tell));
            }
            Err(error) => tracing::warn!(%error, "cannot time when edit windows close"),
        }
    }
}

/// The longest wait, in milliseconds, before the time is read again.
const LONGEST_WAIT: i64 = 60_000;

fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// Wait for each time `told` gives (milliseconds since the epoch, as `now`
/// tells them), calling `shut` once that time is reached, each time once
/// however often it was told. Returns when nothing can tell it any more.
fn wait_for_windows(told: Receiver<i64>, now: impl Fn() -> i64, mut shut: impl FnMut()) {
    let mut due = BTreeSet::<i64>::new();
    loop {
        let heard = match due.first().copied() {
            None => told.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => {
                let left = at - now();
                if left <= 0 {
                    due.pop_first();
                    shut();
                    continue;
                }
                // The wait runs on a clock that stops while the computer
                // sleeps: the time is read again at least once a minute.
                told.recv_timeout(Duration::from_millis(left.min(LONGEST_WAIT) as u64))
            }
        };
        match heard {
            Ok(at) => {
                due.insert(at);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use super::*;

    #[test]
    fn each_window_shuts_once_when_its_time_comes() {
        let (tell, told) = mpsc::channel();
        let (shut_tell, shut_told) = mpsc::channel();
        let start = Instant::now();
        let now = move || start.elapsed().as_millis() as i64;
        let waiting = std::thread::spawn(move || {
            wait_for_windows(told, now, move || shut_tell.send(now()).unwrap())
        });
        // Told twice of one, once of an earlier one, in any order.
        tell.send(150).unwrap();
        tell.send(60).unwrap();
        tell.send(150).unwrap();
        let first = shut_told.recv_timeout(Duration::from_secs(5)).unwrap();
        let second = shut_told.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!((60..150).contains(&first), "{first}");
        assert!(second >= 150, "{second}");
        // Nothing more: the one told twice shut once.
        assert!(shut_told.recv_timeout(Duration::from_millis(100)).is_err());
        drop(tell);
        waiting.join().unwrap();
    }

    #[test]
    fn a_time_already_past_shuts_at_once() {
        let (tell, told) = mpsc::channel();
        let shut = Arc::new(Mutex::new(0));
        let counted = shut.clone();
        tell.send(-1).unwrap();
        drop(tell);
        wait_for_windows(told, || 0, move || *counted.lock().unwrap() += 1);
        assert_eq!(*shut.lock().unwrap(), 1);
    }
}
