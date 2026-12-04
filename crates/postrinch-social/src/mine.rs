//! Which messages are the person's own: those written as any of their
//! accounts. A post as one account lands in every account's copy of its
//! channel (social twins), read in each.

use std::collections::HashSet;

use postrinch_ofscp::ofscp_core::Actor;
use postrinch_store::{Store, StoreResult, social_account_key};

/// The person's accounts, by key.
#[derive(Debug, Clone, Default)]
pub(crate) struct Mine(HashSet<String>);

impl Mine {
    /// The person's accounts as `store` keeps them, and `account` (the
    /// one reading), kept or not.
    pub(crate) fn of(store: &Store, account: &str) -> StoreResult<Self> {
        let mut keys = store.social_account_keys()?;
        keys.insert(social_account_key(account));
        Ok(Self(keys))
    }

    /// Just these accounts.
    #[cfg(test)]
    pub(crate) fn only<'a>(accounts: impl IntoIterator<Item = &'a str>) -> Self {
        Self(accounts.into_iter().map(social_account_key).collect())
    }

    /// Whether the person wrote as `author`.
    pub(crate) fn wrote(&self, author: &Actor) -> bool {
        self.0.contains(&social_account_key(&author.to_string()))
    }
}
