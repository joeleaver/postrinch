use postrinch_commands::HOME;

use super::*;
use crate::social_test_world::{ADA, world};

fn home() -> Ask {
    Ask {
        open: HOME.into(),
        panel: false,
        writer: false,
    }
}

/// Every view, not only Messages, learns the accounts: with none, each
/// says how to add one (ui/social.rs).
#[test]
fn any_view_s_load_knows_the_accounts() {
    let w = world();
    let state = State::with(crate::appearance::Settings::default());
    let messages = state.social.messages;
    assert!(!messages.accounts_known.get());
    answer(&w.commands, state, home());
    assert!(messages.accounts_known.get());
    let actors = messages
        .accounts
        .with(|a| a.iter().map(|a| a.actor.clone()).collect::<Vec<_>>());
    assert_eq!(actors, [ADA]);
    w.store.remove_social_account(ADA).unwrap();
    answer(&w.commands, state, home());
    assert!(messages.accounts.with(Vec::is_empty));
}

/// The article and memo editor, open, is told every place it may post to,
/// whichever view is open.
#[test]
fn the_editor_open_learns_every_place_it_may_post_to() {
    let w = world();
    let state = State::with(crate::appearance::Settings::default());
    let places = state.social.writer.places;
    answer(&w.commands, state, home());
    assert!(places.with(Vec::is_empty), "not asked for");
    let ask = Ask {
        writer: true,
        ..home()
    };
    answer(&w.commands, state, ask);
    assert_eq!(places.get(), w.commands.social_places().unwrap());
}
