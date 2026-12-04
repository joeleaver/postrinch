//! Adding a social account, signing it in again, and signing it out
//! (docs/ofscp.md, "Accounts and sign-in").

use std::sync::Arc;
use std::time::Duration;

use postrinch_ofscp::ofscp_core::Actor;
use postrinch_ofscp::ofscp_core::wire::{DiscoveryDocument, ErrorCode};
use postrinch_ofscp::{Endpoint, Identity};
use postrinch_store::{SocialAccount, SocialAccountState, social_account_key};

use crate::sync::Synced;
use crate::{Social, SocialError, SocialResult, parse_actor, refused};

/// What discovery found for an actor, to show the person before they give
/// the password.
#[derive(Debug, Clone)]
pub struct Found {
    /// The actor, canonical.
    pub actor: Actor,
    /// Its home provider's discovery document (§3.1).
    pub discovery: DiscoveryDocument,
}

/// An account added and synced.
#[derive(Debug, Clone)]
pub struct Added {
    pub account: SocialAccount,
    pub synced: Synced,
}

/// How far signing in has got: the password taken, then this computer's
/// new key registered (§4.1.2, §4.3). The window shows each as it passes,
/// and says of a failure which step it was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SignInStep {
    /// The provider took the password.
    PasswordTaken,
    /// It registered this computer's new key.
    KeyRegistered,
}

/// What became of this computer's key when an account was removed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Revocation {
    /// The provider revoked it.
    Revoked,
    /// It was revoked already, or there was none to revoke.
    AlreadyGone,
    /// The provider could not be asked; the key stays registered there
    /// until revoked from another device. Why, for the person.
    Failed(String),
}

/// An account removed from this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Removed {
    pub revocation: Revocation,
}

impl Social {
    /// Find `actor`'s home provider (§3.1), before asking for a password.
    /// An actor already added is refused.
    pub async fn look_up(&self, actor: &str) -> SocialResult<Found> {
        let actor = parse_actor(actor)?;
        self.refuse_if_added(&actor).await?;
        let discovery = self
            .transport
            .provider(Endpoint::home_of(&actor))
            .discover()
            .await?;
        Ok(Found { actor, discovery })
    }

    /// Add the account [`Social::look_up`] found: sign in with `password`
    /// (sent once, never kept), register a new device key and keep it in
    /// the keychain, then run the first sync. If any step fails, nothing
    /// is kept: the key is revoked again, and its keychain entry and
    /// whatever was stored are deleted.
    ///
    /// While [`Social::keep_connected`] is on, the new account goes live.
    pub async fn add(&self, found: &Found, password: &str) -> SocialResult<Added> {
        self.add_reporting(found, password, |_| {}).await
    }

    /// [`Social::add`], calling `passed` as each step of signing in
    /// passes, before the first sync: the window shows the steps as they
    /// pass, and says of a failure what had passed.
    pub async fn add_reporting(
        &self,
        found: &Found,
        password: &str,
        passed: impl FnMut(SignInStep) + Send,
    ) -> SocialResult<Added> {
        let added = self.add_held(found, password, passed).await?;
        self.live_if_kept(&added.account.actor).await;
        Ok(added)
    }

    async fn add_held(
        &self,
        found: &Found,
        password: &str,
        passed: impl FnMut(SignInStep) + Send,
    ) -> SocialResult<Added> {
        let actor = &found.actor;
        let _held = self.hold(actor).await;
        self.refuse_if_added(actor).await?;
        let identity = Arc::new(self.sign_in(actor, password, passed).await?);
        match self.keep_and_sync(&identity).await {
            Ok(added) => Ok(added),
            Err(e) => {
                tracing::warn!(%actor, error = %e, "adding failed; undoing it");
                self.revoke(&identity).await;
                if let Err(undo) = self.forget(actor).await {
                    tracing::warn!(%actor, error = %undo, "could not undo adding");
                }
                Err(e)
            }
        }
    }

    /// Keep the new account and its key, then sync it.
    async fn keep_and_sync(&self, identity: &Arc<Identity>) -> SocialResult<Added> {
        self.keep_key(identity).await?;
        let account = SocialAccount {
            actor: identity.actor().to_string(),
            state: SocialAccountState::Active,
            profile: None,
            settings: None,
            key_id: Some(identity.key_id().to_owned()),
            added: Some(crate::media::now_ms()),
            read_guessed: Default::default(),
            keeps_read_markers: false,
        };
        let kept = account.clone();
        self.blocking(move |store| store.put_social_account(&kept))
            .await?;
        let synced = self
            .sync_as(&account, identity, crate::sync::Pages::First)
            .await?;
        let account = self.account(identity.actor()).await?;
        Ok(Added { account, synced })
    }

    /// How far `actor`'s home provider's clock is from this computer's, in
    /// seconds, as its last answer's `Date` header said; 0 before it has
    /// answered, or for what is not an actor. The window says it when a
    /// provider refuses Postrinch's clock ([`SocialError::ClockSkewed`]).
    pub fn clock_offset_secs(&self, actor: &str) -> i64 {
        parse_actor(actor).map_or(0, |actor| {
            self.transport
                .clock(&Endpoint::home_of(&actor))
                .offset_secs()
        })
    }

    /// Sign `actor` in again with `password`: a new device key, kept in
    /// place of the old one, which is revoked if the provider still has
    /// it. The account is active again; sync it next. While
    /// [`Social::keep_connected`] is on, it goes live again.
    pub async fn sign_in_again(&self, actor: &str, password: &str) -> SocialResult<SocialAccount> {
        self.sign_in_again_reporting(actor, password, |_| {}).await
    }

    /// [`Social::sign_in_again`], calling `passed` as each step of signing
    /// in passes.
    pub async fn sign_in_again_reporting(
        &self,
        actor: &str,
        password: &str,
        passed: impl FnMut(SignInStep) + Send,
    ) -> SocialResult<SocialAccount> {
        // A run still live signs with the key about to be replaced: stop
        // it first (before the account's lock, which its refreshes take),
        // and start it again with the new key.
        // If signing in fails, the old key is still the account's, and
        // the run starts again with it.
        let parsed = parse_actor(actor)?;
        let was_live = self.stop_live(&parsed).await;
        let signed_in = self.sign_in_again_held(actor, password, passed).await;
        let name = parsed.to_string();
        if was_live {
            if let Err(error) = self.go_live(&name).await {
                tracing::warn!(actor = %name, %error, "not connected again");
            }
        } else if signed_in.is_ok() {
            self.live_if_kept(&name).await;
        }
        signed_in
    }

    async fn sign_in_again_held(
        &self,
        actor: &str,
        password: &str,
        passed: impl FnMut(SignInStep) + Send,
    ) -> SocialResult<SocialAccount> {
        let actor = parse_actor(actor)?;
        let _held = self.hold(&actor).await;
        let old = self.account(&actor).await?;
        let identity = Arc::new(self.sign_in(&actor, password, passed).await?);
        if let Err(e) = self.keep_key(&identity).await {
            self.revoke(&identity).await;
            return Err(e);
        }
        // The keychain now holds only the new key, so the old one is
        // revoked whatever happens next: nothing here can sign with it.
        let old_key = old.key_id.filter(|k| k != identity.key_id());
        if let Some(old_key) = &old_key {
            self.revoke_old(&identity, old_key).await;
        }
        let key_id = identity.key_id().to_owned();
        let name = actor.to_string();
        let changed = self
            .blocking(move |store| {
                store.change_social_account(&name, |a| {
                    a.state = SocialAccountState::Active;
                    a.key_id = Some(key_id);
                })
            })
            .await;
        match changed {
            Ok(Some(account)) => Ok(account),
            // Removed meanwhile (by another process): the new key is not
            // wanted either.
            Ok(None) => {
                self.revoke(&identity).await;
                self.forget_key(&actor).await?;
                Err(SocialError::NoAccount(actor.to_string()))
            }
            // The store still names the old key, now revoked: undo the
            // new one too, so no key is left registered that nothing here
            // knows of; the account then needs to sign in.
            Err(e) => {
                self.revoke(&identity).await;
                if let Err(undo) = self.forget_key(&actor).await {
                    tracing::warn!(%actor, error = %undo, "could not delete the new key");
                }
                Err(e)
            }
        }
    }

    /// Revoke `old_key`, signing as the new `identity`; one already gone
    /// is fine, and a failure is logged (the person can revoke it from
    /// another device, where it shows under this computer's name).
    async fn revoke_old(&self, identity: &Arc<Identity>, old_key: &str) {
        let actor = identity.actor();
        let home = self.client(identity, actor.domain());
        match home.revoke_device_key(old_key).await {
            Ok(()) => {}
            Err(e) if refused::key_already_gone(&home, &e) => {}
            Err(e) => tracing::warn!(%actor, error = %e, "could not revoke the old key"),
        }
    }

    /// Sign `actor` out of this computer and remove it: revoke this
    /// computer's key (§4.7.2), then delete its keychain entry and
    /// everything stored for it. A key the provider cannot be asked to
    /// revoke does not keep the account here: the answer says so.
    pub async fn remove(&self, actor: &str) -> SocialResult<Removed> {
        let actor = parse_actor(actor)?;
        self.go_offline(&actor.to_string()).await?;
        let _held = self.hold(&actor).await;
        let account = self.account(&actor).await?;
        // Before its key goes; and after its drafts have, what started
        // meanwhile.
        let key = social_account_key(&actor.to_string());
        self.stop_tray_uploads(&key).await;
        let revocation = self.revoke_own(&account, &actor).await;
        self.forget(&actor).await?;
        self.people.forget(&key);
        self.stop_tray_uploads(&key).await;
        Ok(Removed { revocation })
    }

    /// Revoke the key `account` signs with, as far as that can be done.
    async fn revoke_own(&self, account: &SocialAccount, actor: &Actor) -> Revocation {
        let Some(key_id) = &account.key_id else {
            return Revocation::AlreadyGone;
        };
        let entry = match self.kept_key(actor).await {
            Ok(entry) => entry,
            Err(e) => return not_revoked(&e, crate::said(&e)),
        };
        let identity = match entry.map(|e| crate::keys::identity_from(actor, key_id, &e)) {
            Some(Ok(Some(identity))) => Arc::new(identity),
            // Without its private key, the key cannot sign its revocation.
            Some(Ok(None)) | None => {
                return Revocation::Failed(
                    "This computer no longer has the key it signed with.".into(),
                );
            }
            Some(Err(e)) => return not_revoked(&e, crate::said(&e)),
        };
        let home = self.client(&identity, actor.domain());
        match home.sign_out().await {
            Ok(()) => Revocation::Revoked,
            Err(e) if refused::key_already_gone(&home, &e) => Revocation::AlreadyGone,
            Err(e) => not_revoked(&e, crate::said_of(&e)),
        }
    }

    /// Log in, then register a new key (§4.1.2, §4.3), telling `passed`
    /// of each. Neither is signed (the key is registered with the token
    /// the login gave), so the login's refusal is the password's, whatever
    /// the provider's clock says; what fails after it is not.
    async fn sign_in(
        &self,
        actor: &Actor,
        password: &str,
        mut passed: impl FnMut(SignInStep) + Send,
    ) -> SocialResult<Identity> {
        let provider = self.transport.provider(Endpoint::home_of(actor));
        let bootstrap = match provider.login(actor.handle(), password).await {
            Ok(bootstrap) => bootstrap,
            Err(e) if e.problem().is_some_and(|p| p.is(&ErrorCode::Unauthorized)) => {
                return Err(SocialError::WrongPassword {
                    actor: actor.to_string(),
                });
            }
            Err(e) => return Err(e.into()),
        };
        passed(SignInStep::PasswordTaken);
        let identity = provider
            .register_device(actor.handle(), &bootstrap, &self.device_name)
            .await?;
        passed(SignInStep::KeyRegistered);
        Ok(identity)
    }

    /// Revoke a key just registered, as an undo; a failure is only logged,
    /// as the key is unused and its private half is about to be deleted.
    async fn revoke(&self, identity: &Arc<Identity>) {
        let actor = identity.actor();
        if let Err(e) = self.client(identity, actor.domain()).sign_out().await {
            tracing::warn!(%actor, error = %e, "could not revoke the new key");
        }
    }

    /// Delete `actor`'s keychain entry and everything stored for it. Both
    /// are tried whatever the other does; the first failure is given.
    async fn forget(&self, actor: &Actor) -> SocialResult<()> {
        let key = self.forget_key(actor).await;
        let name = actor.to_string();
        let stored = self
            .blocking(move |store| {
                store.remove_social_account(&name)?;
                store.collect_garbage(Duration::ZERO).map(|_| ())
            })
            .await;
        key.and(stored)
    }

    async fn refuse_if_added(&self, actor: &Actor) -> SocialResult<()> {
        let name = actor.to_string();
        let kept = self
            .blocking(move |store| store.social_account(&name))
            .await?;
        match kept {
            Some(_) => Err(SocialError::AlreadyAdded(actor.to_string())),
            None => Ok(()),
        }
    }
}

/// A key that could not be revoked: `error` for the log, `said` for the
/// person.
fn not_revoked(error: &dyn std::fmt::Display, said: String) -> Revocation {
    tracing::warn!(%error, "this computer's key could not be revoked");
    Revocation::Failed(said)
}
