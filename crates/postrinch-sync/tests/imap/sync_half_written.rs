//! A message whose writing stopped half way still goes when the server no
//! longer has it: what is left of it is pending like any other message,
//! whether a sync finds its copy gone or a change sent from here does.

use postrinch_model::{
    Flags, ImapPlace, Message, MessageChange, MessageHeaders, ProviderThreadId, Timestamp,
};

use super::changes_support::record;
use super::sync_support::{Fixture, fixture, mail};

/// `half@x` in the inbox, stored half way: its content's write failed.
/// Returns its UID.
///
/// Sync stores a batch of headers in one write, so a write that fails
/// leaves none of the batch; what is left half way is what a store
/// written one message at a time (by an earlier Postrinch) kept. It is
/// put there as that wrote it: the copy, then the message, whose
/// content's write fails.
async fn stored_half_way(f: &Fixture) -> u32 {
    let uid = f
        .user
        .append("INBOX", mail(Some("half@x"), "Half", ""))
        .unwrap();
    f.store.fail_creates("MessageContent", 1);
    let stopped = f.sync.sync(&f.me, quiet()).await;
    assert!(stopped.is_err(), "its content was not written: {stopped:?}");
    let id = f.id("half@x");
    assert!(
        !f.store.has_any_of_message(&f.me, &id).unwrap(),
        "nothing of its batch was written"
    );
    let inbox = f.folder_id("INBOX");
    let state = f.store.imap_folder(&f.me, &inbox).unwrap().unwrap();
    let place = ImapPlace {
        folder: inbox.clone(),
        uidvalidity: state.uidvalidity,
        uid,
        message: id.clone(),
        flags: Vec::new(),
        modseq: 0,
        arrived: None,
    };
    f.store.put_imap_place(&f.me, &place).unwrap();
    let message = Message {
        account: f.me.clone(),
        id: id.clone(),
        thread: ProviderThreadId("half".into()),
        headers: MessageHeaders {
            message_id: Some("half@x".into()),
            subject: Some("Half".into()),
            ..Default::default()
        },
        received: Timestamp::from_millis(1),
        labels: vec![inbox],
        flags: Flags::default(),
        snippet: String::new(),
        body_text: String::new(),
        downloaded: false,
        attachments: Vec::new(),
        size: 1,
    };
    f.store.fail_creates("MessageContent", 1);
    assert!(f.store.put_message(&message, None).is_err());
    assert!(f.message("half@x").is_none(), "not there to read");
    assert!(f.store.has_any_of_message(&f.me, &id).unwrap());
    uid
}

fn quiet() -> postrinch_sync::ProgressFn {
    std::sync::Arc::new(|_| {})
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
