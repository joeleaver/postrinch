use postrinch_model::Proposal;
use postrinch_store::{ContentKind, SocialDraft};

use super::{notice_title, proposed};

fn draft(kind: ContentKind, title: Option<&str>, body: &str, agent: Option<&str>) -> SocialDraft {
    SocialDraft {
        id: "d1".into(),
        account: "ada@groups.example".into(),
        place: None,
        reply_to: None,
        updated: 0,
        kind,
        title: title.map(str::to_owned),
        body: body.into(),
        tags: Vec::new(),
        cover: None,
        attachments: Vec::new(),
        edits: None,
        proposal: agent.map(|agent| Proposal {
            agent: agent.into(),
            reason: None,
        }),
    }
}

#[test]
fn only_what_an_agent_proposed_is_waiting() {
    let drafts = vec![
        draft(ContentKind::Chat, None, "mine", None),
        draft(ContentKind::Chat, None, "its", Some("Helper")),
    ];
    let waiting = proposed(drafts);
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].body, "its");
}

#[test]
fn a_notice_names_the_agent_and_what_it_wrote() {
    let article = draft(
        ContentKind::Article,
        Some("Round two"),
        "# Why",
        Some("Helper"),
    );
    assert_eq!(notice_title(&article), "Helper proposed a post: Round two");
    let line = draft(
        ContentKind::Chat,
        None,
        "  Sure,\nI'll send   it  ",
        Some("Helper"),
    );
    assert_eq!(
        notice_title(&line),
        "Helper proposed a message: Sure, I'll send it"
    );
    let empty = draft(ContentKind::Memo, Some(" "), "", Some("Helper"));
    assert_eq!(
        notice_title(&empty),
        "Helper proposed a post: (nothing written yet)"
    );
}

#[test]
fn a_long_proposal_is_cut_in_its_notice() {
    let long = "word ".repeat(40);
    let memo = draft(ContentKind::Memo, None, &long, Some("Helper"));
    let title = notice_title(&memo);
    assert!(title.ends_with('\u{2026}'), "{title}");
    assert!(title.chars().count() < 100, "{title}");
}
