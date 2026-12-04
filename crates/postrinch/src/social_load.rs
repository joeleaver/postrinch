//! Loading Social mode, on the loader's thread (loader.rs): the views, each
//! one's unread count and the groups its places are in, the open view's
//! places, the social accounts, and, while the view panel is open, every
//! group and place to choose from, as the editor's "To ▾" does every place;
//! in Drafts, the drafts it lists, with every place to name theirs.

use std::collections::HashMap;

use postrinch_commands::{BuiltInView, CommandResult, Commands, DRAFTS, MESSAGES, SocialPlaceInfo};
use postrinch_store::GroupFound;

use crate::notice_object::{Object, Thing};
use crate::social_shown::marking_groups;
use crate::social_ui::Choices;
use crate::state::State;

/// What Social wants loaded.
#[derive(Debug, Clone)]
pub struct Ask {
    /// The open view's id.
    pub open: String,
    /// Whether the panel is open, and wants what it offers.
    pub panel: bool,
    /// Whether the article and memo editor is open, and wants every
    /// place it may post to.
    pub writer: bool,
}

/// Load what `ask` wants into the window's signals. What loads is shown
/// even where some of it fails: a view whose places or count cannot be
/// read shows without them, and each failure is said until that loads.
pub fn answer(commands: &Commands, state: State, ask: Ask) {
    let load = |what: &'static str, of: &str| {
        let object = Object::new(of).of(Thing::SocialView(of.to_owned()));
        state.error.start_unasked(what, object)
    };
    let Some(views) = load("load Social's views", "").ended(commands.social_views()) else {
        return;
    };
    let mut tallies = HashMap::new();
    let mut groups = HashMap::new();
    let mut open_places = Vec::new();
    for entry in &views {
        let id = entry.view.id.clone();
        let tally = commands.social_view_tally(&id);
        if let Some(tally) = load("count a Social view", &id).ended(tally) {
            tallies.insert(id.clone(), tally);
        }
        let loading = load("load a Social view's places", &id);
        let read = if entry.built_in != Some(BuiltInView::AllChannels) {
            commands.social_view_places(&id)
        } else if id == ask.open {
            all_channels(commands, state)
        } else {
            // Not wanted now, so it having failed is nothing to say.
            loading.done();
            continue;
        };
        let Some(places) = loading.ended(read) else {
            continue;
        };
        groups.insert(id.clone(), marking_groups(entry, &places));
        if id == ask.open {
            open_places = places;
        }
    }
    // Every view says so when there are none.
    let loading = load("list the social accounts", "");
    if let Some(accounts) = loading.ended(commands.social_accounts()) {
        state.social.messages.accounts.send(accounts);
        state.social.messages.accounts_known.send(true);
    }
    if ask.open == MESSAGES {
        let loading = load("list the private conversations", MESSAGES);
        if let Some(list) = loading.ended(commands.social_conversations()) {
            state.social.conversations.send(Some(list));
        }
    }
    let drafts = ask.open == DRAFTS;
    // The open view's places are sent first: the header waits on them.
    state.social.places.send((ask.open, open_places));
    let places = load("list Social's places", "").ended(commands.social_place_refs());
    if let Some(places) = places {
        let here = places.iter().map(|p| Thing::place(&p.account, &p.id));
        state.social.here.send(here.collect());
    }
    let known = load("list Social's groups", "").ended(commands.social_group_refs());
    if let Some(known) = known {
        let here = known.iter().filter_map(|(at, found)| match found {
            GroupFound::Member => Some(Thing::group(&at.account, &at.uri)),
            GroupFound::Asked => None,
            GroupFound::Invite | GroupFound::Directory | GroupFound::Followed => {
                Some(Thing::unjoined(&at.account, &at.uri))
            }
        });
        state.social.groups_here.send(here.collect());
    }
    state.social.views.send(views);
    state.social.tallies.send(tallies);
    state.social.groups.send(groups);
    if ask.panel {
        let choices = commands.social_groups().and_then(|groups| {
            Ok(Choices {
                groups,
                places: commands.social_places()?,
            })
        });
        if let Some(choices) = load("load Social's groups and places", "").ended(choices) {
            state.social.choices.send(choices);
        }
    }
    // Proposals are published or discarded here: Social's changes reload them.
    crate::social_proposals::load(commands, state);
    if drafts {
        let loading = load("list your drafts", DRAFTS);
        if let Some(drafts) = loading.ended(commands.social_drafts()) {
            let listed = crate::social_drafts::listed(commands, drafts);
            state.social.drafts.send(Some(listed));
        }
    }
    if ask.writer || drafts {
        let places = load("list where a post can go", "").ended(commands.social_places());
        if let Some(places) = places {
            state.social.writer.places.send(places);
        }
    }
}

/// Load All channels: its groups, and the accounts that can join more. Its
/// places are every channel of its groups, as any may be opened from it.
fn all_channels(commands: &Commands, state: State) -> CommandResult<Vec<SocialPlaceInfo>> {
    let groups = commands.social_directory()?;
    let accounts = commands.social_accounts()?;
    let places = groups.iter().flat_map(|g| g.channels.clone()).collect();
    let join = state.social.join;
    join.accounts
        .send(accounts.into_iter().map(|a| a.actor).collect());
    join.groups.send(Some(groups));
    Ok(places)
}

#[cfg(test)]
#[path = "social_load_tests.rs"]
mod tests;
