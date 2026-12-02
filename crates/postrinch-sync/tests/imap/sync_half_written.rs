//! A message whose writing stopped half way still goes when the server no
//! longer has it: what is left of it is pending like any other message,
//! whether a sync finds its copy gone or a change sent from here does.

use postrinch_model::MessageChange;

use super::changes_support::record;
use super::sync_support::{Fixture, fixture, mail};

/// `half@x` in the inbox, stored half way: its content's write failed.
/// Returns its UID.
async fn stored_half_way(f: &Fixture) -> u32 {
    let uid = f
        .user
        .append("INBOX", mail(Some("half@x"), "Half", ""))
        .unwrap();
    f.store.fail_creates("MessageContent", 1);
    let quiet: postrinch_sync::ProgressFn = std::sync::Arc::new(|_| {});
    let stopped = f.sync.sync(&f.me, quiet).await;
    assert!(stopped.is_err(), "its content was not written: {stopped:?}");
    assert!(f.message("half@x").is_none(), "not there to read");
    assert!(f.store.has_any_of_message(&f.me, &f.id("half@x")).unwrap());
    uid
}

/// Runs passes until pending messages may go; how many were removed.
async fn passes(f: &Fixture) -> usize {
    let mut removed = 0;
    for _ in 0..3 {
        removed += f.sync().await.removed;
    }
    removed
}

#[tokio::test]
async fn a_message_stored_half_way_goes_when_a_sync_finds_it_gone() {
    let f = fixture().await;
    let uid = stored_half_way(&f).await;
    f.user.expunge("INBOX", uid).unwrap();
    assert_eq!(passes(&f).await, 1);
    assert!(!f.store.has_any_of_message(&f.me, &f.id("half@x")).unwrap());
}

/// A change sent from here looks for the message's copies first, and
/// finds its only copy gone: that leaves it pending, not forgotten.
#[tokio::test]
async fn a_message_stored_half_way_goes_when_a_change_finds_it_gone() {
    let f = fixture().await;
    f.user.create_standard_folders().unwrap();
    let uid = stored_half_way(&f).await;
    f.user.expunge("INBOX", uid).unwrap();
    record(&f, &["half@x"], MessageChange::remove_label("INBOX"));
    f.sync.send_outbox(&f.me).await.unwrap();
    assert!(
        f.store
            .imap_message_places(&f.me, &f.id("half@x"))
            .unwrap()
            .is_empty(),
        "the change found its copy gone"
    );
    assert_eq!(passes(&f).await, 1);
    assert!(!f.store.has_any_of_message(&f.me, &f.id("half@x")).unwrap());
}
