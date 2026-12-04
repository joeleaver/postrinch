//! An agent's proposals: it writes and discards only its own, and only
//! until the person saves one, whatever accounts it reaches.

use postrinch_store::{ContentKind, SocialProposal};

use super::*;

fn helper() -> SocialProposal {
    SocialProposal::new("Helper", Some("You asked for it.".into()))
}

/// A memo of Ada's `agent` proposed, saying `body`.
fn proposed(commands: &Commands, agent: &str, body: &str) -> postrinch_store::SocialDraft {
    let mut draft = commands
        .start_social_draft(ADA, None, None, ContentKind::Memo)
        .unwrap();
    draft.body = body.into();
    commands
        .propose_social_draft(&draft, SocialProposal::new(agent, None))
        .unwrap()
}

#[test]
fn what_the_person_saved_of_a_proposal_is_theirs() {
    let world = world();
    // An agent given every account has the window's own commands: the
    // rule holds for it too.
    let agent = &world.commands;
    let draft = proposed(agent, "Helper", "Round two is out.");

    // The agent changes its own, until the person saves it.
    let mut again = draft.clone();
    again.body = "Round two is out today.".into();
    agent.propose_social_draft(&again, helper()).unwrap();

    let mut theirs = world.commands.social_draft(&draft.id).unwrap().unwrap();
    theirs.body = "Round two shipped, and here is why.".into();
    world.commands.save_social_draft(&theirs).unwrap();

    again.body = "Overwritten".into();
    let error = refused(agent.propose_social_draft(&again, helper()));
    assert!(error.contains("the person's own"), "{error}");
    let error = refused(agent.discard_social_proposal(&draft.id, "Helper"));
    assert!(error.contains("the person's own"), "{error}");
    let kept = world.commands.social_draft(&draft.id).unwrap().unwrap();
    assert_eq!(kept.body, "Round two shipped, and here is why.");
    assert!(kept.proposal.unwrap().taken_over);
}

#[test]
fn an_agent_leaves_the_persons_drafts_and_other_agents_proposals_alone() {
    let world = world();
    let agent = &world.commands;
    let mut mine = world.draft(GENERAL, None, ContentKind::Chat, "Half a thought");
    mine = world.commands.save_social_draft(&mine).unwrap();
    mine.body = "Overwritten".into();
    let error = refused(agent.propose_social_draft(&mine, helper()));
    assert!(error.contains("the person's own"), "{error}");
    assert!(refused(agent.discard_social_proposal(&mine.id, "Helper")).contains("person's own"));

    let others = proposed(agent, "Scribe", "Scribe's words");
    let error = refused(agent.propose_social_draft(&others, helper()));
    assert!(error.contains("Scribe's proposal"), "{error}");
    let error = refused(agent.discard_social_proposal(&others.id, "Helper"));
    assert!(error.contains("Scribe's proposal"), "{error}");
    agent.discard_social_proposal(&others.id, "Scribe").unwrap();
    assert!(world.commands.social_draft(&others.id).unwrap().is_none());
    assert_eq!(
        world.commands.social_draft(&mine.id).unwrap().unwrap().body,
        "Half a thought"
    );
}

#[test]
fn the_persons_save_makes_no_proposal_and_an_agent_none_of_another_account() {
    let world = world();
    let mut draft = world.draft(GENERAL, None, ContentKind::Chat, "hi");
    draft.proposal = Some(helper());
    let saved = world.commands.save_social_draft(&draft).unwrap();
    assert_eq!(saved.proposal, None, "only an agent's proposal names one");

    // Ada's proposal, to an agent given only Carl's account, is no draft
    // at all.
    let adas = proposed(&world.commands, "Helper", "Ada's");
    let carls = world.commands.limited(&[], &[CARL]);
    let missing =
        |id: &str| refused(carls.discard_social_proposal(id, "Helper")).replace(id, "<id>");
    assert_eq!(missing(&adas.id), missing("no-such-draft"));
    let unknown = |account: &str| {
        let mut taken = adas.clone();
        (taken.account, taken.body) = (account.into(), "Carl's agent's".into());
        refused(carls.propose_social_draft(&taken, helper())).replace(account, "<account>")
    };
    assert_eq!(unknown(ADA), unknown("nobody@nowhere.example"));
    assert_eq!(
        world.commands.social_draft(&adas.id).unwrap().unwrap().body,
        "Ada's"
    );
}
