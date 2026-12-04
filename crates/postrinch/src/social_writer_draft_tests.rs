use postrinch_store::SocialContent;
use rinch::file::LocalFile;

use super::*;
use crate::social_compose_join::kept_item;
use crate::social_test_world::{ADA, GENERAL, HELP, World, to, world};
use crate::social_writer_files::Goes;

/// The window, with the view of both channels open and its places loaded.
fn state(w: &World) -> State {
    w.window()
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

/// What is being sent to `place`, as the outbox keeps it: its files among
/// it, which the message shows only once they are up.
fn queued(w: &World, place: &str) -> Vec<SocialContent> {
    let page = w.commands.social_place_page(ADA, place, None, 10).unwrap();
    page.items
        .into_iter()
        .filter_map(|i| i.pending.and_then(|p| p.content))
        .collect()
}

/// A memo being written for #general, with Publish waiting for what joins
/// it.
fn memo(w: &World) -> (State, Writer) {
    let state = state(w);
    state.follow_writer();
    state.new_post();
    let writer = state.social.writer;
    writer.set_kind(ContentKind::Memo);
    writer.typed_body("with a file".into());
    (state, writer)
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
    // With no place, from one of the view's accounts, a post is found
    // again; a reply or a chat message still isn't.
    let placeless = |kind, reply| SocialDraft {
        place: None,
        ..kept(kind, reply)
    };
    assert!(written_for(&placeless(ContentKind::Article, None), &places));
    assert!(!written_for(&placeless(ContentKind::Chat, None), &places));
    assert!(!written_for(
        &placeless(ContentKind::Memo, Some("m")),
        &places
    ));
    let other_account = SocialDraft {
        account: "bob@far.example".into(),
        ..placeless(ContentKind::Memo, None)
    };
    assert!(!written_for(&other_account, &places));
    let elsewhere = SocialDraft {
        place: Some("https://far.example/c".into()),
        ..kept(ContentKind::Memo, None)
    };
    assert!(!written_for(&elsewhere, &places));
    // Changes kept for a post published already are the post's, brought
    // back by ✎ on it, not a post being written.
    let changes = SocialDraft {
        edits: Some("a1".into()),
        ..kept(ContentKind::Article, None)
    };
    assert!(!written_for(&changes, &places));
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

#[test]
fn a_publish_waiting_for_a_file_being_read_sends_it_once_it_is_in() {
    let w = world();
    let (state, writer) = memo(&w);
    let bytes = b"the notes".to_vec();
    let notes = LocalFile::from_bytes("notes.txt", bytes.clone());
    writer.attach(vec![notes], Goes::After);
    assert_eq!(writer.joining.get(), 1);
    state.publish_post();
    assert!(writer.open.get() && writer.publish.get());

    // Read: it is kept next, off the window's thread, and still waited for.
    let session = writer.session.get();
    writer.read(session, "notes.txt".into(), Ok(bytes.clone()), Goes::After);
    assert!(writer.open.get(), "Publish waits until the file is in");
    assert_eq!(writer.joining.get(), 1);
    assert!(queued(&w, GENERAL).is_empty());

    // Kept: in the draft, and then sent with it.
    let item = kept_item(&w.commands, Some(ADA), "notes.txt", &bytes);
    writer.made(session, Goes::After, 1, Ok(vec![item]));
    assert!(!writer.open.get(), "it went once the file was in");
    let sent = queued(&w, GENERAL);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].attachments.len(), 1, "{sent:?}");
}

#[test]
fn a_publish_waiting_for_a_paste_sends_the_picture_or_goes_without_one() {
    let w = world();
    let (state, writer) = memo(&w);
    let session = writer.pasting();
    state.publish_post();
    assert!(writer.open.get() && writer.publish.get());
    let png = b"a picture, as pasted".to_vec();
    writer.pasted(session, Ok(Some(png.clone())));
    assert!(writer.open.get(), "Publish waits until the picture is in");
    let item = kept_item(&w.commands, Some(ADA), "Pasted picture.png", &png);
    writer.made(session, Goes::After, 1, Ok(vec![item]));
    assert!(!writer.open.get());
    assert_eq!(queued(&w, GENERAL)[0].attachments.len(), 1);

    // Nothing on the clipboard: what waited goes as it is.
    let (state, writer) = memo(&w);
    let session = writer.pasting();
    state.publish_post();
    writer.pasted(session, Ok(None));
    assert!(!writer.open.get());
    assert_eq!(queued(&w, GENERAL).len(), 2);
}

#[test]
fn a_publish_waiting_for_a_file_that_fails_does_not_go() {
    let w = world();
    let (state, writer) = memo(&w);
    writer.attach(
        vec![LocalFile::from_bytes("a.txt", b"a".to_vec())],
        Goes::After,
    );
    state.publish_post();
    let session = writer.session.get();
    writer.read(session, "a.txt".into(), Ok(b"a".to_vec()), Goes::After);
    writer.made(
        session,
        Goes::After,
        1,
        Ok(vec![Err("a.txt is too large.".into())]),
    );
    assert!(writer.open.get(), "it doesn't go without the file");
    assert!(!writer.publish.get());
    assert_eq!(writer.joining.get(), 0);
    assert_eq!(writer.error.get().as_deref(), Some("a.txt is too large."));
    assert!(queued(&w, GENERAL).is_empty());
}

#[test]
fn a_memo_is_queued_as_plain_text() {
    let w = world();
    let (state, writer) = memo(&w);
    writer.typed_body("*as typed*".into());
    state.publish_post();
    let message = &posted(&w, GENERAL)[0].1;
    assert_eq!(message["content"]["mime"], "text/plain");
    assert_eq!(message["content"]["text"], "*as typed*");
}

#[test]
fn a_draft_switched_to_a_kind_its_place_doesnt_take_keeps_it_and_comes_back() {
    let w = world();
    let state = state(&w);
    let writer = state.social.writer;
    // #general takes articles alone here.
    writer.places.update(|all| {
        for p in all.iter_mut().filter(|p| p.place.id == GENERAL) {
            p.may_post = vec![ContentKind::Article];
        }
    });
    state.new_post();
    writer.typed_body("half a memo".into());
    writer.set_kind(ContentKind::Memo);
    assert_eq!(writer.to.get(), None);
    assert!(writer.picking.get(), "the bar asks where it goes");
    writer.save();
    assert_eq!(w.drafts()[0].place.as_deref(), Some(GENERAL));
    writer.close();

    state.new_post();
    assert!(writer.open.get());
    assert_eq!(w.drafts().len(), 1, "no second draft");
    assert_eq!(writer.kind.get(), ContentKind::Memo);
    assert_eq!(writer.body.get(), "half a memo");
    assert_eq!(writer.to.get(), None, "asked again");
    assert!(writer.picking.get());
}

#[test]
fn switching_kind_before_the_places_are_loaded_keeps_the_place() {
    let w = world();
    let state = state(&w);
    let writer = state.social.writer;
    writer.places.set(Vec::new());
    state.new_post();
    writer.set_kind(ContentKind::Memo);
    assert_eq!(writer.to.get().map(|p| p.id).as_deref(), Some(GENERAL));
    assert!(!writer.picking.get());
}

#[test]
fn new_post_comes_back_to_a_post_whose_place_went() {
    let w = world();
    let state = state(&w);
    let mut draft = w
        .commands
        .start_social_draft(ADA, None, None, ContentKind::Article)
        .unwrap();
    draft.body = "its channel went".into();
    w.commands.save_social_draft(&draft).unwrap();
    state.new_post();
    let writer = state.social.writer;
    assert_eq!(writer.draft.get(), Some(draft.id));
    assert_eq!(writer.body.get(), "its channel went");
    assert_eq!(writer.to.get(), None);
    assert!(writer.picking.get(), "the bar asks where it goes");
}

#[test]
fn a_publish_waiting_for_a_cover_that_is_not_a_picture_does_not_go() {
    let w = world();
    let state = state(&w);
    state.new_post();
    let writer = state.social.writer;
    writer.choose(to(HELP).place);
    writer.typed_title("Notes".into());
    writer.typed_body("Some notes.\n".into());
    let bytes = b"the notes".to_vec();
    writer.attach(
        vec![LocalFile::from_bytes("notes.txt", bytes.clone())],
        Goes::Cover,
    );
    state.publish_post();
    assert!(writer.open.get() && writer.publish.get());
    let session = writer.session.get();
    writer.read(session, "notes.txt".into(), Ok(bytes.clone()), Goes::Cover);
    let item = kept_item(&w.commands, Some(ADA), "notes.txt", &bytes);
    writer.made(session, Goes::Cover, 1, Ok(vec![item]));
    assert!(
        writer.open.get(),
        "it doesn't go without the cover asked for"
    );
    assert!(!writer.publish.get());
    assert_eq!(writer.joining.get(), 0);
    assert_eq!(
        writer.error.get().as_deref(),
        Some("notes.txt is not a picture, so it can\u{2019}t be the cover.")
    );
    assert!(posted(&w, HELP).is_empty());
}

#[test]
fn switching_back_to_a_kind_the_place_takes_goes_there_again() {
    let w = world();
    let state = state(&w);
    let writer = state.social.writer;
    // #general takes articles alone here.
    writer.places.update(|all| {
        for p in all.iter_mut().filter(|p| p.place.id == GENERAL) {
            p.may_post = vec![ContentKind::Article];
        }
    });
    state.new_post();
    writer.set_kind(ContentKind::Memo);
    assert_eq!(writer.to.get(), None);
    writer.set_kind(ContentKind::Article);
    assert_eq!(writer.to.get().map(|p| p.id).as_deref(), Some(GENERAL));
    assert!(!writer.picking.get(), "not asked again");
}

/// An article left being written for `place`, changed at `updated`.
fn left(w: &World, place: Option<&str>, updated: i64) -> SocialDraft {
    let mut draft = w
        .commands
        .start_social_draft(ADA, place, None, ContentKind::Article)
        .unwrap();
    draft.body = format!("for {place:?}");
    draft.updated = updated;
    w.store.put_social_draft(&draft).unwrap();
    draft
}

#[test]
fn new_post_prefers_a_post_for_the_views_own_place_to_a_newer_placeless_one() {
    let w = world();
    let state = state(&w);
    let own = left(&w, Some(GENERAL), 10);
    left(&w, None, 30);
    state.new_post();
    assert_eq!(state.social.writer.draft.get(), Some(own.id));
}

#[test]
fn new_post_prefers_the_place_its_header_is_about_then_the_most_recent() {
    let w = world();
    let places = w.commands.social_places().unwrap();
    let general = left(&w, Some(GENERAL), 10);
    left(&w, Some(HELP), 20);
    let newer_help = left(&w, Some(HELP), 25);
    let drafts = w.drafts();
    let tab = |id: &str| Some(to(id).place);
    let found =
        |t: Option<PlaceRef>| come_back_to(drafts.clone(), &places, t.as_ref()).map(|d| d.id);
    assert_eq!(found(tab(GENERAL)), Some(general.id));
    assert_eq!(found(tab(HELP)), Some(newer_help.id.clone()));
    assert_eq!(found(None), Some(newer_help.id));
}
