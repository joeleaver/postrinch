//! What an event says to the side it came of.

use postrinch_store::{NewestPage, PlaceCursors};
use serde_json::json;

use super::*;

const ADA: &str = "ada@a.example";
const DM: &str = "dm_abc";

/// A conversation both of whose sides were read, and had no messages.
fn empty() -> SocialPlace {
    let mut cursors = PlaceCursors::default();
    for sent in [false, true] {
        let side = cursors.side_mut(sent);
        let asked = side.clone();
        let page = NewestPage {
            marks: Vec::new(),
            resume: None,
            next: None,
        };
        assert!(side.begin(&asked, page, Stamp::fresh()));
    }
    SocialPlace {
        account: ADA.into(),
        id: DM.into(),
        kind: PlaceKind::Conversation,
        group: None,
        object: json!({}),
        followed: false,
        muted: false,
        notices: None,
        read_marker: None,
        last_activity: None,
        cursors,
    }
}

#[test]
fn a_message_begins_the_run_only_of_the_side_it_is_held_at() {
    for (came_sent, held_sent) in [(false, false), (false, true), (true, false), (true, true)] {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("store")).unwrap();
        let before = empty();
        store.put_social_place(&before).unwrap();
        let came = Came {
            sent: came_sent,
            cursor: Some("c1".into()),
            follows: Some(before.cursors.side(came_sent).stamp()),
        };
        let mark = Mark {
            at: 1,
            id: "m1".into(),
        };
        let of = EventOf::Message {
            mark,
            changed: false,
        };
        happened(&store, &before, Some(came), (held_sent, of), Some(1)).unwrap();
        let now = store.social_place(ADA, DM).unwrap().unwrap().cursors;
        for side in [false, true] {
            let begun = came_sent == held_sent && side == came_sent;
            let case = (came_sent, held_sent, side);
            assert_eq!(now.side(side).run().is_some(), begun, "{case:?}");
            if !begun {
                assert_eq!(now.side(side), before.cursors.side(side), "{case:?}");
            }
        }
    }
}

#[test]
fn a_repeated_event_puts_right_what_an_interrupted_write_left_of_the_last_post() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("store")).unwrap();
    store.put_social_place(&empty()).unwrap();
    let host = Authority::canonicalize("a.example").unwrap();
    let ada = Actor::new("ada", host.clone()).unwrap();
    let reader = Reader {
        account: &ada,
        place: DM,
        host: &host,
    };
    let hers: Message = serde_json::from_value(json!({
        "id": "m1", "author": ADA, "type": "message",
        "content": { "text": "Hi", "mime": "text/plain" },
        "attachments": [], "createdAt": "2026-01-01T12:00:00Z",
    }))
    .unwrap();
    let history = crate::history::History::default();
    let keep = || {
        let keeping = history.keeping();
        keep_message(&store, &reader, hers.clone(), None, Arrival::Any, &keeping)
    };
    // The message is written, when she last posted is not.
    store.fail_creates("SocialLastPosted", 1);
    assert!(keep().is_err());
    assert!(store.social_message(ADA, DM, "m1").unwrap().is_some());
    assert_eq!(store.social_last_posted(ADA, DM).unwrap(), None);
    // The event again: the message is as it says, and is left; when she
    // last posted is kept.
    assert!(keep().unwrap().is_empty());
    let posted = store.social_last_posted(ADA, DM).unwrap();
    assert_eq!(posted, Some(1_767_268_800_000));
}
