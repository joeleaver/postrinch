//! Removing an IMAP account while Postrinch is at work for it, and after a
//! removal that stopped half way.

use std::time::Duration;

use postrinch_sync::imap::Added;

use super::add::adding;

use super::support::{PASSWORD, USER, account};
use super::sync_support::mail;

/// What the store has of the account, once it is added again: an account
/// removed is not asked about.
fn assert_empty(store: &postrinch_store::Store) {
    let again = postrinch_model::Account::new(account(), postrinch_model::Provider::Imap);
    store.put_account(&again).unwrap();
    assert!(store.message_ids(&account()).unwrap().is_empty());
    assert!(store.labels(&account()).unwrap().is_empty());
    assert!(store.imap_folders(&account()).unwrap().is_empty());
    assert!(store.outgoing().unwrap().is_empty());
    assert!(store.known_people().unwrap().is_empty());
}

#[tokio::test]
async fn a_pass_under_way_writes_nothing_after_the_removal() {
    let a = adding().await;
    let me = account();
    a.add_over(&a.sync, PASSWORD).await;
    let user = a.fakes.imap.user(USER);
    user.append("INBOX", mail(Some("late@x"), "Late", "x"))
        .unwrap();
    let held = a.fakes.imap.hold_next("UID FETCH", "BODY.PEEK[HEADER]");
    let pass = a.sync.sync(&me, std::sync::Arc::new(|_| {}));
    let removal = async {
        let asked = || {
            let commands = a.fakes.imap.commands();
            commands.iter().any(|c| c.contains("BODY.PEEK[HEADER]"))
        };
        while !asked() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        // It waits for what runs over the account's connections, or cuts
        // it off; the answer comes only once it has begun.
        let removing = a.sync.remove_account(&a.oauth, &me);
        let answer = async {
            while a.stored().is_some() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
            held.let_go();
        };
        tokio::join!(removing, answer).0.unwrap();
    };
    let (pass, ()) = tokio::time::timeout(Duration::from_secs(60), async {
        tokio::join!(pass, removal)
    })
    .await
    .unwrap();
    assert!(pass.is_err(), "its account went: {pass:?}");
    assert_empty(&a.store);
}

#[tokio::test]
async fn adding_the_account_again_finishes_a_removal_that_stopped() {
    let a = adding().await;
    a.add_over(&a.sync, PASSWORD).await;
    a.store
        .update_rules(&account(), |settings, _| {
            settings
                .rules
                .rules
                .push(postrinch_rules::Rule::new(1, "Old"));
        })
        .unwrap();
    a.store.begin_removal(&account()).unwrap();
    let added = a.add_over(&a.sync, PASSWORD).await;
    assert!(matches!(added, Added::Account(_)), "{added:?}");
    assert!(!a.store.being_removed(&account()));
    let (settings, _) = a.store.rules(&account()).unwrap();
    assert!(settings.rules.rules.is_empty(), "the old account's");
}
