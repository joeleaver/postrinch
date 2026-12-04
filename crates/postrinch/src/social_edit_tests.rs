use postrinch_commands::{BuiltInView, SocialViewEntry};
use postrinch_store::{ContentKind, GroupRef, PlaceRef, ReadAs};

use super::*;

fn own(name: &str) -> SocialViewEntry {
    let mut view = SocialEdit::new_view().draft;
    view.id = "v1".into();
    view.name = name.into();
    SocialViewEntry {
        view,
        built_in: None,
        original: None,
    }
}

fn home() -> SocialViewEntry {
    let original = BuiltInView::Home.original();
    SocialViewEntry {
        view: original.clone(),
        built_in: Some(BuiltInView::Home),
        original: Some(original),
    }
}

fn place(account: &str, id: &str) -> PlaceRef {
    PlaceRef {
        account: account.into(),
        id: id.into(),
    }
}

#[test]
fn a_view_opens_as_it_is_and_nothing_is_changed_yet() {
    let edit = SocialEdit::of(&own("Rust Audio"));
    assert!(!edit.changed());
    assert!(!edit.unnamed());
    assert!(edit.is_of("v1"));
    assert!(!edit.is_new());
}

#[test]
fn a_new_view_is_made_by_keeping_it_and_is_edited_from_then_on() {
    let mut edit = SocialEdit::new_view();
    let turn = edit.turn;
    assert!(edit.is_new() && edit.unnamed());
    assert!(!edit.is_of(""));
    edit.draft.name = "   ".into();
    assert!(edit.unnamed());
    edit.draft.name = "Spec ".into();
    assert!(!edit.changed(), "there is nothing to go back to");
    let made = SocialView {
        id: "v7".into(),
        order: 3,
        name: "Spec".into(),
        ..edit.draft.clone()
    };
    edit.keep(made);
    assert!(edit.is_of("v7") && !edit.changed());
    assert_eq!(edit.turn, turn, "the fields stay put");
    assert_eq!(edit.draft.name, "Spec ", "as it is typed");
    assert_eq!(edit.removal(), Some(Removal::Delete));
    edit.draft.name = "Spec work".into();
    assert!(edit.changed());
    edit.undo();
    assert_eq!(
        (edit.draft.id.as_str(), edit.draft.name.as_str()),
        ("v7", "Spec")
    );
}

#[test]
fn each_opening_of_the_panel_has_its_own_turn() {
    let (one, two) = (SocialEdit::new_view(), SocialEdit::new_view());
    assert_ne!(one.turn, two.turn);
}

#[test]
fn what_others_change_meanwhile_is_followed_where_the_panel_did_not_change_it() {
    let (a, b, c, d) = (
        place("ada@groups.example", "a"),
        place("ada@groups.example", "b"),
        place("ada@groups.example", "c"),
        place("ada@groups.example", "d"),
    );
    let mut entry = own("Rust Audio");
    entry.view.places = vec![a.clone(), b.clone()];
    let mut edit = SocialEdit::of(&entry);
    edit.draft.name = "Rust".into();
    edit.draft.filters.search = "tag:mine".into();
    edit.remove_place(&a);
    edit.add_place(c.clone());
    let mut stored = entry.view.clone();
    stored.order = 4;
    stored.name = "Renamed".into();
    stored.read_as = ReadAs::List;
    stored.places = vec![a.clone(), b.clone(), d.clone()];
    edit.adopt(&stored);
    assert_eq!(edit.draft.name, "Rust", "the panel's change stays");
    assert_eq!(edit.draft.filters.search, "tag:mine");
    assert_eq!(edit.draft.read_as, ReadAs::List);
    assert_eq!(edit.draft.order, 4);
    assert_eq!(edit.draft.places, [b.clone(), d.clone(), c]);
    // Undo changes takes back the panel's changes alone.
    edit.undo();
    assert_eq!(edit.draft.name, "Renamed");
    assert_eq!(edit.draft.read_as, ReadAs::List);
    assert_eq!(edit.draft.places, [a, b.clone(), d.clone()]);
    // A place taken out elsewhere is out.
    stored.places = vec![d.clone()];
    edit.adopt(&stored);
    assert_eq!(edit.draft.places, [d]);
    assert!(!edit.changed());
}

#[test]
fn every_kind_shows_until_one_is_unticked() {
    let mut edit = SocialEdit::of(&own("v"));
    assert!(KINDS.iter().all(|&k| edit.shows(k)));
    edit.toggle_kind(ContentKind::Chat);
    assert_eq!(
        edit.draft.filters.kinds,
        [ContentKind::Memo, ContentKind::Article]
    );
    assert!(!edit.shows(ContentKind::Chat));
}

#[test]
fn ticking_every_kind_again_names_none_so_new_kinds_show_too() {
    let mut edit = SocialEdit::of(&own("v"));
    edit.toggle_kind(ContentKind::Memo);
    edit.toggle_kind(ContentKind::Memo);
    assert!(edit.draft.filters.kinds.is_empty());
    assert!(!edit.changed());
}

#[test]
fn the_last_kind_ticked_stays_ticked() {
    let mut edit = SocialEdit::of(&own("v"));
    edit.toggle_kind(ContentKind::Chat);
    edit.toggle_kind(ContentKind::Memo);
    assert_eq!(edit.draft.filters.kinds, [ContentKind::Article]);
    edit.toggle_kind(ContentKind::Article);
    assert_eq!(edit.draft.filters.kinds, [ContentKind::Article]);
}

#[test]
fn kinds_are_kept_in_shows_order_whatever_order_they_are_ticked_in() {
    let mut edit = SocialEdit::of(&own("v"));
    edit.toggle_kind(ContentKind::Chat);
    edit.toggle_kind(ContentKind::Memo);
    edit.toggle_kind(ContentKind::Chat);
    assert_eq!(
        edit.draft.filters.kinds,
        [ContentKind::Chat, ContentKind::Article]
    );
}

#[test]
fn a_place_or_group_is_added_once_whatever_the_accounts_spelling() {
    let mut edit = SocialEdit::of(&own("v"));
    edit.add_place(place("ada@groups.example", "c1"));
    edit.add_place(place("Ada@Groups.Example", "c1"));
    assert_eq!(edit.draft.places.len(), 1);
    let group = GroupRef {
        account: "ada@groups.example".into(),
        uri: "https://groups.example/api/groups/g1".into(),
    };
    edit.add_group(group.clone());
    edit.add_group(group.clone());
    assert_eq!(edit.draft.groups.len(), 1);
    assert!(edit.has_group(&group));
    edit.remove_group(&group);
    edit.remove_place(&place("ADA@groups.example", "c1"));
    assert!(edit.draft.places.is_empty() && edit.draft.groups.is_empty());
}

#[test]
fn the_persons_view_is_deleted_and_a_built_in_one_put_back_only_when_changed() {
    assert_eq!(SocialEdit::of(&own("v")).removal(), Some(Removal::Delete));
    assert_eq!(SocialEdit::new_view().removal(), None);
    assert_eq!(SocialEdit::of(&home()).removal(), None);
    let mut changed = home();
    changed.view.read_as = ReadAs::Stream;
    assert_eq!(SocialEdit::of(&changed).removal(), Some(Removal::PutBack));
    let mut edit = SocialEdit::of(&home());
    edit.draft.read_as = ReadAs::Stream;
    assert_eq!(edit.removal(), Some(Removal::PutBack));
    assert_eq!(Removal::Delete.label(), "Delete view");
    assert_eq!(Removal::PutBack.label(), "Back to the original");
}

#[test]
fn filters_narrow_only_views_that_show_messages() {
    assert!(SocialEdit::of(&own("v")).filters_apply());
    assert!(SocialEdit::of(&home()).filters_apply());
    let drafts = BuiltInView::Drafts.original();
    let edit = SocialEdit::of(&SocialViewEntry {
        view: drafts.clone(),
        built_in: Some(BuiltInView::Drafts),
        original: Some(drafts),
    });
    assert!(!edit.filters_apply());
}

#[test]
fn a_built_in_view_put_back_opens_on_its_original_and_a_persons_own_has_none() {
    let mut changed = home();
    changed.view.read_as = ReadAs::Stream;
    let mut edit = SocialEdit::of(&changed);
    edit.error = Some("trouble".into());
    let back = edit.put_back().unwrap();
    assert_eq!(back.draft, BuiltInView::Home.original());
    assert!(!back.changed());
    assert_eq!(back.error, None);
    assert_eq!(back.removal(), None);
    assert_eq!(SocialEdit::of(&own("v")).put_back(), None);
}

#[test]
fn the_space_around_a_name_is_no_change() {
    let mut edit = SocialEdit::of(&home());
    edit.draft.name.push(' ');
    assert!(!edit.changed());
    assert_eq!(edit.removal(), None);
    edit.draft.name.push('x');
    assert!(edit.changed());
    assert_eq!(edit.removal(), Some(Removal::PutBack));
}

#[test]
fn another_order_is_followed_with_what_the_panel_added_and_took_out() {
    let [a, b, c, d] = ["a", "b", "c", "d"].map(|id| place("ada@x.example", id));
    let mut entry = own("V");
    entry.view.places = vec![a.clone(), b.clone(), c.clone()];
    let mut edit = SocialEdit::of(&entry);
    edit.remove_place(&b);
    edit.add_place(d.clone());
    let mut theirs = entry.view.clone();
    theirs.places = vec![c.clone(), b.clone(), a.clone()];
    edit.adopt(&theirs);
    assert_eq!(edit.draft.places, [c, a, d]);
    edit.undo();
    assert_eq!(edit.draft.places, theirs.places);
}

#[test]
fn a_new_view_shows_replies_in_threads_and_where_they_show_is_edited_as_the_rest() {
    use postrinch_store::SocialReplies;
    assert_eq!(SocialEdit::new_view().draft.replies, SocialReplies::Threads);
    let entry = own("Rust Audio");
    let mut edit = SocialEdit::of(&entry);
    let mut stored = entry.view.clone();
    stored.replies = SocialReplies::Stream;
    edit.adopt(&stored);
    assert_eq!(edit.draft.replies, SocialReplies::Stream, "followed");
    assert!(!edit.changed());
    edit.draft.replies = SocialReplies::Threads;
    assert!(edit.changed());
    stored.name = "Renamed".into();
    edit.adopt(&stored);
    assert_eq!(
        edit.draft.replies,
        SocialReplies::Threads,
        "the panel's stays"
    );
    edit.undo();
    assert_eq!(edit.draft.replies, SocialReplies::Stream);
}
