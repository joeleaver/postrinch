//! What is being written is saved a moment after the last change
//! (docs/ofscp.md "Writing"): an article or memo, and a chat message's
//! draft. What is still waiting for its moment when the window closes is
//! saved then, at once, so the last seconds typed before quitting are not
//! lost.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use rinch::core::reactive::on_cleanup;
use rinch::prelude::*;

/// How long after the last change it is saved.
const SAVE_AFTER: Duration = Duration::from_millis(500);

/// A save waiting for its moment.
struct Waiting {
    /// Which save this is, for its timer to name.
    id: u64,
    /// Counts the changes to what is saved; `n` was this one.
    keys: Signal<u64>,
    n: u64,
    save: Box<dyn FnOnce()>,
}

impl Waiting {
    /// Whether it is still wanted: no later change came, and what owns
    /// `keys` is still there.
    fn wanted(&self) -> bool {
        self.keys.is_alive() && self.keys.get() == self.n
    }
}

thread_local! {
    /// The saves waiting, on the window's thread.
    static WAITING: RefCell<Vec<Waiting>> = const { RefCell::new(Vec::new()) };
}

/// Saves' numbers, never given twice.
static NEXT: AtomicU64 = AtomicU64::new(1);

/// Save soon: `save` runs on the window's thread once [`SAVE_AFTER`] has
/// passed with no later change counted in `keys`, which counts this one,
/// while what owns `keys` is still there; or when the window closes
/// first ([`save_waiting_on_close`]).
pub(crate) fn save_soon(keys: Signal<u64>, save: impl FnOnce() + 'static) {
    let n = keys.get() + 1;
    keys.set(n);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    WAITING.with_borrow_mut(|waiting| {
        waiting.retain(Waiting::wanted);
        waiting.push(Waiting {
            id,
            keys,
            n,
            save: Box::new(save),
        });
    });
    let timer = thread::Builder::new()
        .name("save-soon".into())
        .spawn(move || {
            thread::sleep(SAVE_AFTER);
            rinch::run_on_main_thread(move || due(id));
        });
    if let Err(e) = timer {
        // Saved when what is written is left, or the window closes, instead.
        tracing::warn!("cannot time saving a draft: {e}");
    }
}

/// The moment of the save numbered `id` has come.
fn due(id: u64) {
    let save = WAITING.with_borrow_mut(|waiting| {
        let at = waiting.iter().position(|w| w.id == id)?;
        Some(waiting.remove(at))
    });
    if let Some(save) = save.filter(Waiting::wanted) {
        (save.save)();
    }
}

/// Save at once everything still waiting for its moment.
pub(crate) fn save_waiting_now() {
    // Taken out first: a save may start another.
    let waiting = WAITING.with_borrow_mut(std::mem::take);
    for save in waiting.into_iter().filter(Waiting::wanted) {
        (save.save)();
    }
}

/// Called in the window's root scope: what is waiting is saved when the
/// window closes, on every way of quitting (closing.rs).
pub fn save_waiting_on_close() {
    on_cleanup(save_waiting_now);
}

#[cfg(test)]
#[path = "save_soon_tests.rs"]
mod tests;
