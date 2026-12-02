//! How far back each place of a stream goes (docs/ofscp.md "Scrolling
//! back"), on the loader's thread.
//!
//! What the engine says of a place comes of its cursors alone
//! ([`postrinch_social::older_below`]), so it is worked out from the place
//! as the stream read it, with nothing kept between loads: the answer is
//! always of the cursors the stream's messages were read with, never of
//! ones read before or after them.

use postrinch_commands::SocialPlaceInfo;
use postrinch_store::{PlaceRef, SocialAccountState, Store, social_account_key};

use crate::social_stream_older::{Reach, holds};
use crate::social_ui::place_ref;

/// The store, as the loader asks how far back places go.
#[derive(Clone)]
pub struct Reaches {
    store: Store,
}

impl std::fmt::Debug for Reaches {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reaches")
    }
}

impl Reaches {
    pub fn new(store: Store) -> Self {
        Self { store }
    }

    /// Those of `places` whose provider may have older messages, but for
    /// those of accounts that are not signed in and those to `skip`. Not on
    /// the window's thread: it reads the store.
    pub fn of(&self, places: &[&SocialPlaceInfo], skip: &[PlaceRef]) -> Vec<Reach> {
        let active: Vec<String> = match self.store.social_accounts() {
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
                    below: below(p)?,
                })
            })
            .collect()
    }
}

/// The time below which messages of `info`'s place may be missing, by its
/// cursors as read; `None` at its beginning, or when it can't be asked.
fn below(info: &SocialPlaceInfo) -> Option<i64> {
    postrinch_social::older_below(&info.place).flatten()
}

#[cfg(test)]
#[path = "social_stream_reach_tests.rs"]
mod tests;
