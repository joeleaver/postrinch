use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use postrinch_model::{Account, Provider};
use postrinch_rules::Rule;

use super::*;

fn store_with(accounts: &[&str]) -> (tempfile::TempDir, Store, Vec<EmailAddress>) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let addresses: Vec<EmailAddress> = accounts
        .iter()
        .map(|a| EmailAddress::parse(a).unwrap())
        .collect();
    for a in &addresses {
        store
            .put_account(&Account::new(a.clone(), Provider::Google))
            .unwrap();
    }
    (dir, store, addresses)
}

fn add_rule(store: &Store, account: &EmailAddress, name: &str) {
    store
        .update_rules(account, |s, _| {
            let id = s.rules.take_id();
            s.rules.put(Rule::new(id, name));
        })
        .unwrap();
}

#[test]
fn a_refused_change_is_not_made() {
    let (_dir, store, me) = store_with(&["me@example.com"]);
    add_rule(&store, &me[0], "Guarding");
    let mut made = false;
    let answer = store
        .change_label(
            &me[0],
            |s, _| match s.rules.rules.is_empty() {
                true => Ok(()),
                false => Err("guarded"),
            },
            || made = true,
        )
        .unwrap();
    assert_eq!(answer, Err("guarded"));
    assert!(!made);
    // Nothing is left under way: a write goes straight on.
    add_rule(&store, &me[0], "Later");
}

#[test]
fn a_rules_write_waits_for_the_change_it_would_come_between() {
    let (_dir, store, me) = store_with(&["me@example.com", "other@example.com"]);
    let (started, start) = mpsc::channel();
    let (finish, finished) = mpsc::channel::<()>();
    let changing = {
        let store = store.clone();
        let me = me[0].clone();
        thread::spawn(move || {
            store
                .change_label(
                    &me,
                    |s, _| s.rules.rules.is_empty().then_some(()).ok_or(()),
                    || {
                        started.send(()).unwrap();
                        finished.recv().unwrap();
                    },
                )
                .unwrap()
        })
    };
    start.recv().unwrap();
    // Another account's rules are not held up.
    add_rule(&store, &me[1], "Elsewhere");
    let (wrote, written) = mpsc::channel();
    let writing = {
        let store = store.clone();
        let me = me[0].clone();
        thread::spawn(move || {
            add_rule(&store, &me, "Guarding");
            wrote.send(()).unwrap();
        })
    };
    assert!(
        written.recv_timeout(Duration::from_millis(300)).is_err(),
        "the write came between the check and the change"
    );
    finish.send(()).unwrap();
    assert_eq!(changing.join().unwrap(), Ok(()));
    written.recv_timeout(Duration::from_secs(10)).unwrap();
    writing.join().unwrap();
    assert_eq!(store.rules(&me[0]).unwrap().0.rules.rules.len(), 1);
}

#[test]
fn a_change_that_panics_ends() {
    let (_dir, store, me) = store_with(&["me@example.com"]);
    let panicking = {
        let store = store.clone();
        let me = me[0].clone();
        thread::spawn(move || {
            let _ = store.change_label(&me, |_, _| Ok::<(), ()>(()), || panic!("the call failed"));
        })
    };
    assert!(panicking.join().is_err());
    let (wrote, written) = mpsc::channel();
    let writing = {
        let store = store.clone();
        let me = me[0].clone();
        thread::spawn(move || {
            add_rule(&store, &me, "After");
            wrote.send(()).unwrap();
        })
    };
    written.recv_timeout(Duration::from_secs(10)).unwrap();
    writing.join().unwrap();
}
