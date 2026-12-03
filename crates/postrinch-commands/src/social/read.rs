//! Read state (docs/ofscp.md "Sync engine", Unread): the person's, kept
//! here and changed at once. A channel the home provider holds, and a
//! private conversation, have a read marker at home too (§7.7), moved
//! forward through the outbox; other places have none (§7.7 L1932), so
//! theirs is kept here alone.

use postrinch_store::{PlaceKind, SocialChange, SocialMessage, SocialPlace, social_account_key};

use super::{actor_domain, uri_domain};
use crate::{CommandError, CommandResult, Commands};

impl Commands {
    /// Mark read a place's messages up to `up_to` (by id), or all of them
    /// when `None`, and the same in its twins: the channel as the person's
    /// other accounts have it (`super::twins`). Returns how many of the
    /// place's own were unread.
    pub fn mark_social_read(
        &self,
        account: &str,
        place: &str,
        up_to: Option<&str>,
    ) -> CommandResult<usize> {
        let place = self.check_place(account, place)?;
        let account = social_account_key(&place.account);
        let newest = match up_to {
            Some(id) => match self.store.social_message(&account, &place.id, id)? {
                Some(message) => message,
                None => {
                    return Err(CommandError::Invalid(format!(
                        "There is no message {id} here."
                    )));
                }
            },
            None => match self
                .store
                .social_unread_messages(&account, &place.id)?
                .into_iter()
                .next()
            {
                Some(message) => message,
                None => return Ok(0),
            },
        };
        let marked = self.mark_read_to(&place, &newest)?;
        for twin in self.channel_twins(&place)? {
            self.mark_twin_read(&twin, &newest)?;
        }
        Ok(marked)
    }

    /// Mark a place's messages read up to `newest`, and move its read
    /// marker there, at home too. Returns how many were unread.
    fn mark_read_to(&self, place: &SocialPlace, newest: &SocialMessage) -> CommandResult<usize> {
        let account = social_account_key(&place.account);
        let up_to = (newest.created, newest.seq);
        let marked = self
            .store
            .set_social_messages_read(&account, &place.id, up_to)?;
        self.move_read_marker(place, newest)?;
        Ok(marked)
    }

    /// Mark read in `twin` what was read up to `newest` in its channel's
    /// other copy, replies among them: up to the same message, by where it
    /// comes in the twin (`seq`, social/ties.rs), or, where the twin has not
    /// fetched that yet, every message made up to then, as which of that
    /// instant came first is not known there. Its marker moves to the same
    /// message, or to the newest it holds from up to then.
    fn mark_twin_read(&self, twin: &SocialPlace, newest: &SocialMessage) -> CommandResult<()> {
        let key = social_account_key(&twin.account);
        let same = match self.store.social_message(&key, &twin.id, &newest.id)? {
            Some(message) => Some(message),
            None => {
                let through = (newest.created.saturating_add(1), i64::MIN);
                let held = self
                    .store
                    .social_messages(&key, &twin.id, Some(through), 1, &[])?;
                held.into_iter().next()
            }
        };
        let up_to = match &same {
            Some(message) if message.id == newest.id => (message.created, message.seq),
            _ => (newest.created, i64::MAX),
        };
        self.store.set_social_messages_read(&key, &twin.id, up_to)?;
        if let Some(message) = same {
            self.move_read_marker(twin, &message)?;
        }
        Ok(())
    }

    /// Move a place's read marker to `newest`, at home too, if that is
    /// further on.
    fn move_read_marker(&self, place: &SocialPlace, newest: &SocialMessage) -> CommandResult<()> {
        let marker = self.move_marker(place, newest)?;
        if marker != Marker::Behind
            && let Some(message) = self.provider_marker(place, newest)?
        {
            let account = social_account_key(&place.account);
            let change = SocialChange::Read { message };
            self.queue_change(&account, Some(&place.id), &change)?;
        }
        Ok(())
    }

    /// Mark one message unread again, in the place's twins too. The read
    /// marker stays where it is: markers move forward only (§7.7).
    pub fn mark_social_unread(
        &self,
        account: &str,
        place: &str,
        message: &str,
    ) -> CommandResult<()> {
        let place = self.check_place(account, place)?;
        if !self
            .store
            .set_social_message_unread(&place.account, &place.id, message, true)?
        {
            return Err(CommandError::Invalid(format!(
                "There is no message {message} here."
            )));
        }
        for twin in self.channel_twins(&place)? {
            // A twin that has not fetched it yet has nothing to mark.
            self.store
                .set_social_message_unread(&twin.account, &twin.id, message, true)?;
        }
        Ok(())
    }

    /// Move the place's read marker to `read`, if that is further on than
    /// where it is: later, or of the same instant and after it (`seq`).
    fn move_marker(&self, place: &SocialPlace, read: &SocialMessage) -> CommandResult<Marker> {
        let (id, read_at) = (read.id.as_str(), (read.created, read.seq));
        let account = social_account_key(&place.account);
        loop {
            let Some(now) = self.store.social_place(&account, &place.id)? else {
                return Ok(Marker::Behind);
            };
            let marker = now.read_marker.clone();
            if let Some(current) = &marker {
                match self.store.social_message(&account, &place.id, current)? {
                    Some(m) if (m.created, m.seq) >= read_at => {
                        return Ok(Marker::Behind);
                    }
                    Some(_) => {}
                    // A marker at a message not kept here (one not fetched
                    // yet, newer or older) can't be ordered here: it stays,
                    // and the provider, which moves markers forward only
                    // (§7.7), decides.
                    None => return Ok(Marker::Unknown),
                }
            }
            // Only if sync did not move it meanwhile; else look again.
            let mut moved = false;
            self.store.change_social_place(&account, &place.id, |p| {
                if p.read_marker == marker {
                    p.read_marker = Some(id.to_owned());
                    moved = true;
                }
            })?;
            if moved {
                return Ok(Marker::Moved);
            }
        }
    }
}

/// Where a read marker is, against a message read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Marker {
    /// Moved on to the message.
    Moved,
    /// At or past it already: nothing to tell the provider.
    Behind,
    /// At a message not kept here, so not known to be before or after it.
    Unknown,
}

impl Commands {
    /// The message the place's read marker at home is to name, read up to
    /// `newest`; `None` where home keeps no marker for it (§7.7).
    ///
    /// - A channel home holds: `newest` itself.
    /// - A private conversation: home's marker names a message home holds
    ///   (§7.4: one the person received), so it is the newest of those up
    ///   to `newest`. A message the person sent to someone on another
    ///   provider is held there, kept under its URL, and is never named.
    /// - Any other channel has no marker at home.
    fn provider_marker(
        &self,
        place: &SocialPlace,
        newest: &SocialMessage,
    ) -> CommandResult<Option<String>> {
        match place.kind {
            PlaceKind::Channel => Ok(uri_domain(&place.id)
                .is_some_and(|host| host == actor_domain(&place.account))
                .then(|| newest.id.clone())),
            PlaceKind::Conversation if held_at_home(&newest.id) => Ok(Some(newest.id.clone())),
            PlaceKind::Conversation => {
                let account = social_account_key(&place.account);
                // Newest first.
                let received = self
                    .store
                    .social_place_messages(&account, &place.id)?
                    .into_iter()
                    .find(|m| {
                        held_at_home(&m.id) && (m.created, m.seq) <= (newest.created, newest.seq)
                    });
                Ok(received.map(|m| m.id))
            }
        }
    }
}

/// Whether a conversation's message kept as `id` is held at home: kept
/// under its own id, not under its URL at the other person's provider.
fn held_at_home(id: &str) -> bool {
    uri_domain(id).is_none()
}
