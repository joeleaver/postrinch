use super::*;
use crate::social_test_world::{ADA, GENERAL, HELP, World, to, world};

/// The window, with the view of both channels open and its places loaded.
fn state(w: &World) -> State {
    let state = State::new();
    let view = w.view();
    let places = w.commands.social_view_places(&view).unwrap();
    state.social.open.set(view.clone());
    state.social.places.set((view, places));
    state
        .social
        .writer
        .places
        .set(w.commands.social_places().unwrap());
    state
}

/// What was posted to `place`, sent or still going: its kind, and its
/// message as the stream has it.
fn posted(w: &World, place: &str) -> Vec<(String, serde_json::Value)> {
    let page = w.commands.social_place_page(ADA, place, None, 10).unwrap();
    page.items
        .into_iter()
        .map(|i| (i.message.kind, i.message.message))
        .collect()
}

#[test]
fn new_post_starts_an_article_and_then_comes_back_to_it() {
    let w = world();
    let state = state(&w);
    state.new_post();
    let writer = state.social.writer;
    assert!(writer.open.get());
    assert_eq!(writer.kind.get(), ContentKind::Article);
    assert_eq!(writer.to.get().map(|p| p.id).as_deref(), Some(GENERAL));
    assert_eq!(writer.from_view.get(), w.view());
    writer.typed_title("Half written".into());
    writer.close();
    // ✎ again: the article left being written opens, not a new one.
    state.new_post();
    assert_eq!(writer.title.get(), "Half written");
    assert_eq!(w.drafts().len(), 1);
}

#[test]
fn a_chat_or_a_reply_left_being_written_is_not_a_post_to_come_back_to() {
    let w = world();
    let kept = |kind, reply: Option<&str>| {
        let mut d = w
            .commands
            .start_social_draft(ADA, Some(HELP), None, kind)
            .unwrap();
        d.body = "x".into();
        d.reply_to = reply.map(str::to_owned);
        d
    };
    let places = w.commands.social_places().unwrap();
    assert!(!written_for(&kept(ContentKind::Chat, None), &places));
    assert!(!written_for(
        &kept(ContentKind::Article, Some("m")),
        &places
    ));
    assert!(written_for(&kept(ContentKind::Memo, None), &places));
    let elsewhere = SocialDraft {
        place: Some("https://far.example/c".into()),
        ..kept(ContentKind::Memo, None)
    };
    assert!(!written_for(&elsewhere, &places));
}

#[test]
fn publish_sends_the_article_closes_the_editor_and_shows_its_place() {
    let w = world();
    let state = state(&w);
    state.new_post();
    let writer = state.social.writer;
    writer.choose(to(HELP).place);
    writer.typed_title("Notes".into());
    writer.add_tag("notes");
    writer.typed_body("Some **notes**.\n".into());
    state.publish_post();
    assert!(!writer.open.get());
    assert_eq!(writer.error.get(), None);
    assert!(w.drafts().is_empty(), "the draft is the post now");
    let help = posted(&w, HELP);
    assert_eq!(help.len(), 1, "{help:?}");
    let (kind, message) = &help[0];
    assert_eq!(kind, "article");
    assert_eq!(message["title"], "Notes");
    assert_eq!(message["tags"], serde_json::json!(["notes"]));
    assert_eq!(message["content"]["text"], "Some **notes**.");
    assert!(posted(&w, GENERAL).is_empty());
    assert_eq!(state.social.tab.get(), Some(to(HELP).place));
}

#[test]
fn publish_says_what_is_missing_in_words_and_keeps_the_draft() {
    let w = world();
    let state = state(&w);
    state.new_post();
    let writer = state.social.writer;
    state.publish_post();
    assert!(writer.open.get());
    assert_eq!(
        writer.error.get().as_deref(),
        Some("There is nothing to send.")
    );
    writer.typed_body("ready".into());
    writer.to.set(None);
    state.publish_post();
    assert_eq!(
        writer.error.get().as_deref(),
        Some("Choose where it goes first.")
    );
    assert!(writer.picking.get(), "the places are offered");
    assert!(writer.open.get());
    assert_eq!(w.drafts()[0].body, "ready");
}

#[test]
fn publish_waits_for_files_still_being_read() {
    let w = world();
    let state = state(&w);
    state.follow_writer();
    state.new_post();
    let writer = state.social.writer;
    writer.set_kind(ContentKind::Memo);
    writer.typed_body("with a file".into());
    writer.joining.set(1);
    state.publish_post();
    assert!(writer.open.get());
    assert!(writer.publish.get());
    writer.joining.set(0);
    assert!(!writer.open.get(), "it went once the file was in");
    assert_eq!(posted(&w, GENERAL).len(), 1);
}
