//! Choosing a reply or message in Drafts opens its place, the composer
//! there holding it.

use postrinch_commands::{ALL_CHANNELS, DRAFTS};
use postrinch_store::{ContentKind, PlaceRef, SocialDraft};

use crate::social_compose::WriteTo;
use crate::social_compose_held::{tab_key, thread_key};
use crate::social_drafts::listed;
use crate::social_test_world::{ADA, GENERAL, World, file, to, world};
use crate::state::State;

/// The window with Drafts open, its drafts loaded.
fn drafts_open(w: &World) -> State {
    let state = w.window();
    state.social.open.set(DRAFTS.to_owned());
    state
        .social
        .drafts
        .set(Some(listed(&w.commands, w.drafts())));
    state
}

/// A chat draft kept now in #general, answering `reply_to`, saying `body`
/// with one file already up.
fn kept(w: &World, reply_to: Option<&str>, body: &str) -> SocialDraft {
    let mut d = w
        .commands
        .start_social_draft(ADA, Some(GENERAL), reply_to, ContentKind::Chat)
        .unwrap();
    d.body = body.into();
    d.attachments = vec![file("f1").media];
    w.commands.save_social_draft(&d).unwrap()
}

/// Where a reply to `id` in #general goes.
fn reply_to(id: &str) -> WriteTo {
    WriteTo {
        reply_to: Some(id.into()),
        ..to(GENERAL)
    }
}

fn general() -> PlaceRef {
    to(GENERAL).place
}

/// What the window says went wrong, if anything.
fn said(state: State) -> String {
    format!("{:?}", state.error.shown())
}

#[test]
fn a_reply_chosen_in_drafts_opens_its_thread_with_the_composer_holding_it() {
    let w = world();
    let at = w.put("m1", "bob", 1_000);
    let reply = kept(&w, Some("m1"), "Half a reply");
    let state = drafts_open(&w);
    state.open_listed_draft(&reply.id);

    assert!(state.error.shown().is_none(), "{}", said(state));
    assert_eq!(state.social.open.get(), ALL_CHANNELS);
    assert_eq!(state.social.tab.get(), Some(general()));
    assert_eq!(state.social.stream.thread.get(), Some(at.clone()));
    assert!(!state.social.writer.open.get());

    // The thread's composer, as the thread shows it, writes for it.
    let composer = state.social.stream.thread_composer;
    composer.writes(&thread_key(&at), Some(reply_to("m1")));
    assert_eq!(composer.text.get(), "Half a reply");
    assert_eq!(composer.draft.get().as_deref(), Some(reply.id.as_str()));
    assert_eq!(composer.place.get(), Some(reply_to("m1")));
    let tray = composer.tray.get();
    assert_eq!(tray.len(), 1);
    assert_eq!(tray[0].media, file("f1").media);
    // Still the one draft, not a second made for it.
    assert_eq!(w.drafts().len(), 1);
}

#[test]
fn a_message_chosen_in_drafts_opens_its_channel_with_the_composer_holding_it() {
    let w = world();
    let message = kept(&w, None, "Hello all");
    let state = drafts_open(&w);
    state.open_listed_draft(&message.id);

    assert!(state.error.shown().is_none(), "{}", said(state));
    assert_eq!(state.social.open.get(), ALL_CHANNELS);
    assert_eq!(state.social.tab.get(), Some(general()));
    assert_eq!(state.social.stream.thread.get(), None);
    let composer = state.social.stream.composer;
    composer.writes(&tab_key(ALL_CHANNELS, Some(&general())), Some(to(GENERAL)));
    assert_eq!(composer.text.get(), "Hello all");
    assert_eq!(composer.draft.get().as_deref(), Some(message.id.as_str()));
}

#[test]
fn what_was_being_written_there_is_kept_as_a_draft_of_its_own() {
    let w = world();
    let at = w.put("m1", "bob", 1_000);
    let state = drafts_open(&w);
    let composer = state.social.stream.thread_composer;
    let key = thread_key(&at);
    // Something written in the thread before the draft was kept.
    composer.writes(&key, Some(reply_to("m1")));
    composer.typed("Written meanwhile".into());
    assert_eq!(composer.draft.get(), None);
    let reply = kept(&w, Some("m1"), "The one chosen");

    state.open_listed_draft(&reply.id);
    assert!(state.error.shown().is_none(), "{}", said(state));
    composer.writes(&key, Some(reply_to("m1")));
    assert_eq!(composer.text.get(), "The one chosen");
    assert_eq!(composer.draft.get().as_deref(), Some(reply.id.as_str()));
    let drafts = w.drafts();
    assert_eq!(drafts.len(), 2);
    let parked = drafts.iter().find(|d| d.id != reply.id).unwrap();
    assert_eq!(parked.body, "Written meanwhile");
    assert_eq!(parked.reply_to.as_deref(), Some("m1"));
}

#[test]
fn a_reply_to_a_message_no_longer_here_says_so_and_stays() {
    let w = world();
    w.put("m1", "bob", 1_000);
    let reply = kept(&w, Some("m1"), "Orphaned");
    // The message it answers is gone from this computer since.
    w.store.remove_social_message(ADA, GENERAL, "m1").unwrap();
    let state = drafts_open(&w);
    state.open_listed_draft(&reply.id);
    assert_eq!(state.social.open.get(), DRAFTS);
    assert!(said(state).contains("no longer here"), "{}", said(state));
    assert_eq!(w.drafts().len(), 1);
}

#[test]
fn a_reply_chosen_again_is_held_once_with_what_was_typed() {
    let w = world();
    let at = w.put("m1", "bob", 1_000);
    let reply = kept(&w, Some("m1"), "Once");
    let state = drafts_open(&w);
    state.open_listed_draft(&reply.id);
    let composer = state.social.stream.thread_composer;
    composer.writes(&thread_key(&at), Some(reply_to("m1")));
    composer.typed("Once, and more".into());
    state.social.open.set(DRAFTS.to_owned());
    state.open_listed_draft(&reply.id);
    composer.writes(&thread_key(&at), Some(reply_to("m1")));
    assert_eq!(composer.text.get(), "Once, and more");
    assert_eq!(composer.draft.get().as_deref(), Some(reply.id.as_str()));
    assert_eq!(w.drafts().len(), 1);
}

#[test]
fn a_reply_whose_place_was_left_is_discarded_and_its_kept_bytes_go() {
    let w = world();
    w.put("m1", "bob", 1_000);
    let picture = w
        .commands
        .keep_social_bytes("p.png", Some("image/png"), b"pasted pixels")
        .unwrap();
    let media = picture.media.clone();
    let mut reply = w
        .commands
        .start_social_draft(ADA, Some(GENERAL), Some("m1"), ContentKind::Chat)
        .unwrap();
    reply.body = "Never sent".into();
    reply.attachments = vec![media.clone()];
    let reply = w.commands.save_social_draft(&reply).unwrap();
    // As after a restart: only the draft refers to the bytes.
    drop(picture);
    // #general is left: the reply has nowhere to go, and can't be opened.
    w.store.remove_social_place(ADA, GENERAL).unwrap();
    let state = drafts_open(&w);
    state.open_listed_draft(&reply.id);
    assert_eq!(state.social.open.get(), DRAFTS);
    assert!(said(state).contains("gone"), "{}", said(state));

    let collect = || w.store.collect_garbage(std::time::Duration::ZERO).unwrap();
    collect();
    assert!(w.commands.social_kept_bytes(&media).unwrap().is_some());
    state.discard_listed_draft(&reply.id);
    assert!(w.drafts().is_empty());
    collect();
    assert!(
        w.commands.social_kept_bytes(&media).unwrap().is_none(),
        "nothing keeps its bytes any more"
    );
}

#[test]
fn a_reply_discarded_in_drafts_goes_from_the_composer_holding_it() {
    let w = world();
    let at = w.put("m1", "bob", 1_000);
    let reply = kept(&w, Some("m1"), "Half a reply");
    let state = drafts_open(&w);
    state.open_listed_draft(&reply.id);
    let composer = state.social.stream.thread_composer;
    composer.writes(&thread_key(&at), Some(reply_to("m1")));
    assert!(composer.message_writing(&reply.id).is_some());

    state.social.open.set(DRAFTS.to_owned());
    state.discard_listed_draft(&reply.id);
    assert!(state.error.shown().is_none(), "{}", said(state));
    assert!(w.drafts().is_empty());
    assert_eq!(composer.message_writing(&reply.id), None);
    composer.writes(&thread_key(&at), Some(reply_to("m1")));
    assert_eq!(composer.text.get(), "");
    assert_eq!(composer.draft.get(), None);
}

#[test]
fn what_was_parked_comes_back_once_the_draft_that_took_its_place_goes() {
    let w = world();
    let at = w.put("m1", "bob", 1_000);
    let state = drafts_open(&w);
    let composer = state.social.stream.thread_composer;
    let key = thread_key(&at);
    composer.writes(&key, Some(reply_to("m1")));
    composer.typed("Written meanwhile".into());
    let first = kept(&w, Some("m1"), "The first chosen");
    let second = kept(&w, Some("m1"), "The second chosen");
    state.open_listed_draft(&first.id);
    let parked = w
        .drafts()
        .into_iter()
        .find(|d| d.body == "Written meanwhile")
        .unwrap();

    // Discarded in Drafts: what was parked comes back, not another draft
    // for the same post.
    state.social.open.set(DRAFTS.to_owned());
    state.discard_listed_draft(&first.id);
    assert!(state.error.shown().is_none(), "{}", said(state));
    composer.writes(&key, Some(reply_to("m1")));
    assert_eq!(composer.text.get(), "Written meanwhile");
    assert_eq!(composer.draft.get(), Some(parked.id.clone()));

    // Sent: the same.
    state.open_listed_draft(&second.id);
    composer.writes(&key, Some(reply_to("m1")));
    assert_eq!(composer.text.get(), "The second chosen");
    composer.done(composer.message.get());
    assert_eq!(composer.text.get(), "Written meanwhile");
    assert_eq!(composer.draft.get(), Some(parked.id));
}
