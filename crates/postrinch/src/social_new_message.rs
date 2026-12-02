//! Starting a private conversation (the Social mockup's "Messages: new"):
//! who it is from and to, the people it offers while one types, and the
//! looking up of who was chosen. Nothing is sent by it: it opens a
//! conversation, whose composer sends.

use std::collections::HashMap;

use postrinch_commands::{SocialAccountInfo, SocialConversation};
use postrinch_social::{Groupmate, SocialError};
use postrinch_store::{PlaceRef, SocialAccountState, social_account_key};
use rinch::prelude::*;
use rinch::{Effect, batch, untracked};

use crate::social_accounts::on_engine;
use crate::social_add_flow::{domain_of, shown_actor};
use crate::social_join::OFF;
use crate::social_people::{People, name_of};
use crate::social_stream_shown::author_names;
use crate::social_ui::is_place;
use crate::state::State;

/// How many people are offered at once.
const OFFERED: usize = 8;

/// What Messages keeps besides its list and stream. `Copy`, like the
/// window's state.
#[derive(Clone, Copy)]
pub struct MessagesUi {
    /// The social accounts, loaded with Social's views.
    pub accounts: Signal<Vec<SocialAccountInfo>>,
    /// Whether they have been loaded yet: until then, none is not known to
    /// be none.
    pub accounts_known: Signal<bool>,
    /// There is no room for the list and a conversation side by side.
    pub narrow: Signal<bool>,
    /// Profile is open, about who the conversation shown is with.
    pub profile: Signal<bool>,
    /// A conversation is being started, in the conversation's place.
    pub picking: Signal<bool>,
    /// The account it is from.
    pub from: Signal<String>,
    /// What was typed for who it is to.
    pub to: Signal<String>,
    /// Whom Start writes to, of those offered: the first for what was
    /// typed, or whom the arrow keys went to. It stays who it is when
    /// others come to be offered.
    pub marked: Signal<Option<String>>,
    /// Why it could not be started.
    pub trouble: Signal<Option<String>>,
    /// Who was chosen is being looked up.
    pub busy: Signal<bool>,
    /// The conversation started, until it is listed and can be shown.
    awaited: Signal<Option<PlaceRef>>,
    /// The conversation last shown.
    pub shown: Signal<Option<PlaceRef>>,
    /// The conversation that was shown before.
    before: Signal<Option<PlaceRef>>,
    /// Who each account shares groups with, as last read, by account.
    pub mates: Signal<HashMap<String, Vec<Groupmate>>>,
    /// Counts what was looked up and given up, so that an answer for an
    /// earlier one opens nothing.
    turn: Signal<u64>,
}

impl MessagesUi {
    pub fn new() -> Self {
        Self {
            accounts: Signal::new(Vec::new()),
            accounts_known: Signal::new(false),
            narrow: Signal::new(false),
            profile: Signal::new(false),
            picking: Signal::new(false),
            from: Signal::new(String::new()),
            to: Signal::new(String::new()),
            marked: Signal::new(None),
            trouble: Signal::new(None),
            busy: Signal::new(false),
            awaited: Signal::new(None),
            shown: Signal::new(None),
            before: Signal::new(None),
            mates: Signal::new(HashMap::new()),
            turn: Signal::new(0),
        }
    }

    /// Put away what is open over or in place of a conversation.
    pub fn close(self) {
        self.profile.set(false);
        self.picking.set(false);
        self.reset();
    }

    fn reset(self) {
        self.give_up();
        self.to.set(String::new());
        self.marked.set(None);
        self.trouble.set(None);
    }

    /// Whoever is being looked up is wanted no more: another is being
    /// chosen, or nobody.
    fn give_up(self) {
        self.busy.set(false);
        self.awaited.set(None);
        self.turn.update(|n| *n += 1);
    }
}

/// Someone offered to write to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub user: String,
    pub name: String,
    /// A group shared with them, where no conversation is.
    pub group: Option<String>,
}

/// The address that was typed whole, if one was: it goes to them, whoever
/// else is offered.
pub fn whole(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let typed = typed.strip_prefix('@').unwrap_or(typed);
    typed
        .split_once('@')
        .is_some_and(|(handle, domain)| !handle.is_empty() && !domain.is_empty())
        .then(|| typed.to_owned())
}

/// The people offered to write to as `from` for what was typed: those it
/// has conversations with, the latest first, then those it shares a group
/// with.
pub fn offers(
    typed: &str,
    from: &str,
    conversations: &[SocialConversation],
    mates: &[Groupmate],
    people: &People,
) -> Vec<Offer> {
    let typed = typed.trim().to_lowercase();
    let typed = typed.strip_prefix('@').unwrap_or(&typed);
    let partners = conversations
        .iter()
        .filter(|c| c.place.place.account.eq_ignore_ascii_case(from))
        .map(|c| (c.place.name.as_str(), None, None));
    let mates = mates.iter().map(|m| {
        let group = m.group_name.as_deref();
        (m.user.as_str(), m.nickname.as_deref(), group)
    });
    let mut found: Vec<Offer> = Vec::new();
    for (user, nickname, group) in partners.chain(mates) {
        if user.eq_ignore_ascii_case(from) {
            continue;
        }
        if found.iter().any(|o| o.user.eq_ignore_ascii_case(user)) {
            continue;
        }
        let profile = name_of(people, from, user);
        let handle = author_names(user).0;
        let name = match nickname {
            Some(nickname) if profile == handle => nickname.to_owned(),
            _ => profile,
        };
        let matches = [name.as_str(), nickname.unwrap_or_default(), user]
            .iter()
            .any(|said| said.to_lowercase().contains(typed));
        if matches {
            found.push(Offer {
                user: user.to_owned(),
                name,
                group: group.map(str::to_owned),
            });
            if found.len() == OFFERED {
                break;
            }
        }
    }
    found
}

/// Whom Start writes to: the address typed whole, or else the one marked
/// of those offered. An address typed whole gives way only to the arrow
/// keys. Nobody, where the one marked is offered no more: another is not
/// written to in their place.
pub fn chosen(typed: &str, marked: Option<&str>, offered: &[Offer]) -> Option<String> {
    if let Some(marked) = marked {
        let offer = offered.iter().find(|o| o.user == marked)?;
        return Some(offer.user.clone());
    }
    whole(typed).or_else(|| {
        let first = (!typed.trim().is_empty()).then(|| offered.first())??;
        Some(first.user.clone())
    })
}

/// Why a conversation with `with` could not be started.
fn trouble(error: &SocialError, with: &str) -> String {
    match error {
        SocialError::NoSuchPerson(_) => {
            let (handle, domain) = (with.rsplit_once('@').map_or(with, |w| w.0), domain_of(with));
            format!("{domain} knows nobody called @{handle}. Check the address.")
        }
        SocialError::NotAnActor { .. } => {
            "Type an address, such as @name@provider.example.".to_owned()
        }
        SocialError::WithYourself(_) => "That is your own address.".to_owned(),
        SocialError::Unusable { actor, state } => off_line(*state, actor),
        error => format!(
            "The conversation could not be started. {}",
            postrinch_social::said(error)
        ),
    }
}

/// Why nothing can be written as `actor`.
pub fn off_line(state: SocialAccountState, actor: &str) -> String {
    let actor = shown_actor(actor);
    match state {
        SocialAccountState::ClockSkewed => format!(
            "This computer's clock is off, so nothing can be sent as {actor}. You can read what is here; set the clock, then sign in to write or get new messages."
        ),
        _ => format!(
            "{actor} is signed out. You can read what is here; sign in to write or get new messages."
        ),
    }
}

impl State {
    /// Whether a conversation can be started: there is an account to
    /// start it from.
    pub fn may_message(self) -> bool {
        self.social.messages.accounts.with(|a| !a.is_empty())
    }

    /// The pen: start a conversation, in the place of the one shown.
    pub fn start_message(self) {
        let ui = self.social.messages;
        if !self.may_message() {
            return;
        }
        self.close_social_panel();
        if ui.picking.get() {
            return;
        }
        let shown = self.social.open_tab();
        let accounts = ui.accounts.get();
        let of_shown = shown.as_ref().map(|p| p.account.as_str());
        let from = accounts
            .iter()
            .find(|a| of_shown.is_some_and(|of| of.eq_ignore_ascii_case(&a.actor)))
            .or_else(|| {
                let usable = |a: &&SocialAccountInfo| a.state == SocialAccountState::Active;
                accounts.iter().find(usable)
            })
            .or(accounts.first());
        let from = from.map(|a| a.actor.clone()).unwrap_or_default();
        batch(|| {
            self.choose_social_tab(None);
            ui.before.set(shown);
            ui.picking.set(true);
            ui.from.set(from);
        });
        self.read_mates(&ui.from.get());
    }

    /// Cancel: back to what was shown.
    pub fn cancel_message(self) {
        self.choose_social_tab(self.social.messages.before.get());
    }

    /// Start it as another account.
    pub fn message_from(self, actor: String) {
        let ui = self.social.messages;
        batch(|| {
            ui.give_up();
            ui.marked.set(None);
            ui.trouble.set(None);
            ui.from.set(actor);
        });
        self.read_mates(&ui.from.get());
    }

    /// Who to write to is typed.
    pub fn type_message_to(self, typed: String) {
        let ui = self.social.messages;
        batch(|| {
            ui.give_up();
            ui.marked.set(None);
            ui.trouble.set(None);
            ui.to.set(typed);
        });
    }

    /// The people offered now.
    pub fn message_offers(self) -> Vec<Offer> {
        let ui = self.social.messages;
        let (typed, from) = (ui.to.get(), ui.from.get());
        let key = social_account_key(&from);
        ui.mates.with(|mates| {
            let mates = mates.get(&key).map(Vec::as_slice).unwrap_or_default();
            self.social.conversations.with(|list| {
                let list = list.as_deref().unwrap_or_default();
                let people = self.social.people;
                people.with(|people| offers(&typed, &from, list, mates, people))
            })
        })
    }

    /// Whom Start writes to now.
    pub fn message_to(self) -> Option<String> {
        let ui = self.social.messages;
        let offered = self.message_offers();
        chosen(&ui.to.get(), ui.marked.get().as_deref(), &offered)
    }

    /// The arrow keys: to the next of those offered, or the one before.
    pub fn mark_message_to(self, step: isize) {
        let ui = self.social.messages;
        let offered = self.message_offers();
        let Some(last) = offered.len().checked_sub(1) else {
            return;
        };
        let now = self
            .message_to()
            .and_then(|to| offered.iter().position(|o| o.user == to));
        ui.give_up();
        let next = match now {
            Some(at) => at.saturating_add_signed(step).min(last),
            None if step > 0 => 0,
            None => last,
        };
        ui.trouble.set(None);
        ui.marked.set(Some(offered[next].user.clone()));
    }

    /// Start: look up who was chosen, and open the conversation with them.
    pub fn begin_message(self) {
        let ui = self.social.messages;
        if ui.busy.get() {
            return;
        }
        let Some(to) = self.message_to() else {
            if !ui.to.get().trim().is_empty() {
                let what = "Choose someone, or type an address, such as @name@provider.example.";
                ui.trouble.set(Some(what.to_owned()));
            }
            return;
        };
        let from = ui.from.get();
        let turn = ui.turn.get();
        ui.trouble.set(None);
        ui.busy.set(true);
        let (account, with) = (from.clone(), to.clone());
        let asked = on_engine(
            move |social| async move {
                social
                    .start_conversation(&account, &with)
                    .await
                    .map_err(|error| trouble(&error, &with))
            },
            move |answer| {
                self.message_began(turn, from, answer.unwrap_or_else(Err));
            },
        );
        if !asked {
            ui.busy.set(false);
            ui.trouble.set(Some(OFF.to_owned()));
        }
    }

    /// The conversation looked up at `turn` is there, or why
    /// not. One that was cancelled meanwhile is listed and not opened.
    fn message_began(self, turn: u64, account: String, answer: Result<String, String>) {
        let ui = self.social.messages;
        let ours = ui.turn.get() == turn;
        match answer {
            Ok(id) => {
                if ours {
                    ui.awaited.set(Some(PlaceRef { account, id }));
                }
                self.social.changed.update(|n| *n += 1);
            }
            Err(why) if ours => {
                ui.busy.set(false);
                ui.trouble.set(Some(why));
            }
            Err(_) => {}
        }
    }

    /// Show a conversation that was started once it is listed, hold on to
    /// whom Start writes to, and have the names of the people offered read.
    pub fn watch_messages(self) {
        let ui = self.social.messages;
        Effect::new(move || {
            if !ui.picking.get() || ui.marked.get().is_some() {
                return;
            }
            if ui.to.with(|typed| whole(typed).is_some()) {
                return;
            }
            if let Some(first) = self.message_to() {
                untracked(|| ui.marked.set(Some(first)));
            }
        });
        Effect::new(move || {
            let Some(place) = ui.awaited.get() else {
                return;
            };
            if self
                .social
                .open_places()
                .iter()
                .any(|p| is_place(p, &place))
            {
                untracked(|| self.choose_social_tab(Some(place)));
            }
        });
        let offered = Memo::new(move || {
            let on = ui.picking.get();
            let offers = if on {
                self.message_offers()
            } else {
                Vec::new()
            };
            offers.into_iter().map(|o| o.user).collect::<Vec<_>>()
        });
        Effect::new(move || {
            let people = offered.get();
            untracked(|| {
                let from = ui.from.get();
                self.know_people(
                    people
                        .into_iter()
                        .map(|user| (from.clone(), user))
                        .collect(),
                );
            });
        });
    }

    /// Read who `account` shares groups with.
    pub fn read_mates(self, account: &str) {
        let mates = self.social.messages.mates;
        let key = social_account_key(account);
        let actor = account.to_owned();
        on_engine(
            move |social| async move { social.groupmates(&actor).await },
            move |answer| match answer {
                Ok(Ok(found)) => mates.update(|m| drop(m.insert(key, found))),
                Ok(Err(error)) => tracing::debug!(%error, "who shares a group could not be read"),
                Err(error) => tracing::debug!(%error, "who shares a group could not be read"),
            },
        );
    }

    /// The groups `account` shares with `user`, by name, as last read.
    pub fn groups_shared(self, account: &str, user: &str) -> Vec<String> {
        self.social.messages.mates.with(|mates| {
            mates
                .get(&social_account_key(account))
                .into_iter()
                .flatten()
                .filter(|m| m.user.eq_ignore_ascii_case(user))
                .filter_map(|m| m.group_name.clone())
                .collect()
        })
    }

    /// Open Profile, or close it. An open panel closes, its changes kept.
    pub fn toggle_social_profile(self) {
        self.close_social_panel();
        let open = self.social.messages.profile;
        open.update(|o| *o = !*o);
        if open.get()
            && let Some(shown) = self.open_conversation()
        {
            self.read_mates(&shown.place.account);
        }
    }

    /// Why nothing can be written in Messages as `account`: its state,
    /// where that is not signed in.
    pub fn message_off(self, account: &str) -> Option<SocialAccountState> {
        if !self.in_messages() {
            return None;
        }
        self.social.messages.accounts.with(|accounts| {
            accounts
                .iter()
                .find(|a| a.actor.eq_ignore_ascii_case(account))
                .map(|a| a.state)
                .filter(|s| *s != SocialAccountState::Active)
        })
    }
}

#[cfg(test)]
#[path = "social_new_message_tests.rs"]
pub(crate) mod tests;
