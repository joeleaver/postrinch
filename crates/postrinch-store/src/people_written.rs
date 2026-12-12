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
//! A message one of the accounts wrote, once it is stored and is not a
//! draft, is added to each of its To, Cc and Bcc people but the account
//! itself, and marked on the message as counted (`wrote_counted`), so it
//! counts once however often it is stored ([`Store::count_written`]). It is
//! checked against what is stored after both a message is stored and its
//! labels change, so a draft that becomes sent by its labels alone counts
//! too. The store's upgrade to format 10, and each account's removal, work
//! it out again from the mail stored ([`Store::recount_written`]): a
//! removed account's mail no longer counts.

use std::collections::{HashMap, HashSet};

use postrinch_model::{EmailAddress, Mailbox, SystemLabel};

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

    /// Two weights as one, kept at the later of their moments: as the
    /// messages both counted, as when two copies of a person are merged.
    pub(crate) fn plus(self, other: Self) -> Self {
        let at = self.at.max(other.at);
        Self {
            weight: self.at(at) + other.at(at),
            at,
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

    pub(crate) fn fields(self) -> FieldsBuilder {
        FieldsBuilder::new()
            .f64("wrote", self.weight)
            .datetime("wrote_at", self.at)
    }
}

/// What a message's count is after `ms` milliseconds.
fn halved(ms: i64) -> f64 {
    0.5f64.powf(ms as f64 / HALF_LIFE_MS as f64)
}

/// Whether a message with `labels` (after the outbox) from `from` may be
/// one `account` wrote and sent: in its Sent or from its own address, and
/// not in its Drafts. Read from what is being written, so that the store is
/// asked ([`Store::count_written`]) only about mail that may count.
pub(crate) fn may_count(account: &EmailAddress, labels: &[String], from: &[Mailbox]) -> bool {
    let has = |label: SystemLabel| labels.iter().any(|l| l == label.provider_id());
    !has(SystemLabel::Drafts)
        && (has(SystemLabel::Sent) || from.iter().any(|f| f.address.key() == account.key()))
}

impl Store {
    /// The stored message `id` of `account`, as its labels are now: if the
    /// account wrote it, it is not a draft and it was not counted before,
    /// add it to how much each of its recipients was written to, and mark
    /// it counted. Read from what is stored, after its labels are, so a
    /// draft counts from the moment it is sent, whether it was stored again
    /// whole or only its labels changed. Two writers count it once.
    ///
    /// rhypedb commits one object at a time, so a stop between adding and
    /// marking counts the message again when it is next stored: once too
    /// often, never lost.
    pub(crate) fn count_written(&self, account: &EmailAddress, id: u64) -> StoreResult<()> {
        let _one_at_a_time =
            self.unless_batched(|| self.people_lock.lock().unwrap_or_else(|e| e.into_inner()));
        let Some(message) = self
            .get_many_projected(MESSAGE, &[id], &["received", "wrote_counted"])?
            .pop()
        else {
            return Ok(());
        };
        if message.opt_bool("wrote_counted")? == Some(true) || !self.wrote_stored(account, id)? {
            return Ok(());
        }
        let recipients = self.links(MESSAGE, id, "recipients")?;
        self.note_written(account, &recipients, message.datetime("received")?)?;
        let counted = FieldsBuilder::new().bool("wrote_counted", true);
        self.db_update(MESSAGE, id, counted.build())
    }

    /// Whether the stored message `id` is one `account` wrote and sent: in
    /// its Sent or from its own address, and not in its Drafts.
    fn wrote_stored(&self, account: &EmailAddress, id: u64) -> StoreResult<bool> {
        let labels = self.links(MESSAGE, id, "labels")?;
        let has = |label: SystemLabel| -> StoreResult<bool> {
            Ok(self
                .find_label(account, label.provider_id())?
                .is_some_and(|l| labels.contains(&l.id())))
        };
        if has(SystemLabel::Drafts)? {
            return Ok(false);
        }
        if has(SystemLabel::Sent)? {
            return Ok(true);
        }
        let Some(own) = self.find(TYPE, "address", &account.key())? else {
            return Ok(false);
        };
        Ok(self.links(MESSAGE, id, "from")?.contains(&own.id()))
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
    /// accounts wrote and sent that is stored, keep it on them, and mark
    /// those messages counted. Starts from nothing, so it is safe to run
    /// again and anyone no stored mail was written to is written to no
    /// more. Run by the upgrade to format 10 and after an account's mail is
    /// removed; a message stored meanwhile waits, and then counts if this
    /// did not count it.
    pub(crate) fn recount_written(&self) -> StoreResult<()> {
        let _one_at_a_time =
            self.unless_batched(|| self.people_lock.lock().unwrap_or_else(|e| e.into_inner()));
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
            let fields = ["key", "received", "wrote_counted"];
            for message in self.get_many_projected(MESSAGE, &sent, &fields)? {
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
                if message.opt_bool("wrote_counted")? != Some(true) {
                    let counted = FieldsBuilder::new().bool("wrote_counted", true);
                    self.db_update(MESSAGE, message.id(), counted.build())?;
                }
            }
        }
        self.each_projected(TYPE, &["wrote"], |person| {
            if person.opt_f64("wrote")?.is_some() && !wrote.contains_key(&person.id()) {
                let none = FieldsBuilder::new().null("wrote").null("wrote_at");
                self.db_update(TYPE, person.id(), none.build())?;
            }
            Ok(true)
        })?;
        for (person, wrote) in wrote {
            self.db_update(TYPE, person, wrote.fields().build())?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "people_written_tests.rs"]
mod tests;
