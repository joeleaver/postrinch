//! Events about messages that are not here, noted while an older page that
//! may have them is on its way: the page may have been made before them.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard};

use postrinch_ofscp::ofscp_core::wire::{Message, Reaction, Timestamp};
use postrinch_store::social_account_key;

use super::asks::PlaceKey;
use crate::live::apply::tombstone;
use crate::sync::message::Held;

/// What an event says of a message.
#[derive(Debug)]
pub(crate) enum Change {
    /// It was edited, and is now this.
    Edited(Box<Message>),
    /// It was deleted, at this time.
    Deleted(Timestamp),
    /// All its reactions, as they now are.
    Reactions(Vec<Reaction>),
}

/// The places with a page on its way, each with what happened meanwhile to
/// messages of it that are not here, by the id each would be kept under.
#[derive(Debug, Default)]
pub(super) struct Watched {
    by_place: HashMap<PlaceKey, Vec<(String, Change)>>,
}

impl Watched {
    /// Watch a place; one watched already goes on being so.
    pub(super) fn start(&mut self, key: &PlaceKey) {
        self.by_place.entry(key.clone()).or_default();
    }

    /// No longer watch a place.
    pub(super) fn stop(&mut self, key: &PlaceKey) {
        self.by_place.remove(key);
    }
}

/// The right to keep what an event or a page says: one at a time has it,
/// over the look at what is here and the write that follows from it. What
/// is watched has a lock of its own, held for a moment, so that beginning
/// and ending a watch waits for no write.
pub(crate) struct Keeping<'a> {
    pub(super) _turn: MutexGuard<'a, ()>,
    pub(super) watched: &'a Mutex<Watched>,
}

impl Keeping<'_> {
    fn watched(&self) -> MutexGuard<'_, Watched> {
        self.watched.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Note `change` of the message `id` of a place, if it is watched.
    pub(crate) fn note(&self, account: &str, place: &str, id: String, change: Change) {
        let key = (social_account_key(account), place.to_owned());
        if let Some(noted) = self.watched().by_place.get_mut(&key) {
            noted.push((id, change));
        }
    }

    /// The message `id` of a place, which is here, now has other
    /// reactions: those noted before it was are no longer its.
    pub(crate) fn forget_reactions(&self, account: &str, place: &str, id: &str) {
        let key = (social_account_key(account), place.to_owned());
        if let Some(noted) = self.watched().by_place.get_mut(&key) {
            noted.retain(|(of, change)| of != id || !matches!(change, Change::Reactions(_)));
        }
    }

    /// `held`, a message of a page that would be kept as `id`, with what
    /// was noted of it since the page was asked for.
    pub(super) fn with_noted(&self, key: &PlaceKey, id: &str, mut held: Held) -> Held {
        let watched = self.watched();
        let noted = watched.by_place.get(key).into_iter().flatten();
        for (_, change) in noted.filter(|(of, _)| of == id) {
            match change {
                // The page may be the newer of the two.
                Change::Edited(edited) => {
                    let stands = edited.deleted_at.is_some()
                        || (held.message.deleted_at.is_none()
                            && held.message.edited_at <= edited.edited_at);
                    if stands {
                        held.message = (**edited).clone();
                    }
                }
                Change::Deleted(at) => {
                    if held.message.deleted_at.is_none() {
                        tombstone(&mut held.message, *at);
                    }
                }
                Change::Reactions(all) => held.reactions.clone_from(all),
            }
        }
        held
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::history::History;

    fn message(edited: Option<&str>, text: &str) -> Message {
        let mut message = json!({
            "id": "m1", "author": "bob@a.example", "type": "message",
            "content": { "text": text, "mime": "text/plain" },
            "attachments": [], "createdAt": "2026-01-01T12:00:00Z",
        });
        if let Some(at) = edited {
            message["editedAt"] = json!(at);
        }
        serde_json::from_value(message).unwrap()
    }

    fn text(held: &Held) -> Option<&str> {
        held.message.content.as_ref().map(|c| c.text.as_str())
    }

    #[test]
    fn a_page_takes_in_what_was_noted_of_its_messages() {
        let history = History::default();
        let key = ("ada@a.example".to_owned(), "p".to_owned());
        let held = |edited, text: &str| Held {
            holder: postrinch_ofscp::ofscp_core::Authority::canonicalize("a.example").unwrap(),
            message: message(edited, text),
            reactions: Vec::new(),
        };
        let note = |change| history.keeping().note(&key.0, &key.1, "m1".into(), change);
        let edit = |at, text| Change::Edited(Box::new(message(Some(at), text)));
        note(edit("2026-01-02T00:00:00Z", "unwatched"));
        history.watched().start(&key);
        note(edit("2026-01-03T00:00:00Z", "better"));
        let taken = |held| history.keeping().with_noted(&key, "m1", held);
        assert_eq!(text(&taken(held(None, "as made"))), Some("better"));
        let newer = held(Some("2026-01-04T00:00:00Z"), "best");
        assert_eq!(text(&taken(newer)), Some("best"));
        let other = history
            .keeping()
            .with_noted(&key, "m2", held(None, "as made"));
        assert_eq!(text(&other), Some("as made"));

        let reaction: Reaction = serde_json::from_value(json!({
            "id": "r1", "author": "bob@a.example", "key": "+1",
            "reference": { "type": "message", "id": "m1" },
            "createdAt": "2026-01-05T00:00:00Z",
        }))
        .unwrap();
        note(Change::Reactions(vec![reaction]));
        assert_eq!(taken(held(None, "as made")).reactions.len(), 1);
        history.keeping().forget_reactions(&key.0, &key.1, "m1");
        assert!(taken(held(None, "as made")).reactions.is_empty());

        // A delete told as a private message, which may say nothing of when
        // it was edited, is of any edit.
        let mut gone = message(None, "");
        tombstone(&mut gone, "2026-01-05T00:00:00Z".parse().unwrap());
        note(Change::Edited(Box::new(gone)));
        let newer = held(Some("2026-01-04T00:00:00Z"), "best");
        assert!(taken(newer).message.deleted_at.is_some());
        history.watched().stop(&key);
        history.watched().start(&key);
        note(Change::Deleted("2026-01-05T00:00:00Z".parse().unwrap()));
        assert_eq!(text(&taken(held(None, "as made"))), None);
    }
}
