//! A read marker that moves by sync or a live event (the person read on
//! another device) moves the channel's twins too: its copies in the
//! person's other accounts, read once as one channel (as
//! `mark_social_read` in postrinch-commands does for reading here).
//!
//! Each twin is marked read up to the same message (or, where the twin
//! has not fetched it, every message made up to then:
//! [`Store::read_social_twin`]), and its marker moves there, forward only.
//! Where the twin's home holds the channel, home keeps a marker for it
//! (§7.7), and the move is queued for it through the outbox, so the
//! twin's account's other devices see it read too.

use postrinch_store::{SocialChange, Store, StoreResult};
use sha2::{Digest, Sha256};

use super::markers::move_to;
use crate::uris::parse_channel_uri;

/// A copy of a place whose read marker moved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Moved {
    pub(crate) account: String,
    pub(crate) place: String,
    pub(crate) marker: String,
    /// Whether the move was queued for the account's home.
    pub(crate) queued: bool,
}

/// Move `place`'s read marker to the message `id`, if that is further on
/// ([`move_to`]), and its twins' to the same: each copy whose marker
/// moved. Twins follow only a marker that moved: one already there was
/// followed when it got there.
pub(crate) fn move_with_twins(
    store: &Store,
    account: &str,
    place: &str,
    id: &str,
) -> StoreResult<Vec<Moved>> {
    if !move_to(store, account, place, id)? {
        return Ok(Vec::new());
    }
    let mut moved = vec![Moved {
        account: account.to_owned(),
        place: place.to_owned(),
        marker: id.to_owned(),
        queued: false,
    }];
    moved.extend(follow(store, account, place, id)?);
    Ok(moved)
}

/// Move the twins of `account`'s `place` on to where its read marker
/// moved, the message `id`: each twin whose marker moved.
fn follow(
    store: &Store,
    account: &str,
    place: &str,
    id: &str,
) -> StoreResult<Vec<Moved>> {
    let Some(newest) = store.social_message(account, place, id)? else {
        return Ok(Vec::new());
    };
    let mut moved = Vec::new();
    for twin in store.social_channel_twins(account, place)? {
        let Some(same) = store.read_social_twin(&twin, &newest)? else {
            continue;
        };
        if !move_to(store, &twin.account, place, &same.id)? {
            continue;
        }
        let queued = home_keeps_marker(&twin.account, place);
        if queued {
            let change = SocialChange::Read {
                message: same.id.clone(),
            };
            let client_id = client_id(&twin.account, place, &same.id);
            let now = crate::media::now_ms();
            store.queue_social_change(&twin.account, &client_id, Some(place), &change, now)?;
        }
        moved.push(Moved {
            account: twin.account,
            place: place.to_owned(),
            marker: same.id,
            queued,
        });
    }
    Ok(moved)
}

/// Whether `account`'s home holds the channel `place`, and so keeps a
/// read marker for it (§7.7).
fn home_keeps_marker(account: &str, place: &str) -> bool {
    let (Ok(actor), Some(at)) = (crate::parse_actor(account), parse_channel_uri(place)) else {
        return false;
    };
    *actor.domain() == at.authority
}

/// The client id of the queued move of `account`'s marker in `place` to
/// `message`: the same move queued twice is queued once.
fn client_id(account: &str, place: &str, message: &str) -> String {
    let mut hash = Sha256::new();
    for part in ["twin-read", account, place, message] {
        hash.update(part.as_bytes());
        hash.update([0]);
    }
    hash.finalize()[..16]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[cfg(test)]
#[path = "twin_marks_tests.rs"]
mod tests;
