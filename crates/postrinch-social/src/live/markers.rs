//! The home provider's read markers (§7.7), as they move on the person's
//! other devices (`read.updated`) or are read again after a reconnect.
//!
//! A marker only moves forward: one behind where the place's marker is
//! here (moved by the person on this computer, and on its way to the
//! provider through the outbox) changes nothing. Messages up to it become
//! read; none becomes unread.
//!
//! "Up to it" is in the order the store keeps a place (and as
//! `mark_social_read` in postrinch-commands reads): by when messages were
//! made, and of those made in one instant (times are whole seconds on the
//! wire) by `seq`, the order they came in. One that came after the
//! marker's message in its own second stays unread.

use postrinch_ofscp::ofscp_core::wire::ReadMarker;
use postrinch_store::{Store, StoreResult};

use super::LiveEvent;
use super::session::Context;
use super::twin_marks::{Moved, move_with_twins};
use crate::uris::channel_uri;
use crate::{Social, SocialResult};

/// Move `place`'s read marker to the message `id`, if that is further on
/// than where it is, marking read every message up to it. Whether the
/// marker moved.
pub(crate) fn move_to(store: &Store, account: &str, place: &str, id: &str) -> StoreResult<bool> {
    move_to_with(store, account, place, id, || {})
}

/// [`move_to`], calling `between` after the marker is read and before it
/// is written: where it moved meanwhile (the person read here, or
/// another sync moved it), it is weighed again, so it never moves back.
fn move_to_with(
    store: &Store,
    account: &str,
    place: &str,
    id: &str,
    mut between: impl FnMut(),
) -> StoreResult<bool> {
    loop {
        let Some(kept) = store.social_place(account, place)? else {
            return Ok(false);
        };
        let marker = kept.read_marker;
        if marker.as_deref() == Some(id) || !is_forward(store, account, place, id, &marker)? {
            return Ok(false);
        }
        let read = store.social_message(account, place, id)?;
        if let Some(read) = read {
            store.set_social_messages_read(account, place, (read.created, read.seq))?;
        }
        between();
        let mut moved = false;
        store.change_social_place(account, place, |p| {
            if p.read_marker == marker {
                p.read_marker = Some(id.to_owned());
                moved = true;
            }
        })?;
        if moved {
            return Ok(true);
        }
    }
}

/// Whether the message `id` is further on in `place` than its read
/// marker, at `marker`.
fn is_forward(
    store: &Store,
    account: &str,
    place: &str,
    id: &str,
    marker: &Option<String>,
) -> StoreResult<bool> {
    // Where each comes in the place: of one instant, by `seq`.
    let at = |m: postrinch_store::SocialMessage| (m.created, m.seq);
    let read = store.social_message(account, place, id)?.map(at);
    let current = match marker {
        Some(current) => store.social_message(account, place, current)?.map(at),
        None => None,
    };
    Ok(match (read, current) {
        (Some(read), Some(current)) => read > current,
        // Where the place's own marker is, is unknown: the provider's
        // stands.
        (_, None) => true,
        // The provider's names a message not kept here, and the place's a
        // message that is. Kept history runs from the newest message back,
        // so a message not in it is older than all of it: the provider's
        // marker is the one behind. (A message too new to be kept yet is
        // read by the marker the next refresh reads.)
        (None, Some(_)) => false,
    })
}

/// Apply markers the home provider sent (`read.updated`), to the places'
/// twins too ([`twin_marks`](super::twin_marks)).
pub(crate) async fn read_updated(cx: &Context, markers: Vec<ReadMarker>) -> SocialResult<()> {
    let home = cx.identity.actor().domain().clone();
    let account = cx.actor();
    let moved = cx
        .social
        .blocking(move |store| {
            let mut moved = Vec::new();
            for marker in markers {
                let Some(id) = marker.last_read_message_id else {
                    continue;
                };
                // A channel's scope is its local id at home; a
                // conversation's is its dmId (§7.7).
                let place = match &marker.group_id {
                    Some(group) => channel_uri(&home, group, &marker.scope_id),
                    None => marker.scope_id.to_string(),
                };
                moved.extend(move_with_twins(store, &account, &place, id.as_str())?);
            }
            Ok(moved)
        })
        .await?;
    tell_moved(&cx.social, moved);
    Ok(())
}

/// Tell of each copy whose marker moved, and have the outbox send the
/// moves queued for twins.
pub(crate) fn tell_moved(social: &Social, moved: Vec<Moved>) {
    for moved in moved {
        if moved.queued {
            social.outbox_changed(&moved.account);
        }
        social.live.tell(LiveEvent::Read {
            account: moved.account,
            place: moved.place,
            marker: moved.marker,
        });
    }
}

#[cfg(test)]
#[path = "markers_tests.rs"]
mod tests;
