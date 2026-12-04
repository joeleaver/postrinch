//! What an agent changes in Social: drafts it proposes to the person, read
//! markers and views. It publishes and sends nothing, and the person's own
//! drafts are theirs.

use postrinch_agents::social_view_shape::{SocialViewShape, ViewPlace};
use postrinch_agents::{Chosen, Reach, SocialCall};
use postrinch_store::ContentKind;
use serde_json::{Value, json};

use crate::social;
use crate::world::{ADA, CARL, GENERAL, World};

/// A new draft of `kind` from `account`, for `place`, with `body`.
fn propose(
    w: &World,
    account: &str,
    place: Option<&str>,
    kind: &str,
    body: &str,
) -> Result<Value, String> {
    social(
        w,
        SocialCall::SaveDraft {
            draft: None,
            account: Some(account.into()),
            place: place.map(str::to_owned),
            reply_to: None,
            kind: Some(kind.into()),
            title: None,
            body: Some(body.into()),
            tags: None,
            reason: Some("You asked me to post the notes.".into()),
        },
    )
}

/// A change to the draft `id`'s body.
fn rewrite(w: &World, id: &str, body: &str) -> Result<Value, String> {
    social(
        w,
        SocialCall::SaveDraft {
            draft: Some(id.into()),
            account: None,
            place: None,
            reply_to: None,
            kind: None,
            title: None,
            body: Some(body.into()),
            tags: None,
            reason: None,
        },
    )
}

#[test]
fn an_agent_proposes_a_post_that_waits_for_the_person() {
    let w = World::new(Reach::Every);
    let saved = propose(&w, ADA, None, "memo", "Round two is out.").unwrap();
    let draft = &saved["draft"];
    assert_eq!(draft["kind"], "memo");
    assert_eq!(draft["proposal"]["agent"], "Test agent");
    assert_eq!(
        draft["proposal"]["reason"],
        "You asked me to post the notes."
    );
    assert!(saved["note"].as_str().unwrap().contains("Publish or Send"));
    let id = draft["draft"].as_str().unwrap().to_owned();

    // Kept, as a proposal, and nothing is on its way anywhere.
    let kept = w.commands.social_draft(&id).unwrap().unwrap();
    assert_eq!(kept.proposal.unwrap().agent, "Test agent");
    let listed = social(&w, SocialCall::Drafts).unwrap();
    assert_eq!(listed[0]["draft"], id.as_str());

    // The agent may change it, its reason kept unless it gives another.
    let changed = rewrite(&w, &id, "Round two is out today.").unwrap();
    assert_eq!(changed["draft"]["body"], "Round two is out today.");
    assert_eq!(changed["draft"]["proposal"]["agent"], "Test agent");

    // A kept draft's account and kind stay.
    let moved = social(
        &w,
        SocialCall::SaveDraft {
            draft: Some(id.clone()),
            account: Some(CARL.into()),
            place: None,
            reply_to: None,
            kind: None,
            title: None,
            body: None,
            tags: None,
            reason: None,
        },
    );
    assert!(moved.unwrap_err().contains("write a new draft"));

    social(&w, SocialCall::DiscardDraft { draft: id.clone() }).unwrap();
    assert!(w.commands.social_draft(&id).unwrap().is_none());
}

#[test]
fn a_message_names_where_it_goes() {
    let w = World::new(Reach::Every);
    let refused = propose(&w, ADA, None, "chat", "On my way.").unwrap_err();
    assert!(refused.contains("place"), "{refused}");
    let saved = propose(&w, ADA, Some(GENERAL), "chat", "On my way.").unwrap();
    assert_eq!(saved["draft"]["place"], GENERAL);
    assert_eq!(saved["draft"]["kind"], "chat");
}

#[test]
fn the_persons_own_draft_is_theirs() {
    let w = World::new(Reach::Every);
    let mine = w
        .commands
        .start_social_draft(ADA, Some(GENERAL), None, ContentKind::Chat)
        .unwrap();
    let mut mine = mine;
    mine.body = "Half a thought".into();
    let mine = w.commands.save_social_draft(&mine).unwrap();

    // The agent reads it…
    let listed = social(&w, SocialCall::Drafts).unwrap();
    assert_eq!(listed[0]["body"], "Half a thought");
    assert_eq!(listed[0]["proposal"], Value::Null);
    // …and neither changes nor discards it.
    let refused = rewrite(&w, &mine.id, "Something else").unwrap_err();
    assert!(refused.contains("the person's own"), "{refused}");
    let refused = social(
        &w,
        SocialCall::DiscardDraft {
            draft: mine.id.clone(),
        },
    )
    .unwrap_err();
    assert!(refused.contains("the person's own"), "{refused}");
    let kept = w.commands.social_draft(&mine.id).unwrap().unwrap();
    assert_eq!(kept.body, "Half a thought");
}

#[test]
fn an_agent_marks_a_place_read() {
    let w = World::new(Reach::Every);
    w.chat(GENERAL, "m1", 1_000, None, "one");
    w.chat(GENERAL, "m2", 2_000, None, "two");
    w.chat(GENERAL, "m3", 3_000, None, "three");
    let unread = |w: &World| {
        let places = social(w, SocialCall::Places).unwrap();
        places
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["place"] == GENERAL)
            .unwrap()["unread"]
            .clone()
    };
    assert_eq!(unread(&w), 3);
    let marked = social(
        &w,
        SocialCall::MarkRead {
            account: ADA.into(),
            place: GENERAL.into(),
            up_to: Some("m2".into()),
        },
    )
    .unwrap();
    assert_eq!(marked, json!({ "marked_read": 2 }));
    assert_eq!(unread(&w), 1);
    social(
        &w,
        SocialCall::MarkRead {
            account: ADA.into(),
            place: GENERAL.into(),
            up_to: None,
        },
    )
    .unwrap();
    assert_eq!(unread(&w), 0);
}

#[test]
fn an_agent_makes_changes_and_deletes_a_view() {
    let w = World::new(Reach::Every);
    let made = social(
        &w,
        SocialCall::SaveView {
            view: None,
            change: SocialViewShape {
                name: Some("Ada's general".into()),
                places: Some(vec![ViewPlace {
                    account: ADA.into(),
                    place: GENERAL.into(),
                }]),
                kinds: Some(vec!["article".into()]),
                read_as: Some("list".into()),
                ..SocialViewShape::default()
            },
        },
    )
    .unwrap();
    assert_eq!(made["name"], "Ada's general");
    assert_eq!(made["kinds"], json!(["article"]));
    assert_eq!(made["read_as"], "list");
    assert_eq!(made["places"][0]["place"], GENERAL);

    let renamed = social(
        &w,
        SocialCall::SaveView {
            view: Some("ada's general".into()),
            change: SocialViewShape {
                name: Some("General".into()),
                ..SocialViewShape::default()
            },
        },
    )
    .unwrap();
    assert_eq!(renamed["view"], made["view"]);
    assert_eq!(
        renamed["kinds"],
        json!(["article"]),
        "only the name changed"
    );

    social(
        &w,
        SocialCall::DeleteView {
            view: "General".into(),
        },
    )
    .unwrap();
    let views = social(&w, SocialCall::Views).unwrap();
    assert!(
        views
            .as_array()
            .unwrap()
            .iter()
            .all(|v| v["view"] != made["view"])
    );
}

#[test]
fn an_agent_changes_nothing_of_an_account_it_was_not_given() {
    let w = World::new(Reach::Only(Chosen {
        mail: Vec::new(),
        social: vec![CARL.into()],
    }));
    w.chat(GENERAL, "m1", 1_000, None, "Ada's");
    let adas = w
        .commands
        .start_social_draft(ADA, Some(GENERAL), None, ContentKind::Chat)
        .unwrap();
    let adas = w.commands.save_social_draft(&adas).unwrap();

    // Ada's account answers as an account that is not there.
    let draft = |account: &str| {
        propose(&w, account, Some(GENERAL), "chat", "hi")
            .unwrap_err()
            .replace(account, "<account>")
    };
    assert_eq!(draft(ADA), draft("nobody@nowhere.example"));
    let mark = |account: &str| {
        social(
            &w,
            SocialCall::MarkRead {
                account: account.into(),
                place: GENERAL.into(),
                up_to: None,
            },
        )
        .unwrap_err()
        .replace(account, "<account>")
    };
    assert_eq!(mark(ADA), mark("nobody@nowhere.example"));

    // Ada's drafts are not listed, nor there to discard.
    let listed = social(&w, SocialCall::Drafts).unwrap();
    assert_eq!(listed, json!([]));
    let gone = |id: &str| {
        social(&w, SocialCall::DiscardDraft { draft: id.into() })
            .unwrap_err()
            .replace(id, "<id>")
    };
    assert_eq!(gone(&adas.id), gone("no-such-draft"));
    // Nor there to rewrite, and a made-up id is no new draft.
    let unwritten = |id: &str| {
        rewrite(&w, id, "Carl's agent's")
            .unwrap_err()
            .replace(id, "<id>")
    };
    assert_eq!(unwritten(&adas.id), unwritten("no-such-draft"));
    assert!(w.commands.social_draft("no-such-draft").unwrap().is_none());
    assert!(w.commands.social_draft(&adas.id).unwrap().is_some());
}

#[test]
fn once_the_person_saves_a_proposal_its_words_are_theirs() {
    let w = World::new(Reach::Every);
    let saved = propose(&w, ADA, None, "memo", "Round two is out.").unwrap();
    let id = saved["draft"]["draft"].as_str().unwrap().to_owned();

    // The person rewrites it in the editor, which saves as they type.
    let mut theirs = w.commands.social_draft(&id).unwrap().unwrap();
    theirs.body = "Round two shipped; here is what changed.".into();
    w.commands.save_social_draft(&theirs).unwrap();

    let refused = rewrite(&w, &id, "Overwritten").unwrap_err();
    assert!(refused.contains("the person's own"), "{refused}");
    let refused = social(&w, SocialCall::DiscardDraft { draft: id.clone() }).unwrap_err();
    assert!(refused.contains("the person's own"), "{refused}");
    let kept = w.commands.social_draft(&id).unwrap().unwrap();
    assert_eq!(kept.body, "Round two shipped; here is what changed.");
    let listed = social(&w, SocialCall::Drafts).unwrap();
    assert_eq!(listed[0]["proposal"]["agent"], "Test agent");
    assert_eq!(listed[0]["proposal"]["taken_over_by_the_person"], true);
}
