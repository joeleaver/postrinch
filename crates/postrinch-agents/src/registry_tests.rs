//! The agents file's tests.

use super::*;

#[test]
fn a_key_finds_its_agent_until_it_is_removed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("agents.json");
    let mut agents = Agents::load(&path).unwrap();
    let work = EmailAddress::parse("work@example.org").unwrap();
    let (agent, key) = agents
        .create("Claude Desktop", Reach::mail(vec![work]))
        .unwrap();
    assert!(key.starts_with("postrinch_agent_"));
    assert!(matches!(
        agents.create("claude desktop", Reach::Every),
        Err(RegistryError::NameTaken(_))
    ));

    let again = Agents::load(&path).unwrap();
    assert_eq!(again.find_by_key(&key).map(|a| &a.id), Some(&agent.id));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(
        !text.contains(&key[key.len() - 20..]),
        "the key is not kept"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    let mut wrong = key.clone();
    wrong.pop();
    wrong.push(if key.ends_with('A') { 'B' } else { 'A' });
    assert!(again.find_by_key(&wrong).is_none());
    assert!(again.find_by_key("postrinch_agent_nope_x").is_none());

    assert_eq!(agents.free_name("claude desktop"), "claude desktop 2");
    assert_eq!(agents.free_name("Cursor"), "Cursor");
    agents.set_reach(&agent.id, Reach::Every).unwrap();
    let setup = Setup {
        app: App::Claude,
        entry: "postrinch-claude-desktop".into(),
    };
    agents.set_setup(&agent.id, Some(setup.clone())).unwrap();
    let again = Agents::load(&path).unwrap();
    assert_eq!(again.list()[0].reach, Reach::Every);
    assert_eq!(again.list()[0].setup, Some(setup));

    agents.remove("Claude Desktop").unwrap().unwrap();
    assert!(Agents::load(&path).unwrap().find_by_key(&key).is_none());
}

#[test]
fn a_removed_account_goes_from_what_agents_see() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("agents.json");
    let mut agents = Agents::load(&path).unwrap();
    let [gone, here] =
        ["gone@example.org", "here@example.org"].map(|a| EmailAddress::parse(a).unwrap());
    let both = Reach::mail(vec![gone.clone(), here.clone()]);
    agents.create("Both", both).unwrap();
    agents
        .create("One", Reach::mail(vec![gone.clone()]))
        .unwrap();
    agents.create("All", Reach::Every).unwrap();
    assert!(agents.forget_accounts(|a| *a == gone).unwrap());
    assert!(!agents.forget_accounts(|a| *a == gone).unwrap());

    let again = Agents::load(&path).unwrap();
    let reach: Vec<_> = again.list().iter().map(|a| a.reach.clone()).collect();
    // Never every account, which an agent that saw one was not given.
    let expected = [
        Reach::mail(vec![here]),
        Reach::mail(Vec::new()),
        Reach::Every,
    ];
    assert_eq!(reach, expected);
    assert!(!std::fs::read_to_string(&path).unwrap().contains("gone@"));
}

#[test]
fn a_removed_social_account_goes_from_what_agents_see() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("agents.json");
    let mut agents = Agents::load(&path).unwrap();
    let work = EmailAddress::parse("joe@forumall.app").unwrap();
    let chosen = Chosen {
        mail: vec![work.clone()],
        social: vec!["Joe@Forumall.app".into(), "ada@ofscp.org".into()],
    };
    agents.create("Both", Reach::Only(chosen)).unwrap();
    agents.create("All", Reach::Every).unwrap();
    let gone = |a: &str| a.eq_ignore_ascii_case("joe@forumall.app");
    assert!(agents.forget_social_accounts(gone).unwrap());
    assert!(!agents.forget_social_accounts(gone).unwrap());

    let again = Agents::load(&path).unwrap();
    let reach: Vec<_> = again.list().iter().map(|a| a.reach.clone()).collect();
    // The mail account of the same address stays.
    let left = Chosen {
        mail: vec![work],
        social: vec!["ada@ofscp.org".into()],
    };
    assert_eq!(reach, [Reach::Only(left), Reach::Every]);
}

#[test]
fn the_social_accounts_not_here_are_named_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut agents = Agents::load(&dir.path().join("agents.json")).unwrap();
    let chosen = |social: &[&str]| {
        Reach::Only(Chosen {
            mail: vec![],
            social: social.iter().map(|s| s.to_string()).collect(),
        })
    };
    agents
        .create("One", chosen(&["Gone@Forumall.app", "ada@ofscp.org"]))
        .unwrap();
    agents
        .create("Two", chosen(&["gone@forumall.app"]))
        .unwrap();
    agents.create("All", Reach::Every).unwrap();
    let here = |a: &str| a.eq_ignore_ascii_case("ada@ofscp.org");
    assert_eq!(agents.social_accounts_not(here), ["Gone@Forumall.app"]);
}
