//! What is kept in memory of each unread message of a place whose timeline
//! is read (social/timeline.rs): what a view's tally, a notice and "read
//! all" ask of it, read from its scalars alone. Counting a view's unread
//! messages so decodes none of them; only a filter by tags or words, which
//! the message itself says, reads those it has not ruled out already.

use std::cmp::Reverse;

use super::messages::{MESSAGE, message_key};
use super::{KEY, SocialMessage, scoped};
use crate::codec::Fields;
use crate::keys::SEP;
use crate::{Store, StoreError, StoreResult};

/// An unread message as its scalars have it: what a view's filter needs
/// of it but its tags and words, and what its place's notices do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SocialUnreadFacts {
    /// Its id in its place.
    pub id: String,
    pub author: String,
    /// Its type (chat, memo, article, ...).
    pub kind: String,
    pub created: i64,
    /// Its place among its place's messages of the same instant.
    pub seq: i64,
    /// The id of the message it answers, in the same place.
    pub parent: Option<String>,
    pub deleted: bool,
    pub mentions_me: bool,
}

/// What a place's timeline keeps of one of its unread messages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Unread {
    pub(super) facts: SocialUnreadFacts,
    /// Whether its content is here: a put interrupted between its scalars
    /// and its content left it without (its repeat finishes it), and such
    /// a message counts as unread but is not read as a message yet.
    pub(super) whole: bool,
}

impl Unread {
    /// Of `message`, being kept whole.
    pub(super) fn of(message: &SocialMessage) -> Self {
        Self {
            facts: SocialUnreadFacts {
                id: message.id.clone(),
                author: message.author.clone(),
                kind: message.kind.clone(),
                created: message.created,
                seq: message.seq,
                parent: message.parent.clone(),
                deleted: message.deleted,
                mentions_me: message.mentions_me,
            },
            whole: true,
        }
    }
}

impl Store {
    /// What is kept of the message of `scalars`, as unread.
    pub(super) fn unread_of(&self, scalars: &Fields) -> StoreResult<Unread> {
        let key = scalars.str(KEY)?;
        let malformed = || StoreError::corrupt(MESSAGE, scalars.id(), format!("key {key:?}"));
        // "<account>␟<place>␟<id>": the id is what follows the place.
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
        Ok(Unread {
            facts: SocialUnreadFacts {
                id: id.to_owned(),
                author: scalars.str("author")?,
                kind: scalars.str("kind")?,
                created: scalars.datetime("created")?,
                seq: scalars.i64("seq")?,
                parent,
                deleted: scalars.bool("deleted")?,
                mentions_me: scalars.bool("mentions_me")?,
            },
            whole: !self.links(MESSAGE, scalars.id(), "content")?.is_empty(),
        })
    }

    /// A place's unread messages whose content is here, replies among
    /// them, newest first: those [`Store::social_unread_messages`] reads,
    /// without reading them.
    pub fn social_unread_facts(
        &self,
        account: &str,
        place: &str,
    ) -> StoreResult<Vec<SocialUnreadFacts>> {
        let timeline = self.timeline(&scoped(account, place), false)?;
        let mut found: Vec<SocialUnreadFacts> = timeline
            .unread
            .values()
            .filter(|u| u.whole)
            .map(|u| u.facts.clone())
            .collect();
        found.sort_unstable_by_key(|f| Reverse((f.created, f.seq)));
        Ok(found)
    }

    /// Who wrote the message `id` of a place, if it is here whole, as
    /// [`Store::social_message`] would say, without reading what it says.
    pub fn social_message_author(
        &self,
        account: &str,
        place: &str,
        id: &str,
    ) -> StoreResult<Option<String>> {
        let Some(scalars) = self.find(MESSAGE, KEY, &message_key(account, place, id))? else {
            return Ok(None);
        };
        if self.links(MESSAGE, scalars.id(), "content")?.is_empty() {
            return Ok(None);
        }
        Ok(Some(scalars.str("author")?))
    }
}
