//! The drafts' uploads running now, and starting and stopping them.
//!
//! An upload starts, is stopped, and keeps what came of it only while
//! [`Running::change`]'s lock is held, so those happen one after another:
//! one that was stopped keeps and tells nothing after, and a file taken
//! off the tray and added again is started after it was forgotten. The
//! map's own lock is held only to look at it or change it, never across a
//! spawn, as a runtime shutting down drops what is spawned at once, and
//! [`Ended`] with it.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use postrinch_store::{DraftMedia, Store, StoreResult};
use tokio::runtime::Handle;
use tokio::sync::{OwnedMutexGuard, oneshot};
use tokio::task::AbortHandle;

use crate::media::progress::file_key;

/// The drafts' uploads running now, by [`file_key`].
#[derive(Default)]
pub(crate) struct Running {
    tasks: Mutex<HashMap<String, Task>>,
    next: AtomicU64,
    changing: Arc<tokio::sync::Mutex<()>>,
}

/// What an upload is of.
#[derive(Debug, Clone)]
pub(super) struct TrayFile {
    /// The account's store key.
    pub(super) account: String,
    pub(super) draft: String,
    pub(super) media: DraftMedia,
    /// The place it goes up for.
    pub(super) place: Option<String>,
}

impl TrayFile {
    pub(super) fn key(&self) -> String {
        file_key(&self.account, &self.draft, &self.media)
    }
}

/// One running upload of a draft's file.
struct Task {
    /// Tells this task from a later one of the same file.
    id: u64,
    file: TrayFile,
    /// `None` only until it is spawned.
    abort: Option<AbortHandle>,
    ended: oneshot::Receiver<()>,
}

/// An upload that was stopped, and may still be on its way out.
pub(super) struct Stopped(oneshot::Receiver<()>);

impl Stopped {
    /// Wait until nothing of it runs any more.
    pub(super) async fn ended(self) {
        // Never sent to: closed as the task's end is dropped.
        let _ = self.0.await;
    }
}

/// Forgets a task once it ends, however it ends (done, failed, stopped).
struct Ended {
    running: Arc<Running>,
    key: String,
    id: u64,
    /// Dropped last, telling whoever stopped it.
    _told: oneshot::Sender<()>,
}

impl Drop for Ended {
    fn drop(&mut self) {
        self.running.forget(&self.key, self.id);
    }
}

impl Running {
    fn tasks(&self) -> MutexGuard<'_, HashMap<String, Task>> {
        self.tasks.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Wait for, then hold, the right to start or stop an upload or to
    /// keep what came of one, in the order asked for.
    pub(super) async fn change(&self) -> OwnedMutexGuard<()> {
        Arc::clone(&self.changing).lock_owned().await
    }

    /// Run `work` (given the task's id) on `on` as the upload of `file`,
    /// in the place of one running for it. Called with
    /// [`Running::change`] held, so nothing stops it before it is spawned.
    pub(super) fn start<F>(
        self: &Arc<Self>,
        on: &Handle,
        file: TrayFile,
        work: impl FnOnce(u64) -> F,
    ) where
        F: Future<Output = ()> + Send + 'static,
    {
        let key = file.key();
        self.stop(&key);
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let (told, ended) = oneshot::channel();
        let task = Task {
            id,
            file,
            abort: None,
            ended,
        };
        self.tasks().insert(key.clone(), task);
        let ended = Ended {
            running: Arc::clone(self),
            key: key.clone(),
            id,
            _told: told,
        };
        let work = work(id);
        let spawned = on.spawn(async move {
            let _ended = ended;
            work.await;
        });
        // Gone already when it ended at once.
        if let Some(task) = self.tasks().get_mut(&key).filter(|t| t.id == id) {
            task.abort = Some(spawned.abort_handle());
        }
    }

    /// Stop the upload of the file `key` names, if one runs. Called with
    /// [`Running::change`] held.
    pub(super) fn stop(&self, key: &str) -> Option<Stopped> {
        let task = self.tasks().remove(key)?;
        if let Some(abort) = task.abort {
            abort.abort();
        }
        Some(Stopped(task.ended))
    }

    /// Stop every upload `goes` names. Called with [`Running::change`]
    /// held.
    pub(super) fn stop_where(&self, goes: impl Fn(&TrayFile) -> bool) -> Vec<Stopped> {
        self.keys_where(goes)
            .into_iter()
            .filter_map(|(key, _)| self.stop(&key))
            .collect()
    }

    /// Stop every upload `goes` names but those a queued change waits for
    /// ([`sent_with`]). Called with [`Running::change`] held.
    pub(super) fn stop_unsent_where(
        &self,
        store: &Store,
        goes: impl Fn(&TrayFile) -> bool,
    ) -> StoreResult<Vec<Stopped>> {
        let mut stopped = Vec::new();
        for (key, file) in self.keys_where(goes) {
            if !sent_with(store, &file.account, &file.draft, &file.media)? {
                stopped.extend(self.stop(&key));
            }
        }
        Ok(stopped)
    }

    fn keys_where(&self, wanted: impl Fn(&TrayFile) -> bool) -> Vec<(String, TrayFile)> {
        self.tasks()
            .iter()
            .filter(|(_, t)| wanted(&t.file))
            .map(|(key, t)| (key.clone(), t.file.clone()))
            .collect()
    }

    /// The uploads of `account`'s draft `draft` running now, by key.
    pub(super) fn of_draft(&self, account: &str, draft: &str) -> Vec<(String, TrayFile)> {
        self.keys_where(|f| f.account == account && f.draft == draft)
    }

    /// The place the upload running for the file `key` names goes up for.
    pub(super) fn place_of(&self, key: &str) -> Option<Option<String>> {
        self.tasks().get(key).map(|t| t.file.place.clone())
    }

    /// Say that the upload `id` of the file `key` names goes up for
    /// `place`: its draft may have moved before it began.
    pub(super) fn set_place(&self, key: &str, id: u64, place: &Option<String>) {
        if let Some(task) = self.tasks().get_mut(key).filter(|t| t.id == id) {
            task.file.place.clone_from(place);
        }
    }

    /// Whether `id` is the upload running for the file `key` names: it
    /// was not stopped, nor started again.
    pub(super) fn is_current(&self, key: &str, id: u64) -> bool {
        self.tasks().get(key).is_some_and(|t| t.id == id)
    }

    /// Forget the upload `id` of the file `key` names, as it ends.
    pub(super) fn forget(&self, key: &str, id: u64) {
        let mut tasks = self.tasks();
        if tasks.get(key).is_some_and(|t| t.id == id) {
            tasks.remove(key);
        }
    }
}

/// Whether `account`'s draft `draft` was sent with `media`: its change is
/// queued, and waits for the file's upload.
pub(super) fn sent_with(
    store: &Store,
    account: &str,
    draft: &str,
    media: &DraftMedia,
) -> StoreResult<bool> {
    Ok(store
        .social_change(account, draft)?
        .is_some_and(|entry| entry.change.media().contains(&media)))
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    fn picture() -> TrayFile {
        TrayFile {
            account: "ada@groups.example".into(),
            draft: "d1".into(),
            media: DraftMedia::File {
                path: "/tmp/p.png".into(),
                mime: None,
            },
            place: None,
        }
    }

    #[test]
    fn an_upload_spawned_as_the_runtime_shuts_down_ends_and_is_forgotten() {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let handle = runtime.handle().clone();
        // Spawned on it from now on, work is dropped at once.
        drop(runtime);
        let (done, finished) = mpsc::channel();
        // On a thread of its own, so a deadlock fails the test.
        std::thread::spawn(move || {
            let running = Arc::new(Running::default());
            running.start(&handle, picture(), |_| async {});
            done.send(running.tasks().len()).unwrap();
        });
        let left = finished.recv_timeout(Duration::from_secs(10));
        assert_eq!(left.expect("starting it does not deadlock"), 0);
    }

    #[tokio::test]
    async fn an_upload_started_over_another_replaces_it_and_one_stopped_ends() {
        let running = Arc::new(Running::default());
        let key = picture().key();
        let here = Handle::current();
        running.start(&here, picture(), |_| std::future::pending());
        let first = running.tasks()[&key].id;
        running.start(&here, picture(), |_| std::future::pending());
        assert!(!running.is_current(&key, first));
        tokio::task::yield_now().await;
        // The first's end leaves the second known.
        assert_eq!(running.tasks().len(), 1);
        running.stop(&key).expect("running").ended().await;
        assert_eq!(running.tasks().len(), 0);
        assert!(running.stop(&key).is_none());
    }
}
