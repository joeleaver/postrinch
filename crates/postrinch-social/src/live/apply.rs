//! Messages kept as a provider gives them: live timeline events (new
//! messages, edits, deletes and reactions), and the outbox's answers.
//!
//! Delivery is at least once (§7.1), and a resume may replay what already
//! arrived, so every write is checked against what is kept: an event that
//! changes nothing is a duplicate, and is neither written nor told.

use std::sync::Arc;

use postrinch_ofscp::http::{Direction, PageRequest};
use postrinch_ofscp::ofscp_core::wire::{Message, Paged, Reaction, Timestamp};
use postrinch_ofscp::ofscp_core::{Actor, Authority};
use postrinch_store::{
    EventOf, Mark, MessagePut, PlaceKind, SideEvent, SocialMessage, SocialPlace, Stamp, Store,
    StoreResult, social_account_key,
};

use super::backfill::held_at;
use super::{LiveEvent, MessageChange};
use crate::history::{Change, Keeping};
use crate::sync::message::{Held, Kept, Reader, dm_holder, keep};
use crate::{Social, SocialResult};

/// Who keeps a provider's messages: the engine, the account, and the
/// provider hosting the place (home, for a conversation).
pub(crate) struct Keeper<'a> {
    pub social: &'a Social,
    pub actor: &'a Actor,
    pub host: &'a Authority,
}

impl Keeper<'_> {
    fn tell(&self, event: LiveEvent) {
        self.social.live.tell(event);
    }
}

/// What a message event is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arrival {
    /// `message.created`, or a private message (`dm.message` is sent for
    /// new, edited and deleted messages alike, §7.4), or the provider's
    /// answer to a send or an edit: kept whether or not it is here
    /// already, unless it is an edited or deleted one below what is here
    /// of the place: that waits for scrolling back to it.
    Any,
    /// `message.updated`: an edit of a message that is not kept (older
    /// than what is here) waits for scrolling back to it.
    IfKept,
}

/// What an event that came says of the side its session follows
/// ([`postrinch_store::Side::event`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Came {
    /// Whether that is, in a conversation with someone on another provider,
    /// that provider's, which holds the messages the person sent, rather
    /// than the place's host's (§7.4: a cursor issued by one participant's
    /// provider is never valid on the other's).
    pub sent: bool,
    /// Its cursor there.
    pub cursor: Option<String>,
    /// What it follows on from; `None` when something may be missing
    /// before it.
    pub follows: Option<Stamp>,
}

/// Keep `message`, which arrived in `place` as `came`, or which a
/// request was answered with. When it is the
/// copy of a post of the account's still queued, keeping it settles the
/// post, which is told as sent ([`sent`]): its copy may arrive on a socket
/// before the provider's answer.
pub(crate) async fn message(
    k: &Keeper<'_>,
    place: String,
    message: Message,
    came: Option<Came>,
    arrival: Arrival,
) -> SocialResult<()> {
    let history = Arc::clone(&k.social.history);
    let (actor, host) = (k.actor.clone(), k.host.clone());
    let told = k
        .social
        .blocking(move |store| {
            let keeping = history.keeping();
            let reader = Reader {
                account: &actor,
                place: &place,
                host: &host,
            };
            keep_message(store, &reader, message, came, arrival, &keeping)
        })
        .await?;
    for event in told {
        k.tell(event);
    }
    Ok(())
}

/// [`message`], in the store. An edit of a message that is not here is
/// noted by `keeping`: an older page on its way may have the message as it
/// was before.
pub(crate) fn keep_message(
    store: &Store,
    reader: &Reader<'_>,
    message: Message,
    came: Option<Came>,
    arrival: Arrival,
    keeping: &Keeping<'_>,
) -> StoreResult<Vec<LiveEvent>> {
    let account = reader.account.to_string();
    let Some(kept_place) = store.social_place(&account, reader.place)? else {
        return Ok(Vec::new());
    };
    let held = held_in(&kept_place, reader, message, Vec::new());
    // Looked up by the key it is kept under, which names the
    // provider holding it (docs/ofscp.md, "Private messages").
    let mut kept = keep(reader, &held, false);
    let existing = store.social_message(&account, reader.place, &kept.message.id)?;
    let sent = held.holder != *reader.host;
    let changed = held.message.edited_at.is_some() || held.message.deleted_at.is_some();
    let created = kept.message.created;
    let left =
        arrival == Arrival::IfKept || (changed && kept_place.cursors.side(sent).is_below(created));
    if existing.is_none() && left {
        let change = Change::Edited(Box::new(held.message));
        keeping.note(&account, reader.place, kept.message.id, change);
        happened(store, &kept_place, came, (sent, EventOf::Missing), None)?;
        return Ok(Vec::new());
    }
    if existing.is_none() && is_new_unread(store, &kept_place, &held.message)? {
        kept.message.unread = true;
    }
    // Events carry no reactions: those kept stay, as does whether
    // it is read.
    if let Some(existing) = &existing {
        kept.message.reactions = existing.reactions.clone();
        kept.message.unread = existing.unread;
    }
    let told = write(store, existing.as_ref(), &kept)?;
    let mark = Mark {
        at: created,
        id: kept.message.id,
    };
    let of = (sent, EventOf::Message { mark, changed });
    happened(store, &kept_place, came, of, Some(created))?;
    Ok(told)
}

/// `message`, with `reactions`, as the provider holding it has it.
fn held_in(
    place: &SocialPlace,
    reader: &Reader<'_>,
    message: Message,
    reactions: Vec<Reaction>,
) -> Held {
    Held {
        holder: holder_in(place, &message.author, reader.account)
            .unwrap_or_else(|| reader.host.clone()),
        message,
        reactions,
    }
}

/// What keeping `message` tells besides the message itself: that it sent
/// the account's queued post it is the copy of, if it settled one. Every
/// write of a message tells it, so a post is told sent exactly once,
/// however its copy arrived (an answer, a socket, a sync or a backfill).
pub(crate) fn sent(message: &SocialMessage, put: &MessagePut) -> Option<LiveEvent> {
    put.settled.clone().map(|client_id| LiveEvent::Sent {
        account: message.account.clone(),
        client_id,
        place: Some(message.place.clone()),
    })
}

/// Make the kept message `id` in `place` a tombstone deleted at
/// `deleted_at` (§7.1 `message.deleted`, or a delete the provider took).
pub(crate) async fn deleted(
    k: &Keeper<'_>,
    place: String,
    id: String,
    deleted_at: Timestamp,
    came: Option<Came>,
) -> SocialResult<()> {
    let history = Arc::clone(&k.social.history);
    let (actor, host) = (k.actor.clone(), k.host.clone());
    let told = k
        .social
        .blocking(move |store| {
            let keeping = history.keeping();
            let reader = Reader {
                account: &actor,
                place: &place,
                host: &host,
            };
            keep_deleted(store, &reader, id, deleted_at, came, &keeping)
        })
        .await?;
    for event in told {
        k.tell(event);
    }
    Ok(())
}

/// [`deleted`], in the store; one that is not here is noted by `keeping`.
pub(crate) fn keep_deleted(
    store: &Store,
    reader: &Reader<'_>,
    id: String,
    deleted_at: Timestamp,
    came: Option<Came>,
    keeping: &Keeping<'_>,
) -> StoreResult<Vec<LiveEvent>> {
    let account = reader.account.to_string();
    let Some(kept_place) = store.social_place(&account, reader.place)? else {
        return Ok(Vec::new());
    };
    let Some(existing) = store.social_message(&account, reader.place, &id)? else {
        let sent = held_at(reader.host, &id) != *reader.host;
        keeping.note(&account, reader.place, id, Change::Deleted(deleted_at));
        happened(store, &kept_place, came, (sent, EventOf::Missing), None)?;
        return Ok(Vec::new());
    };
    let Some(mut message) = wire(&existing) else {
        return Ok(Vec::new());
    };
    if message.deleted_at.is_none() {
        tombstone(&mut message, deleted_at);
    }
    let held = held_in(&kept_place, reader, message, Vec::new());
    let mut kept = keep(reader, &held, existing.unread);
    kept.message.reactions = existing.reactions.clone();
    let told = write(store, Some(&existing), &kept)?;
    happened(store, &kept_place, came, (false, EventOf::Other), None)?;
    Ok(told)
}

/// Sum `reactions`, all of a kept message's as its provider now gives
/// them, onto it. Reading them all, rather than adding or taking away the
/// one an event names, makes a repeated event change nothing.
pub(crate) async fn reactions(
    k: &Keeper<'_>,
    place: String,
    id: String,
    reactions: Vec<Reaction>,
) -> SocialResult<()> {
    let history = Arc::clone(&k.social.history);
    let (actor, host) = (k.actor.clone(), k.host.clone());
    let told = k
        .social
        .blocking(move |store| {
            let keeping = history.keeping();
            let reader = Reader {
                account: &actor,
                place: &place,
                host: &host,
            };
            keep_reactions(store, &reader, id, reactions, &keeping)
        })
        .await?;
    for event in told {
        k.tell(event);
    }
    Ok(())
}

/// [`reactions`], in the store; those of a message that is not here are
/// noted by `keeping`.
pub(crate) fn keep_reactions(
    store: &Store,
    reader: &Reader<'_>,
    id: String,
    reactions: Vec<Reaction>,
    keeping: &Keeping<'_>,
) -> StoreResult<Vec<LiveEvent>> {
    let account = reader.account.to_string();
    let Some(kept_place) = store.social_place(&account, reader.place)? else {
        return Ok(Vec::new());
    };
    let Some(existing) = store.social_message(&account, reader.place, &id)? else {
        keeping.note(&account, reader.place, id, Change::Reactions(reactions));
        return Ok(Vec::new());
    };
    let Some(message) = wire(&existing) else {
        return Ok(Vec::new());
    };
    let held = held_in(&kept_place, reader, message, reactions);
    let kept = keep(reader, &held, existing.unread);
    keeping.forget_reactions(&account, reader.place, &id);
    if kept.message.reactions == existing.reactions {
        return Ok(Vec::new());
    }
    let put = store.put_social_message(&kept.message, &kept.search_text)?;
    let mut told: Vec<LiveEvent> = sent(&kept.message, &put).into_iter().collect();
    told.push(LiveEvent::Reactions {
        account,
        place: reader.place.to_owned(),
        id,
    });
    Ok(told)
}

/// When a kept message was last edited, if it was.
fn edited(kept: &SocialMessage) -> Option<Timestamp> {
    wire(kept).and_then(|m| m.edited_at)
}

/// Keep a message a page of the newest has. `_keeping` is held so that no
/// event is kept between reading what is here and writing over it.
pub(crate) fn put_paged(
    store: &Store,
    kept: &Kept,
    _keeping: &Keeping<'_>,
) -> StoreResult<MessagePut> {
    let m = &kept.message;
    let here = store.social_message(&m.account, &m.place, &m.id)?;
    match &here {
        None => store.put_social_message(m, &kept.search_text),
        Some(here) => match newer(here, m.clone()) {
            Some(m) => store.put_social_message(&m, &kept.search_text),
            None => Ok(MessagePut::default()),
        },
    }
}

/// What to keep of a message here that a page has as `paged`; `None` to
/// leave it as it is. The page may have been made before an edit or a
/// delete that is kept, and arrive after it: those stay. Pages carry
/// messages alone (§7.2), so the reactions kept stay too, unless the page
/// gave some.
pub(crate) fn newer(here: &SocialMessage, paged: SocialMessage) -> Option<SocialMessage> {
    if !paged.deleted && (here.deleted || edited(&paged) < edited(here)) {
        return None;
    }
    let reactions = if paged.reactions.is_empty() {
        here.reactions.clone()
    } else {
        paged.reactions
    };
    Some(SocialMessage {
        reactions,
        unread: here.unread,
        ..paged
    })
}

/// Write `kept` unless it is what `existing` already holds; the events to
/// tell when it was written.
fn write(
    store: &Store,
    existing: Option<&SocialMessage>,
    kept: &Kept,
) -> StoreResult<Vec<LiveEvent>> {
    let change = match existing {
        // Its first write settled whatever post it is the copy of. One
        // interrupted after the message may have left when its account
        // last posted there unkept: that is put right.
        Some(e) if e.message == kept.message.message && e.reactions == kept.message.reactions => {
            store.check_social_last_post(&e.account, &e.place, &e.id)?;
            return Ok(Vec::new());
        }
        None => MessageChange::New,
        Some(e) if !e.deleted && kept.message.deleted => MessageChange::Deleted,
        Some(_) => MessageChange::Edited,
    };
    let put = store.put_social_message(&kept.message, &kept.search_text)?;
    let unread = existing.map_or(kept.message.unread, |e| e.unread);
    let mut told = vec![LiveEvent::Message {
        account: kept.message.account.clone(),
        place: kept.message.place.clone(),
        id: kept.message.id.clone(),
        change,
        unread,
        mentions_me: kept.message.mentions_me,
    }];
    told.extend(sent(&kept.message, &put));
    Ok(told)
}

/// Tell `place` that an event came, `of` something of the side of its host,
/// or of the other provider's, and that a message made at `created` is
/// here. What a request was answered with is no event: what came before it
/// may be missing, so it is part of no run until its event comes.
fn happened(
    store: &Store,
    place: &SocialPlace,
    came: Option<Came>,
    of: (bool, EventOf),
    created: Option<i64>,
) -> StoreResult<()> {
    if came.is_none() && created <= place.last_activity {
        return Ok(());
    }
    store.change_social_place(&place.account, &place.id, |p| {
        if let Some(came) = came {
            let (sent, of) = of;
            let event = SideEvent {
                follows: came.follows,
                cursor: came.cursor,
                of: if sent == came.sent {
                    of
                } else {
                    EventOf::Other
                },
            };
            p.cursors.side_mut(came.sent).event(event, Stamp::fresh());
        }
        p.last_activity = p.last_activity.max(created);
    })?;
    Ok(())
}

/// Whether a message new here is unread: not the person's own (written
/// as any of their accounts: a post as one lands read in every account's
/// copy of its channel), and after the place's read marker (the
/// provider's at home, the place's own elsewhere, §7.7).
fn is_new_unread(store: &Store, place: &SocialPlace, message: &Message) -> StoreResult<bool> {
    let author = message.author.to_string();
    if social_account_key(&author) == social_account_key(&place.account)
        || store.is_social_account(&author)?
    {
        return Ok(false);
    }
    let Some(marker) = &place.read_marker else {
        return Ok(true);
    };
    if marker == message.id.as_str() {
        return Ok(false);
    }
    let read_up_to = store
        .social_message(&place.account, &place.id, marker)?
        .map(|m| m.created);
    Ok(read_up_to.is_none_or(|read| message.created_at.as_millisecond() > read))
}

/// Who holds a message `author` wrote in `place`, where that is not the
/// provider it arrived from: in a conversation, the recipient's home
/// (§7.4), whichever provider sent the copy. One written to `me` is held
/// at my home; one I wrote, at the other participant's, read from the
/// conversation kept. `None` for a channel, whose host holds it, and for a
/// conversation kept without its participants.
fn holder_in(place: &SocialPlace, author: &Actor, me: &Actor) -> Option<Authority> {
    if place.kind != PlaceKind::Conversation {
        return None;
    }
    if social_account_key(&author.to_string()) != social_account_key(&me.to_string()) {
        return Some(me.domain().clone());
    }
    let conversation = serde_json::from_value(place.object.clone()).ok()?;
    dm_holder(&conversation, author)
}

/// The wire message a kept one holds.
fn wire(kept: &SocialMessage) -> Option<Message> {
    match serde_json::from_value(kept.message.clone()) {
        Ok(message) => Some(message),
        Err(error) => {
            tracing::warn!(id = %kept.id, %error, "a kept message does not read back");
            None
        }
    }
}

/// Clear what a tombstone does not keep (§7.1 *Deleting*).
pub(crate) fn tombstone(message: &mut Message, at: Timestamp) {
    message.content = None;
    message.attachments.clear();
    message.title = None;
    message.summary = None;
    message.cover = None;
    message.tags = None;
    message.mentions = None;
    message.deleted_at = Some(at);
}

/// Add a page of reactions to `all`; the request for the next page, if
/// there is one (§7.2: continue in the same direction).
pub(crate) fn collect(all: &mut Vec<Reaction>, page: Paged<Reaction>) -> Option<PageRequest> {
    all.extend(page.items);
    page.page
        .next_cursor
        .map(|next| PageRequest::after(next, Direction::Backward))
}

#[cfg(test)]
#[path = "apply_tests.rs"]
mod tests;
