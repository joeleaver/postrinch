//! Loading Social mode, on the loader's thread (loader.rs): the views, each
//! one's unread count and the groups its places are in, the open view's
//! places, and, while the view panel is open, every group and place to
//! choose from.

use std::collections::HashMap;

use postrinch_commands::Commands;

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
        let places = commands.social_view_places(&id);
        let Some(places) = load("load a Social view's places", &id).ended(places) else {
            continue;
        };
        groups.insert(id.clone(), marking_groups(entry, &places));
        if id == ask.open {
            open_places = places;
        }
    }
    // The open view's places are sent first: the header waits on them.
    state.social.places.send((ask.open, open_places));
    let places = load("list Social's places", "").ended(commands.social_place_refs());
    if let Some(places) = places {
        let here = places.iter().map(|p| Thing::place(&p.account, &p.id));
        state.social.here.send(here.collect());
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
}
