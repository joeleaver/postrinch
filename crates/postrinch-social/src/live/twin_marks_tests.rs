//! A read marker that moves by sync moves the channel's twins: Ada's and
//! Carl's copies of a channel Ada's home holds, and Dan's, whose home is
//! elsewhere.

use postrinch_store::{
    PlaceCursors, PlaceKind, SocialAccount, SocialAccountState, SocialChange, SocialMessage,
    SocialPlace,
};
use serde_json::json;

use super::*;

const ADA: &str = "ada@a.example";
const CARL: &str = "carl@a.example";
const DAN: &str = "dan@b.example";
const PLACE: &str = "https://a.example/api/groups/g1/channels/c1";

fn place(account: &str, id: &str, kind: PlaceKind) -> SocialPlace {
    SocialPlace {
        account: account.into(),
        id: id.into(),
        kind,
        group: None,
        object: json!({}),
        followed: true,
        muted: false,
        notices: None,
        read_marker: None,
        last_activity: None,
        cursors: PlaceCursors::default(),
    }
}

fn message(account: &str, id: &str, created: i64) -> SocialMessage {
    SocialMessage {
        account: account.into(),
        place: PLACE.into(),
        id: id.into(),
        parent: None,
        author: "bob@a.example".into(),
        kind: "message".into(),
        created,
        seq: 0,
        unread: true,
        mentions_me: false,
        deleted: false,
        message: json!({}),
        reactions: Vec::new(),
    }
}

/// Each account with the channel, and `m1`..`m3` in each copy but Dan's,
/// which has not fetched `m2` yet.
fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("store")).unwrap();
    for account in [ADA, CARL, DAN] {
        store
            .put_social_account(&SocialAccount {
                actor: account.into(),
                state: SocialAccountState::Active,
                profile: None,
                settings: None,
                key_id: None,
                added: None,
                read_guessed: Default::default(),
                keeps_read_markers: false,
            })
            .unwrap();
        store
            .put_social_place(&place(account, PLACE, PlaceKind::Channel))
            .unwrap();
        for (id, created) in [("m1", 10), ("m2", 20), ("m3", 30)] {
            if account != DAN || id != "m2" {
                store
                    .put_social_message(&message(account, id, created), "")
                    .unwrap();
            }
        }
    }
    (dir, store)
}

fn unread(store: &Store, account: &str) -> Vec<String> {
    let mut ids: Vec<_> = store
        .social_unread_messages(account, PLACE)
        .unwrap()
        .into_iter()
        .map(|m| m.id)
        .collect();
    ids.sort();
    ids
}

fn marker(store: &Store, account: &str) -> Option<String> {
    store
        .social_place(account, PLACE)
        .unwrap()
        .unwrap()
        .read_marker
}

fn queued(store: &Store, account: &str) -> Vec<SocialChange> {
    store
        .social_outbox(account)
        .unwrap()
        .into_iter()
        .map(|e| e.change)
        .collect()
}

#[test]
fn a_marker_that_moves_by_sync_moves_the_twins() {
    let (_dir, store) = store();
    let moved = move_with_twins(&store, ADA, PLACE, "m2").unwrap();
    let copies: Vec<_> = moved
        .iter()
        .map(|m| (m.account.as_str(), m.marker.as_str(), m.queued))
        .collect();
    // Dan has no `m2`: his marker moves to the newest he holds of up to
    // then. Only Carl's home holds the channel, and keeps a marker.
    assert_eq!(
        copies,
        [(ADA, "m2", false), (CARL, "m2", true), (DAN, "m1", false)]
    );
    for account in [ADA, CARL, DAN] {
        assert_eq!(unread(&store, account), ["m3"], "{account}");
    }
    assert_eq!(marker(&store, CARL).as_deref(), Some("m2"));
    assert_eq!(marker(&store, DAN).as_deref(), Some("m1"));
    let read_m2 = SocialChange::Read {
        message: "m2".into(),
    };
    assert_eq!(queued(&store, CARL), [read_m2]);
    assert!(queued(&store, DAN).is_empty());
    assert!(queued(&store, ADA).is_empty());
}

#[test]
fn twins_follow_only_forward_and_only_a_marker_that_moved() {
    let (_dir, store) = store();
    move_with_twins(&store, CARL, PLACE, "m3").unwrap();
    assert!(unread(&store, ADA).is_empty());
    // Ada's marker, behind where Carl's moved hers, moves nothing.
    assert!(
        move_with_twins(&store, ADA, PLACE, "m2")
            .unwrap()
            .is_empty()
    );
    assert_eq!(marker(&store, CARL).as_deref(), Some("m3"));
    // Followed again, the twins are where it is: nothing more is queued.
    assert!(follow(&store, CARL, PLACE, "m3").unwrap().is_empty());
    assert_eq!(queued(&store, ADA).len(), 1);
}

#[test]
fn the_same_move_queued_again_is_queued_once() {
    let (_dir, store) = store();
    let id = client_id(ADA, PLACE, "m2");
    assert_eq!(id.len(), 32);
    assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));
    assert_ne!(id, client_id(ADA, PLACE, "m3"));
    assert_ne!(id, client_id(CARL, PLACE, "m2"));
    let read = SocialChange::Read {
        message: "m2".into(),
    };
    for _ in 0..2 {
        let id = client_id(ADA, PLACE, "m2");
        store
            .queue_social_change(ADA, &id, Some(PLACE), &read, 0)
            .unwrap();
    }
    assert_eq!(queued(&store, ADA), [read]);
}

#[test]
fn a_conversation_has_no_twins() {
    let (_dir, store) = store();
    let dm = "dm_1";
    for account in [ADA, CARL] {
        store
            .put_social_place(&place(account, dm, PlaceKind::Conversation))
            .unwrap();
        let mut m = message(account, "d1", 10);
        m.place = dm.into();
        store.put_social_message(&m, "").unwrap();
    }
    let moved = move_with_twins(&store, ADA, dm, "d1").unwrap();
    assert_eq!(moved.len(), 1);
    assert_eq!(store.social_unread_count(CARL, dm).unwrap(), 1);
}
