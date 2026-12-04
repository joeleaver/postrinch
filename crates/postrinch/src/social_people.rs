//! The people of private conversations as the window names them: their
//! profiles' names and their presence, as the engine knows them
//! (`postrinch_social::people`, `live::presence`), by account. What the
//! engine's events change is changed here, without a reload.

use std::collections::HashMap;

use postrinch_model::{name_for_window, names_look_alike};
use postrinch_ofscp::ofscp_core::wire::Availability;
use postrinch_social::{LiveEvent, Social};
use postrinch_store::social_account_key;
use rinch::prelude::*;
use rinch::{Effect, untracked};

use crate::social_accounts::on_engine;
use crate::social_stream_shown::author_names;
use crate::state::{State, View};

/// What is known of a person.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Known {
    /// Their profile's name; `None` until it is read, and where they give
    /// none.
    pub name: Option<String>,
    /// Their profile's about line.
    pub bio: Option<String>,
    /// `None` while it is not known.
    pub presence: Option<Availability>,
}

/// What each account knows of people, by [`key`].
pub type People = HashMap<(String, String), Known>;

/// An account and a person, in one spelling.
pub fn key(account: &str, user: &str) -> (String, String) {
    (social_account_key(account), social_account_key(user))
}

/// What to call `user`: their profile's name, or the handle until there is
/// one.
pub fn name_of(people: &People, account: &str, user: &str) -> String {
    people
        .get(&key(account, user))
        .and_then(|known| known.name.clone())
        .unwrap_or_else(|| author_names(user).0)
}

/// Whether someone other than `user` that `account` knows has a name that
/// looks like `name`.
fn shares_name(people: &People, account: &str, user: &str, name: &str) -> bool {
    let (of, me) = key(account, user);
    people.keys().any(|(a, other)| {
        *a == of && *other != me && names_look_alike(&name_of(people, account, other), name)
    })
}

/// What the engine knows of `user` now.
fn known(social: &Social, account: &str, user: &str) -> Known {
    let person = social.person(account, user).unwrap_or_default();
    Known {
        name: person.name,
        bio: person.bio,
        presence: social.presence(account, user).map(|p| p.availability),
    }
}

/// Keep what `event` (`None` for events missed) changed of people.
pub fn note_people(people: Signal<People>, event: Option<&LiveEvent>, social: &Social) {
    let social = social.clone();
    match event {
        Some(LiveEvent::Person { account, user } | LiveEvent::Presence { account, user, .. }) => {
            let (account, user) = (account.clone(), user.clone());
            people.update_send(move |p| {
                let known = known(&social, &account, &user);
                p.insert(key(&account, &user), known);
            });
        }
        // What a session saw is known no longer once it ends.
        Some(
            LiveEvent::Connected { account, .. }
            | LiveEvent::Disconnected { account, .. }
            | LiveEvent::AccountState { account, .. },
        ) => {
            let of = social_account_key(account);
            people.update_send(move |p| refresh(p, &social, Some(&of)));
        }
        None => people.update_send(move |p| refresh(p, &social, None)),
        Some(_) => {}
    }
}

/// Read again what the engine knows of everyone here, of one account or of
/// each.
fn refresh(people: &mut People, social: &Social, account: Option<&str>) {
    for ((of, user), kept) in people.iter_mut() {
        if account.is_none_or(|account| account == of) {
            *kept = known(social, of, user);
        }
    }
}

impl State {
    /// What to call `user`, as `account` knows them, made safe to show.
    pub fn person_name(self, account: &str, user: &str) -> String {
        self.social
            .people
            .with(|people| name_for_window(&name_of(people, account, user)))
    }

    /// What to call `user` where their name stands alone, as a composer's
    /// "Posting to" and a thread's subtitle do: their name, and their
    /// address after it while someone else `account` knows has a name that
    /// looks alike.
    pub fn person_label(self, account: &str, user: &str) -> String {
        self.social.people.with(|people| {
            let name = name_of(people, account, user);
            let shown = name_for_window(&name);
            if shares_name(people, account, user, &name) {
                let address = name_for_window(&author_names(user).1);
                format!("{shown} ({address})")
            } else {
                shown
            }
        })
    }

    /// `user`'s about line, as `account` read it.
    pub fn person_bio(self, account: &str, user: &str) -> Option<String> {
        self.social
            .people
            .with(|people| people.get(&key(account, user))?.bio.clone())
    }

    /// `user`'s presence, as `account` knows it.
    pub fn presence_of(self, account: &str, user: &str) -> Option<Availability> {
        self.social
            .people
            .with(|people| people.get(&key(account, user))?.presence.clone())
    }

    /// Have the engine read the profiles of the people listed while Social
    /// is shown, and take over what it knows of them already. It reads
    /// each rarely, however often it is asked.
    pub fn learn_social_people(self) {
        let shown = Memo::new(move || self.view.get() == View::Social);
        let people = Memo::new(move || {
            self.social.conversations.with(|list| {
                list.iter()
                    .flatten()
                    .map(|c| (c.place.place.account.clone(), c.place.name.clone()))
                    .collect::<Vec<_>>()
            })
        });
        Effect::new(move || {
            // A connection may reach who couldn't be.
            self.social.accounts.connected.get();
            if !shown.get() {
                return;
            }
            let people = people.get();
            untracked(|| self.know_people(people));
        });
    }

    /// Take over what the engine knows of `people` (each an account and
    /// whom it sees), and have it read the profiles it is time for.
    pub fn know_people(self, people: Vec<(String, String)>) {
        let Some(sync) = crate::actions::sync() else {
            return;
        };
        let kept: People = people
            .iter()
            .map(|(account, user)| (key(account, user), known(&sync.social, account, user)))
            .collect();
        if self
            .social
            .people
            .with(|p| kept.iter().any(|(k, v)| p.get(k) != Some(v)))
        {
            self.social.people.update(|p| p.extend(kept));
        }
        for (account, user) in people {
            learn(account, user);
        }
    }
}

/// Have the engine read `user`'s profile, if it is time.
fn learn(account: String, user: String) {
    on_engine(
        move |social| async move {
            if let Err(error) = social.learn_person(&account, &user).await {
                tracing::debug!(%account, %user, %error, "a profile could not be read");
            }
        },
        |_| {},
    );
}
