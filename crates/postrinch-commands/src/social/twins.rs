//! One channel seen through several of the person's accounts: each of
//! those accounts keeps its own copy of the channel and of its messages,
//! a twin of the others. The person reads the channel once, so a view
//! shows it once, under one account ([`Commands::one_per_channel`]), and
//! reading or unreading a message there does the same to its twins
//! (`super::read`). A private conversation is never a twin: each side of
//! one is its own account's.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use postrinch_store::{PlaceKind, SocialPlace, social_account_key};

use crate::{CommandResult, Commands};

impl Commands {
    /// `places` with each channel once, in the place of its first copy.
    /// The copy kept is the one of the account the person last posted
    /// as there; else the account added first; else the first by name.
    pub(crate) fn one_per_channel(
        &self,
        places: Vec<SocialPlace>,
    ) -> CommandResult<Vec<SocialPlace>> {
        let mut copies: HashMap<&str, usize> = HashMap::new();
        for place in places.iter().filter(|p| p.kind == PlaceKind::Channel) {
            *copies.entry(place.id.as_str()).or_default() += 1;
        }
        if copies.values().all(|&n| n < 2) {
            return Ok(places);
        }
        let shared: Vec<String> = copies
            .into_iter()
            .filter(|(_, n)| *n > 1)
            .map(|(id, _)| id.to_owned())
            .collect();
        let added = self.accounts_added()?;
        let mut chosen: HashMap<String, (String, Rank)> = HashMap::new();
        for place in places.iter().filter(|p| shared.contains(&p.id)) {
            let key = social_account_key(&place.account);
            let rank = Rank {
                posted: self.store.social_last_posted(&place.account, &place.id)?,
                first: Reverse(added.get(&key).copied().unwrap_or(UNKNOWN)),
            };
            let better = chosen.get(&place.id).is_none_or(|(_, best)| rank > *best);
            if better {
                chosen.insert(place.id.clone(), (key, rank));
            }
        }
        let mut placed = HashSet::new();
        let mut out = Vec::with_capacity(places.len());
        for place in &places {
            let Some((account, _)) = chosen.get(&place.id) else {
                out.push(place.clone());
                continue;
            };
            // The chosen copy goes where the channel first came.
            if placed.insert(place.id.clone()) {
                let copy = places
                    .iter()
                    .find(|p| p.id == place.id && social_account_key(&p.account) == *account);
                out.push(copy.unwrap_or(place).clone());
            }
        }
        Ok(out)
    }

    /// The channel's copies in the person's other accounts that this
    /// caller sees. None for a conversation.
    pub(crate) fn channel_twins(&self, place: &SocialPlace) -> CommandResult<Vec<SocialPlace>> {
        if place.kind != PlaceKind::Channel {
            return Ok(Vec::new());
        }
        let own = social_account_key(&place.account);
        let mut twins = Vec::new();
        for account in self.store.social_accounts()? {
            if social_account_key(&account.actor) == own || !self.sees_social(&account.actor) {
                continue;
            }
            if let Some(twin) = self.store.social_place(&account.actor, &place.id)?
                && twin.kind == PlaceKind::Channel
            {
                twins.push(twin);
            }
        }
        Ok(twins)
    }

    /// Each account, by key, as it ranks by when it was added: one added
    /// earlier first, one added before that was kept after every other,
    /// then by name.
    fn accounts_added(&self) -> CommandResult<HashMap<String, Added>> {
        Ok(self
            .store
            .social_accounts()?
            .into_iter()
            .enumerate()
            .map(|(at, a)| {
                let added = (a.added.is_none(), a.added.unwrap_or(0), at);
                (social_account_key(&a.actor), added)
            })
            .collect())
    }
}

/// How an account ranks by when it was added, least first: whether that
/// is unknown, when, and its place by name.
type Added = (bool, i64, usize);

/// An account not kept (removed meanwhile): it ranks last.
const UNKNOWN: Added = (true, i64::MAX, usize::MAX);

/// How fit a copy of a channel is to be the one shown, best greatest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    /// When the person last posted as its account there.
    posted: Option<i64>,
    /// How its account ranks by when it was added, earliest best.
    first: Reverse<Added>,
}
