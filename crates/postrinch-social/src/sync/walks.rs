//! Member lists a sync walked without coming to an end (`outside`): their
//! pages came back round, or went on past the most pages or the longest
//! time a walk takes. Each walk holds the account's sync while it lasts, so
//! a group whose walk failed is not walked again for a while
//! (`LiveOptions::walk_backoff`), and is left as kept meanwhile, as the
//! failed walk left it. What is remembered goes with the app: a walk
//! failed before it started again is tried once more.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// When each group's member walk last failed, by account and group URI.
#[derive(Default)]
pub(crate) struct FailedWalks {
    failed: Mutex<HashMap<(String, String), Instant>>,
}

impl FailedWalks {
    /// Whether `account`'s walk of `group`'s member list failed less than
    /// `backoff` ago.
    pub(crate) fn lately(&self, account: &str, group: &str, backoff: Duration) -> bool {
        let failed = self.failed.lock().unwrap_or_else(|e| e.into_inner());
        failed
            .get(&(account.to_owned(), group.to_owned()))
            .is_some_and(|at| at.elapsed() < backoff)
    }

    /// `account`'s walk of `group`'s member list failed just now.
    pub(crate) fn failed(&self, account: &str, group: &str) {
        let mut failed = self.failed.lock().unwrap_or_else(|e| e.into_inner());
        failed.insert((account.to_owned(), group.to_owned()), Instant::now());
    }

    /// `account`'s walk of `group`'s member list came to an end.
    pub(crate) fn ended(&self, account: &str, group: &str) {
        let mut failed = self.failed.lock().unwrap_or_else(|e| e.into_inner());
        failed.remove(&(account.to_owned(), group.to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_walk_is_remembered_for_its_backoff_until_one_ends() {
        let walks = FailedWalks::default();
        let day = Duration::from_secs(86_400);
        assert!(!walks.lately("ada", "g", day));
        walks.failed("ada", "g");
        assert!(walks.lately("ada", "g", day));
        assert!(
            !walks.lately("ada", "g", Duration::ZERO),
            "backed off long enough"
        );
        assert!(!walks.lately("bob", "g", day) && !walks.lately("ada", "h", day));
        walks.ended("ada", "g");
        assert!(!walks.lately("ada", "g", day));
    }
}
