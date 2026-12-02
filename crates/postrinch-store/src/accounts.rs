use postrinch_model::{Account, AccountState, EmailAddress, ImapSettings, Provider};

use crate::codec::{Fields, FieldsBuilder};
use crate::removal_record::a_mark;
use crate::{Store, StoreError, StoreResult};

const TYPE: &str = "Account";

fn provider_name(provider: Provider) -> &'static str {
    match provider {
        Provider::Google => "google",
        Provider::Imap => "imap",
    }
}

fn decode(fields: &Fields) -> StoreResult<Account> {
    let address = fields.str("address")?;
    let address =
        EmailAddress::parse(&address).map_err(|e| StoreError::corrupt(TYPE, fields.id(), e))?;
    let provider = match fields.str("provider")?.as_str() {
        "google" => Provider::Google,
        "imap" => Provider::Imap,
        other => {
            return Err(StoreError::corrupt(
                TYPE,
                fields.id(),
                format!("unknown provider {other:?}"),
            ));
        }
    };
    Ok(Account {
        address,
        display_name: fields.opt_str("display_name")?,
        provider,
        state: fields.json("state")?,
        imap: fields.opt_json("imap")?,
    })
}

impl Store {
    /// Add an account, or replace what is stored about it. Its labels,
    /// messages and sync position are kept.
    pub fn put_account(&self, account: &Account) -> StoreResult<()> {
        self.clear_leftovers_of(&account.address.key())?;
        let _held = self.account_lock.lock().unwrap_or_else(|e| e.into_inner());
        self.write_account(account)
    }

    /// Reads the account as it is now (none when it is not here), and
    /// stores what `change` makes of it, with no other change to the
    /// account in between: what sending learned about an IMAP account's
    /// settings meanwhile ([`Store::server_files_sent`]) is read, never
    /// overwritten. `change` must not write accounts. Returns what was
    /// stored.
    pub fn change_account(
        &self,
        address: &EmailAddress,
        change: impl FnOnce(Option<Account>) -> Account,
    ) -> StoreResult<Account> {
        self.clear_leftovers_of(&address.key())?;
        let _held = self.account_lock.lock().unwrap_or_else(|e| e.into_inner());
        let account = change(self.account(address)?);
        self.write_account(&account)?;
        Ok(account)
    }

    /// Changes the account only if it is here, with no other change to it
    /// in between, as [`Store::change_account`]: none when it is not here,
    /// and nothing is written. `change` must not write accounts. Returns
    /// what was stored.
    pub fn update_account(
        &self,
        address: &EmailAddress,
        change: impl FnOnce(&mut Account),
    ) -> StoreResult<Option<Account>> {
        let _held = self.account_lock.lock().unwrap_or_else(|e| e.into_inner());
        let Some(mut account) = self.account(address)? else {
            return Ok(None);
        };
        change(&mut account);
        self.write_account(&account)?;
        Ok(Some(account))
    }

    /// [`Store::put_account`], the account lock held by the caller, who
    /// has cleared what a new one would find left of it.
    fn write_account(&self, account: &Account) -> StoreResult<()> {
        let key = account.address.key();
        if self.here().erasing(&key) {
            return Err(StoreError::BeingRemoved(account.address.clone()));
        }
        let fields = || {
            FieldsBuilder::new()
                .str("key", key.clone())
                .str("address", account.address.to_string())
                .opt_str("display_name", account.display_name.clone())
                .str("provider", provider_name(account.provider))
                .json("state", &account.state)
                .opt_json("imap", account.imap.as_ref())
        };
        let new = if self.here().has(&key) {
            fields()
        } else {
            self.leftovers_to_tidy(&key)?;
            let mut before = self.removals_of(&key)?.into_iter();
            let untidied = before.find(|r| r.may_tidy(&[])).map(|r| r.account);
            let new = fields().u64("mark", a_mark());
            match untidied {
                Some(account) => new.u64("untidied", account),
                None => new,
            }
        };
        self.upsert(TYPE, "key", &key, new.build(), fields().build())?;
        self.here_mut().added(&key);
        Ok(())
    }

    /// The account, unless it is not here or being removed.
    pub fn account(&self, address: &EmailAddress) -> StoreResult<Option<Account>> {
        if !self.is_here(address) {
            return Ok(None);
        }
        self.find(TYPE, "key", &address.key())?
            .as_ref()
            .map(decode)
            .transpose()
    }

    /// Every account, in the order they were added, but those being removed.
    pub fn accounts(&self) -> StoreResult<Vec<Account>> {
        let mut objects = self.db.scan_type(TYPE)?;
        objects.sort_by_key(|o| o.id);
        let mut accounts: Vec<Account> = Vec::new();
        for object in objects {
            let (id, account) = (object.id, decode(&Fields::new(TYPE, object))?);
            if !self.is_here(&account.address) {
                continue;
            }
            let key = account.address.key();
            let Some(i) = accounts.iter().position(|a| a.address.key() == key) else {
                accounts.push(account);
                continue;
            };
            // One deleted that has come back (removal_record.rs): the one
            // its key finds is the account.
            if self.find(TYPE, "key", &key)?.is_some_and(|f| f.id() == id) {
                accounts[i] = account;
            }
        }
        Ok(accounts)
    }

    pub fn set_account_state(
        &self,
        address: &EmailAddress,
        state: &AccountState,
    ) -> StoreResult<()> {
        let id = self.account_id(address)?;
        self.db_update(TYPE, id, FieldsBuilder::new().json("state", state).build())?;
        Ok(())
    }

    /// Replace an IMAP account's settings, and nothing else about it.
    /// Sending changes one of them by itself with
    /// [`Store::sent_copy_filed`] and [`Store::server_files_sent`].
    pub fn set_imap_settings(
        &self,
        address: &EmailAddress,
        settings: &ImapSettings,
    ) -> StoreResult<()> {
        let _held = self.account_lock.lock().unwrap_or_else(|e| e.into_inner());
        let id = self.account_id(address)?;
        let fields = FieldsBuilder::new().json("imap", settings).build();
        self.db_update(TYPE, id, fields)?;
        Ok(())
    }

    /// Where the provider's incremental sync last got to, if it has run.
    pub fn sync_cursor(&self, address: &EmailAddress) -> StoreResult<Option<String>> {
        let id = self.account_id(address)?;
        self.get(TYPE, id)?.opt_str("sync_cursor")
    }

    /// Record the sync position. Call only once everything the provider
    /// reported before it is stored: a crash then repeats work, never skips
    /// it.
    pub fn set_sync_cursor(&self, address: &EmailAddress, cursor: Option<&str>) -> StoreResult<()> {
        let id = self.account_id(address)?;
        let fields = FieldsBuilder::new().opt_str("sync_cursor", cursor).build();
        self.db_update(TYPE, id, fields)?;
        Ok(())
    }

    /// Reads the sync position, changes it with `change` and writes back
    /// what it returns, with no other `update_sync_cursor` of any account
    /// in between: callers that change different parts of one cursor from
    /// different connections lose none of each other's changes. `change`
    /// may use the store, but not this method. Nothing is written when it
    /// fails.
    pub fn update_sync_cursor<T, E: From<StoreError>>(
        &self,
        address: &EmailAddress,
        change: impl FnOnce(Option<String>) -> Result<(Option<String>, T), E>,
    ) -> Result<T, E> {
        let _held = self.cursor_lock.lock().unwrap_or_else(|e| e.into_inner());
        let (cursor, out) = change(self.sync_cursor(address)?)?;
        self.set_sync_cursor(address, cursor.as_deref())?;
        Ok(out)
    }

    /// Forget an account's mail but keep the account, its labels and its
    /// sign-in: every thread and message goes and the sync cursor (an IMAP
    /// account's position in each folder, and the copies it knew) is
    /// cleared, so the next sync rebuilds the local copy from the provider.
    /// Returns how many messages were removed. Raw messages stay in the
    /// blob store until [`Store::collect_garbage`].
    pub fn clear_mail(&self, address: &EmailAddress) -> StoreResult<usize> {
        let id = self.account_id(address)?;
        // Clear the cursor first: if this is interrupted, the next sync is a
        // full one, which removes or refetches whatever is left.
        self.set_sync_cursor(address, None)?;
        // An IMAP account's positions are per folder: they go the same way,
        // first, and so do the copies they knew.
        self.reset_imap_folders(address)?;
        // Those there to read: one still being written was not yet mail
        // (written.rs).
        let messages = self.written_message_ids(address)?.len();
        // A thread's messages are deleted with it (Message.thread cascades).
        for thread in self.links(TYPE, id, "threads")? {
            self.db_delete("Thread", thread)?;
        }
        Ok(messages)
    }

    pub(crate) fn account_id(&self, address: &EmailAddress) -> StoreResult<u64> {
        self.may_write(&self.here(), Some(&address.key()))?;
        self.find(TYPE, "key", &address.key())?
            .map(|f| f.id())
            .ok_or_else(|| StoreError::UnknownAccount(address.clone()))
    }
}

#[cfg(test)]
mod tests {
    use postrinch_model::SignInReason;

    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        (dir, store)
    }

    #[test]
    fn changing_an_account_reads_it_as_it_is_now() {
        let (_dir, store) = store();
        let address = EmailAddress::parse("ada@example.org").unwrap();
        let added = store
            .change_account(&address, |before| {
                assert_eq!(before, None);
                Account::new(address.clone(), Provider::Imap)
            })
            .unwrap();
        assert_eq!(store.account(&address).unwrap(), Some(added.clone()));

        let changed = store
            .change_account(&address, |before| {
                let mut account = before.unwrap();
                account.display_name = Some("Ada".into());
                account
            })
            .unwrap();
        assert_eq!(changed.display_name.as_deref(), Some("Ada"));
        assert_eq!(store.account(&address).unwrap(), Some(changed));
    }

    #[test]
    fn updating_changes_only_an_account_that_is_here() {
        let (_dir, store) = store();
        let address = EmailAddress::parse("ada@example.org").unwrap();
        let missing = store
            .update_account(&address, |_| panic!("there is no account to change"))
            .unwrap();
        assert_eq!(missing, None);
        assert_eq!(store.account(&address).unwrap(), None, "nothing written");

        let mut account = Account::new(address.clone(), Provider::Imap);
        account.needs_sign_in(SignInReason::NoCredential);
        store.put_account(&account).unwrap();
        let changed = store
            .update_account(&address, Account::signed_in)
            .unwrap()
            .unwrap();
        assert!(changed.is_active());
        assert_eq!(store.account(&address).unwrap(), Some(changed));
    }

    #[test]
    fn put_get_and_update() {
        let (_dir, store) = store();
        let address = EmailAddress::parse("Ada@Example.org").unwrap();
        let mut account = Account::new(address.clone(), Provider::Google);
        store.put_account(&account).unwrap();

        account.display_name = Some("Ada".into());
        account.needs_sign_in(SignInReason::NoCredential);
        store.put_account(&account).unwrap();

        let lookup = EmailAddress::parse("ada@example.org").unwrap();
        assert_eq!(store.account(&lookup).unwrap(), Some(account.clone()));
        assert_eq!(store.accounts().unwrap(), vec![account]);
    }

    #[test]
    fn sync_cursor_round_trip() {
        let (_dir, store) = store();
        let address = EmailAddress::parse("ada@example.org").unwrap();
        store
            .put_account(&Account::new(address.clone(), Provider::Google))
            .unwrap();
        assert_eq!(store.sync_cursor(&address).unwrap(), None);
        store.set_sync_cursor(&address, Some("12345")).unwrap();
        assert_eq!(
            store.sync_cursor(&address).unwrap().as_deref(),
            Some("12345")
        );
    }

    #[test]
    fn sync_cursor_updates_lose_nothing_to_each_other() {
        let (_dir, store) = store();
        let address = EmailAddress::parse("ada@example.org").unwrap();
        store
            .put_account(&Account::new(address.clone(), Provider::Imap))
            .unwrap();
        let count = |store: &Store, address: &EmailAddress| {
            for _ in 0..200 {
                store
                    .update_sync_cursor(address, |raw| {
                        let n: u32 = raw.map_or(0, |r| r.parse().unwrap());
                        Ok::<_, StoreError>((Some((n + 1).to_string()), ()))
                    })
                    .unwrap();
            }
        };
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| count(&store, &address));
            }
        });
        assert_eq!(store.sync_cursor(&address).unwrap().as_deref(), Some("800"));
    }

    #[test]
    fn imap_settings_change_alone() {
        use postrinch_model::{FolderRoles, Security, Server, SignInMethod};

        let (_dir, store) = store();
        let address = EmailAddress::parse("ada@example.org").unwrap();
        let server = |host: &str, port| Server {
            host: host.into(),
            port,
            security: Security::Tls,
            username: "ada".into(),
        };
        let mut settings = ImapSettings {
            imap: server("imap.example.org", 993),
            smtp: server("smtp.example.org", 465),
            sign_in: SignInMethod::Password,
            roles: FolderRoles::default(),
            server_files_sent: true,
            server_files_sent_chosen: false,
        };
        let mut account = Account::new(address.clone(), Provider::Imap);
        account.display_name = Some("Ada".into());
        account.imap = Some(settings.clone());
        store.put_account(&account).unwrap();
        store.set_sync_cursor(&address, Some("7")).unwrap();

        settings.server_files_sent = false;
        store.set_imap_settings(&address, &settings).unwrap();
        account.imap = Some(settings);
        assert_eq!(store.account(&address).unwrap(), Some(account));
        assert_eq!(store.sync_cursor(&address).unwrap().as_deref(), Some("7"));
    }

    #[test]
    fn unknown_account_is_an_error() {
        let (_dir, store) = store();
        let address = EmailAddress::parse("nobody@example.org").unwrap();
        assert!(matches!(
            store.sync_cursor(&address),
            Err(StoreError::UnknownAccount(_))
        ));
        assert_eq!(store.account(&address).unwrap(), None);
    }
}
