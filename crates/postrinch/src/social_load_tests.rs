use postrinch_commands::HOME;

use super::*;
use crate::social_test_world::{ADA, world};

fn home() -> Ask {
    Ask {
        open: HOME.into(),
        panel: false,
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
