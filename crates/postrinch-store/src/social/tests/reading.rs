//! A guessed read state corrected to the home provider's marker.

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

/// Ada's read state of `GENERAL` is a guess.
fn guessed(store: &Store) {
    store
        .change_social_account(ADA, |a| {
            a.read_guessed.insert(GENERAL.into());
        })
        .unwrap();
}

fn is_guessed(store: &Store) -> bool {
    let ada = store.social_account(ADA).unwrap().unwrap();
    ada.read_guessed.contains(GENERAL)
}

/// GENERAL with m1, m2, m2b (in m2's second), m3 and Ada's own m4, all
/// read here.
fn all_read() -> (tempfile::TempDir, Store) {
    let (dir, store) = ada_with_general();
    let mut mine = message(ADA, GENERAL, "m4", 4);
    mine.author = ADA.into();
    for m in [
        message(ADA, GENERAL, "m1", 1),
        message(ADA, GENERAL, "m2", 2),
        // In m2's second, and came after it.
        message(ADA, GENERAL, "m2b", 2),
        message(ADA, GENERAL, "m3", 3),
        mine,
    ] {
        store.put_social_message(&m, &m.id).unwrap();
    }
    store
        .set_social_messages_read(ADA, GENERAL, (4, 0))
        .unwrap();
    // The count is held from here on, and must follow.
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 0);
    (dir, store)
}

const NOTHING_READ: [(&str, bool); 5] = [
    ("m1", true),
    ("m2", true),
    ("m2b", true),
    ("m3", true),
    ("m4", false),
];

#[test]
fn a_guess_reads_as_the_marker_says_whatever_was_read_here() {
    let (_dir, store) = all_read();
    guessed(&store);
    let changed = store
        .correct_social_read_guess(ADA, GENERAL, Some("m2"), false)
        .unwrap();
    assert_eq!(changed, Some(2));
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
    assert!(!is_guessed(&store));

    // Corrected once: what is read here from now on stays read.
    store
        .set_social_messages_read(ADA, GENERAL, (4, 0))
        .unwrap();
    let again = store.correct_social_read_guess(ADA, GENERAL, None, true);
    assert_eq!(again.unwrap(), Some(0));
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 0);
}

#[test]
fn of_the_markers_own_second_what_came_before_it_is_read() {
    let (_dir, store) = all_read();
    guessed(&store);
    store
        .correct_social_read_guess(ADA, GENERAL, Some("m2b"), false)
        .unwrap();
    let expected = [
        ("m1", false),
        ("m2", false),
        ("m2b", false),
        ("m3", true),
        ("m4", false),
    ];
    assert_eq!(unread(&store), pairs(&expected));
}

/// No marker, or one naming a message older than all that is kept, once
/// the newest page is: nothing but the person's own is read.
#[test]
fn a_guess_with_nothing_read_at_home_is_unread() {
    for read in [None, Some("m0")] {
        let (_dir, store) = all_read();
        guessed(&store);
        store
            .correct_social_read_guess(ADA, GENERAL, read, true)
            .unwrap();
        assert_eq!(unread(&store), pairs(&NOTHING_READ), "{read:?}");
        assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 4);
        assert!(!is_guessed(&store));
    }
}

/// A marker naming a message not kept, before the newest page is: it may
/// be newer than all that is, so nothing changes yet.
#[test]
fn a_marker_ahead_of_what_is_kept_waits() {
    let (_dir, store) = all_read();
    guessed(&store);
    let waits = store.correct_social_read_guess(ADA, GENERAL, Some("m9"), false);
    assert_eq!(waits.unwrap(), None);
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 0);
    assert!(is_guessed(&store));
}

#[test]
fn a_place_not_guessed_or_not_here_changes_nothing() {
    let (_dir, store) = all_read();
    let not_guessed = store.correct_social_read_guess(ADA, GENERAL, None, true);
    assert_eq!(not_guessed.unwrap(), Some(0));
    assert_eq!(store.social_unread_count(ADA, GENERAL).unwrap(), 0);

    let other = "https://groups.example/api/groups/g1/channels/other";
    store
        .change_social_account(ADA, |a| {
            a.read_guessed.insert(other.into());
        })
        .unwrap();
    let gone = store.correct_social_read_guess(ADA, other, None, true);
    assert_eq!(gone.unwrap(), Some(0));
    assert!(store.social_place(ADA, other).unwrap().is_none());
    let ada = store.social_account(ADA).unwrap().unwrap();
    assert!(ada.read_guessed.is_empty());
}

#[test]
fn a_place_forgotten_is_no_longer_a_guess() {
    let (_dir, store) = all_read();
    guessed(&store);
    let other = "https://groups.example/api/groups/g1/channels/other";
    store
        .change_social_account(ADA, |a| {
            a.read_guessed.insert(other.into());
        })
        .unwrap();
    store.remove_social_place(ADA, GENERAL).unwrap();
    assert!(!is_guessed(&store));
    // Only the place forgotten.
    let ada = store.social_account(ADA).unwrap().unwrap();
    assert!(ada.read_guessed.contains(other));
}

#[test]
fn a_group_forgotten_takes_its_channels_guesses() {
    let (_dir, store) = all_read();
    let other = "https://groups.example/api/groups/g1/channels/other";
    store.put_social_place(&channel(ADA, other, None)).unwrap();
    store
        .change_social_account(ADA, |a| {
            a.read_guessed.insert(other.into());
        })
        .unwrap();
    store.remove_social_group(ADA, GROUP).unwrap();
    let ada = store.social_account(ADA).unwrap().unwrap();
    assert!(ada.read_guessed.is_empty());
}
