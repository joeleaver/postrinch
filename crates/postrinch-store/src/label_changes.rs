//! A change to one of an account's labels made at the provider, on a
//! condition of its rules, with no change to those rules coming between.
//!
//! Renaming or deleting a label is a call to the mail server, too slow to
//! make while [`Store::update_rules`] is held for every account. Instead
//! the condition is read with the rules held, and from then until the call
//! returns the account counts as changing a label: writes to its rules wait
//! for it, so none can come between what was read and what was done.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard};

use postrinch_model::EmailAddress;
use postrinch_rules::{Local, Settings};

use crate::{Store, StoreResult};

/// The accounts changing a label now, each with how many changes.
#[derive(Default)]
pub(crate) struct LabelChanges {
    under_way: Mutex<HashMap<String, usize>>,
    /// Woken as each change ends.
    ended: Condvar,
}

impl LabelChanges {
    fn under_way(&self) -> MutexGuard<'_, HashMap<String, usize>> {
        self.under_way.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Wait, with the guard on what is under way, until the account
    /// changes no label.
    fn wait_for<'a>(
        &self,
        under_way: MutexGuard<'a, HashMap<String, usize>>,
        key: &str,
    ) -> MutexGuard<'a, HashMap<String, usize>> {
        self.ended
            .wait_while(under_way, |u| u.contains_key(key))
            .unwrap_or_else(|e| e.into_inner())
    }
}

/// One change under way, ended when dropped, the change's call panicking
/// included.
struct UnderWay<'a> {
    changes: &'a LabelChanges,
    key: String,
}

impl Drop for UnderWay<'_> {
    fn drop(&mut self) {
        let mut under_way = self.changes.under_way();
        if let Some(n) = under_way.get_mut(&self.key) {
            *n -= 1;
            if *n == 0 {
                under_way.remove(&self.key);
            }
        }
        self.changes.ended.notify_all();
    }
}

impl Store {
    /// Make `change` to one of the account's labels if `allowed` says so of
    /// its rules as they are, with no write to its rules coming between:
    /// they wait until `change` returns. `Err` holds `allowed`'s refusal.
    pub fn change_label<T, R>(
        &self,
        account: &EmailAddress,
        allowed: impl FnOnce(&Settings, &Local) -> Result<(), R>,
        change: impl FnOnce() -> T,
    ) -> StoreResult<Result<T, R>> {
        let key = account.key();
        let _under_way = {
            let held = self.rules_lock()?;
            let (settings, local) = self.rules(account)?;
            if let Err(refusal) = allowed(&settings, &local) {
                return Ok(Err(refusal));
            }
            *self
                .label_changes
                .under_way()
                .entry(key.clone())
                .or_default() += 1;
            drop(held);
            UnderWay {
                changes: &self.label_changes,
                key,
            }
        };
        Ok(Ok(change()))
    }

    /// Hold the rules for the account's write, once it changes no label.
    /// The rules are let go while waiting, so other accounts' writes go on.
    pub(crate) fn hold_rules_for(&self, account: &EmailAddress) -> StoreResult<MutexGuard<'_, ()>> {
        let key = account.key();
        loop {
            let held = self.rules_lock()?;
            let under_way = self.label_changes.under_way();
            if !under_way.contains_key(&key) {
                return Ok(held);
            }
            drop(held);
            drop(self.label_changes.wait_for(under_way, &key));
        }
    }

    fn rules_lock(&self) -> StoreResult<MutexGuard<'_, ()>> {
        Ok(self.rules_lock.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

#[cfg(test)]
mod tests;
