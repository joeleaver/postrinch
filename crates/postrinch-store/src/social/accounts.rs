//! Social accounts and providers, and removing an account with everything
//! it holds.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{KEY, RECORD, SocialAccount, SocialAccountState, SocialProvider, social_account_key};
use crate::codec::{Fields, FieldsBuilder};
use crate::{Store, StoreError, StoreResult};

pub(super) const ACCOUNT: &str = "SocialAccount";
const PROVIDER: &str = "SocialProvider";
/// The unique field of a provider.
const DOMAIN: &str = "domain";

/// A provider's record as written: what is known of it, and whether it is
/// known to send `federation_denied`.
#[derive(Serialize)]
struct ProviderRecord<'a> {
    #[serde(flatten)]
    provider: &'a SocialProvider,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    sends_federation_denied: bool,
}

/// What a provider's record says of `federation_denied`. A record that
/// says nothing is of a provider it was never received from.
#[derive(Deserialize)]
struct SendsDenied {
    #[serde(default)]
    sends_federation_denied: bool,
}

impl Store {
    /// Keep a social account, replacing what was kept for its actor.
    pub fn put_social_account(&self, account: &SocialAccount) -> StoreResult<()> {
        self.social_locked(|| self.write_social_account(account))
    }

    fn write_social_account(&self, account: &SocialAccount) -> StoreResult<()> {
        let fields = FieldsBuilder::new()
            .str("state", account.state.name())
            .json(RECORD, account);
        self.social_put(ACCOUNT, KEY, &social_account_key(&account.actor), fields)?;
        Ok(())
    }

    /// The social account of `actor`, in any spelling.
    pub fn social_account(&self, actor: &str) -> StoreResult<Option<SocialAccount>> {
        self.social_record(ACCOUNT, KEY, &social_account_key(actor))
    }

    /// Every social account, by key.
    pub fn social_accounts(&self) -> StoreResult<Vec<SocialAccount>> {
        let mut accounts = Vec::new();
        for object in self.db.scan_type_projected(ACCOUNT, &[KEY, RECORD])? {
            let fields = Fields::new(ACCOUNT, object);
            accounts.push((fields.str(KEY)?, fields.json(RECORD)?));
        }
        accounts.sort_by(|a: &(String, SocialAccount), b| a.0.cmp(&b.0));
        Ok(accounts.into_iter().map(|(_, account)| account).collect())
    }

    /// The social accounts in `state`, by key.
    pub fn social_accounts_in(&self, state: SocialAccountState) -> StoreResult<Vec<SocialAccount>> {
        let mut accounts: Vec<SocialAccount> =
            self.social_records_where(ACCOUNT, "state", state.name())?;
        accounts.sort_by_key(|a| social_account_key(&a.actor));
        Ok(accounts)
    }

    /// Change the social account of `actor` as it is now, with no other
    /// change to a social object in between. `change` must not call the
    /// store: the social lock is held while it runs. Returns it as changed, or
    /// `None` when it is not here.
    pub fn change_social_account(
        &self,
        actor: &str,
        change: impl FnOnce(&mut SocialAccount),
    ) -> StoreResult<Option<SocialAccount>> {
        self.social_locked(|| {
            let Some(mut account) = self.social_account(actor)? else {
                return Ok(None);
            };
            change(&mut account);
            self.write_social_account(&account)?;
            Ok(Some(account))
        })
    }

    /// Remove a social account and everything it holds: its outbox, drafts,
    /// notifications, media, messages, places and groups, and its places
    /// and groups from every view. Providers stay: other accounts may use
    /// them. Cached media bytes no other account's record names go from
    /// the media cache with it. Removing an account that is not here
    /// does nothing, and an interrupted removal is finished by a repeat.
    /// Stop the account's sync first: what it writes meanwhile is left
    /// until a repeat.
    pub fn remove_social_account(&self, actor: &str) -> StoreResult<()> {
        let account = social_account_key(actor);
        // Its changes first, so nothing is sent for an account half gone.
        self.remove_social_outbox(&account)?;
        self.remove_social_drafts(&account)?;
        self.remove_social_notifications(&account)?;
        self.remove_social_media_of(&account)?;
        for place in self.all_social_place_ids(&account)? {
            self.remove_social_place(&account, &place)?;
        }
        for group in self.social_groups(&account)? {
            self.remove_social_group(&account, &group.uri)?;
        }
        // Messages of places that were never kept, too.
        self.remove_social_messages_of(&account)?;
        self.forget_social_account_in_views(&account)?;
        self.social_remove(ACCOUNT, KEY, &account)?;
        Ok(())
    }

    /// Keep what is known of a provider, replacing what was kept for its
    /// domain, but for whether it is known to send `federation_denied`
    /// ([`Store::mark_sends_federation_denied`]), which stays.
    pub fn put_social_provider(&self, provider: &SocialProvider) -> StoreResult<()> {
        self.social_locked(|| {
            let sends = self.record_sends_denied(&provider.domain)?;
            self.write_social_provider(provider, sends)
        })
    }

    /// The provider at `domain` is known to send `federation_denied` (the
    /// spec's §5.7 *My groups*): it was received from it. It stays so.
    pub fn mark_sends_federation_denied(&self, domain: &str) -> StoreResult<()> {
        self.social_locked(|| {
            if self.record_sends_denied(domain)? {
                return Ok(());
            }
            let provider = readable(self.social_provider(domain))?;
            // Heard from before its documents were kept: they are still to come.
            let provider = provider.unwrap_or_else(|| SocialProvider {
                domain: domain.to_owned(),
                discovery: Value::Null,
                capabilities: Value::Null,
                clock_offset_ms: 0,
            });
            self.write_social_provider(&provider, true)
        })
    }

    /// Whether the provider at `domain` is known to send `federation_denied`.
    pub fn sends_federation_denied(&self, domain: &str) -> StoreResult<bool> {
        let kept: Option<SendsDenied> =
            self.social_record(PROVIDER, DOMAIN, &domain.to_ascii_lowercase())?;
        Ok(kept.is_some_and(|k| k.sends_federation_denied))
    }

    /// The same, of a record about to be written over: one that does not
    /// read says nothing.
    fn record_sends_denied(&self, domain: &str) -> StoreResult<bool> {
        Ok(readable(self.sends_federation_denied(domain).map(Some))?.unwrap_or(false))
    }

    fn write_social_provider(
        &self,
        provider: &SocialProvider,
        sends_federation_denied: bool,
    ) -> StoreResult<()> {
        let record = ProviderRecord {
            provider,
            sends_federation_denied,
        };
        let fields = FieldsBuilder::new().json(RECORD, &record);
        let domain = provider.domain.to_ascii_lowercase();
        self.social_put(PROVIDER, DOMAIN, &domain, fields)?;
        Ok(())
    }

    /// What is known of the provider at `domain`, in any case.
    pub fn social_provider(&self, domain: &str) -> StoreResult<Option<SocialProvider>> {
        self.social_record(PROVIDER, DOMAIN, &domain.to_ascii_lowercase())
    }
}

/// What a record holds, taking one that does not read for none at all.
fn readable<T>(read: StoreResult<Option<T>>) -> StoreResult<Option<T>> {
    match read {
        Err(StoreError::Corrupt { .. }) => Ok(None),
        read => read,
    }
}
