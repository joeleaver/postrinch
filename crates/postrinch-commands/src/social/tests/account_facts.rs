//! What Settings says of a social account.

use postrinch_store::SocialProvider;

use super::*;
use crate::SocialAccountFacts;

#[test]
fn an_account_counts_its_groups_their_providers_and_followed_channels() {
    let world = world();
    world
        .store
        .put_social_provider(&SocialProvider {
            domain: "groups.example".into(),
            discovery: json!({ "provider": { "software": { "name": "Forumall" } } }),
            capabilities: json!({}),
            clock_offset_ms: 0,
        })
        .unwrap();
    let facts = world.commands.social_account_facts(ADA).unwrap();
    assert_eq!(
        facts,
        SocialAccountFacts {
            domain: "groups.example".into(),
            provider: Some("Forumall".into()),
            groups: 2,
            providers: 2,
            followed: 1,
        }
    );
    assert_eq!(facts.provider_line(), "Forumall · groups.example");
    assert_eq!(
        facts.groups_line(),
        "2 groups on 2 providers · 1 channel followed"
    );
}

#[test]
fn an_account_with_nothing_yet_says_so() {
    let world = world();
    world.store.remove_social_account(ADA).unwrap();
    world
        .store
        .put_social_account(&account(ADA, "Ada"))
        .unwrap();
    let facts = world.commands.social_account_facts(ADA).unwrap();
    assert_eq!(facts.provider_line(), "groups.example");
    assert_eq!(facts.groups_line(), "0 groups · 0 channels followed");
}
