//! A place read again as the home provider's marker says.

use super::*;

/// Whether each of `GENERAL`'s messages is unread, by id.
fn unread(store: &Store) -> Vec<(String, bool)> {
    let mut all: Vec<_> = store
        .social_place_messages(ADA, GENERAL)
        .unwrap()
        .into_iter()
        .map(|m| (m.id, m.unread))
        .collect();
    all.sort();
    all
}

fn pairs(expected: &[(&str, bool)]) -> Vec<(String, bool)> {
    expected
        .iter()
        .map(|(id, u)| (id.to_string(), *u))
        .collect()
}

#[test]
fn a_place_reads_as_the_marker_says_whatever_was_read_here() {
    let (_dir, store) = ada_with_general();
    let mut mine = message(ADA, GENERAL, "m4", 4);
    mine.author = ADA.into();
    for m in [
        message(ADA, GENERAL, "m1", 1),
        message(ADA, GENERAL, "m2", 2),
        // In the marker's second: before or after it, which is not known.
        message(ADA, GENERAL, "m2b", 2),
        message(ADA, GENERAL, "m3", 3),
        mine,
    ] {
        store.put_social_message(&m, &m.id).unwrap();
    }
    store.set_social_messages_read(ADA, GENERAL, 4).unwrap();
    // The count is held from here on, and must follow.
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 0);

    let changed = store
        .read_social_place_as(ADA, GENERAL, Some("m2"))
        .unwrap();
    assert_eq!(changed, 2);
    let expected = [
        ("m1", false),
        ("m2", false),
        ("m2b", true),
        ("m3", true),
        ("m4", false),
    ];
    assert_eq!(unread(&store), pairs(&expected));
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 2);
    let place = store.social_place(ADA, GENERAL).unwrap().unwrap();
    assert_eq!(place.read_marker.as_deref(), Some("m2"));

    // No marker, or one naming a message not kept (older than all that
    // is): nothing but the person's own is read.
    for read in [None, Some("m0")] {
        store.read_social_place_as(ADA, GENERAL, read).unwrap();
        let expected = [
            ("m1", true),
            ("m2", true),
            ("m2b", true),
            ("m3", true),
            ("m4", false),
        ];
        assert_eq!(unread(&store), pairs(&expected), "{read:?}");
        assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 4);
    }
}

#[test]
fn a_place_not_here_changes_nothing() {
    let (_dir, store) = ada_with_general();
    let other = "https://groups.example/api/groups/g1/channels/other";
    assert_eq!(store.read_social_place_as(ADA, other, None).unwrap(), 0);
    assert!(store.social_place(ADA, other).unwrap().is_none());
}
