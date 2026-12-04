//! The messages of places. A message's scalars are a `SocialMessage`
//! object, small because rhypedb copies it into each of its indexes; what
//! it says (the protocol message, its reactions, its search text) is its
//! `SocialMessageContent` (see `schema.rhype`).

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::ties::Arrival;
use super::timeline::At;
use super::unread_facts::Unread;
use super::{KEY, RECORD, ReactionSum, SocialMessage, scoped, social_account_key};
use crate::codec::{Fields, FieldsBuilder};
use crate::keys::SEP;
use crate::{Store, StoreError, StoreResult};

pub(crate) const MESSAGE: &str = "SocialMessage";
pub(crate) const CONTENT: &str = "SocialMessageContent";

/// What a message's content keeps in `record`.
#[derive(Serialize, Deserialize, PartialEq)]
struct Body {
    message: Value,
    reactions: Vec<ReactionSum>,
}

/// What keeping a message did ([`Store::put_social_message`]).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MessagePut {
    /// Whether it changed what is kept: a replayed event changes nothing.
    pub changed: bool,
    /// The client id of the account's queued post it took off the outbox,
    /// being that post's copy: the post is sent.
    pub settled: Option<String>,
}

pub(super) fn message_key(account: &str, place: &str, id: &str) -> String {
    format!("{}{SEP}{id}", scoped(account, place))
}

impl Store {
    /// Keep a message as its place has it, with the text full-text search
    /// finds it by (its plain text and its author's name). Returns whether
    /// that changed anything: a replayed event is not written again. A
    /// repeat of the same call finishes what an interrupted one left.
    ///
    /// A message of the account's own that carries the client id of a post
    /// queued to its place (`clientMessageId`) takes that post off the
    /// outbox, and says so ([`MessagePut::settled`]), whether or not the
    /// message itself changed: this is the one place a post leaves the
    /// outbox for being sent, however its copy arrived.
    ///
    /// [`SocialMessage::unread`] is taken only for a message not here yet,
    /// and never for the person's own:
    /// whether a kept one is read is the read marker's and the person's
    /// ([`Store::set_social_messages_read`],
    /// [`Store::set_social_message_unread`]), so an edit or a reaction
    /// arriving never makes a read message unread again.
    pub fn put_social_message(
        &self,
        message: &SocialMessage,
        search_text: &str,
    ) -> StoreResult<MessagePut> {
        self.social_locked(|| {
            // The message first: readers do not take the lock, so in
            // between one sees the post both queued and kept rather than
            // neither. Interrupted there, the post is sent again, and the
            // provider answers with this copy (§7.1, `clientMessageId`).
            let changed = self.write_social_message(message, search_text, Arrival::Newest)?;
            let settled = self.settle_own_post(message)?;
            Ok(MessagePut { changed, settled })
        })
    }

    /// Take off the outbox the account's queued post `message` is the copy
    /// of, if it is one, returning its client id. The client id is matched
    /// only on the account's own messages: others choose theirs, and may
    /// choose the same.
    pub(super) fn settle_own_post(&self, message: &SocialMessage) -> StoreResult<Option<String>> {
        let account = social_account_key(&message.account);
        if social_account_key(&message.author) != account {
            return Ok(None);
        }
        let Some(client_id) = message
            .message
            .get("clientMessageId")
            .and_then(Value::as_str)
        else {
            return Ok(None);
        };
        let settled = self.settle_social_post(&account, &message.place, client_id)?;
        Ok(settled.then(|| client_id.to_owned()))
    }

    /// Keep `message`; one not here yet comes, among its place's messages
    /// made in the same instant, where `arrival` says (social/ties.rs).
    pub(super) fn write_social_message(
        &self,
        message: &SocialMessage,
        search_text: &str,
        arrival: Arrival,
    ) -> StoreResult<bool> {
        let key = message_key(&message.account, &message.place, &message.id);
        let row = self.find(MESSAGE, KEY, &key)?;
        let kept = match &row {
            Some(scalars) => self.decode_social_message(scalars)?,
            None => None,
        };
        let account = social_account_key(&message.account);
        // As it reads back: by its account's key, read as it is here. What
        // the person wrote is never unread to them.
        let own = social_account_key(&message.author) == account;
        // Its row's, even one a put interrupted before its content wrote,
        // unless it was made at another instant (an edit can say so).
        let seq = match &row {
            Some(scalars) if scalars.datetime("created")? == message.created => {
                scalars.i64("seq")?
            }
            _ => self.seq_of_new(
                &scoped(&message.account, &message.place),
                message.created,
                arrival,
            )?,
        };
        let message = &SocialMessage {
            unread: kept
                .as_ref()
                .map_or(message.unread && !own, |kept| kept.unread),
            account,
            seq,
            ..message.clone()
        };
        if kept.as_ref() == Some(message)
            && self.social_search_text(&key)?.as_deref() == Some(search_text)
        {
            return Ok(false);
        }
        let parent = message
            .parent
            .as_ref()
            .map(|parent| message_key(&message.account, &message.place, parent));
        let scalars = FieldsBuilder::new()
            .str("place", scoped(&message.account, &message.place))
            .str("author", message.author.clone())
            .str("kind", message.kind.clone())
            .datetime("created", message.created)
            .i64("seq", message.seq)
            .opt_str("parent", parent)
            .bool("deleted", message.deleted)
            .bool("mentions_me", message.mentions_me)
            .bool("unread", message.unread);
        let id = self.social_put(MESSAGE, KEY, &key, scalars)?;
        let place = scoped(&message.account, &message.place);
        // What its place's timeline holds of it (social/timeline.rs)
        // changes once its content is here too: a timeline read and kept
        // meanwhile is told after. Anything failing once its scalars are
        // written has the timeline read again.
        let finished = self
            .finish_social_message(id, &key, own, kept.as_ref(), message, search_text)
            .and_then(|()| {
                self.change_timeline(&place, &key, row.is_some(), kept.as_ref(), message)
            });
        if finished.is_err() {
            self.timelines.forget(&place);
        }
        finished.map(|()| true)
    }

    /// What keeping `message` (`kept` before; `own` if the account wrote
    /// it) does once its scalars are written, as object `id`: its content.
    fn finish_social_message(
        &self,
        id: u64,
        key: &str,
        own: bool,
        kept: Option<&SocialMessage>,
        message: &SocialMessage,
        search_text: &str,
    ) -> StoreResult<()> {
        // The changes kept for one's own post deleted have nothing to edit.
        if own && message.deleted && kept.is_none_or(|k| !k.deleted) {
            self.remove_social_edits_of(&message.account, &message.place, &message.id)?;
        }
        let body = Body {
            message: message.message.clone(),
            reactions: message.reactions.clone(),
        };
        let content = FieldsBuilder::new()
            .str("search_text", search_text)
            .json(RECORD, &body);
        let create = content
            .clone()
            .str(KEY, key.to_owned())
            .relation("message", id);
        self.upsert(CONTENT, KEY, key, create.build(), content.build())?;
        Ok(())
    }

    /// Tell the timeline of `place` of `message`, kept whole as `key`:
    /// `kept` is what was here before, and `row` whether its scalars were.
    fn change_timeline(
        &self,
        place: &str,
        key: &str,
        row: bool,
        kept: Option<&SocialMessage>,
        message: &SocialMessage,
    ) -> StoreResult<()> {
        let unread = |m: &SocialMessage| m.unread.then(|| Unread::of(m));
        match kept {
            // Its fields were written by a put interrupted before its
            // content, maybe as they are no more.
            None if row => self.timelines.forget(place),
            Some(k) if k.created != message.created || k.parent != message.parent => {
                self.timelines.forget(place);
            }
            _ => {
                if kept.is_none() {
                    // It begins what is kept of its thread when what it
                    // answers isn't here. If replies kept here answer it,
                    // the order is read again: they may no longer begin
                    // their threads, or it may close a circle of them, as
                    // one that answers itself does (social/cycles.rs).
                    let begins = match &message.parent {
                        None => true,
                        Some(parent) => {
                            let parent = message_key(&message.account, &message.place, parent);
                            self.find(MESSAGE, KEY, &parent)?.is_none()
                        }
                    };
                    if !self.social_where(MESSAGE, "parent", key)?.is_empty() {
                        self.timelines.forget(place);
                    } else {
                        let at = At {
                            created: message.created,
                            seq: message.seq,
                            key: key.to_owned(),
                        };
                        self.timelines.added(place, at, begins);
                    }
                }
                if kept.map(unread) != Some(unread(message)) {
                    self.timelines.unread(place, key, unread(message));
                }
            }
        }
        Ok(())
    }

    /// The message `id` of a place.
    pub fn social_message(
        &self,
        account: &str,
        place: &str,
        id: &str,
    ) -> StoreResult<Option<SocialMessage>> {
        self.social_message_at(&message_key(account, place, id))
    }

    /// When the account last posted in a place, replies included: when
    /// the newest message it wrote there was made. `None` if it wrote
    /// none that is kept. Read through the author index, so it costs what
    /// the account has written, not what the place holds.
    pub fn social_last_posted(&self, account: &str, place: &str) -> StoreResult<Option<i64>> {
        let key = social_account_key(account);
        let in_place = scoped(account, place);
        // The author is kept as the provider spelled it, which is how the
        // account was signed in as (its record's actor), the spelling asked
        // with, or its key.
        let mut spellings = vec![account.to_owned(), key];
        if let Some(kept) = self.social_account(account)? {
            spellings.push(kept.actor);
        }
        spellings.sort();
        spellings.dedup();
        let mut last = None;
        for author in &spellings {
            for scalars in self.social_where(MESSAGE, "author", author)? {
                if scalars.str("place")? == in_place {
                    let created = scalars.datetime("created")?;
                    last = last.max(Some(created));
                }
            }
        }
        Ok(last)
    }

    fn social_message_at(&self, key: &str) -> StoreResult<Option<SocialMessage>> {
        match self.find(MESSAGE, KEY, key)? {
            Some(scalars) => self.decode_social_message(&scalars),
            None => Ok(None),
        }
    }

    fn social_search_text(&self, key: &str) -> StoreResult<Option<String>> {
        match self.find(CONTENT, KEY, key)? {
            Some(content) => content.opt_str("search_text"),
            None => Ok(None),
        }
    }

    /// Forget a message for good (its content goes with it, and the
    /// changes kept for it, if it is the account's own post: there is
    /// nothing left for them to change). A message its provider deleted is
    /// kept, marked [`SocialMessage::deleted`]. A place left with none
    /// forgets how far back its history was read: it is read again from
    /// the newest.
    pub fn remove_social_message(&self, account: &str, place: &str, id: &str) -> StoreResult<()> {
        self.social_locked(|| {
            let key = message_key(account, place, id);
            let here = self.social_where(MESSAGE, "place", &scoped(account, place))?;
            // Before the last goes: interrupted between, it is read again.
            if let [last] = &here[..]
                && last.str(KEY)? == key
            {
                self.forget_how_far_read(account, place)?;
            }
            self.social_remove(MESSAGE, KEY, &key)?;
            self.remove_social_edits_of(account, place, id)?;
            self.timelines.forget(&scoped(account, place));
            Ok(())
        })
    }

    /// Forget every message of `account`, whether or not its place is
    /// here (a message may come before its place, or be written while the
    /// account is being removed: that place forgets how far it was read,
    /// before they go). Returns how many went.
    pub(super) fn remove_social_messages_of(&self, account: &str) -> StoreResult<usize> {
        self.social_locked(|| {
            for place in self.all_social_place_ids(account)? {
                self.forget_how_far_read(account, &place)?;
            }
            let prefix = format!("{}{SEP}", social_account_key(account));
            let mut ids = Vec::new();
            for object in self.db.scan_type_projected(MESSAGE, &[KEY])? {
                let scalars = Fields::new(MESSAGE, object);
                if scalars.str(KEY)?.starts_with(&prefix) {
                    ids.push(scalars.id());
                }
            }
            for &id in &ids {
                self.db_delete(MESSAGE, id)?;
            }
            self.timelines.forget_all();
            Ok(ids.len())
        })
    }

    /// Forget every message of the place whose key is `place`.
    pub(super) fn remove_social_messages_of_place(&self, place: &str) -> StoreResult<usize> {
        let removed = self.social_remove_where(MESSAGE, "place", place)?;
        self.timelines.forget(place);
        Ok(removed)
    }

    /// The first `limit` of `scalars` that have their content, decoded.
    pub(super) fn decode_social_messages(
        &self,
        scalars: impl Iterator<Item = Fields>,
        limit: usize,
    ) -> StoreResult<Vec<SocialMessage>> {
        let mut found = Vec::new();
        for scalars in scalars {
            if found.len() == limit {
                break;
            }
            if let Some(message) = self.decode_social_message(&scalars)? {
                found.push(message);
            }
        }
        Ok(found)
    }

    /// A message from its scalars and content. `None` when its content is
    /// not here yet: a put was interrupted, and its repeat finishes it.
    pub(super) fn decode_social_message(
        &self,
        scalars: &Fields,
    ) -> StoreResult<Option<SocialMessage>> {
        let key = scalars.str(KEY)?;
        let Some(content) = self.find(CONTENT, KEY, &key)? else {
            return Ok(None);
        };
        let body: Body = content.json(RECORD)?;
        let malformed = || StoreError::corrupt(MESSAGE, scalars.id(), format!("key {key:?}"));
        let mut parts = key.splitn(3, SEP);
        let (Some(account), Some(place), Some(id)) = (parts.next(), parts.next(), parts.next())
        else {
            return Err(malformed());
        };
        let prefix = format!("{account}{SEP}{place}{SEP}");
        let parent = match scalars.opt_str("parent")? {
            Some(parent) => Some(
                parent
                    .strip_prefix(&prefix)
                    .ok_or_else(malformed)?
                    .to_owned(),
            ),
            None => None,
        };
        Ok(Some(SocialMessage {
            account: social_account_key(account),
            place: place.to_owned(),
            id: id.to_owned(),
            author: scalars.str("author")?,
            kind: scalars.str("kind")?,
            created: scalars.datetime("created")?,
            seq: scalars.i64("seq")?,
            parent,
            deleted: scalars.bool("deleted")?,
            mentions_me: scalars.bool("mentions_me")?,
            unread: scalars.bool("unread")?,
            message: body.message,
            reactions: body.reactions,
        }))
    }
}

/// Where a message comes among its place's, oldest least: when it was
/// made, then its place among those made in the same instant.
pub(super) fn order_of(scalars: &Fields) -> StoreResult<(i64, i64)> {
    Ok((scalars.datetime("created")?, scalars.i64("seq")?))
}
