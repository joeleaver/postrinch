//! Removing a mail account with everything the store keeps for it.
//!
//! A removal is recorded before anything goes (a StoreInfo object named
//! for the account), and from then on the account is gone to everyone
//! else: no list has it and nothing more is written for it (gate.rs). The
//! record stays until everything is deleted, so a removal that stops half
//! way, by a crash or a full disk, is carried on by
//! [`Store::finish_removals`] at the next start, or by removing or adding
//! the account again. It is then kept on as a note of what the window
//! keeps outside the store for the account, until the window has cleared
//! that too ([`Store::removed_accounts`]).
//!
//! What belongs to the account goes ([`crate::gate::OWNED`] lists the
//! types). What accounts share goes unless another still uses it: a person
//! some other account's mail is from or to, a file another draft or
//! message holds. Views are the person's: they lose the account, and one
//! that was of no other account goes.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use postrinch_model::{EmailAddress, MessageHeaders, SavedView};
use rhypedb_engine::EngineError;

use crate::codec::{Fields, FieldsBuilder};
use crate::gate::{self, Here, OWNED};
use crate::messages::{CONTENT, THREAD, TYPE as MESSAGE};
use crate::people::TYPE as PERSON;
use crate::{Store, StoreError, StoreResult};

const ACCOUNT: &str = "Account";
const INFO: &str = "StoreInfo";
/// A removal's record is named this and then the account's key.
const REMOVAL: &str = "removal\u{1f}";
/// `version` of a removal's record: its data is being deleted.
const ERASING: u32 = 1;
/// `version` of a removal's record: the store has nothing left of it, and
/// what the window keeps for it is to be cleared.
const TO_TIDY: u32 = 2;
/// Set when a removal left files in the blob store that a message being
/// written may still hold: they are collected at the next start.
const COLLECT: &str = "collect";
/// Set when data was deleted that the database's files still hold: they
/// are written anew without it, at the next start if not at once.
const SHED: &str = "shed";
/// Where clearing up after removals by versions that kept no record has
/// got to, which left much behind.
const LEFTOVERS: &str = "leftovers";
/// `version` of [`LEFTOVERS`]: the store is clear, the window's part is
/// left.
const LEFTOVERS_TO_TIDY: u32 = 1;
/// `version` of [`LEFTOVERS`]: nothing is left to clear.
const LEFTOVERS_CLEARED: u32 = 2;

fn record_of(key: &str) -> String {
    format!("{REMOVAL}{key}")
}

impl Store {
    /// Remove an account with everything the store keeps for it, as this
    /// module says. Returns how many files went from the blob store.
    pub fn remove_account(&self, address: &EmailAddress) -> StoreResult<usize> {
        self.begin_removal(address)?;
        self.finish_removal(address)
    }

    /// Record that the account is being removed: it is gone to everyone
    /// from now, and nothing more is written for it.
    /// [`Store::finish_removal`] deletes what there is. Beginning a removal
    /// that has begun does nothing.
    pub fn begin_removal(&self, address: &EmailAddress) -> StoreResult<()> {
        let key = address.key();
        let _account = self.account_lock.lock().unwrap_or_else(|e| e.into_inner());
        if self.here().erasing(&key) {
            return Ok(());
        }
        if !self.here().has(&key) {
            return Err(StoreError::UnknownAccount(address.clone()));
        }
        self.put_info(&record_of(&key), ERASING)?;
        self.here_mut().removal_begun(&key);
        // A message being stored refers to people and a raw file made just
        // before it: wait for those under way, so none of that comes after
        // what nothing refers to is looked for.
        drop(self.referring.write().unwrap_or_else(|e| e.into_inner()));
        Ok(())
    }

    /// Delete what the store keeps for an account whose removal has begun.
    /// Does nothing for one whose removal has not, or is over. Returns how
    /// many files went from the blob store.
    pub fn finish_removal(&self, address: &EmailAddress) -> StoreResult<usize> {
        self.erase(&address.key())
    }

    /// Whether the account's removal has begun and is not over.
    pub fn being_removed(&self, address: &EmailAddress) -> bool {
        self.here().erasing(&address.key())
    }

    /// Carry on every removal that stopped half way, and collect the files
    /// the last ones had to leave. Returns how many removals it finished.
    /// Takes a while when there are any: run it off the window's thread.
    pub fn finish_removals(&self) -> StoreResult<usize> {
        let mut finished = 0;
        for key in self.removals(ERASING)? {
            self.erase(&key)?;
            finished += 1;
        }
        if self.info(COLLECT)?.is_some() {
            let _erase = self.erase_lock.lock().unwrap_or_else(|e| e.into_inner());
            self.collect_after_removal()?;
        }
        self.shed()?;
        Ok(finished)
    }

    /// The accounts removed whose traces outside the store are still to be
    /// cleared, by [`EmailAddress::key`].
    pub fn removed_accounts(&self) -> StoreResult<Vec<String>> {
        self.removals(TO_TIDY)
    }

    /// What was kept outside the store for a removed account is cleared:
    /// the store forgets there was one.
    pub fn removal_tidied(&self, key: &str) -> StoreResult<()> {
        let _erase = self.erase_lock.lock().unwrap_or_else(|e| e.into_inner());
        match self.info(&record_of(key))? {
            Some(TO_TIDY) => {
                // The record names the account, so it goes from the files.
                self.put_info(SHED, 1)?;
                self.remove_info(&record_of(key))?;
                self.shed()
            }
            _ => Ok(()),
        }
    }

    /// Delete what removals by earlier versions left in the store: what
    /// belongs to an account that is not here, people no mail refers to,
    /// views' accounts that are not here, and files nothing refers to. Once
    /// per store. Returns whether the window's own part is still to be
    /// done ([`Store::leftovers_tidied`]).
    pub fn clear_leftovers(&self) -> StoreResult<bool> {
        let _erase = self.erase_lock.lock().unwrap_or_else(|e| e.into_inner());
        match self.info(LEFTOVERS)? {
            Some(LEFTOVERS_TO_TIDY) => return Ok(true),
            Some(_) => return Ok(false),
            None => {}
        }
        let absent = |here: &Here, key: &str| !here.has(key) && !here.erasing(key);
        for (type_name, field) in OWNED {
            for (id, owner) in self.owned(type_name, field, |_| true)? {
                if absent(&self.here(), &owner) {
                    // Asked again as it goes: an account added meanwhile
                    // takes over what it finds.
                    self.erase_object(type_name, id, |here| absent(here, &owner))?;
                }
            }
        }
        self.forget_in_views(|a| !self.is_here(a))?;
        self.remove_unused_people()?;
        self.collect_after_removal()?;
        self.put_info(SHED, 1)?;
        self.put_info(LEFTOVERS, LEFTOVERS_TO_TIDY)?;
        self.shed()?;
        Ok(true)
    }

    /// The window has cleared what earlier versions' removals left outside
    /// the store.
    pub fn leftovers_tidied(&self) -> StoreResult<()> {
        self.put_info(LEFTOVERS, LEFTOVERS_CLEARED)
    }

    /// A store just made: no earlier version has removed anything from it.
    pub(crate) fn has_no_leftovers(&self) -> StoreResult<()> {
        self.put_info(LEFTOVERS, LEFTOVERS_CLEARED)
    }

    /// Read which accounts are here, as the store opens.
    pub(crate) fn read_accounts_here(&self) -> StoreResult<()> {
        let erasing = self.removals(ERASING)?;
        let mut here = self.here_mut();
        for object in self.db.scan_type_projected(ACCOUNT, &["key"])? {
            here.added(&Fields::new(ACCOUNT, object).str("key")?);
        }
        for key in erasing {
            here.removal_begun(&key);
        }
        Ok(())
    }

    /// Everyone mail here is from or to, by [`EmailAddress::key`].
    pub fn known_people(&self) -> StoreResult<HashSet<String>> {
        self.db
            .scan_type_projected(PERSON, &["address"])?
            .into_iter()
            .map(|o| Fields::new(PERSON, o).str("address"))
            .collect()
    }

    fn erase(&self, key: &str) -> StoreResult<usize> {
        let _erase = self.erase_lock.lock().unwrap_or_else(|e| e.into_inner());
        if !self.here().erasing(key) {
            return Ok(0);
        }
        // Files with nothing in common: what is deleted below is in older
        // ones than its deletion, so writing them anew drops both.
        self.db.storage().flush().map_err(EngineError::from)?;
        self.forget_names(key)?;
        self.forget_outbox(key)?;
        self.forget_in_views(|a| a.key() == key)?;
        // Threads one at a time, each with its messages: in one write with
        // the account they would hold every other writer up.
        self.erase_owned(THREAD, "key", key)?;
        // The account, with whatever else is related to it.
        self.erase_owned(ACCOUNT, "key", key)?;
        for (type_name, field) in OWNED {
            self.erase_owned(type_name, field, key)?;
        }
        self.remove_unused_people()?;
        let files = self.collect_after_removal()?;
        self.forget_counts(key);
        self.put_info(SHED, 1)?;
        {
            let _account = self.account_lock.lock().unwrap_or_else(|e| e.into_inner());
            self.put_info(&record_of(key), TO_TIDY)?;
            self.here_mut().removal_over(key);
        }
        // The account is gone either way; what could not be done now is at
        // the next start.
        if let Err(e) = self.shed() {
            tracing::warn!("could not rewrite the database after a removal: {e}");
        }
        Ok(files)
    }

    /// Where another account's mail names someone too, their name becomes
    /// one that mail gives them, if it gives any: what stays is only what
    /// the mail that stays says. While the account's mail is still here,
    /// so it is known which people it named.
    fn forget_names(&self, key: &str) -> StoreResult<()> {
        let mut going = HashSet::new();
        for object in self.db.scan_type_projected(MESSAGE, &["key"])? {
            let fields = Fields::new(MESSAGE, object);
            if gate::account_in(&fields.str("key")?) == key {
                going.insert(fields.id());
            }
        }
        for object in self.db.scan_type_projected(PERSON, &["address", "name"])? {
            let person = Fields::new(PERSON, object);
            let Some(name) = person.opt_str("name")? else {
                continue;
            };
            let mut mail = self.links(PERSON, person.id(), "sent")?;
            mail.extend(self.links(PERSON, person.id(), "received")?);
            let (theirs, others): (Vec<u64>, Vec<u64>) =
                mail.into_iter().partition(|id| going.contains(id));
            if theirs.is_empty() || others.is_empty() {
                continue;
            }
            let address = person.str("address")?;
            let given = self.name_given(&address, &name, others)?;
            if given.as_ref() != Some(&name) {
                let update = match given {
                    Some(given) => FieldsBuilder::new().str("name", given),
                    None => FieldsBuilder::new().null("name"),
                };
                self.db_update(PERSON, person.id(), update.build())?;
            }
        }
        Ok(())
    }

    /// What the messages `mail` call `address`: `known` if any does, else
    /// the first name any gives.
    fn name_given(
        &self,
        address: &str,
        known: &str,
        mut mail: Vec<u64>,
    ) -> StoreResult<Option<String>> {
        mail.sort_unstable();
        mail.dedup();
        let mut first = None;
        for message in mail {
            let Some(content) = self.link(MESSAGE, message, "content")? else {
                continue;
            };
            let content = self.get_many_projected(CONTENT, &[content], &["headers"])?;
            let Some(content) = content.first() else {
                continue;
            };
            let headers: MessageHeaders = content.json("headers")?;
            for person in headers.participants() {
                if person.address.key() != address {
                    continue;
                }
                match &person.name {
                    Some(name) if name == known => return Ok(Some(name.clone())),
                    Some(name) if first.is_none() => first = Some(name.clone()),
                    _ => {}
                }
            }
        }
        Ok(first)
    }

    /// Write the database's files anew without what removals deleted, which
    /// they hold until then, if that has not been done since.
    fn shed(&self) -> StoreResult<()> {
        if self.info(SHED)?.is_none() {
            return Ok(());
        }
        self.db.storage().flush().map_err(EngineError::from)?;
        self.db.storage().compact().map_err(EngineError::from)?;
        self.remove_info(SHED)?;
        self.release_memory();
        Ok(())
    }

    /// Delete a removed account's objects of one type.
    pub(crate) fn erase_owned(
        &self,
        type_name: &'static str,
        field: &str,
        key: &str,
    ) -> StoreResult<()> {
        for (id, _) in self.owned(type_name, field, |owner| owner == key)? {
            self.erase_object(type_name, id, |_| true)?;
        }
        Ok(())
    }

    /// Take accounts out of the views that name them; a view left with none
    /// goes, as a view of no account is one of every account.
    fn forget_in_views(&self, gone: impl Fn(&EmailAddress) -> bool) -> StoreResult<()> {
        // No view is saved or removed between being read and written.
        let _held = self.referring.write().unwrap_or_else(|e| e.into_inner());
        for mut view in self.views()? {
            let before = view.accounts.len();
            view.accounts.retain(|a| !gone(a));
            match view.accounts.len() {
                same if same == before => {}
                0 => self.drop_view(&view.key)?,
                _ => self.write_view(&view)?,
            }
        }
        Ok(())
    }

    /// Refuses a view of accounts that are not here. The caller holds
    /// `referring`, so none of them goes before the view is stored.
    pub(crate) fn check_view(&self, view: &SavedView) -> StoreResult<()> {
        match view.accounts.iter().find(|a| !self.is_here(a)) {
            Some(gone) => Err(StoreError::UnknownAccount(gone.clone())),
            None => Ok(()),
        }
    }

    pub(crate) fn is_here(&self, account: &EmailAddress) -> bool {
        self.may_write(&self.here(), Some(&account.key())).is_ok()
    }

    /// Delete the people no mail is from or to.
    fn remove_unused_people(&self) -> StoreResult<()> {
        let mut unused = Vec::new();
        for object in self.db.scan_type_projected(PERSON, &["address"])? {
            let id = Fields::new(PERSON, object).id();
            if self.is_unused(id)? {
                unused.push(id);
            }
        }
        for id in unused {
            // Not between a message's being given its people and being
            // linked to them.
            let _held = self.referring.write().unwrap_or_else(|e| e.into_inner());
            if self.is_unused(id)? {
                self.erase_object(PERSON, id, |_| true)?;
            }
        }
        Ok(())
    }

    fn is_unused(&self, person: u64) -> StoreResult<bool> {
        Ok(self.links(PERSON, person, "sent")?.is_empty()
            && self.links(PERSON, person, "received")?.is_empty())
    }

    /// Delete the files nothing refers to, but those a message being
    /// written may hold, which are noted for the next start.
    fn collect_after_removal(&self) -> StoreResult<usize> {
        let (files, held) = self.collect(Duration::ZERO)?;
        if held {
            self.put_info(COLLECT, 1)?;
        } else {
            self.remove_info(COLLECT)?;
        }
        Ok(files)
    }

    /// The ids of a type's objects whose account `wanted` takes, with that
    /// account's key.
    fn owned(
        &self,
        type_name: &'static str,
        field: &str,
        wanted: impl Fn(&str) -> bool,
    ) -> StoreResult<Vec<(u64, String)>> {
        let mut found = Vec::new();
        for object in self.db.scan_type_projected(type_name, &[field])? {
            let fields = Fields::new(type_name, object);
            let key = fields.str(field)?;
            let owner = gate::account_in(&key);
            if wanted(owner) {
                found.push((fields.id(), owner.to_owned()));
            }
        }
        Ok(found)
    }

    /// The accounts whose removal's record says `stage`.
    fn removals(&self, stage: u32) -> StoreResult<Vec<String>> {
        let mut found = BTreeMap::new();
        for object in self.db.scan_type_projected(INFO, &["key", "version"])? {
            let info = Fields::new(INFO, object);
            if let Some(key) = info.str("key")?.strip_prefix(REMOVAL)
                && info.u32("version")? == stage
            {
                found.insert(info.id(), key.to_owned());
            }
        }
        Ok(found.into_values().collect())
    }

    /// The ids and versions of the StoreInfo objects named `key`: looked
    /// for among them all, as a key that another starts with can be missed
    /// after a reopen (rhypedb#27), and one address often starts another.
    fn infos(&self, key: &str) -> StoreResult<Vec<(u64, u32)>> {
        let mut found = Vec::new();
        for object in self.db.scan_type_projected(INFO, &["key", "version"])? {
            let info = Fields::new(INFO, object);
            if info.str("key")? == key {
                found.push((info.id(), info.u32("version")?));
            }
        }
        Ok(found)
    }

    fn info(&self, key: &str) -> StoreResult<Option<u32>> {
        Ok(self.infos(key)?.first().map(|(_, version)| *version))
    }

    fn put_info(&self, key: &str, version: u32) -> StoreResult<()> {
        let fields = FieldsBuilder::new().str("key", key).u32("version", version);
        match self.infos(key)?.first() {
            Some((id, _)) => self.db_update(INFO, *id, fields.build()),
            None => self.db_create(INFO, fields.build()).map(drop),
        }
    }

    fn remove_info(&self, key: &str) -> StoreResult<()> {
        for (id, _) in self.infos(key)? {
            self.erase_object(INFO, id, |_| true)?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "removal_tests.rs"]
mod tests;
