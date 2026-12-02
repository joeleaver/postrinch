//! Removals interrupted after each of their writes: whatever of the
//! messages is gone is asked for again, and a repeat finishes.

use super::*;

fn with_messages(ids: &[(&str, i64)]) -> (tempfile::TempDir, Store) {
    let (dir, store) = ada_with_general();
    for (id, at) in ids {
        let message = message(ADA, GENERAL, id, *at);
        store.put_social_message(&message, id).unwrap();
    }
    let mark = |(id, at): &(&str, i64)| Mark {
        at: *at,
        id: (*id).into(),
    };
    let page = NewestPage {
        marks: ids.iter().map(mark).collect(),
        resume: Some("live".into()),
        next: None,
    };
    store
        .change_social_place(ADA, GENERAL, |p| {
            for sent in [false, true] {
                let side = p.cursors.side_mut(sent);
                let asked = side.clone();
                assert!(side.begin(&asked, page.clone(), Stamp::fresh()));
            }
        })
        .unwrap()
        .unwrap();
    (dir, store)
}

/// Ada's place, with three messages and a queued change, both its sides
/// read to the beginning.
fn read_whole() -> (tempfile::TempDir, Store) {
    let (dir, store) = with_messages(&[("m3", 3), ("m2", 2), ("m1", 1)]);
    store
        .queue_social_change(ADA, "c1", Some(GENERAL), &read_change("m1"), 1)
        .unwrap();
    (dir, store)
}

fn left(store: &Store) -> usize {
    store.social_place_message_ids(ADA, GENERAL).unwrap().len()
}

/// Where any of the `had` messages is gone, the place, as it is or as a
/// sync keeps it again, does not say that they are here.
fn asks_again(store: &Store, had: usize) {
    let kept = store
        .keep_social_place(channel(ADA, GENERAL, None), |kept, _| kept)
        .unwrap();
    let left = left(store);
    for sent in [false, true] {
        let side = kept.cursors.side(sent);
        assert!(left == had || !side.is_known(), "{left} of {had}: {side:?}");
    }
}

/// `remove`, in what `world` gives, interrupted after each of its writes:
/// what is left asks again, and a repeat leaves what `done` expects.
fn interrupted(
    world: impl Fn() -> (tempfile::TempDir, Store),
    remove: impl Fn(&Store) -> StoreResult<()>,
    done: impl Fn(&Store),
) {
    for writes in 0.. {
        let (dir, store) = world();
        let had = left(&store);
        store.fail_writes_after(Some(writes));
        let removed = remove(&store);
        store.fail_writes_after(None);
        if removed.is_ok() {
            assert!(writes > 1, "it writes more than once");
            done(&store);
            return;
        }
        // As the next start finds it.
        drop(store);
        let store = Store::open(dir.path()).unwrap();
        let place_gone = store.social_place(ADA, GENERAL).unwrap().is_none();
        asks_again(&store, had);
        if place_gone {
            // That kept it again.
            store.remove_social_place(ADA, GENERAL).unwrap();
        }
        remove(&store).unwrap();
        done(&store);
    }
}

fn gone(store: &Store) {
    assert!(store.social_place(ADA, GENERAL).unwrap().is_none());
    assert_eq!(store.db.count_type("SocialMessage").unwrap(), 0);
    assert_eq!(store.db.count_type("SocialMessageContent").unwrap(), 0);
    assert!(store.social_outbox(ADA).unwrap().is_empty());
}

#[test]
fn of_a_place() {
    interrupted(read_whole, |s| s.remove_social_place(ADA, GENERAL), gone);
}

#[test]
fn of_a_group() {
    interrupted(read_whole, |s| s.remove_social_group(ADA, GROUP), gone);
}

#[test]
fn of_an_account() {
    interrupted(read_whole, |s| s.remove_social_account(ADA), gone);
}

#[test]
fn of_an_accounts_messages_where_a_place_was_kept_meanwhile() {
    let remove = |s: &Store| s.remove_social_messages_of(ADA).map(drop);
    interrupted(read_whole, remove, |store| {
        asks_again(store, 3);
        assert_eq!(left(store), 0);
    });
}

#[test]
fn of_a_places_last_message() {
    let one = || with_messages(&[("m1", 1)]);
    let remove = |s: &Store| s.remove_social_message(ADA, GENERAL, "m1");
    interrupted(one, remove, |store| {
        asks_again(store, 1);
        assert_eq!(left(store), 0);
    });
}

#[test]
fn of_a_message_that_is_not_the_last_leaves_how_far_it_was_read() {
    let (_dir, store) = read_whole();
    let before = store.social_place(ADA, GENERAL).unwrap();
    for id in ["m2", "m1", "m1"] {
        store.remove_social_message(ADA, GENERAL, id).unwrap();
        assert_eq!(store.social_place(ADA, GENERAL).unwrap(), before);
    }
    assert_eq!(left(&store), 1);
}
