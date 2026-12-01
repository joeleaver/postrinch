//! Work done on a thread of its own, its answer handed back on the
//! window's, so the window never waits for a disk or a large encode.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

/// Run `work` on a thread named `name`, then `done` with its answer on the
/// window's thread: an error when the work could not start or stopped.
pub fn off_window<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(Result<T, String>) + Send + 'static,
) {
    off_thread(name, work, move |answer| {
        rinch::run_on_main_thread(move || done(answer));
    });
}

/// Run `work` on a thread named `name`, and hand its answer to `done`
/// there, or here when there is no such thread.
pub fn off_thread<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(Result<T, String>) + Send + 'static,
) {
    type Done<T> = Box<dyn FnOnce(Result<T, String>) + Send>;
    fn answer<T>(done: &Mutex<Option<Done<T>>>, answer: Result<T, String>) {
        let done = done.lock().unwrap_or_else(PoisonError::into_inner).take();
        if let Some(done) = done {
            done(answer);
        }
    }
    let done: Arc<Mutex<Option<Done<T>>>> = Arc::new(Mutex::new(Some(Box::new(done))));
    let theirs = done.clone();
    let spawned = thread::Builder::new().name(name.into()).spawn(move || {
        let made =
            catch_unwind(AssertUnwindSafe(work)).map_err(|_| "it stopped unexpectedly".to_owned());
        answer(&theirs, made);
    });
    if let Err(e) = spawned {
        answer(&done, Err(e.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn work_is_answered_also_when_it_stops() {
        let (tx, rx) = mpsc::channel();
        let sent = tx.clone();
        off_thread("t", || 2 + 2, move |a| sent.send(a).unwrap());
        assert_eq!(rx.recv().unwrap(), Ok(4));
        off_thread(
            "t",
            || -> i32 { panic!("on purpose") },
            move |a| tx.send(a).unwrap(),
        );
        assert!(rx.recv().unwrap().is_err());
    }
}
