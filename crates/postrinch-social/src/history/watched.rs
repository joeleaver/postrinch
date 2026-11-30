//! Events about messages that are not here, noted while an older page that
//! may have them is on its way: the page may have been made before them.

use std::collections::HashMap;

use postrinch_ofscp::ofscp_core::wire::{Message, Reaction, Timestamp};
use postrinch_store::social_account_key;

use super::asks::PlaceKey;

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
pub(crate) struct Watched {
    by_place: HashMap<PlaceKey, Vec<(String, Change)>>,
}

impl Watched {
    /// Note `change` of the message `id` of a place, if it is watched.
    pub(crate) fn note(&mut self, account: &str, place: &str, id: String, change: Change) {
        let key = (social_account_key(account), place.to_owned());
        if let Some(noted) = self.by_place.get_mut(&key) {
            noted.push((id, change));
        }
    }

    /// Watch a place; one watched already goes on being so.
    pub(super) fn start(&mut self, key: &PlaceKey) {
        self.by_place.entry(key.clone()).or_default();
    }

    /// No longer watch a place.
    pub(super) fn stop(&mut self, key: &PlaceKey) {
        self.by_place.remove(key);
    }

    /// Take the changes noted of the messages of a place `is_here` says
    /// are here now, in the order they came.
    pub(super) fn take<E>(
        &mut self,
        key: &PlaceKey,
        mut is_here: impl FnMut(&str) -> Result<bool, E>,
    ) -> Result<Vec<(String, Change)>, E> {
        let Some(noted) = self.by_place.get_mut(key) else {
            return Ok(Vec::new());
        };
        let (mut here, mut not) = (Vec::new(), Vec::new());
        for (id, change) in std::mem::take(noted) {
            if is_here(&id)? {
                here.push((id, change));
            } else {
                not.push((id, change));
            }
        }
        *noted = not;
        Ok(here)
    }
}
