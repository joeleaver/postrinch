//! A change to one of an account's labels made at the provider, on a
//! condition of its rules, with no change to those rules coming between
//! that breaks the condition.
//!
//! Renaming or deleting a label is a call to the mail server, too slow to
//! make while [`Store::update_rules`] is held for every account, and the
//! person's rule writes are made on the window's thread, which must not
//! wait for it. So the condition is read with the rules held, and kept from
//! then until the call returns: a write to the account's rules that breaks
//! it is refused ([`StoreError::LabelChanging`]), and any other goes on.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use postrinch_model::EmailAddress;
use postrinch_rules::{Local, Settings};

use crate::{Store, StoreError, StoreResult};

/// What a label change needs of the account's rules while it is made.
type Condition = Arc<dyn Fn(&Settings, &Local) -> bool + Send + Sync>;

/// The conditions of the label changes under way, by account, each with
/// its change's number.
#[derive(Default)]
pub(crate) struct LabelChanges {
    under_way: Mutex<HashMap<String, Vec<(u64, Condition)>>>,
    next: AtomicU64,
}

impl LabelChanges {
    fn under_way(&self) -> MutexGuard<'_, HashMap<String, Vec<(u64, Condition)>>> {
        self.under_way.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// One change under way, ended when dropped, the change's call panicking
/// included.
struct UnderWay<'a> {
    changes: &'a LabelChanges,
    key: String,
    number: u64,
}

impl Drop for UnderWay<'_> {
    fn drop(&mut self) {
        let mut under_way = self.changes.under_way();
        if let Some(conditions) = under_way.get_mut(&self.key) {
            conditions.retain(|(n, _)| *n != self.number);
            if conditions.is_empty() {
                under_way.remove(&self.key);
            }
        }
    }
}

impl Store {
    /// Make `change` to one of the account's labels if `allowed` says so of
    /// its rules as they are, and refuse every write to its rules that
    /// `allowed` would not say so of until `change` returns. `Err` holds
    /// `allowed`'s refusal.
    pub fn change_label<T, R: 'static>(
        &self,
        account: &EmailAddress,
        allowed: impl Fn(&Settings, &Local) -> Result<(), R> + Send + Sync + 'static,
        change: impl FnOnce() -> T,
    ) -> StoreResult<Result<T, R>> {
        let key = account.key();
        let _under_way = {
            let _held = self.rules_lock.lock().unwrap_or_else(|e| e.into_inner());
            let (settings, local) = self.rules(account)?;
            if let Err(refusal) = allowed(&settings, &local) {
                return Ok(Err(refusal));
            }
            let number = self.label_changes.next.fetch_add(1, Ordering::Relaxed);
            let condition: Condition = Arc::new(move |s, l| allowed(s, l).is_ok());
            self.label_changes
                .under_way()
                .entry(key.clone())
                .or_default()
                .push((number, condition));
            UnderWay {
                changes: &self.label_changes,
                key,
                number,
            }
        };
        Ok(Ok(change()))
    }

    /// Refuse the account's rules as a write would leave them, while a
    /// label change under way needs them otherwise. Called with the rules
    /// held.
    pub(crate) fn keeps_label_changes(
        &self,
        account: &EmailAddress,
        settings: &Settings,
        local: &Local,
    ) -> StoreResult<()> {
        let under_way = self.label_changes.under_way();
        let conditions = under_way.get(&account.key()).into_iter().flatten();
        match conditions
            .into_iter()
            .all(|(_, kept)| kept(settings, local))
        {
            true => Ok(()),
            false => Err(StoreError::LabelChanging(account.clone())),
        }
    }
}

#[cfg(test)]
mod tests;
