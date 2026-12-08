//! How much the person using Postrinch has written to each person, so that
//! those they write to most, and most lately, are offered first when they
//! address a message (people.rs).
//!
//! Each message they sent counts one on the day it went, half that
//! [`HALF_LIFE_MS`] later, a quarter after twice that, and so on. The sum
//! of a person's messages is kept on them as one number and the moment it
//! was worked out for (`wrote`, `wrote_at`): it can be brought forward to
//! any later moment by halving alone, so a message stored adds to it
//! without reading the others. Messages stored in any order give the same
//! sum.
//!
//! Storing a new message that one of the accounts wrote, and that is not a
//! draft, adds it to each of its To, Cc and Bcc people but the account
//! itself ([`Store::writing_message`]). The store's upgrade to format 10 works
//! it out once from the sent mail already stored ([`Store::fill_written`]).

use std::collections::{HashMap, HashSet};

use postrinch_model::{EmailAddress, Message, SystemLabel, is_draft, is_mine};

use crate::codec::{Fields, FieldsBuilder};
use crate::keys::scoped;
use crate::labels::TYPE as LABEL;
use crate::messages::TYPE as MESSAGE;
use crate::people::TYPE;
use crate::{Store, StoreResult};

/// How long it takes a message's count to halve: 30 days.
pub(crate) const HALF_LIFE_MS: i64 = 30 * 24 * 60 * 60 * 1000;

/// How much someone was written to, as it was at a moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Wrote {
    pub(crate) weight: f64,
    /// Milliseconds since the epoch.
    pub(crate) at: i64,
}

impl Wrote {
    /// One message, sent at `sent`.
    pub(crate) fn once(sent: i64) -> Self {
        Self {
            weight: 1.0,
            at: sent,
        }
    }

    /// With one more message, sent at `sent`: kept at the later of the two
    /// moments, so nothing is ever brought backwards.
    pub(crate) fn and(self, sent: i64) -> Self {
        if sent >= self.at {
            Self {
                weight: self.weight * halved(sent - self.at) + 1.0,
                at: sent,
            }
        } else {
            Self {
                weight: self.weight + halved(self.at - sent),
                at: self.at,
            }
        }
    }

    /// The weight as it is at `now`. Mail dated later than `now` (a clock
    /// set wrong) counts as of its own date, never more.
    pub(crate) fn at(self, now: i64) -> f64 {
        self.weight * halved(now.saturating_sub(self.at).max(0))
    }

    /// Read from a person, if they were ever written to.
    pub(crate) fn of(person: &Fields) -> StoreResult<Option<Self>> {
        Ok(
            match (person.opt_f64("wrote")?, person.opt_datetime("wrote_at")?) {
                (Some(weight), Some(at)) => Some(Self { weight, at }),
                _ => None,
            },
        )
    }

    fn fields(self) -> FieldsBuilder {
        FieldsBuilder::new()
            .f64("wrote", self.weight)
            .datetime("wrote_at", self.at)
    }
}

/// What a message's count is after `ms` milliseconds.
fn halved(ms: i64) -> f64 {
    0.5f64.powf(ms as f64 / HALF_LIFE_MS as f64)
}

impl Store {
    /// Write `message`'s object, whose key is `key`, with `write`, which
    /// returns its id. If its account wrote it, it is not a draft, and it
    /// was not stored before as anything but a draft, it is added to how
    /// much each of `recipients` (its To, Cc and Bcc people) was written
    /// to. Two writers storing one message at once count it once: the
    /// check and the write are made together.
    pub(crate) fn writing_message(
        &self,
        message: &Message,
        key: &str,
        recipients: &[u64],
        write: impl FnOnce() -> StoreResult<u64>,
    ) -> StoreResult<u64> {
        let account = &message.account;
        if !is_mine(account, message) || is_draft(message) {
            return write();
        }
        let _one_at_a_time = self.people_lock.lock().unwrap_or_else(|e| e.into_inner());
        let counted = match self.find(MESSAGE, "key", key)? {
            None => false,
            Some(stored) => !self.is_draft_stored(account, stored.id())?,
        };
        let id = write()?;
        if !counted {
            self.note_written(account, recipients, message.received.as_millis())?;
        }
        Ok(id)
    }

    /// Whether the stored message `id` of `account` is a draft.
    fn is_draft_stored(&self, account: &EmailAddress, id: u64) -> StoreResult<bool> {
        let Some(draft) = self.find_label(account, SystemLabel::Drafts.provider_id())? else {
            return Ok(false);
        };
        Ok(self.links(MESSAGE, id, "labels")?.contains(&draft.id()))
    }

    /// `account` wrote a message, sent at `sent`, to the people `recipients`
    /// (store ids): add it to how much each was written to, but the account
    /// itself.
    fn note_written(
        &self,
        account: &EmailAddress,
        recipients: &[u64],
        sent: i64,
    ) -> StoreResult<()> {
        let own = account.key();
        for person in
            self.get_many_projected(TYPE, recipients, &["address", "wrote", "wrote_at"])?
        {
            if person.str("address")? == own {
                continue;
            }
            let wrote = match Wrote::of(&person)? {
                Some(wrote) => wrote.and(sent),
                None => Wrote::once(sent),
            };
            self.db_update(TYPE, person.id(), wrote.fields().build())?;
        }
        Ok(())
    }

    /// Work out how much each person was written to from every message the
    /// accounts sent that is stored, and keep it on them. Safe to run again:
    /// it starts from nothing each time. Run by the upgrade to format 10,
    /// before anything else has the store.
    pub(crate) fn fill_written(&self) -> StoreResult<()> {
        let mut wrote: HashMap<u64, Wrote> = HashMap::new();
        for account in self.accounts()? {
            let address = &account.address;
            let own = self.find(TYPE, "address", &address.key())?.map(|p| p.id());
            let mut sent: HashSet<u64> = HashSet::new();
            if let Some(own) = own {
                sent.extend(self.links(TYPE, own, "sent")?);
            }
            if let Some(label) = self.find_label(address, SystemLabel::Sent.provider_id())? {
                sent.extend(self.links(LABEL, label.id(), "messages")?);
            }
            let draft = self
                .find_label(address, SystemLabel::Drafts.provider_id())?
                .map(|label| label.id());
            // People are every account's, so the address's messages include
            // its mail stored in the other accounts (what it sent them, or
            // their copies of it): only this account's own count, as when
            // they are stored.
            let prefix = scoped(address, "");
            let mut sent: Vec<u64> = sent.into_iter().collect();
            sent.sort_unstable();
            for message in self.get_many_projected(MESSAGE, &sent, &["key", "received"])? {
                if !message.str("key")?.starts_with(&prefix) {
                    continue;
                }
                if let Some(draft) = draft
                    && self
                        .links(MESSAGE, message.id(), "labels")?
                        .contains(&draft)
                {
                    continue;
                }
                let at = message.datetime("received")?;
                for person in self.links(MESSAGE, message.id(), "recipients")? {
                    if Some(person) == own {
                        continue;
                    }
                    wrote
                        .entry(person)
                        .and_modify(|w| *w = w.and(at))
                        .or_insert_with(|| Wrote::once(at));
                }
            }
        }
        for (person, wrote) in wrote {
            self.db_update(TYPE, person, wrote.fields().build())?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "people_written_tests.rs"]
mod tests;
