//! How far back each place of a stream goes, read from the engine on the
//! loader's thread (docs/ofscp.md "Scrolling back").
//!
//! The engine reads when every message of a place was made to say it, so
//! what it said is kept until the place's cursors for older pages change,
//! which each page kept changes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use postrinch_commands::SocialPlaceInfo;
use postrinch_social::Social;
use postrinch_store::{PlaceCursors, PlaceRef, SocialAccountState, social_account_key};
use tokio::runtime::Handle;

use crate::social_stream_older::{Reach, holds};
use crate::social_ui::place_ref;

/// What the engine said of each place, by account and place.
pub type Known = Arc<Mutex<HashMap<(String, String), (Older, Option<i64>)>>>;

/// Where a place's older pages start, which says whether what is kept of
/// how far it goes back still holds.
#[derive(Debug, Clone, PartialEq)]
pub struct Older {
    older: Option<String>,
    complete: bool,
    older_sent: Option<String>,
    sent_complete: bool,
}

impl Older {
    fn of(cursors: &PlaceCursors) -> Self {
        Self {
            older: cursors.older.clone(),
            complete: cursors.complete,
            older_sent: cursors.older_sent.clone(),
            sent_complete: cursors.sent_complete,
        }
    }

    /// Whether a page was ever kept of it: until then its messages may
    /// come and go with no cursor to tell.
    fn known(&self) -> bool {
        self.older.is_some() || self.complete
    }
}

/// The engine, as the loader asks it how far back places go.
#[derive(Clone)]
pub struct Reaches {
    social: Social,
    runtime: Handle,
    known: Known,
}

impl std::fmt::Debug for Reaches {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reaches")
    }
}

impl Reaches {
    pub fn new(social: Social, runtime: Handle, known: Known) -> Self {
        Self {
            social,
            runtime,
            known,
        }
    }

    /// Those of `places` whose provider may have older messages, but for
    /// those of accounts that are not signed in and those to `skip`. Not on
    /// the window's thread: it waits for the store.
    pub fn of(&self, places: &[&SocialPlaceInfo], skip: &[PlaceRef]) -> Vec<Reach> {
        let active: Vec<String> = match self.social.store().social_accounts() {
            Ok(accounts) => accounts
                .iter()
                .filter(|a| a.state == SocialAccountState::Active)
                .map(|a| social_account_key(&a.actor))
                .collect(),
            Err(error) => {
                tracing::warn!(%error, "the social accounts could not be read");
                return Vec::new();
            }
        };
        places
            .iter()
            .filter(|p| active.contains(&social_account_key(&p.place.account)))
            .filter(|p| !holds(skip, &place_ref(p)))
            .filter_map(|p| {
                Some(Reach {
                    place: place_ref(p),
                    below: self.below(p)?,
                })
            })
            .collect()
    }

    /// The time below which messages of `info`'s place may be missing.
    fn below(&self, info: &SocialPlaceInfo) -> Option<i64> {
        let place = &info.place;
        let key = (social_account_key(&place.account), place.id.clone());
        let older = Older::of(&place.cursors);
        {
            let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some((at, below)) = known.get(&key)
                && *at == older
            {
                return *below;
            }
        }
        let below = match self
            .runtime
            .block_on(self.social.older_below(&place.account, &place.id))
        {
            Ok(below) => below,
            // Left meanwhile, or it can't be read: nothing to ask for now.
            Err(error) => {
                tracing::debug!(%error, place = place.id, "how far back it goes is not known");
                return None;
            }
        };
        if older.known() && below != Some(i64::MAX) {
            self.known
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(key, (older, below));
        }
        below
    }
}

#[cfg(test)]
#[path = "social_stream_reach_tests.rs"]
mod tests;
