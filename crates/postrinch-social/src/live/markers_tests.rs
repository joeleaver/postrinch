//! A marker moves forward in the order the store keeps a place: of messages
//! made in one instant, by the order they came in, not by id.

use postrinch_store::{PlaceCursors, PlaceKind, SocialMessage, SocialPlace};
use serde_json::json;

use super::*;

const ADA: &str = "ada@a.example";
const PLACE: &str = "https://a.example/api/groups/g1/channels/c1";

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("store")).unwrap();
    store
        .put_social_place(&SocialPlace {
            account: ADA.into(),
            id: PLACE.into(),
            kind: PlaceKind::Channel,
            group: None,
            object: json!({}),
            followed: true,
            muted: false,
            notices: None,
            read_marker: None,
            last_activity: None,
            cursors: PlaceCursors::default(),
        })
        .unwrap();
    // "10" came after "9", though it is the lesser as text.
    for id in ["9", "10"] {
        let message = SocialMessage {
            account: ADA.into(),
            place: PLACE.into(),
            id: id.into(),
            parent: None,
            author: "bob@a.example".into(),
            kind: "message".into(),
            created: 10,
            seq: 0,
            unread: true,
            mentions_me: false,
            deleted: false,
            message: json!({}),
            reactions: Vec::new(),
        };
        store.put_social_message(&message, "").unwrap();
    }
    (dir, store)
}

fn marker(store: &Store) -> Option<String> {
    store.social_place(ADA, PLACE).unwrap().unwrap().read_marker
}

#[test]
fn of_one_instant_it_moves_to_the_later_and_not_back() {
    let (_dir, store) = store();
    assert!(move_to(&store, ADA, PLACE, "9").unwrap());
    // Read up to "9" alone: "10" came after it.
    assert_eq!(store.social_unread_count(ADA, PLACE).unwrap(), 1);
    assert!(move_to(&store, ADA, PLACE, "10").unwrap());
    assert_eq!(store.social_unread_count(ADA, PLACE).unwrap(), 0);
    assert!(!move_to(&store, ADA, PLACE, "9").unwrap());
    assert_eq!(marker(&store).as_deref(), Some("10"));
}

#[test]
fn a_marker_moved_meanwhile_further_on_is_not_moved_back() {
    let (_dir, store) = store();
    let mut moved_meanwhile = false;
    // While "9" is weighed against no marker, the person reads to "10".
    let moved = move_to_with(&store, ADA, PLACE, "9", || {
        if !moved_meanwhile {
            moved_meanwhile = true;
            assert!(move_to(&store, ADA, PLACE, "10").unwrap());
        }
    })
    .unwrap();
    assert!(!moved);
    assert_eq!(marker(&store).as_deref(), Some("10"));
}
