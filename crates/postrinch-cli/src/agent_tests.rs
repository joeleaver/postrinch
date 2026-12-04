//! Agents and the social accounts added from the command line.

use postrinch_agents::{Agents, Chosen, Reach};
use postrinch_store::{SocialAccount, SocialAccountState, Store};

use super::forget_social_at;

fn given(path: &std::path::Path, actor: &str) {
    let mut agents = Agents::load(path).unwrap();
    let reach = Reach::Only(Chosen {
        mail: vec![],
        social: vec![actor.into()],
    });
    agents.create("Helper", reach).unwrap();
}

fn social(path: &std::path::Path) -> Vec<String> {
    match &Agents::load(path).unwrap().list()[0].reach {
        Reach::Only(chosen) => chosen.social.clone(),
        Reach::Every => panic!("limited"),
    }
}

#[test]
fn an_account_added_again_after_its_removal_is_given_to_no_agent() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("store")).unwrap();
    let path = dir.path().join("agents.json");
    given(&path, "Ada@Groups.example");
    forget_social_at(&path, &store, "ada@GROUPS.example").unwrap();
    assert!(social(&path).is_empty());
}

#[test]
fn an_account_still_here_keeps_its_agents() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("store")).unwrap();
    store
        .put_social_account(&SocialAccount {
            actor: "ada@groups.example".into(),
            state: SocialAccountState::Active,
            profile: None,
            settings: None,
            key_id: None,
            added: None,
            read_guessed: Default::default(),
            keeps_read_markers: false,
        })
        .unwrap();
    let path = dir.path().join("agents.json");
    given(&path, "ada@groups.example");
    // Adding it again, however it is spelled, is refused after this: its
    // agents keep it.
    forget_social_at(&path, &store, "Ada@GROUPS.example").unwrap();
    assert_eq!(social(&path), ["ada@groups.example"]);
}
