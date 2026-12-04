//! Turns to decode a picture: what takes the memory. Two at a time,
//! whatever asks. A thread that may wait waits for one where it is
//! ([`Turn::wait`]); a load waits without a thread, and can be given up
//! while it waits, the bytes it would decode let go of then
//! ([`Turn::soon`]).

use std::pin::pin;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};

use tokio::sync::Notify;

/// How many decode at once.
const AT_ONCE: usize = 2;

/// How many turns are taken.
static TAKEN: Mutex<usize> = Mutex::new(0);
/// A turn freed, for the threads that wait.
static FREED: Condvar = Condvar::new();
/// A turn freed, for the loads that wait.
static FREED_SOON: Notify = Notify::const_new();

/// A turn to decode, given back when dropped.
#[must_use = "the turn is given back when dropped"]
#[derive(Debug)]
pub struct Turn(());

impl Turn {
    /// A turn, waited for on this thread.
    pub fn wait() -> Self {
        let taken = FREED
            .wait_while(taken(), |taken| *taken >= AT_ONCE)
            .unwrap_or_else(PoisonError::into_inner);
        Self::take(taken)
    }

    /// A turn, waited for without a thread. Dropped while it waits, it
    /// takes none.
    pub async fn soon() -> Self {
        loop {
            // Listening before looking, so that no turn freed in between is
            // missed.
            let mut freed = pin!(FREED_SOON.notified());
            freed.as_mut().enable();
            if let Some(turn) = Self::free() {
                return turn;
            }
            freed.await;
        }
    }

    /// A turn if one is free now.
    fn free() -> Option<Self> {
        let taken = taken();
        (*taken < AT_ONCE).then(|| Self::take(taken))
    }

    fn take(mut taken: MutexGuard<'_, usize>) -> Self {
        *taken += 1;
        Turn(())
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *taken() -= 1;
        FREED.notify_one();
        FREED_SOON.notify_waiters();
    }
}

fn taken() -> MutexGuard<'static, usize> {
    TAKEN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Every turn, for a test, waited for on this thread. One test at a time
/// takes them all: two each holding some would wait for each other.
#[cfg(test)]
pub fn every() -> (MutexGuard<'static, ()>, Vec<Turn>) {
    static ONE_TEST: Mutex<()> = Mutex::new(());
    let one = ONE_TEST.lock().unwrap_or_else(PoisonError::into_inner);
    (one, (0..AT_ONCE).map(|_| Turn::wait()).collect())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_load_waits_for_a_turn_freed_by_a_thread() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
            .unwrap();
        let (_one, held) = every();
        runtime.block_on(async {
            let freeing = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(50));
                drop(held);
                Turn::wait()
            });
            let soon = tokio::time::timeout(Duration::from_secs(30), Turn::soon());
            let mine = soon.await.expect("a turn freed is had");
            drop(mine);
            drop(freeing.join().unwrap());
        });
    }
}
