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
    for v in [
        view("mine", &[&me]),
        view("both", &[&me, &other]),
        view("other", &[&other]),
    ] {
        store.put_view(&v).unwrap();
    }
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
    expected.insert("SavedView".into(), 2);
    assert_eq!(counts(&store), expected);
    let mut views = store.views().unwrap();
    views.sort_by(|a, b| a.key.cmp(&b.key));
    assert_eq!(views, [view("both", &[&other]), view("other", &[&other])]);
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
    // As a Google account is, and as an IMAP account is.
    added_before_the_clearing(|store, account| store.put_account(account).unwrap());
    added_before_the_clearing(|store, account| {
        let changed = store.change_account(&account.address, |_| account.clone());
        assert_eq!(changed.unwrap(), *account);
    });
}

fn added_before_the_clearing(put: impl Fn(&Store, &Account)) {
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
    put(&store, &again);
    for (type_name, field) in OWNED {
        let mine = store.owned(type_name, field, |o| o == me.key()).unwrap();
        assert!(mine.is_empty(), "{type_name}");
    }
    assert!(store.outbox(&me).unwrap().is_empty());
    assert_eq!(store.outbox(&other).unwrap().len(), 1);
    let removed = store.removed_accounts().unwrap();
    assert_eq!(removed.len(), 1, "the window is to clear its part");
    assert_eq!(removed[0].key, me.key());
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

/// Added while its leftovers are looked for, it loses nothing of its own:
/// each thing is asked about again as it goes.
#[test]
fn an_account_added_during_the_clearing_loses_nothing() {
    let (_dir, store) = store_with(&["other@example.org"]);
    let (me, other) = (address("me@example.org"), address("other@example.org"));
    fill(&store, &other);
    let added = std::cell::Cell::new(false);
    let wanted = |owner: &str| {
        // Asked of something of the other's, so in the midst of looking.
        if owner == other.key() && !added.replace(true) {
            add(&store, &me);
            fill(&store, &me);
        }
        owner == me.key()
    };
    store.erase_absent(wanted).unwrap();
    assert!(added.get());
    for (type_name, field) in OWNED {
        let mine = store.owned(type_name, field, |o| o == me.key()).unwrap();
        assert!(!mine.is_empty(), "{type_name}");
    }
    assert_eq!(store.outbox(&me).unwrap().len(), 1);
}

/// No account's settings are written while `account_lock` is held, so it
/// is not held while what an account to be added had is cleared.
#[test]
fn others_accounts_are_written_while_one_is_cleared_for() {
    let (_dir, store) = store_with(&["other@example.org"]);
    store.remove_info("leftovers").unwrap();
    let _account = store.account_lock.lock().unwrap();
    let (done, cleared) = std::sync::mpsc::channel();
    let clearing = store.clone();
    std::thread::spawn(move || {
        clearing.clear_leftovers_of("me@example.org").unwrap();
        let _ = done.send(());
    });
    assert_eq!(cleared.recv_timeout(Duration::from_secs(20)), Ok(()));
}
