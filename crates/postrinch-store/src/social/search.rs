//! Finding social messages by their words.

use std::collections::HashMap;

use super::messages::{CONTENT, MESSAGE};
use super::{SocialMessage, scoped};
use crate::{Store, StoreResult};

impl Store {
    /// The best `limit` full-text matches for `text` among every account's
    /// messages, best first. `text` is in rhypedb's `.matches` language.
    ///
    /// Only messages of a place that is here and reads are found: one of a
    /// place whose record does not read is passed over with it, as one
    /// whose place is not here yet (or no longer) is.
    pub fn search_social_messages(
        &self,
        text: &str,
        limit: usize,
    ) -> StoreResult<Vec<SocialMessage>> {
        let result = self
            .db
            .fulltext_search(CONTENT, "search_text", text, limit, None, None)?;
        let mut found = Vec::with_capacity(result.hits.len());
        let mut places: HashMap<String, bool> = HashMap::new();
        for hit in &result.hits {
            let Some(id) = self.link(CONTENT, hit.object_id, "message")? else {
                continue;
            };
            let Some(message) = self.decode_social_message(&self.get(MESSAGE, id)?)? else {
                continue;
            };
            let place = scoped(&message.account, &message.place);
            let shown = match places.get(&place) {
                Some(&shown) => shown,
                None => {
                    let shown = self
                        .social_place(&message.account, &message.place)?
                        .is_some();
                    places.insert(place, shown);
                    shown
                }
            };
            if shown {
                found.push(message);
            }
        }
        Ok(found)
    }
}
