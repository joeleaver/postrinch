//! Which accounts are here, and so whose data may be written.
//!
//! An account's data is written by much besides the window: a sync pass, a
//! send, an agent, a rule. Any of them may still be running when the
//! account is removed, so each write asks here first, at the one place
//! every write goes through (objects.rs): an object that belongs to an
//! account is made only while the account is here, and a removal cannot
//! begin between the asking and the write. What was made before is gone by
//! the end of the removal, so a late change of it finds nothing to change.
//!
//! An account removed and added again is another account: [`Store::bound_to`]
//! gives a store that writes for the account as it is now and no later one.

use std::collections::{HashMap, HashSet};
use std::sync::{RwLockReadGuard, RwLockWriteGuard};

use postrinch_model::EmailAddress;
use rhypedb_engine::object::{FieldMap, Value};

use crate::keys::SEP;
use crate::{Store, StoreError, StoreResult};

/// The accounts, by [`EmailAddress::key`].
#[derive(Debug, Default)]
pub(crate) struct Here {
    /// Each account that is here, with a number no other adding had.
    present: HashMap<String, u64>,
    /// Accounts whose removal has begun and is not over.
    erasing: HashSet<String>,
    last: u64,
}

impl Here {
    pub(crate) fn has(&self, key: &str) -> bool {
        self.present.contains_key(key)
    }

    pub(crate) fn erasing(&self, key: &str) -> bool {
        self.erasing.contains(key)
    }

    /// The account is stored: it is here, under the number it had if it
    /// already was.
    pub(crate) fn added(&mut self, key: &str) {
        if !self.present.contains_key(key) {
            self.last += 1;
            self.present.insert(key.to_owned(), self.last);
        }
    }

    pub(crate) fn removal_begun(&mut self, key: &str) {
        self.present.remove(key);
        self.erasing.insert(key.to_owned());
    }

    pub(crate) fn removal_over(&mut self, key: &str) {
        self.erasing.remove(key);
    }
}

/// How an object of a type names the account it belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Owner {
    /// By the start of this field, up to the separator (all of it when
    /// there is none).
    Field(&'static str),
    /// It belongs to no mail account.
    None,
}

/// The types whose objects belong to a mail account, each with the field
/// that says which. The order is the one leftovers are deleted in.
pub(crate) const OWNED: &[(&str, &str)] = &[
    ("OutboxEntry", "key"),
    ("Outgoing", "key"),
    ("AccountRules", "account"),
    ("ProposedAnswer", "key"),
    ("ProposedEvent", "key"),
    ("Event", "key"),
    ("Calendar", "key"),
    ("ImapCopyAttempt", "key"),
    ("ImapPlace", "key"),
    ("ImapFolder", "key"),
    ("MessageContent", "key"),
    ("Message", "key"),
    ("Thread", "key"),
    ("Label", "key"),
];

pub(crate) fn owner_of(type_name: &str) -> Owner {
    OWNED
        .iter()
        .find(|(t, _)| *t == type_name)
        .map_or(Owner::None, |(_, field)| Owner::Field(field))
}

/// The account key at the start of a stored key.
pub(crate) fn account_in(key: &str) -> &str {
    key.split_once(SEP).map_or(key, |(account, _)| account)
}

/// The account an object about to be made belongs to.
pub(crate) fn owner_in<'a>(type_name: &str, fields: &'a FieldMap) -> Option<&'a str> {
    let Owner::Field(field) = owner_of(type_name) else {
        return None;
    };
    match fields.get(field) {
        Some(Value::String(key)) => Some(account_in(key)),
        _ => None,
    }
}

fn gone(key: &str) -> StoreError {
    match EmailAddress::parse(key) {
        Ok(address) => StoreError::UnknownAccount(address),
        Err(e) => StoreError::corrupt("Account", 0, format!("{key:?}: {e}")),
    }
}

impl Store {
    pub(crate) fn here(&self) -> RwLockReadGuard<'_, Here> {
        self.here.read().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn here_mut(&self) -> RwLockWriteGuard<'_, Here> {
        self.here.write().unwrap_or_else(|e| e.into_inner())
    }

    /// Refuses a write for an account that is not here, or (through a
    /// store of [`Store::bound_to`]) is not the account it was.
    pub(crate) fn may_write(&self, here: &Here, owner: Option<&str>) -> StoreResult<()> {
        if let Some((key, number)) = &self.bound
            && here.present.get(key) != Some(number)
        {
            return Err(gone(key));
        }
        match owner {
            Some(key) if !here.has(key) => Err(gone(key)),
            _ => Ok(()),
        }
    }

    /// The account as it was added, for what is kept in memory of it: added
    /// again after a removal it has another name.
    pub fn name_as_added(&self, account: &EmailAddress) -> String {
        let key = account.key();
        let number = match &self.bound {
            Some((bound, number)) if *bound == key => *number,
            _ => self.here().present.get(&key).copied().unwrap_or(0),
        };
        format!("{key}{SEP}{number}")
    }

    /// This store, for work that belongs to the account as it is now:
    /// once the account is removed everything written through it fails
    /// with [`StoreError::UnknownAccount`], even if the account has been
    /// added again since, and it finds no account.
    pub fn bound_to(&self, account: &EmailAddress) -> StoreResult<Store> {
        let key = account.key();
        if self.bound.as_ref().is_some_and(|(bound, _)| *bound == key) {
            // As it was when it was bound, which may not be as it is now.
            self.may_write(&self.here(), Some(&key))?;
            return Ok(self.clone());
        }
        let number = self.here().present.get(&key).copied();
        let number = number.ok_or_else(|| StoreError::UnknownAccount(account.clone()))?;
        Ok(Store {
            bound: Some((key, number)),
            ..self.clone()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Types that belong to no mail account. A new type must be put here
    /// or in [`OWNED`]: one in neither would outlive its account.
    const OF_NO_ACCOUNT: &[&str] = &[
        "Account",
        "Person",
        "StoreInfo",
        "SavedView",
        "SocialAccount",
        "SocialProvider",
        "SocialGroup",
        "SocialPlace",
        "SocialView",
        "SocialMessage",
        "SocialMessageContent",
        "SocialLastPosted",
        "SocialMedia",
        "SocialDraft",
        "SocialDraftUpload",
        "SocialNotification",
        "SocialOutbox",
    ];

    #[test]
    fn every_type_says_whose_it_is() {
        let schema = rhypedb_schema::parser::parse_schema(crate::SCHEMA).unwrap();
        let mut unknown = Vec::new();
        for name in crate::SCHEMA
            .lines()
            .filter_map(|l| l.strip_prefix("type "))
            .filter_map(|l| l.split_whitespace().next())
        {
            let of_none = OF_NO_ACCOUNT.contains(&name);
            match owner_of(name) {
                Owner::Field(field) => {
                    assert!(!of_none, "{name} is in both lists");
                    let t = schema.get_type(name).expect("a type of the schema");
                    assert!(t.get_field(field).is_some(), "{name} has no {field}");
                }
                Owner::None if !of_none => unknown.push(name),
                Owner::None => {}
            }
        }
        assert!(unknown.is_empty(), "whose are {unknown:?}?");
    }
}
