//! Write failures a test can program (feature `faults`, for the tests of
//! crates that use the store): the next so many updates of a type fail, or
//! every write from some write on, as a full or failing disk, or the
//! process dying there, would fail them. Never built into the app.

use std::sync::Mutex;

use crate::{Store, StoreError, StoreResult};

/// The failures waiting.
#[derive(Debug, Default)]
pub(crate) struct Faults {
    /// By type: how many updates of it fail next.
    pending: Mutex<Vec<(String, usize)>>,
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
        let mut pending = self.pending.lock().unwrap_or_else(|e| e.into_inner());
        let Some(at) = pending.iter().position(|(t, _)| t == type_name) else {
            return Ok(());
        };
        pending[at].1 -= 1;
        if pending[at].1 == 0 {
            pending.remove(at);
        }
        Err(failure(type_name))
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
        if times == 0 {
            return;
        }
        let mut pending = self
            .faults
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        pending.retain(|(t, _)| t != type_name);
        pending.push((type_name.to_owned(), times));
    }
}
