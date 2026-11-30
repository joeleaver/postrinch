//! Clearing up after removals by versions that kept no record of them.

use super::*;

/// As a version that deleted only the account, its calendars and proposed
/// answers left it.
#[test]
fn what_earlier_versions_left_is_cleared_once() {
    let (dir, store) = store_with(&["me@example.org", "other@example.org"]);
    let (me, other) = (address("me@example.org"), address("other@example.org"));
    fill(&store, &other);
    let before = counts(&store);
    fill(&store, &me);
    store.put_view(&view("mine", &[&me])).unwrap();
    for (type_name, field) in [(ACCOUNT, "key"), ("ProposedAnswer", "key")] {
        for (id, _) in store.owned(type_name, field, |o| o == me.key()).unwrap() {
            store.db.delete(type_name, id).unwrap();
        }
    }
    store.remove_info("leftovers").unwrap();
    drop(store);
    let store = Store::open(dir.path()).unwrap();
    assert!(!store.outgoing_for(&me).unwrap().is_empty(), "left behind");
    assert_eq!(store.outbox(&me).unwrap().len(), 1, "read into memory");

    assert!(store.clear_leftovers().unwrap());
    let mut expected = before;
    expected.insert("Label".into(), 1);
    expected.insert(ACCOUNT.into(), 1);
    assert_eq!(counts(&store), expected);
    assert!(
        store.clear_leftovers().unwrap(),
        "the window's part is left"
    );
    store.leftovers_tidied().unwrap();
    assert!(!store.clear_leftovers().unwrap());
    assert_eq!(store.outbox(&other).unwrap().len(), 1);
    assert!(store.outbox(&me).unwrap().is_empty());
}

#[test]
fn an_account_added_before_the_clearing_finds_nothing_left_of_it() {
    let (dir, store) = store_with(&["me@example.org", "other@example.org"]);
    let (me, other) = (address("me@example.org"), address("other@example.org"));
    fill(&store, &me);
    fill(&store, &other);
    for (id, _) in store.owned(ACCOUNT, "key", |o| o == me.key()).unwrap() {
        store.db.delete(ACCOUNT, id).unwrap();
    }
    store.remove_info("leftovers").unwrap();
    drop(store);
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(store.outbox(&me).unwrap().len(), 1, "left behind");

    let again = Account::new(me.clone(), Provider::Google);
    store.put_account(&again).unwrap();
    for (type_name, field) in OWNED {
        let mine = store.owned(type_name, field, |o| o == me.key()).unwrap();
        assert!(mine.is_empty(), "{type_name}");
    }
    assert!(store.outbox(&me).unwrap().is_empty());
    assert_eq!(store.outbox(&other).unwrap().len(), 1);
    let removed = store.removed_accounts().unwrap();
    assert_eq!(removed.len(), 1, "the window is to clear its part");
    assert_eq!(removed[0].0, me.key());
    store.put_account(&again).unwrap();
    assert!(store.clear_leftovers().unwrap());
    assert!(store.account(&me).unwrap().is_some());
}

/// The store is clear, and the window has not done its part.
#[test]
fn an_account_added_before_the_windows_part_leaves_it_to_be_done() {
    let (_dir, store) = store_with(&[]);
    store.remove_info("leftovers").unwrap();
    assert!(store.clear_leftovers().unwrap());
    let me = address("me@example.org");
    let account = Account::new(me.clone(), Provider::Google);
    store.put_account(&account).unwrap();
    assert_eq!(store.removed_accounts().unwrap().len(), 1);
}

#[test]
fn a_new_store_has_no_leftovers() {
    let (_dir, store) = store_with(&[]);
    assert!(!store.clear_leftovers().unwrap());
}
