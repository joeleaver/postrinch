//! Removals' records that come back: rhypedb drops a deletion when it
//! compacts, so a file it superseded that is loaded again brings back what
//! was in it. Since rhypedb 0.3 its SST manifest keeps such a file from
//! loading, except after a rollback to a release from before the manifest
//! (or a copy that loses `LOCK`), so the tests leave the directory as such
//! a release does.

use std::path::{Path, PathBuf};

use super::*;
use crate::removal_record::Record;

/// The database's SST files (not its manifest).
fn sst_files(dir: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(dir.join("db").join("sst")).unwrap();
    let paths = files.map(|f| f.unwrap().path());
    paths
        .filter(|p| p.extension().is_some_and(|e| e == "sst"))
        .collect()
}

/// The database's files as they are, with all it holds in them.
fn kept_files(dir: &Path, store: &Store) -> Vec<(PathBuf, Vec<u8>)> {
    store.db.storage().flush().unwrap();
    let read = |path: PathBuf| (path.clone(), std::fs::read(path).unwrap());
    sst_files(dir).into_iter().map(read).collect()
}

/// Open the store again with `files` still there, as a release from before
/// rhypedb's manifest leaves the directory after opening it with them: it
/// takes every SST file there as live, and stamps `LOCK` without the
/// continuity line, so rhypedb 0.3 no longer trusts its manifest to say
/// which files were superseded and loads the ones it does not name.
fn reopened_with(dir: &Path, store: Store, files: Vec<(PathBuf, Vec<u8>)>) -> Store {
    store.db.storage().flush().unwrap();
    drop(store);
    let back: Vec<PathBuf> = files.iter().map(|(path, _)| path.clone()).collect();
    for (path, bytes) in files {
        assert!(!path.exists(), "it went when the files were rewritten");
        std::fs::write(path, bytes).unwrap();
    }
    let lock = dir.join("db").join("LOCK");
    let stamp = std::fs::read_to_string(&lock).unwrap();
    assert!(
        stamp.contains("continuity="),
        "rhypedb's own stamp: {stamp}"
    );
    std::fs::write(&lock, "owner_id=beef\npid=1\nhost=older-release\n").unwrap();
    let store = Store::open(dir).unwrap();
    // Taken as live, not deleted as superseded.
    assert!(back.iter().all(|path| path.exists()), "they were loaded");
    store
}

fn rules(store: &Store, account: &EmailAddress) -> usize {
    store.rules(account).unwrap().0.rules.rules.len()
}

/// Remove `me`, tidy, and add it again with data of its own. Returns the
/// files with the record as it was at `stage`.
fn removed_and_added_again(dir: &Path, store: &Store, stage: u32) -> Vec<(PathBuf, Vec<u8>)> {
    let me = address("me@example.org");
    store.begin_removal(&me).unwrap();
    let begun = kept_files(dir, store);
    store.finish_removal(&me).unwrap();
    let removed = store.removed_accounts().unwrap().remove(0);
    let over = kept_files(dir, store);
    store.removal_tidied(&removed).unwrap();
    add(store, &me);
    fill(store, &me);
    if stage == ERASING { begun } else { over }
}

#[test]
fn a_record_that_comes_back_erases_no_account_added_again() {
    let (dir, store) = store_with(&["me@example.org", "other@example.org"]);
    let me = address("me@example.org");
    let files = removed_and_added_again(dir.path(), &store, ERASING);
    let before = store.account(&me).unwrap();
    let outgoing = store.outgoing_for(&me).unwrap().len();
    assert_ne!(outgoing, 0);
    let store = reopened_with(dir.path(), store, files);
    assert!(!store.being_removed(&me));
    assert_eq!(store.finish_removals().unwrap(), 0);
    assert_eq!(store.finish_removal(&me).unwrap(), 0);
    assert_eq!(store.account(&me).unwrap(), before);
    assert_eq!(store.accounts().unwrap().len(), 2, "once each");
    assert_eq!(rules(&store, &me), 1);
    assert_eq!(store.outgoing_for(&me).unwrap().len(), outgoing);
    assert!(store.message(&me, &id("m1")).unwrap().is_some());
    assert!(store.removals().unwrap().is_empty());

    // And it can be removed, whatever came back.
    store.remove_account(&me).unwrap();
    let left = store.owned(ACCOUNT, "key", |o| o == me.key()).unwrap();
    assert!(left.is_empty() && !store.being_removed(&me));
}

#[test]
fn a_record_that_comes_back_clears_nothing_the_window_keeps_for_the_new_one() {
    let (dir, store) = store_with(&["me@example.org", "other@example.org"]);
    let files = removed_and_added_again(dir.path(), &store, TO_TIDY);
    let store = reopened_with(dir.path(), store, files);
    assert!(store.removed_accounts().unwrap().is_empty());
    assert!(store.removals().unwrap().is_empty());
    assert!(store.account(&address("me@example.org")).unwrap().is_some());
}

/// Added again before the window had cleared up, which is done since.
#[test]
fn what_was_cleared_for_an_account_added_again_is_not_cleared_twice() {
    let (dir, store) = store_with(&["me@example.org"]);
    let me = address("me@example.org");
    store.remove_account(&me).unwrap();
    add(&store, &me);
    let removed = store.removed_accounts().unwrap();
    assert_eq!(removed.len(), 1, "still to be cleared");
    let files = kept_files(dir.path(), &store);
    store.removal_tidied(&removed[0]).unwrap();
    let store = reopened_with(dir.path(), store, files);
    assert!(store.removed_accounts().unwrap().is_empty());
    assert!(store.account(&me).unwrap().is_some());
}

/// With nothing added since, what came back is what was being deleted.
#[test]
fn a_removed_account_that_comes_back_with_its_record_goes_again() {
    let (dir, store) = store_with(&["me@example.org"]);
    let me = address("me@example.org");
    fill(&store, &me);
    store.begin_removal(&me).unwrap();
    let files = kept_files(dir.path(), &store);
    store.finish_removal(&me).unwrap();
    let removed = store.removed_accounts().unwrap().remove(0);
    store.removal_tidied(&removed).unwrap();
    let store = reopened_with(dir.path(), store, files);
    assert!(store.being_removed(&me));
    assert_eq!(store.finish_removals().unwrap(), 1);
    assert!(store.accounts().unwrap().is_empty());
}

/// The removal of an account that has no number, or whose record names
/// none: never carried on, and the account can be removed again.
#[test]
fn a_record_that_names_no_account_erases_none() {
    let (dir, store) = store_with(&["me@example.org"]);
    let me = address("me@example.org");
    fill(&store, &me);
    store
        .put_info(&crate::removal_record::record_of(&me.key()), ERASING)
        .unwrap();
    let account = store.account_id(&me).unwrap();
    let unmarked = FieldsBuilder::new().null("mark").build();
    store.db_update(ACCOUNT, account, unmarked).unwrap();
    drop(store);
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(store.finish_removals().unwrap(), 0);
    assert_eq!(rules(&store, &me), 1);
    assert!(store.removals().unwrap().is_empty());

    store.begin_removal(&me).unwrap();
    drop(store);
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(store.finish_removals().unwrap(), 1, "it has one now");
    assert!(store.accounts().unwrap().is_empty());
}

#[test]
fn each_adding_has_a_mark_of_its_own() {
    let (dir, store) = store_with(&["me@example.org"]);
    let me = address("me@example.org");
    let first = store.added_mark(&me).unwrap();
    assert_ne!(first, 0);
    store
        .put_account(&Account::new(me.clone(), Provider::Google))
        .unwrap();
    assert_eq!(store.added_mark(&me).unwrap(), first, "changed, not added");
    let id = store.account_id(&me).unwrap();
    store.remove_account(&me).unwrap();
    let removed = store.removed_accounts().unwrap().remove(0);
    store.removal_tidied(&removed).unwrap();
    drop(store);
    let store = Store::open(dir.path()).unwrap();
    add(&store, &me);
    assert_ne!(store.added_mark(&me).unwrap(), first);
    // Why an object's id would not do.
    assert_eq!(store.account_id(&me).unwrap(), id);
}

#[test]
fn a_removal_under_way_is_not_taken_for_one_cleared_up_after() {
    let (_dir, store) = store_with(&["me@example.org"]);
    let me = address("me@example.org");
    store.begin_removal(&me).unwrap();
    assert!(store.removed_accounts().unwrap().is_empty());
    let record = store.removals().unwrap().remove(0);
    assert!(!record.may_tidy(&[]));
    let removed = Removed {
        key: record.key,
        people: record.people,
        settings_cleared: false,
        account: record.account,
    };
    store.removal_settings_tidied(&removed).unwrap();
    store.removal_tidied(&removed).unwrap();
    assert!(matches!(
        &store.removals().unwrap()[..],
        [Record { stage: ERASING, .. }]
    ));
}

#[test]
fn the_record_says_whom_only_its_mail_named_though_the_removal_stopped() {
    let (dir, store) = store_with(&["me@example.org", "other@example.org"]);
    let (me, other) = (address("me@example.org"), address("other@example.org"));
    for m in [
        message(&me, "m1", "only@example.net", None),
        message(&me, "m2", "shared@example.net", None),
        message(&other, "m1", "shared@example.net", None),
    ] {
        store.put_message(&m, None).unwrap();
    }
    store.begin_removal(&me).unwrap();
    // Stops once the threads, and so who is in them, are gone.
    let people = store.forget_names(&me.key()).unwrap();
    store.put_removed_people(&me.key(), people).unwrap();
    store.erase_owned(THREAD, "key", &me.key()).unwrap();
    drop(store);
    let store = Store::open(dir.path()).unwrap();
    store.finish_removals().unwrap();
    let removed = store.removed_accounts().unwrap().remove(0);
    assert!(removed.people.contains(&person_mark("only@example.net")));
    assert!(!removed.people.contains(&person_mark("shared@example.net")));
}
