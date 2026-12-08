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

use std::collections::{BTreeSet, HashSet};
use std::time::Duration;

use postrinch_model::{EmailAddress, MessageHeaders, SavedView};
use rhypedb_engine::EngineError;

use crate::codec::{Fields, FieldsBuilder};
use crate::gate::{self, OWNED};
use crate::messages::{CONTENT, THREAD, TYPE as MESSAGE};
use crate::people::TYPE as PERSON;
use crate::removal_record::{
    AGENTS_TO_TIDY, COLLECT, ERASING, INFO, SHED, TO_TIDY, a_mark, person_mark,
};
use crate::{Store, StoreError, StoreResult};

const ACCOUNT: &str = "Account";

/// A removal whose traces outside the store are still to be cleared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    /// The account's [`EmailAddress::key`].
    pub key: String,
    /// The [`crate::person_mark`] of everyone its mail alone was from or to.
    pub people: BTreeSet<String>,
    /// Whether the settings are cleared, and only agents are left
    /// ([`Store::removal_settings_tidied`]).
    pub settings_cleared: bool,
    /// Which Account it was.
    account: u64,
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
        self.put_removal(&key, ERASING, self.mark(&key)?)?;
        {
            let _gate = self.gate.write().unwrap_or_else(|e| e.into_inner());
            self.here_mut().removal_begun(&key);
        }
        // A message being stored refers to people and a raw file made just
        // before it: wait for those under way, so none of that comes after
        // what nothing refers to is looked for.
        drop(self.referring.write().unwrap_or_else(|e| e.into_inner()));
        Ok(())
    }

    /// The mark of the account that has the key, given one if it has none
    /// or another with its key has come back (removal_record.rs).
    fn mark(&self, key: &str) -> StoreResult<u64> {
        let accounts = self.marks_of(key)?;
        if let [one] = accounts[..]
            && let Some(mark) = one.mark
        {
            return Ok(mark);
        }
        let mark = a_mark();
        for account in accounts {
            let fields = FieldsBuilder::new().u64("mark", mark);
            self.db_update(ACCOUNT, account.id, fields.build())?;
        }
        Ok(mark)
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
        for record in self.removals()? {
            // Only if it was believed when the store opened.
            if record.stage == ERASING && self.here().erasing(&record.key) {
                self.erase(&record.key)?;
                finished += 1;
            }
        }
        // What a removal meanwhile asks for is not taken for done here.
        let _erase = self.erase_lock.lock().unwrap_or_else(|e| e.into_inner());
        if self.info(COLLECT)?.is_some() {
            self.collect_after_removal()?;
        }
        self.shed()?;
        Ok(finished)
    }

    /// The removals whose traces outside the store are still to be
    /// cleared. The account may have been added again since.
    pub fn removed_accounts(&self) -> StoreResult<Vec<Removed>> {
        let marks = self.marks()?;
        let mut records = self.removals()?;
        records.retain(|r| r.may_tidy(marks.get(&r.key).map_or(&[], Vec::as_slice)));
        Ok(records
            .into_iter()
            .map(|record| Removed {
                key: record.key,
                people: record.people,
                settings_cleared: record.stage == AGENTS_TO_TIDY,
                account: record.account,
            })
            .collect())
    }

    /// A number for the account as it was added this time: removed and
    /// added again, it has another.
    pub fn added_mark(&self, address: &EmailAddress) -> StoreResult<u64> {
        // One added by a version that kept none has 0.
        match self.find(ACCOUNT, "key", &address.key())? {
            Some(account) => Ok(account.opt_u64("mark")?.unwrap_or(0)),
            None => Ok(0),
        }
    }

    /// The settings are cleared of what they said of a removed account:
    /// what they say of one added again is its own.
    pub fn removal_settings_tidied(&self, removed: &Removed) -> StoreResult<()> {
        let _erase = self.erase_lock.lock().unwrap_or_else(|e| e.into_inner());
        for record in self.removals_of(&removed.key)? {
            if record.stage == TO_TIDY && record.account == removed.account {
                let stage = FieldsBuilder::new().u32("version", AGENTS_TO_TIDY);
                self.db_update(INFO, record.id, stage.build())?;
            }
        }
        Ok(())
    }

    /// What was kept outside the store for a removed account is cleared:
    /// the store forgets that removal. A later one of the same account is
    /// still to be cleared up after.
    pub fn removal_tidied(&self, removed: &Removed) -> StoreResult<()> {
        let _erase = self.erase_lock.lock().unwrap_or_else(|e| e.into_inner());
        {
            let _account = self.account_lock.lock().unwrap_or_else(|e| e.into_inner());
            for account in self.marks_of(&removed.key)? {
                if account.untidied == Some(removed.account) {
                    let tidied = FieldsBuilder::new().null("untidied");
                    self.db_update(ACCOUNT, account.id, tidied.build())?;
                }
            }
        }
        for record in self.removals_of(&removed.key)? {
            if record.stage != ERASING && record.account == removed.account {
                // The record names the account, so it goes from the files.
                self.put_info(SHED, 1)?;
                self.erase_object(INFO, record.id, |_| true)?;
            }
        }
        self.shed()
    }

    /// Read which accounts are here, as the store opens.
    pub(crate) fn read_accounts_here(&self) -> StoreResult<()> {
        let marks = self.marks()?;
        let erasing = self.removals()?;
        let mut here = self.here_mut();
        for key in marks.keys() {
            here.added(key);
        }
        for record in erasing {
            let accounts = marks.get(&record.key).map_or(&[][..], Vec::as_slice);
            if record.may_erase(accounts) {
                here.removal_begun(&record.key);
            }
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
        // Before the lock, which is held long by one at work: adding any
        // account comes here.
        if !self.here().erasing(key) {
            return Ok(0);
        }
        let _erase = self.erase_lock.lock().unwrap_or_else(|e| e.into_inner());
        if !self.here().erasing(key) {
            return Ok(0);
        }
        let records = self.removals_of(key)?;
        let Some(account) = records.first().map(|r| r.account) else {
            return Ok(0);
        };
        // Files with nothing in common: what is deleted below is in older
        // ones than its deletion, so writing them anew drops both.
        self.db.storage().flush().map_err(EngineError::from)?;
        let only_its = self.forget_names(key)?;
        self.put_removed_people(key, only_its)?;
        self.forget_outbox(key)?;
        self.forget_in_views(|a| a.key() == key)?;
        // Threads one at a time, each with its messages, then the rest: in
        // one write with the account they would hold every other writer up.
        self.erase_owned(THREAD, "key", key)?;
        for (type_name, field) in OWNED {
            self.erase_owned(type_name, field, key)?;
        }
        self.erase_owned(ACCOUNT, "key", key)?;
        self.remove_unused_people()?;
        // What the account wrote no longer counts for whom it wrote to
        // (people_written.rs); a stop before this does it again.
        self.recount_written()?;
        let files = self.collect_after_removal()?;
        self.forget_counts(key);
        self.put_info(SHED, 1)?;
        {
            let _account = self.account_lock.lock().unwrap_or_else(|e| e.into_inner());
            self.put_removal(key, TO_TIDY, account)?;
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
    /// so it is known which people it named. Returns the [`person_mark`] of
    /// everyone no other mail is from or to.
    fn forget_names(&self, key: &str) -> StoreResult<Vec<String>> {
        let mut going = HashSet::new();
        for object in self.db.scan_type_projected(MESSAGE, &["key"])? {
            let fields = Fields::new(MESSAGE, object);
            if gate::account_in(&fields.str("key")?) == key {
                going.insert(fields.id());
            }
        }
        let mut only_its = Vec::new();
        for object in self.db.scan_type_projected(PERSON, &["address", "name"])? {
            let person = Fields::new(PERSON, object);
            let mut mail = self.links(PERSON, person.id(), "sent")?;
            mail.extend(self.links(PERSON, person.id(), "received")?);
            let (theirs, others): (Vec<u64>, Vec<u64>) =
                mail.into_iter().partition(|id| going.contains(id));
            if theirs.is_empty() {
                continue;
            }
            let address = person.str("address")?;
            if others.is_empty() {
                only_its.push(person_mark(&address));
                continue;
            }
            let Some(name) = person.opt_str("name")? else {
                continue;
            };
            let given = self.name_given(&address, &name, others)?;
            if given.as_ref() != Some(&name) {
                let update = match given {
                    Some(given) => FieldsBuilder::new().str("name", given),
                    None => FieldsBuilder::new().null("name"),
                };
                self.db_update(PERSON, person.id(), update.build())?;
            }
        }
        Ok(only_its)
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
    pub(crate) fn shed(&self) -> StoreResult<()> {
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
            self.let_others_write();
        }
        Ok(())
    }

    /// Between deletions: let the writers that waited for one go first.
    pub(crate) fn let_others_write(&self) {
        std::thread::sleep(Duration::from_millis(1));
    }

    /// Take accounts out of the views that name them; a view left with none
    /// goes, as a view of no account is one of every account.
    pub(crate) fn forget_in_views(&self, gone: impl Fn(&EmailAddress) -> bool) -> StoreResult<()> {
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
    pub(crate) fn remove_unused_people(&self) -> StoreResult<()> {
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
            let held = self.referring.write().unwrap_or_else(|e| e.into_inner());
            if self.is_unused(id)? {
                self.erase_object(PERSON, id, |_| true)?;
            }
            drop(held);
            self.let_others_write();
        }
        Ok(())
    }

    fn is_unused(&self, person: u64) -> StoreResult<bool> {
        Ok(self.links(PERSON, person, "sent")?.is_empty()
            && self.links(PERSON, person, "received")?.is_empty())
    }

    /// Delete the files nothing refers to, but those a message being
    /// written may hold, which are noted for the next start.
    pub(crate) fn collect_after_removal(&self) -> StoreResult<usize> {
        let (files, held) = self.collect_unused()?;
        if held {
            self.put_info(COLLECT, 1)?;
        } else {
            self.remove_info(COLLECT)?;
        }
        Ok(files)
    }

    /// The ids of a type's objects whose account `wanted` takes, with that
    /// account's key.
    pub(crate) fn owned(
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
}

#[cfg(test)]
#[path = "removal_tests.rs"]
mod tests;
