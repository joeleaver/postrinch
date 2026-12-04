//! A view's tally is read from what each place keeps of its unread
//! messages, decoding only those a filter by tags or words must read: it
//! counts as reading each message would, for every kind of filter, and
//! follows what changes once kept.

use postrinch_store::{ContentKind, PlaceRef, SocialView};

use super::*;
use crate::{HOME, MENTIONS, SocialViewTally};

const CARL_ELSEWHERE: &str = "carl@elsewhere.example";

/// #general (heard for mentions and replies): Ada's own question, read,
/// and, unread, Bob's tagged hello, his memo mentioning her, his answer
/// to her, his aside answering his hello, his deleted mention, and a
/// hello from Carl.
fn general() -> World {
    let world = world();
    let mut own = message(ADA, GENERAL, "mine", 1, ADA, "my question");
    own.unread = false;
    world.put(&own);
    let mut tagged = message(ADA, GENERAL, "b1", 2, BOB, "hello world");
    tagged.message["tags"] = json!(["#News"]);
    world.put(&tagged);
    let mut memo = message(ADA, GENERAL, "b2", 3, BOB, "hello there");
    memo.kind = "memo".into();
    memo.mentions_me = true;
    world.put(&memo);
    let mut answer = message(ADA, GENERAL, "b3", 4, BOB, "an answer");
    answer.parent = Some("mine".into());
    world.put(&answer);
    let mut aside = message(ADA, GENERAL, "b4", 5, BOB, "an aside");
    aside.parent = Some("b1".into());
    world.put(&aside);
    let mut gone = message(ADA, GENERAL, "b5", 6, BOB, "bye");
    gone.mentions_me = true;
    gone.deleted = true;
    world.put(&gone);
    world.put(&message(ADA, GENERAL, "c1", 7, CARL_ELSEWHERE, "hello"));
    world
}

/// A view of Ada's of #general, filtered by `search` and `kinds`.
fn filtered(world: &World, search: &str, kinds: &[ContentKind]) -> String {
    let mut view: SocialView = world.commands.social_view(HOME).unwrap().view;
    view.id = String::new();
    view.name = format!("{search} {kinds:?}");
    view.places = vec![PlaceRef {
        account: ADA.into(),
        id: GENERAL.into(),
    }];
    view.filters.search = search.into();
    view.filters.kinds = kinds.to_vec();
    world.commands.save_social_view(&view).unwrap().id
}

/// A view's unread, mentions and called.
fn tally(world: &World, id: &str) -> (usize, usize, usize) {
    let SocialViewTally {
        unread,
        mentions,
        called,
        ..
    } = world.commands.social_view_tally(id).unwrap();
    (unread, mentions, called)
}

#[test]
fn a_tally_counts_as_each_filter_reads_the_messages() {
    let world = general();
    let view =
        |search: &str, kinds: &[ContentKind]| tally(&world, &filtered(&world, search, kinds));
    // Home shows posts alone: Bob's memo.
    assert_eq!(tally(&world, HOME), (1, 1, 1));
    // The deleted mention counts, but is quiet; the answer to Ada calls.
    assert_eq!(tally(&world, MENTIONS), (2, 2, 1));
    assert_eq!(view("", &[]), (6, 2, 2));
    assert_eq!(view("from:bob", &[]), (5, 2, 2));
    assert_eq!(view("from:carl", &[]), (1, 0, 0));
    assert_eq!(view("from:carl@elsewhere.example", &[]), (1, 0, 0));
    assert_eq!(view("tag:news", &[]), (1, 0, 0));
    assert_eq!(view("tag:#NEWS from:bob", &[]), (1, 0, 0));
    assert_eq!(view("tag:news from:carl", &[]), (0, 0, 0));
    assert_eq!(view("hello", &[]), (3, 1, 1));
    // A word matches the author too.
    assert_eq!(view("elsewhere", &[]), (1, 0, 0));
    assert_eq!(view("\"hello there\"", &[]), (1, 1, 1));
    assert_eq!(view("from:bob hello", &[]), (2, 1, 1));
    assert_eq!(view("", &[ContentKind::Memo]), (1, 1, 1));
    assert_eq!(view("hello", &[ContentKind::Memo]), (1, 1, 1));
    assert_eq!(view("aside", &[ContentKind::Memo]), (0, 0, 0));
}

#[test]
fn a_tally_follows_what_changes_once_counted() {
    let world = general();
    let memos = filtered(&world, "", &[ContentKind::Memo]);
    let bob = filtered(&world, "from:bob", &[]);
    assert_eq!(tally(&world, &memos), (1, 1, 1));
    assert_eq!(tally(&world, &bob), (5, 2, 2));
    // The aside is edited into a memo; Bob's memo is deleted.
    let mut aside = message(ADA, GENERAL, "b4", 5, BOB, "an aside");
    aside.parent = Some("b1".into());
    aside.kind = "memo".into();
    world.put(&aside);
    let mut memo = message(ADA, GENERAL, "b2", 3, BOB, "hello there");
    memo.kind = "memo".into();
    memo.mentions_me = true;
    memo.deleted = true;
    world.put(&memo);
    assert_eq!(tally(&world, &memos), (2, 1, 0));
    assert_eq!(tally(&world, &bob), (5, 2, 1));
    // Ada's question goes: the answer to it no longer calls for her.
    world
        .store
        .remove_social_message(ADA, GENERAL, "mine")
        .unwrap();
    assert_eq!(tally(&world, &bob), (5, 2, 0));
    // Read all: nothing is left to count.
    let marked = world.commands.mark_social_read(ADA, GENERAL, None).unwrap();
    assert_eq!(marked, 6);
    assert_eq!(tally(&world, MENTIONS), (0, 0, 0));
}

#[test]
fn read_all_reads_up_to_the_newest_unread_reply() {
    let world = general();
    let mut late = message(ADA, GENERAL, "b6", 9, BOB, "late answer");
    late.parent = Some("b1".into());
    world.put(&late);
    // Bob's newest after it, already read: read all stops at the reply.
    let mut seen = message(ADA, GENERAL, "b7", 10, BOB, "seen");
    seen.unread = false;
    world.put(&seen);
    assert_eq!(
        world.commands.mark_social_read(ADA, GENERAL, None).unwrap(),
        7
    );
    let place = world.store.social_place(ADA, GENERAL).unwrap().unwrap();
    assert_eq!(place.read_marker.as_deref(), Some("b6"));
}
