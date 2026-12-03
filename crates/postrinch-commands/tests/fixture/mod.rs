//! The store both action tests use: one thread of three messages.
// Each test file uses only some of these.
#![allow(dead_code)]

use postrinch_commands::Commands;
use postrinch_model::{
    Account, EmailAddress, Flags, Label, LabelKind, Mailbox, Message, MessageHeaders, Provider,
    ProviderMessageId, ProviderThreadId, SystemLabel, Timestamp,
};
use postrinch_store::Store;

pub fn address(s: &str) -> EmailAddress {
    EmailAddress::parse(s).unwrap()
}

pub fn message(me: &EmailAddress, id: &str, at: i64, labels: &[&str], flags: Flags) -> Message {
    Message {
        account: me.clone(),
        id: ProviderMessageId(id.into()),
        thread: ProviderThreadId("t1".into()),
        headers: MessageHeaders {
            subject: Some("Thursday rota".into()),
            from: vec![Mailbox::new(None, address("ada@example.org"))],
            to: vec![Mailbox::new(None, me.clone())],
            ..Default::default()
        },
        received: Timestamp::from_millis(at),
        labels: labels.iter().map(|l| l.to_string()).collect(),
        flags,
        snippet: String::new(),
        body_text: "who can cover thursday".into(),
        downloaded: true,
        attachments: Vec::new(),
        size: 0,
    }
}

pub const UNREAD: Flags = Flags {
    unread: true,
    starred: false,
};
pub const READ: Flags = Flags {
    unread: false,
    starred: false,
};

/// One thread of three messages: m1 read in the inbox and Receipts, m2
/// unread in the inbox, m3 (latest) unread and only in Sent.
pub fn setup() -> (tempfile::TempDir, Store, Commands, EmailAddress) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let me = address("me@example.org");
    store
        .put_account(&Account::new(me.clone(), Provider::Google))
        .unwrap();
    for (id, kind) in [
        ("INBOX", LabelKind::System(SystemLabel::Inbox)),
        ("SENT", LabelKind::System(SystemLabel::Sent)),
        ("TRASH", LabelKind::System(SystemLabel::Trash)),
        ("Label_1", LabelKind::User),
    ] {
        store.put_label(&me, &Label::new(id, id, kind)).unwrap();
    }
    for m in [
        message(&me, "m1", 100, &["INBOX", "Label_1"], READ),
        message(&me, "m2", 200, &["INBOX"], UNREAD),
        message(&me, "m3", 300, &["SENT"], UNREAD),
    ] {
        store.put_message(&m, None).unwrap();
    }
    let commands = Commands::new(store.clone());
    (dir, store, commands, me)
}

pub fn thread(me: &EmailAddress) -> [(EmailAddress, ProviderThreadId); 1] {
    [(me.clone(), ProviderThreadId("t1".into()))]
}

/// Each message's labels and flags, oldest first.
pub fn state(store: &Store, me: &EmailAddress) -> Vec<(String, Vec<String>, Flags)> {
    store
        .thread_messages(me, &ProviderThreadId("t1".into()))
        .unwrap()
        .into_iter()
        .map(|m| (m.id.0, m.labels, m.flags))
        .collect()
}

/// The messages each outbox entry names.
pub fn sent(store: &Store, me: &EmailAddress) -> Vec<Vec<String>> {
    store
        .outbox(me)
        .unwrap()
        .into_iter()
        .map(|e| e.messages.into_iter().map(|m| m.0).collect())
        .collect()
}
