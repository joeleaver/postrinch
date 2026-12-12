//! Finding social messages by their words.

use std::collections::HashMap;

use rhypedb_engine::fulltext::FulltextHit;

use super::messages::{CONTENT, MESSAGE};
use super::{SocialMessage, scoped};
use crate::search_ready::search_error;
use crate::{Store, StoreResult};

impl Store {
    /// The best `limit` full-text matches for `text` among every account's
    /// messages, best first. `text` is in rhypedb's `.matches` language.
    ///
    /// Only messages of a place that is here and reads are found: one of a
    /// place whose record does not read is passed over with it, as one
    /// whose place is not here yet (or no longer) is. Matches passed over
    /// do not count toward `limit`: more are asked for until `limit` are
    /// found or there are no more.
    pub fn search_social_messages(
        &self,
        text: &str,
        limit: usize,
    ) -> StoreResult<Vec<SocialMessage>> {
        let mut places: HashMap<String, bool> = HashMap::new();
        let mut asked = limit;
        loop {
            let result = self
                .db
                .fulltext_search(CONTENT, "search_text", text, asked, None, None)
                .map_err(search_error)?;
            let found = self.shown_hits(&result.hits, limit, &mut places)?;
            if found.len() >= limit || result.hits.len() < asked {
                return Ok(found);
            }
            asked = asked.saturating_mul(2);
        }
    }

    /// The messages of `hits`, best first, but for those of a place not
    /// shown, up to `limit` of them. `places` remembers, by place key,
    /// whether each place asked about is shown.
    fn shown_hits(
        &self,
        hits: &[FulltextHit],
        limit: usize,
        places: &mut HashMap<String, bool>,
    ) -> StoreResult<Vec<SocialMessage>> {
        let mut found = Vec::with_capacity(hits.len().min(limit));
        for hit in hits {
            if found.len() == limit {
                break;
            }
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
