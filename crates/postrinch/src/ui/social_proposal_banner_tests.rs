//! The banner over an agent's proposal, in a window of its own, off
//! screen.

use postrinch_model::Proposal;
use postrinch_store::{ContentKind, SocialDraft};
use rinch::testing::TestApp;

use super::*;

fn draft(id: &str, proposal: Option<Proposal>) -> SocialDraft {
    SocialDraft {
        id: id.into(),
        account: "ada@groups.example".into(),
        place: None,
        reply_to: None,
        updated: 0,
        kind: ContentKind::Memo,
        title: None,
        body: "Shipped.".into(),
        tags: Vec::new(),
        cover: None,
        attachments: Vec::new(),
        edits: None,
        proposal,
    }
}

fn window(open: Signal<Option<String>>) -> (State, TestApp) {
    let state = State::with(crate::appearance::Settings::default());
    let mut app = TestApp::builder(move |__scope| {
        rsx! {
            div {
                style { {crate::ui::compose::CSS} {CSS} }
                {social_proposal_banner(__scope, state, open, "Publish")}
            }
        }
    })
    .size(600, 300)
    .mount();
    app.settle();
    (state, app)
}

#[test]
fn a_proposal_names_its_agent_and_its_reason_and_the_persons_draft_has_none() {
    let open = Signal::new(Some("theirs".to_owned()));
    let (state, mut app) = window(open);
    state.social.proposals.set(vec![draft(
        "theirs",
        Some(Proposal {
            agent: "Helper".into(),
            reason: Some("You said you'd post the release notes.".into()),
        }),
    )]);
    app.settle();
    let shown = app.text(".spb");
    assert!(shown.contains("Helper proposed this"), "{shown}");
    assert!(shown.contains("when you press Publish"), "{shown}");
    assert!(shown.contains("release notes"), "{shown}");

    // The person's own draft open: no banner.
    open.set(Some("mine".to_owned()));
    app.settle();
    assert!(app.query(".compose-banner").is_none());

    // Published: the proposal is gone from those loaded, and so is its banner.
    open.set(Some("theirs".to_owned()));
    state.social.proposals.set(Vec::new());
    app.settle();
    assert!(app.query(".compose-banner").is_none());
}

#[test]
fn a_proposal_without_a_reason_shows_no_reason() {
    let open = Signal::new(Some("theirs".to_owned()));
    let (state, mut app) = window(open);
    state.social.proposals.set(vec![draft(
        "theirs",
        Some(Proposal {
            agent: "Helper".into(),
            reason: None,
        }),
    )]);
    app.settle();
    assert!(app.query(".compose-banner").is_some());
    assert!(app.query(".compose-reason").is_none());
}
