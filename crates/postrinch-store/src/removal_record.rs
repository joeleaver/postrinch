//! The notes the store keeps of removals (removal.rs), as StoreInfo
//! objects.
//!
//! A note may come back. rhypedb drops deletions as it compacts, so a file
//! a compaction superseded that is loaded again brings back what was
//! deleted since. rhypedb 0.3's SST manifest lists such a file as obsolete
//! until its delete succeeds and never loads it, but a release from before
//! the manifest takes every file in the directory as live: after a
//! rollback to one (a Postrinch built on rhypedb 0.2), or a copy of the store
//! that loses `LOCK` and the files' times, a superseded file that had not
//! been deleted yet (Windows refuses while it is open) is live again, and
//! rhypedb 0.3 keeps loading it, since that release's open breaks the
//! chain by which the manifest knows it is current. So no note is believed for what it says of an
//! address. A removal's record names the one Account it is of, by the
//! Account's `mark`, and is ignored if that address is another's now; what
//! is to be tidied of an account that is here again counts only if that
//! Account says so itself (`untidied`), which a newer write of it ends.
//! Marks are random. Object ids would not do: rhypedb goes on from the
//! highest id that is left when it opens, so one that was deleted is
//! given again.
//!
//! The other notes cannot harm an account by coming back: [`COLLECT`] and
//! [`SHED`] delete nothing in use, and that of leftovers (leftovers.rs) is
//! never deleted, only changed, so its newest state is what is read.

use std::collections::{BTreeSet, HashMap};

use sha2::{Digest, Sha256};

use crate::codec::{Fields, FieldsBuilder};
use crate::{Store, StoreResult};

pub(crate) const INFO: &str = "StoreInfo";
const ACCOUNT: &str = "Account";
/// A removal's record is named this and then the account's key.
pub(crate) const REMOVAL: &str = "removal\u{1f}";
/// `version` of a removal's record: its data is being deleted.
pub(crate) const ERASING: u32 = 1;
/// `version` of a removal's record: the store has nothing left of the
/// account, and what the window keeps for it is to be cleared.
pub(crate) const TO_TIDY: u32 = 2;
/// `version` of a removal's record: of that, the settings are cleared, and
/// agents may still be let see the account.
pub(crate) const AGENTS_TO_TIDY: u32 = 3;
/// Set when a removal left files in the blob store that a message being
/// written may still hold: they are collected at the next start.
pub(crate) const COLLECT: &str = "collect";
/// Set when data was deleted that the database's files still hold: they
/// are written anew without it, at the next start if not at once.
pub(crate) const SHED: &str = "shed";

/// A number no other time had.
pub(crate) fn a_mark() -> u64 {
    use std::hash::{BuildHasher, RandomState};
    RandomState::new()
        .hash_one(std::time::SystemTime::now())
        .max(1)
}

/// What stands for a person in a removal's record, without saying who.
pub fn person_mark(key: &str) -> String {
    let hash = Sha256::digest(key.as_bytes());
    hash.iter().take(16).map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn record_of(key: &str) -> String {
    format!("{REMOVAL}{key}")
}

/// A removal's record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Record {
    pub id: u64,
    /// The account's key.
    pub key: String,
    pub stage: u32,
    /// The mark of the Account, or 0 where the record names none.
    pub account: u64,
    pub people: BTreeSet<String>,
}

/// What an Account object says of itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Marks {
    pub id: u64,
    pub mark: Option<u64>,
    pub untidied: Option<u64>,
}

impl Record {
    /// Whether it is of the account that has its address, if any has:
    /// `here` is every Account with the address.
    pub(crate) fn may_erase(&self, here: &[Marks]) -> bool {
        self.stage == ERASING && here.iter().all(|a| a.mark == Some(self.account))
    }

    /// Whether what the window keeps for the address is still what the
    /// account removed left.
    pub(crate) fn may_tidy(&self, here: &[Marks]) -> bool {
        self.stage != ERASING
            && (here.is_empty() || here.iter().any(|a| a.untidied == Some(self.account)))
    }
}

impl Store {
    /// Every removal's record, oldest first.
    pub(crate) fn removals(&self) -> StoreResult<Vec<Record>> {
        let mut found = Vec::new();
        for object in self.db.scan_type(INFO)? {
            let info = Fields::new(INFO, object);
            if let Some(key) = info.str("key")?.strip_prefix(REMOVAL) {
                found.push(Record {
                    id: info.id(),
                    key: key.to_owned(),
                    stage: info.u32("version")?,
                    account: info.opt_u64("account")?.unwrap_or(0),
                    people: info.opt_json("people")?.unwrap_or_default(),
                });
            }
        }
        found.sort_by_key(|r| r.id);
        Ok(found)
    }

    pub(crate) fn removals_of(&self, key: &str) -> StoreResult<Vec<Record>> {
        let mut found = self.removals()?;
        found.retain(|r| r.key == key);
        Ok(found)
    }

    /// What each Account object says of itself, by its key. More than one
    /// has a key if one that was deleted has come back.
    pub(crate) fn marks(&self) -> StoreResult<HashMap<String, Vec<Marks>>> {
        let mut found: HashMap<String, Vec<Marks>> = HashMap::new();
        let fields = ["key", "mark", "untidied"];
        for object in self.db.scan_type_projected(ACCOUNT, &fields)? {
            let account = Fields::new(ACCOUNT, object);
            found.entry(account.str("key")?).or_default().push(Marks {
                id: account.id(),
                mark: account.opt_u64("mark")?,
                untidied: account.opt_u64("untidied")?,
            });
        }
        Ok(found)
    }

    pub(crate) fn marks_of(&self, key: &str) -> StoreResult<Vec<Marks>> {
        Ok(self.marks()?.remove(key).unwrap_or_default())
    }

    /// Drop the records that are of no account here any more and say what
    /// to delete of one that is.
    pub(crate) fn drop_stale_removals(&self) -> StoreResult<()> {
        let marks = self.marks()?;
        for record in self.removals()? {
            let here = marks.get(&record.key).map_or(&[][..], Vec::as_slice);
            if !record.may_erase(here) && !record.may_tidy(here) {
                tracing::warn!("a removal that is not of the account here now is not carried on");
                self.erase_object(INFO, record.id, |_| true)?;
            }
        }
        Ok(())
    }

    /// Record a removal of the account with the mark `account`, or how far
    /// it has got.
    pub(crate) fn put_removal(&self, key: &str, stage: u32, account: u64) -> StoreResult<()> {
        let fields = FieldsBuilder::new()
            .str("key", record_of(key))
            .u32("version", stage)
            .u64("account", account);
        match self.removals_of(key)?.first() {
            Some(record) => self.db_update(INFO, record.id, fields.build()),
            None => self.db_create(INFO, fields.build()).map(drop),
        }
    }

    /// Add to the people a removal's record names.
    pub(crate) fn put_removed_people(
        &self,
        key: &str,
        people: impl IntoIterator<Item = String>,
    ) -> StoreResult<()> {
        let Some(mut record) = self.removals_of(key)?.into_iter().next() else {
            return Ok(());
        };
        record.people.extend(people);
        let fields = FieldsBuilder::new().json("people", &record.people);
        self.db_update(INFO, record.id, fields.build())
    }

    /// The ids and versions of the StoreInfo objects named `key`: looked
    /// for among them all, as a key that another starts with can be missed
    /// after a reopen (rhypedb#27), and one address often starts another.
    pub(crate) fn infos(&self, key: &str) -> StoreResult<Vec<(u64, u32)>> {
        let mut found = Vec::new();
        for object in self.db.scan_type_projected(INFO, &["key", "version"])? {
            let info = Fields::new(INFO, object);
            if info.str("key")? == key {
                found.push((info.id(), info.u32("version")?));
            }
        }
        Ok(found)
    }

    pub(crate) fn info(&self, key: &str) -> StoreResult<Option<u32>> {
        Ok(self.infos(key)?.first().map(|(_, version)| *version))
    }

    pub(crate) fn put_info(&self, key: &str, version: u32) -> StoreResult<()> {
        let fields = FieldsBuilder::new().str("key", key).u32("version", version);
        match self.infos(key)?.first() {
            Some((id, _)) => self.db_update(INFO, *id, fields.build()),
            None => self.db_create(INFO, fields.build()).map(drop),
        }
    }

    pub(crate) fn remove_info(&self, key: &str) -> StoreResult<()> {
        for (id, _) in self.infos(key)? {
            self.erase_object(INFO, id, |_| true)?;
        }
        Ok(())
    }
}
