use std::cell::Cell;
use std::rc::Rc;

use postrinch_store::ContentKind;

use super::*;
use crate::social_test_world::{ADA, GENERAL, HELP, World, world};
use crate::state::View;

/// The window with Drafts open, its drafts loaded as Social loads them.
fn drafts_open(w: &World) -> State {
    let state = w.window();
    state.social.open.set(DRAFTS.to_owned());
    state.social.drafts.set(Some(w.drafts()));
    state
}

/// A draft kept now, of `kind`, for `place`, saying `body`.
fn kept(w: &World, kind: ContentKind, place: Option<&str>, body: &str) -> SocialDraft {
    let mut d = w
        .commands
        .start_social_draft(ADA, place, None, kind)
        .unwrap();
    d.body = body.into();
    w.commands.save_social_draft(&d).unwrap()
}

fn noon() -> Zoned {
    "2026-12-03T12:00:00+00:00[UTC]".parse().unwrap()
}

/// A draft of `kind` saved at `updated`, saying `body`.
fn draft(
    id: &str,
    kind: ContentKind,
    place: Option<&str>,
    updated: i64,
    body: &str,
) -> SocialDraft {
    SocialDraft {
        id: id.into(),
        account: ADA.into(),
        place: place.map(str::to_owned),
        reply_to: None,
        updated,
        kind,
        title: None,
        body: body.into(),
        tags: Vec::new(),
        cover: None,
        attachments: Vec::new(),
    }
}

#[test]
fn drafts_lists_articles_and_memos_newest_first_saying_what_each_is() {
    let w = world();
    let places = w.commands.social_places().unwrap();
    let today = noon().timestamp().as_millisecond();
    let mut titled = draft(
        "a1",
        ContentKind::Article,
        Some(GENERAL),
        today - 60_000,
        "Part *three* ended.",
    );
    titled.title = Some("Ladders".into());
    let mut reply = draft("r1", ContentKind::Chat, Some(GENERAL), today, "a reply");
    reply.reply_to = Some("m1".into());
    let drafts = vec![
        titled,
        draft(
            "m1",
            ContentKind::Memo,
            Some(HELP),
            today - 120_000,
            "Meetup on 4 December\nLibrary again, 18:00.",
        ),
        draft(
            "a2",
            ContentKind::Article,
            None,
            today - 30 * 86_400_000,
            "# Envelopes\n\nNotes on the envelope.",
        ),
        draft(
            "a3",
            ContentKind::Article,
            None,
            today - 40 * 86_400_000,
            "Notes.",
        ),
        draft(
            "c1",
            ContentKind::Chat,
            Some(GENERAL),
            today,
            "left in a composer",
        ),
        reply,
    ];
    let rows = draft_rows(&drafts, &places, &noon());
    let ids: Vec<&str> = rows.iter().map(|r| r.id.as_str()).collect();
    assert_eq!(ids, ["a1", "m1", "a2", "a3"]);
    let first = &rows[0];
    assert_eq!((first.kind, first.title.as_str()), ("Article", "Ladders"));
    assert_eq!(first.snippet, "Part three ended.");
    assert!(first.place.contains("general"), "{}", first.place);
    assert_eq!(first.when, "11:59");
    assert_eq!(
        (rows[1].kind, rows[1].title.as_str()),
        ("Memo", "Meetup on 4 December")
    );
    assert_eq!(rows[1].snippet, "Library again, 18:00.");
    assert!(rows[1].place.contains("help"), "{}", rows[1].place);
    // Its body's heading is its title, and is not said twice.
    assert_eq!(
        (rows[2].title.as_str(), rows[2].snippet.as_str()),
        ("Envelopes", "Notes on the envelope.")
    );
    assert_eq!(rows[2].place, "no place yet");
    assert_eq!(rows[2].when, "3 Nov");
    assert_eq!(rows[3].title, "Untitled");
}

#[test]
fn choosing_a_draft_opens_it_and_keeps_the_one_open_before() {
    let w = world();
    let first = kept(&w, ContentKind::Article, Some(GENERAL), "First.");
    let second = kept(&w, ContentKind::Memo, Some(HELP), "Second.");
    let state = drafts_open(&w);
    let writer = state.social.writer;
    state.open_listed_draft(&first.id);
    assert!(writer.open.get());
    assert_eq!(writer.draft.get().as_deref(), Some(first.id.as_str()));
    assert_eq!(writer.from_view.get(), DRAFTS);
    writer.typed_body("First, changed.".into());
    state.open_listed_draft(&second.id);
    assert_eq!(writer.draft.get().as_deref(), Some(second.id.as_str()));
    assert_eq!(writer.kind.get(), ContentKind::Memo);
    assert_eq!(writer.body.get(), "Second.");
    let left = w.drafts().into_iter().find(|d| d.id == first.id).unwrap();
    assert_eq!(left.body, "First, changed.");
}

#[test]
fn a_draft_emptied_is_deleted_and_drafts_loads_again_to_drop_it() {
    let w = world();
    let only = kept(&w, ContentKind::Article, Some(GENERAL), "Soon gone.");
    let state = drafts_open(&w);
    state.view.set(View::Social);
    let asks = Rc::new(Cell::new(0));
    let counted = asks.clone();
    state.load_social(move |_| counted.set(counted.get() + 1));
    state.open_listed_draft(&only.id);
    let writer = state.social.writer;
    writer.save();
    let before = asks.get();
    writer.typed_body("   ".into());
    writer.save();
    assert!(w.drafts().is_empty());
    assert!(asks.get() > before, "Drafts loads again once one goes");
    assert!(draft_rows(&w.drafts(), &[], &noon()).is_empty());
}

#[test]
fn new_post_in_drafts_starts_one_with_where_it_goes_to_be_chosen() {
    let w = world();
    let left = kept(
        &w,
        ContentKind::Article,
        Some(GENERAL),
        "Left being written.",
    );
    let state = drafts_open(&w);
    state.new_post();
    let writer = state.social.writer;
    assert!(writer.open.get());
    assert_eq!(writer.body.get(), "", "a new one, not the one left");
    assert_eq!(writer.to.get(), None);
    assert!(writer.picking.get());
    assert_ne!(writer.draft.get(), Some(left.id));
    writer.typed_body("Begun in Drafts.".into());
    writer.save();
    let begun = w
        .drafts()
        .into_iter()
        .find(|d| d.body == "Begun in Drafts.");
    assert_eq!(begun.map(|d| d.place), Some(None));
}
