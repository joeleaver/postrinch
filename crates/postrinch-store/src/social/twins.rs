//! One channel seen through several of the person's accounts: each keeps
//! its own copy of it, a twin of the others. The person reads the channel
//! once, so what is read in one copy is read in its twins, whether the
//! person read it here or a read marker moved it (on another device, by
//! sync or a live event).

use std::collections::HashSet;

use super::{PlaceKind, SocialMessage, SocialPlace, social_account_key};
use crate::{Store, StoreResult};

impl Store {
    /// The channel `place` of `account` as the person's other accounts keep
    /// it: its twins. None for a conversation, which is only ever its own
    /// account's, or for a place not kept.
    pub fn social_channel_twins(
        &self,
        account: &str,
        place: &str,
    ) -> StoreResult<Vec<SocialPlace>> {
        match self.social_place(account, place)? {
            Some(kept) if kept.kind == PlaceKind::Channel => {}
            _ => return Ok(Vec::new()),
        }
        let own = social_account_key(account);
        let mut twins = Vec::new();
        for other in self.social_accounts()? {
            if social_account_key(&other.actor) == own {
                continue;
            }
            if let Some(twin) = self.social_place(&other.actor, place)?
                && twin.kind == PlaceKind::Channel
            {
                twins.push(twin);
            }
        }
        Ok(twins)
    }

    /// Mark read in `twin` what was read up to `newest` in its channel's
    /// other copy, replies among them: up to the same message, by where it
    /// comes in the twin (`seq`, social/ties.rs), or, where the twin has
    /// not fetched that yet, every message made up to then, as which of
    /// that instant came first is not known there.
    ///
    /// Returns the message the twin's read marker is to move to: the same
    /// one, or the newest it holds from up to then; `None` where it holds
    /// nothing that old.
    pub fn read_social_twin(
        &self,
        twin: &SocialPlace,
        newest: &SocialMessage,
    ) -> StoreResult<Option<SocialMessage>> {
        let key = social_account_key(&twin.account);
        let same = match self.social_message(&key, &twin.id, &newest.id)? {
            Some(message) => Some(message),
            None => {
                let through = (newest.created.saturating_add(1), i64::MIN);
                let held = self.social_messages(&key, &twin.id, Some(through), 1, &[])?;
                held.into_iter().next()
            }
        };
        match &same {
            Some(message) if message.id == newest.id => {
                self.set_social_messages_read_to(&key, &twin.id, &message.id)?
            }
            _ => self.set_social_messages_read(&key, &twin.id, (newest.created, i64::MAX))?,
        };
        Ok(same)
    }

    /// Whether `actor` is one of the person's social accounts, in any
    /// spelling: what it writes is the person's own, in every account's
    /// copy of a place.
    pub fn is_social_account(&self, actor: &str) -> StoreResult<bool> {
        Ok(self.social_account(actor)?.is_some())
    }

    /// The keys of the person's social accounts
    /// ([`social_account_key`]).
    pub fn social_account_keys(&self) -> StoreResult<HashSet<String>> {
        Ok(self
            .social_accounts()?
            .into_iter()
            .map(|a| social_account_key(&a.actor))
            .collect())
    }
}
