use postrinch_commands::{ALL_CHANNELS, MESSAGES};
use postrinch_store::{ContentKind, Notices, PlaceRef, ReadAs, SocialView};

use super::*;
use crate::social_test_world::{ADA, GENERAL, HELP, World, world};

/// A store with one view of the person's, and the window on it.
fn opened() -> (World, State, SocialView) {
    let w = world();
    let state = State::with(crate::appearance::Settings::default());
    let mut view = SocialEdit::new_view().draft;
    view.name = "Rust Audio".into();
    view.places.push(place(GENERAL));
    let view = w.commands.save_social_view(&view).unwrap();
    load(&w, state);
    state.social.open.set(view.id.clone());
    (w, state, view)
}

fn load(w: &World, state: State) {
    state.social.views.set(w.commands.social_views().unwrap());
}

fn place(id: &str) -> PlaceRef {
    PlaceRef {
        account: ADA.into(),
        id: id.into(),
    }
}

fn stored(w: &World, id: &str) -> SocialView {
    w.commands.social_view(id).unwrap().view
}

fn rename(state: State, name: &str) {
    state.change_social_edit(|e| e.draft.name = name.into());
}

fn edit(state: State) -> SocialEdit {
    state.social.edit.get().expect("the panel is open")
}

/// Every way something else takes the right pane.
#[test]
fn whatever_closes_the_panel_keeps_its_changes() {
    type Close = fn(State, &SocialView);
    let ways: [(&str, Close); 9] = [
        ("Done", |s, _| s.finish_social_edit()),
        ("Escape", |s, _| assert!(s.escape_social_panel())),
        ("\u{270e} again", |s, v| s.toggle_social_edit(&v.id)),
        ("another's \u{270e}", |s, _| s.toggle_social_edit(HOME)),
        ("New view", |s, _| s.new_social_view()),
        ("another view", |s, _| s.open_social_view(MESSAGES)),
        ("All channels", |s, _| s.open_social_view(ALL_CHANNELS)),
        ("a thread", |s, _| s.open_social_thread(&item())),
        ("a profile", |s, _| s.toggle_social_profile()),
    ];
    let (w, state, first) = opened();
    for (way, close) in ways {
        let view = SocialView {
            id: String::new(),
            ..first.clone()
        };
        let view = w.commands.save_social_view(&view).unwrap();
        state.toggle_social_edit(&view.id);
        rename(state, "Audio");
        state.change_social_edit(|e| e.add_place(place(HELP)));
        close(state, &view);
        let now = stored(&w, &view.id);
        assert_eq!(now.name, "Audio", "{way}");
        assert_eq!(now.places.len(), 2, "{way}");
        let still = state
            .social
            .edit
            .with(|e| e.as_ref().is_some_and(|e| e.is_of(&view.id)));
        assert!(!still, "{way}");
    }
}

fn item() -> postrinch_commands::SocialItem {
    postrinch_commands::SocialItem {
        message: postrinch_store::SocialMessage {
            account: ADA.into(),
            place: GENERAL.into(),
            id: "m1".into(),
            author: ADA.into(),
            kind: "message".into(),
            created: 0,
            seq: 0,
            parent: None,
            deleted: false,
            mentions_me: false,
            unread: false,
            message: serde_json::json!({}),
            reactions: vec![],
        },
        posted: true,
        replies: 0,
        pending: None,
        apart: false,
        newest_unread_reply: None,
        quote: None,
    }
}

#[test]
fn a_view_without_a_name_is_not_kept_and_says_so() {
    let (w, state, view) = opened();
    state.toggle_social_edit(&view.id);
    rename(state, "  ");
    state.keep_social_edit();
    assert_eq!(edit(state).error.as_deref(), Some("A view needs a name."));
    assert_eq!(stored(&w, &view.id), view);
    // The panel can't say it any more once it is closed.
    state.finish_social_edit();
    assert!(state.error.shown().is_some_and(|n| n.trouble));
    assert_eq!(stored(&w, &view.id), view);
    state.toggle_social_edit(&view.id);
    rename(state, "Named");
    state.finish_social_edit();
    assert_eq!(state.error.shown(), None);
    assert_eq!(stored(&w, &view.id).name, "Named");
}

#[test]
fn a_filter_that_does_not_read_overwrites_nothing() {
    let (w, state, view) = opened();
    state.toggle_social_edit(&view.id);
    state.change_social_edit(|e| {
        e.draft.name = "Audio".into();
        e.draft.filters.search = "from:".into();
    });
    state.keep_social_edit();
    assert!(edit(state).error.is_some());
    assert_eq!(stored(&w, &view.id), view);
    state.change_social_edit(|e| e.draft.filters.search.clear());
    assert_eq!(edit(state).error, None);
    state.keep_social_edit();
    assert_eq!(stored(&w, &view.id).name, "Audio");
}

#[test]
fn a_new_view_is_made_and_opened_once_it_has_a_name() {
    let (w, state, _) = opened();
    let before = w.commands.social_views().unwrap().len();
    state.new_social_view();
    state.change_social_edit(|e| e.add_place(place(HELP)));
    state.keep_social_edit();
    assert!(state.making_social_view() && state.social_stream_hidden());
    assert_eq!(edit(state).error, None, "it waits quietly");
    let turn = edit(state).turn;
    rename(state, "Spec ");
    state.keep_social_edit();
    let made = edit(state);
    assert!(!made.is_new());
    assert_eq!((made.turn, made.draft.name.as_str()), (turn, "Spec "));
    assert_eq!(state.social.open.get(), made.kept.id);
    assert_eq!(stored(&w, &made.kept.id).name, "Spec");
    // More typed goes to the same view.
    rename(state, "Spec work");
    state.finish_social_edit();
    assert_eq!(stored(&w, &made.kept.id).name, "Spec work");
    assert_eq!(w.commands.social_views().unwrap().len(), before + 1);
}

#[test]
fn a_new_view_never_named_leaves_nothing() {
    let (w, state, view) = opened();
    let before = w.commands.social_views().unwrap();
    state.new_social_view();
    state.change_social_edit(|e| e.add_place(place(HELP)));
    state.finish_social_edit();
    assert_eq!(w.commands.social_views().unwrap(), before);
    assert_eq!(state.social.open.get(), view.id);
    assert_eq!(state.error.shown(), None);
}

#[test]
fn undo_changes_puts_the_view_back_and_leaves_the_places_notices() {
    let (w, state, view) = opened();
    state.toggle_social_edit(&view.id);
    state.set_place_notices(&place(GENERAL), Some(Notices::Everything));
    rename(state, "Audio");
    state.change_social_edit(|e| e.toggle_kind(ContentKind::Chat));
    state.keep_social_edit();
    assert!(edit(state).changed());
    state.undo_social_edit();
    assert!(!edit(state).changed());
    assert_eq!(stored(&w, &view.id), view);
    let notices = w.commands.social_place(ADA, GENERAL).unwrap().place.notices;
    assert_eq!(notices, Some(Notices::Everything));
}

#[test]
fn keeping_does_not_overwrite_what_others_changed_meanwhile() {
    let (w, state, view) = opened();
    let other = w
        .commands
        .save_social_view(&SocialView {
            id: String::new(),
            name: "Other".into(),
            ..view.clone()
        })
        .unwrap();
    state.toggle_social_edit(&view.id);
    rename(state, "Audio");
    w.commands
        .order_social_views(&[other.id.clone(), view.id.clone()])
        .unwrap();
    let mut theirs = stored(&w, &view.id);
    theirs.places.push(place(HELP));
    theirs.read_as = ReadAs::List;
    w.commands.save_social_view(&theirs).unwrap();
    state.finish_social_edit();
    let now = stored(&w, &view.id);
    assert_eq!(
        now,
        SocialView {
            name: "Audio".into(),
            ..theirs
        }
    );
}

#[test]
fn a_panel_opened_again_before_the_sidebar_loads_starts_from_what_was_kept() {
    let (w, state, view) = opened();
    state.toggle_social_edit(&view.id);
    state.change_social_edit(|e| e.add_place(place(HELP)));
    state.finish_social_edit();
    state.toggle_social_edit(&view.id);
    assert_eq!(edit(state).draft, stored(&w, &view.id));
}

#[test]
fn a_view_deleted_elsewhere_is_not_made_again() {
    let (w, state, view) = opened();
    state.toggle_social_edit(&view.id);
    rename(state, "Audio");
    w.commands.remove_social_view(&view.id).unwrap();
    state.keep_social_edit();
    assert!(edit(state).error.is_some());
    assert!(w.commands.social_view(&view.id).is_err());
}

#[test]
fn deleting_a_view_drops_what_waits_to_be_kept() {
    let (w, state, view) = opened();
    state.toggle_social_edit(&view.id);
    rename(state, "Audio");
    state.social.bell.set(Some("general".into()));
    state.remove_social_edit();
    assert_eq!(state.social.bell.get(), None);
    assert_eq!(state.social.edit.get(), None);
    assert_eq!(state.social.open.get(), HOME);
    state.keep_social_edit();
    assert!(w.commands.social_view(&view.id).is_err());
}

#[test]
fn a_built_in_view_put_back_stays_open_as_it_first_was() {
    let (w, state, _) = opened();
    state.toggle_social_edit(HOME);
    let original = edit(state).draft;
    rename(state, "Mine");
    state.keep_social_edit();
    assert_eq!(stored(&w, HOME).name, "Mine");
    state.remove_social_edit();
    assert_eq!(edit(state).draft, original);
    assert!(!edit(state).changed());
    assert_eq!(stored(&w, HOME), original);
}

#[test]
fn escape_is_an_open_menus_first() {
    let (_w, state, view) = opened();
    assert!(!state.escape_social_panel(), "nothing is open");
    state.toggle_social_edit(&view.id);
    state.social.bell.set(Some("general".into()));
    assert!(!state.escape_social_panel());
    state.social.bell.set(None);
    // A picture full size is over the panel too.
    state
        .social
        .full
        .set(Some(crate::social_lightbox::Lightbox {
            pictures: Vec::new(),
            at: 0,
            caption: "Ada \u{b7} # general".into(),
        }));
    assert!(!state.escape_social_panel());
    assert!(state.social_panel_open());
    state.social.full.set(None);
    assert!(state.escape_social_panel());
    assert_eq!(state.social.edit.get(), None);
}

#[test]
fn what_a_panel_hides_is_known() {
    let (_w, state, view) = opened();
    state.toggle_social_edit(&view.id);
    assert!(state.social_panel_open() && !state.social_stream_hidden());
    state.social.messages.narrow.set(true);
    assert!(state.social_stream_hidden());
    state.finish_social_edit();
    assert!(!state.social_stream_hidden());
    state.social.messages.narrow.set(false);
    state.toggle_social_edit(MESSAGES);
    assert!(state.social_stream_hidden(), "the conversation's place");
}

#[test]
fn an_order_others_gave_the_places_stays() {
    let (w, state, view) = opened();
    state.toggle_social_edit(&view.id);
    state.change_social_edit(|e| e.add_place(place(HELP)));
    state.keep_social_edit();
    let mut theirs = stored(&w, &view.id);
    theirs.places.reverse();
    w.commands.save_social_view(&theirs).unwrap();
    rename(state, "Audio");
    state.keep_social_edit();
    assert_eq!(stored(&w, &view.id).places, theirs.places);
}

#[test]
fn undo_changes_leaves_what_others_changed_since() {
    let (w, state, view) = opened();
    state.toggle_social_edit(&view.id);
    rename(state, "Audio");
    state.change_social_edit(|e| e.draft.read_as = ReadAs::List);
    state.keep_social_edit();
    let theirs = SocialView {
        name: "Theirs".into(),
        ..stored(&w, &view.id)
    };
    w.commands.save_social_view(&theirs).unwrap();
    state.undo_social_edit();
    let now = stored(&w, &view.id);
    assert_eq!((now.name.as_str(), now.read_as), ("Theirs", view.read_as));
}

#[test]
fn a_place_that_is_gone_keeps_no_change_from_being_kept() {
    let (w, state, view) = opened();
    // One the view has stays in it, while others it was about to have
    // can't be put there.
    state.toggle_social_edit(&view.id);
    rename(state, "Audio");
    state.change_social_edit(|e| e.add_place(place(HELP)));
    w.store.remove_social_place(ADA, GENERAL).unwrap();
    w.store.remove_social_place(ADA, HELP).unwrap();
    state.keep_social_edit();
    assert_eq!(edit(state).error, None);
    let now = stored(&w, &view.id);
    assert_eq!(now.name, "Audio");
    assert_eq!(now.places, [place(GENERAL)]);
    // Nor does Undo changes put back one that is gone.
    state.change_social_edit(|e| e.remove_place(&place(GENERAL)));
    state.keep_social_edit();
    assert!(stored(&w, &view.id).places.is_empty());
    state.undo_social_edit();
    assert_eq!(edit(state).error, None);
    assert!(!edit(state).changed());
    let now = stored(&w, &view.id);
    assert_eq!((now.name, now.places), (view.name, vec![]));
}

/// A place the panel took out, gone at a save in between and back since,
/// is put back by Undo changes.
#[test]
fn undo_changes_puts_back_a_place_that_was_gone_and_came_back() {
    let (w, state, view) = opened();
    state.toggle_social_edit(&view.id);
    state.change_social_edit(|e| e.remove_place(&place(GENERAL)));
    state.keep_social_edit();
    assert!(stored(&w, &view.id).places.is_empty());
    let general = w.store.social_place(ADA, GENERAL).unwrap().unwrap();
    w.store.remove_social_place(ADA, GENERAL).unwrap();
    rename(state, "Audio");
    state.keep_social_edit();
    assert_eq!(edit(state).error, None);
    w.store.put_social_place(&general).unwrap();
    state.undo_social_edit();
    assert_eq!(edit(state).error, None);
    assert!(!edit(state).changed());
    let now = stored(&w, &view.id);
    assert_eq!((now.name, now.places), (view.name, vec![place(GENERAL)]));
}

#[test]
fn a_new_view_is_made_without_what_is_gone() {
    let (w, state, _) = opened();
    state.new_social_view();
    state.change_social_edit(|e| e.add_place(place(HELP)));
    state.change_social_edit(|e| e.add_place(place(GENERAL)));
    rename(state, "Spec");
    w.store.remove_social_place(ADA, HELP).unwrap();
    state.keep_social_edit();
    let made = edit(state);
    assert_eq!((made.error, made.kept.places), (None, vec![place(GENERAL)]));
}

#[test]
fn an_account_removed_meanwhile_takes_its_places_and_no_change() {
    let (w, state, view) = opened();
    state.toggle_social_edit(&view.id);
    rename(state, "Audio");
    w.store.remove_social_account(ADA).unwrap();
    state.finish_social_edit();
    let now = stored(&w, &view.id);
    assert_eq!((now.name.as_str(), now.places), ("Audio", vec![]));
}

#[test]
fn a_space_after_a_kept_name_overwrites_no_one_elses_name() {
    let (w, state, view) = opened();
    state.toggle_social_edit(&view.id);
    rename(state, "Audio ");
    state.keep_social_edit();
    let mut theirs = stored(&w, &view.id);
    theirs.name = "Theirs".into();
    w.commands.save_social_view(&theirs).unwrap();
    state.change_social_edit(|e| e.draft.read_as = ReadAs::List);
    state.finish_social_edit();
    let now = stored(&w, &view.id);
    assert_eq!((now.name.as_str(), now.read_as), ("Theirs", ReadAs::List));
}

#[test]
fn where_replies_show_is_kept_with_the_view() {
    use postrinch_store::SocialReplies;
    let (w, state, view) = opened();
    assert_eq!(view.replies, SocialReplies::Threads, "new views start so");
    state.toggle_social_edit(&view.id);
    state.change_social_edit(|e| e.draft.replies = SocialReplies::Stream);
    state.finish_social_edit();
    assert_eq!(stored(&w, &view.id).replies, SocialReplies::Stream);
}
