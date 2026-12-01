//! Taking turns: one ask for a place's older messages at a time, others
//! made meanwhile taking its answer.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use tokio::sync::OwnedMutexGuard;

use super::{History, OlderPage};

/// An account, by key, and a place of its.
pub(super) type PlaceKey = (String, String);

/// The asks running or waiting, by place. A place no one asks about is
/// forgotten.
#[derive(Default)]
pub(super) struct Asks {
    by_place: Mutex<HashMap<PlaceKey, Arc<Slot>>>,
}

#[derive(Default)]
struct Slot {
    /// How many asks came to something.
    done: AtomicU64,
    /// What the last of them came to; held by the one running.
    running: Arc<tokio::sync::Mutex<Option<OlderPage>>>,
}

impl Asks {
    fn slots(&self) -> MutexGuard<'_, HashMap<PlaceKey, Arc<Slot>>> {
        self.by_place.lock().unwrap_or_else(|p| p.into_inner())
    }
}

/// An ask: waiting for its turn, or having it until it is dropped.
pub(super) struct Ask {
    history: Arc<History>,
    key: PlaceKey,
    slot: Arc<Slot>,
    running: Option<OwnedMutexGuard<Option<OlderPage>>>,
}

/// What waiting for a turn came to.
pub(super) enum Turn {
    /// The ask waited for came to this, which answers this one as well.
    Joined(OlderPage),
    /// It is this one's turn: none was running, or the one that was failed
    /// or was given up.
    Mine(Ask),
}

impl Ask {
    /// Wait for a turn at `key`'s place.
    pub(super) async fn turn(history: &Arc<History>, key: PlaceKey) -> Turn {
        let slot = Arc::clone(history.asks.slots().entry(key.clone()).or_default());
        let seen = slot.done.load(Ordering::Acquire);
        // Made before the wait: a waiter given up on forgets the place too.
        let mut ask = Ask {
            history: Arc::clone(history),
            key,
            slot,
            running: None,
        };
        let running = Arc::clone(&ask.slot.running).lock_owned().await;
        let last = *running;
        ask.running = Some(running);
        match last {
            Some(page) if ask.slot.done.load(Ordering::Acquire) != seen => Turn::Joined(page),
            _ => Turn::Mine(ask),
        }
    }

    /// Note, from now until this ask ends, the events about messages of
    /// its place that are not here.
    pub(super) fn watch(&self) {
        self.history.watched().start(&self.key);
    }

    /// The place this asks about.
    pub(super) fn key(&self) -> &PlaceKey {
        &self.key
    }

    /// Where events are noted.
    pub(super) fn history(&self) -> Arc<History> {
        Arc::clone(&self.history)
    }

    /// Say what this came to, for those waiting.
    pub(super) fn finish(&mut self, page: OlderPage) {
        if let Some(running) = &mut self.running {
            **running = Some(page);
            self.slot.done.fetch_add(1, Ordering::AcqRel);
        }
    }

    /// Finish with nothing kept, and `more` as given.
    pub(super) fn finish_empty(mut self, more: bool) -> OlderPage {
        let page = OlderPage {
            kept: 0,
            shown: 0,
            newest: None,
            more,
        };
        self.finish(page);
        page
    }
}

impl Drop for Ask {
    fn drop(&mut self) {
        // The watch ends before the turn does: the next has its own.
        if let Some(running) = self.running.take() {
            self.history.watched().stop(&self.key);
            drop(running);
        }
        // Each ask takes and gives up its hold of the slot under the map's
        // lock, so when the map's is the only one left no one wants it.
        let mut slots = self.history.asks.slots();
        drop(std::mem::take(&mut self.slot));
        if slots
            .get(&self.key)
            .is_some_and(|slot| Arc::strong_count(slot) == 1)
        {
            slots.remove(&self.key);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::future::Future;
    use std::pin::{Pin, pin};
    use std::task::{Context, Poll, Waker};

    use super::*;

    const PAGE: OlderPage = OlderPage {
        kept: 1,
        shown: 1,
        newest: Some(7),
        more: true,
    };

    fn key() -> PlaceKey {
        ("ada@a.example".into(), "place".into())
    }

    /// What `f` comes to, if it is ready now.
    fn now<T>(f: Pin<&mut impl Future<Output = T>>) -> Option<T> {
        match f.poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(t) => Some(t),
            Poll::Pending => None,
        }
    }

    /// A turn, taken at once.
    fn mine(history: &Arc<History>, key: PlaceKey) -> Ask {
        match now(pin!(Ask::turn(history, key))) {
            Some(Turn::Mine(ask)) => ask,
            Some(Turn::Joined(page)) => panic!("joined: {page:?}"),
            None => panic!("another has the turn"),
        }
    }

    fn remembered(history: &History) -> usize {
        history.asks.slots().len()
    }

    #[test]
    fn one_that_waited_takes_what_the_one_before_came_to() {
        let history = Arc::new(History::default());
        let mut first = mine(&history, key());
        let mut second = Box::pin(Ask::turn(&history, key()));
        assert!(now(second.as_mut()).is_none());
        first.finish(PAGE);
        drop(first);
        let Some(Turn::Joined(page)) = now(second.as_mut()) else {
            panic!("not joined");
        };
        assert_eq!(page, PAGE);
        drop(second);
        // One made afterwards has its own turn.
        drop(mine(&history, key()));
        assert_eq!(remembered(&history), 0);
    }

    #[test]
    fn one_that_waited_for_a_failure_has_its_own_turn() {
        let history = Arc::new(History::default());
        let mut first = mine(&history, key());
        let mut second = Box::pin(Ask::turn(&history, key()));
        let mut third = Box::pin(Ask::turn(&history, key()));
        assert!(now(second.as_mut()).is_none());
        first.finish(PAGE);
        // One made after that one finished, and before its turn ended, is
        // not answered by it.
        assert!(now(third.as_mut()).is_none());
        drop(first);
        let Some(Turn::Joined(_)) = now(second.as_mut()) else {
            panic!("not joined");
        };
        let Some(Turn::Mine(failed)) = now(third.as_mut()) else {
            panic!("answered by one that ended before it was made");
        };
        let mut fourth = Box::pin(Ask::turn(&history, key()));
        assert!(now(fourth.as_mut()).is_none());
        drop(failed);
        assert!(matches!(now(fourth.as_mut()), Some(Turn::Mine(_))));
        assert_eq!(remembered(&history), 0);
    }

    #[test]
    fn places_do_not_wait_for_each_other_and_one_given_up_is_forgotten() {
        let history = Arc::new(History::default());
        let first = mine(&history, key());
        assert!(now(pin!(Ask::turn(&history, key()))).is_none());
        drop(mine(&history, ("ada@a.example".into(), "other".into())));
        assert_eq!(remembered(&history), 1);
        drop(first);
        assert_eq!(remembered(&history), 0);
    }

    #[test]
    fn asks_given_up_at_once_leave_nothing() {
        let history = Arc::new(History::default());
        for _ in 0..2_000 {
            let asks: Vec<_> = (0..2)
                .map(|_| {
                    let slot = Arc::clone(history.asks.slots().entry(key()).or_default());
                    Ask {
                        history: Arc::clone(&history),
                        key: key(),
                        slot,
                        running: None,
                    }
                })
                .collect();
            let at_once = std::sync::Barrier::new(asks.len());
            std::thread::scope(|scope| {
                for ask in asks {
                    scope.spawn(|| {
                        at_once.wait();
                        drop(ask);
                    });
                }
            });
            assert_eq!(remembered(&history), 0);
        }
    }

    #[test]
    fn a_watch_begins_and_ends_while_a_page_is_written() {
        let history = Arc::new(History::default());
        let keeping = history.keeping();
        let (done, is_done) = std::sync::mpsc::channel();
        let other = Arc::clone(&history);
        std::thread::spawn(move || {
            let ask = mine(&other, key());
            ask.watch();
            drop(ask);
            done.send(()).unwrap();
        });
        is_done
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("it waits for no write");
        drop(keeping);
    }
}
