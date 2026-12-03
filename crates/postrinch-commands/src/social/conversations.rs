//! Private conversations as Messages lists them (§7.4): each with the
//! other person and the last thing either said, newest first.

use postrinch_store::{PlaceKind, SocialMessage, SocialPlace, social_account_key};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::overlay::client_ids;
use super::pages::order;
use super::places::SocialPlaceInfo;
use super::same_actor;
use crate::{CommandResult, Commands};

/// A private conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SocialConversation {
    /// Its place; the name is the other person's actor.
    pub place: SocialPlaceInfo,
    /// The last message, sent or still being sent; `None` where nothing
    /// was said yet.
    pub last: Option<SocialLast>,
}

/// The last message of a conversation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SocialLast {
    /// How its body starts, as plain text; empty for a message of files
    /// alone, or a deleted one.
    pub text: String,
    /// Whether the account itself wrote it.
    pub mine: bool,
    pub at: i64,
    pub deleted: bool,
    /// How many pictures and files it carries.
    pub files: usize,
}

impl Commands {
    /// The private conversations of every account this caller sees, the
    /// one something was last said in first.
    pub fn social_conversations(&self) -> CommandResult<Vec<SocialConversation>> {
        let mut out = Vec::new();
        for account in self.store.social_accounts()? {
            if !self.sees_social(&account.actor) {
                continue;
            }
            for place in self.store.social_places(&account.actor)? {
                if place.kind == PlaceKind::Conversation {
                    let last = self.last_said(&place)?;
                    let place = self.place_info(place)?;
                    out.push(SocialConversation { place, last });
                }
            }
        }
        // By id after the time, so that equals keep their order.
        out.sort_by_cached_key(|c| {
            let place = &c.place.place;
            let at = c.last.as_ref().map(|l| l.at).or(place.last_activity);
            (
                std::cmp::Reverse(at),
                place.account.clone(),
                place.id.clone(),
            )
        });
        Ok(out)
    }

    /// The last message of a conversation, replies and those being sent
    /// among them, with its pending changes made.
    fn last_said(&self, place: &SocialPlace) -> CommandResult<Option<SocialLast>> {
        let account = social_account_key(&place.account);
        let outbox = self.place_outbox(&account, &place.id)?;
        let kept = self.store.social_last_message(&account, &place.id)?;
        let sent = client_ids(kept.as_slice());
        let message = outbox
            .queued_all(&account, &place.id, &sent)
            .into_iter()
            .chain(kept.map(|m| outbox.lay_over(m)))
            .map(|item| item.message)
            .max_by(|a, b| order(a).cmp(&order(b)));
        message.map(|m| self.said(&m)).transpose()
    }

    fn said(&self, m: &SocialMessage) -> CommandResult<SocialLast> {
        let text = if m.deleted {
            String::new()
        } else {
            self.snippet(m)?
        };
        let files = match m.message.get("attachments").and_then(Value::as_array) {
            Some(files) if !m.deleted => files.len(),
            _ => 0,
        };
        Ok(SocialLast {
            text,
            mine: same_actor(&m.author, &m.account),
            at: m.created,
            deleted: m.deleted,
            files,
        })
    }
}
