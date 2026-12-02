use std::thread;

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

fn add_rule(store: &Store, account: &EmailAddress, name: &str) -> StoreResult<()> {
    store.update_rules(account, |s, _| {
        let id = s.rules.take_id();
        s.rules.put(Rule::new(id, name));
    })
}

/// Allowed while the account has no rule named "Guarding".
fn unguarded(s: &Settings, _: &Local) -> Result<(), &'static str> {
    match s.rules.rules.iter().any(|r| r.name == "Guarding") {
        true => Err("guarded"),
        false => Ok(()),
    }
}

#[test]
fn a_refused_change_is_not_made() {
    let (_dir, store, me) = store_with(&["me@example.com"]);
    add_rule(&store, &me[0], "Guarding").unwrap();
    let mut made = false;
    let answer = store
        .change_label(&me[0], unguarded, || made = true)
        .unwrap();
    assert_eq!(answer, Err("guarded"));
    assert!(!made);
    // Nothing is left under way.
    add_rule(&store, &me[0], "Guarding").unwrap();
}

#[test]
fn while_a_change_is_made_no_write_breaks_what_allowed_it() {
    let (_dir, store, me) = store_with(&["me@example.com", "other@example.com"]);
    let answer = store
        .change_label(&me[0], unguarded, || {
            // From another thread, as the window writes while the agent's
            // call runs. Nothing waits: each write is answered at once.
            let writes = thread::scope(|scope| {
                scope
                    .spawn(|| {
                        [
                            add_rule(&store, &me[0], "Plain"),
                            add_rule(&store, &me[0], "Guarding"),
                            add_rule(&store, &me[1], "Guarding"),
                        ]
                    })
                    .join()
                    .unwrap()
            });
            let [plain, guarding, elsewhere] = writes;
            plain.unwrap();
            assert!(
                matches!(guarding, Err(StoreError::LabelChanging(ref a)) if *a == me[0]),
                "{guarding:?}"
            );
            elsewhere.unwrap();
        })
        .unwrap();
    assert_eq!(answer, Ok(()));
    let names: Vec<String> = store
        .rules(&me[0])
        .unwrap()
        .0
        .rules
        .rules
        .into_iter()
        .map(|r| r.name)
        .collect();
    assert_eq!(names, ["Plain"], "the refused write wrote nothing");
    // Once it is done, the write goes on.
    add_rule(&store, &me[0], "Guarding").unwrap();
}

#[test]
fn a_change_that_panics_ends() {
    let (_dir, store, me) = store_with(&["me@example.com"]);
    let panicked = thread::scope(|scope| {
        scope
            .spawn(|| store.change_label(&me[0], unguarded, || panic!("the call failed")))
            .join()
    });
    assert!(panicked.is_err());
    add_rule(&store, &me[0], "Guarding").unwrap();
}
