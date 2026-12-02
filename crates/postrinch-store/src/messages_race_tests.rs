//! A message read while it is being written, and one whose writing stopped
//! half way: either is not there yet, never a corrupt message.

use std::thread;

use postrinch_model::{Account, Label, LabelKind, Mailbox, Provider, SystemLabel};

use super::*;
use crate::{Find, MessageCounts};

fn me() -> EmailAddress {
    EmailAddress::parse("me@example.org").unwrap()
}

fn store() -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    store
        .put_account(&Account::new(me(), Provider::Google))
        .unwrap();
    let inbox = Label::new("INBOX", "Inbox", LabelKind::System(SystemLabel::Inbox));
    store.put_label(&me(), &inbox).unwrap();
    (dir, store)
}

/// Message `n` of thread `t`, received at `at`, from someone else.
fn message(n: &str, at: i64) -> Message {
    Message {
        account: me(),
        id: ProviderMessageId(n.into()),
        thread: ProviderThreadId("t".into()),
        headers: MessageHeaders {
            subject: Some("Plans".into()),
            from: vec![Mailbox::new(
                None,
                EmailAddress::parse("them@example.net").unwrap(),
            )],
            to: vec![Mailbox::new(None, me())],
            ..Default::default()
        },
        received: Timestamp::from_millis(at),
        labels: vec!["INBOX".into()],
        flags: Flags {
            unread: true,
            starred: false,
        },
        snippet: format!("{n} says hello"),
        body_text: format!("{n} says hello"),
        downloaded: true,
        attachments: Vec::new(),
        size: 10,
    }
}

fn ids(messages: &[Message]) -> Vec<&str> {
    messages.iter().map(|m| m.id.0.as_str()).collect()
}

/// Held just before its content is written, a new message is in the store
/// with its thread, labels and people, but none of the readers sees it,
/// and none fails. Let go, it is there to all of them.
#[test]
fn a_message_being_written_is_not_there_until_it_all_is() {
    let (_dir, store) = store();
    let (first, second) = (message("m1", 1_000), message("m2", 2_000));
    store.put_message(&first, None).unwrap();
    let thread = first.thread.clone();

    let held = store.hold_create(CONTENT);
    thread::scope(|s| {
        let writer = s.spawn(|| store.put_message(&second, Some(b"raw m2")));
        held.reached();
        // The message itself is written: what the readers must pass by.
        assert!(
            store
                .find(TYPE, "key", &scoped(&me(), "m2"))
                .unwrap()
                .is_some()
        );

        assert_eq!(store.message(&me(), &second.id).unwrap(), None);
        assert!(!store.has_message(&me(), &second.id).unwrap());
        let messages = store.thread_messages(&me(), &thread).unwrap();
        assert_eq!(ids(&messages), ["m1"]);
        // Working out who answered the thread reads each message in full.
        assert!(
            store
                .thread_answered_again(store.thread_object(&first))
                .is_ok()
        );
        // Nor is it listed or counted anywhere yet.
        assert_eq!(store.listed(), Listed::only_m1());
        // Its thread is there already, for a reply to join.
        assert_eq!(
            store.message_thread(&me(), &second.id).unwrap(),
            Some(thread.clone())
        );

        drop(held);
        writer.join().unwrap().unwrap();
    });

    assert_eq!(
        store.message(&me(), &second.id).unwrap(),
        Some(second.clone())
    );
    assert!(store.has_message(&me(), &second.id).unwrap());
    let messages = store.thread_messages(&me(), &thread).unwrap();
    assert_eq!(ids(&messages), ["m1", "m2"]);
    assert_eq!(
        store.listed(),
        Listed {
            messages: vec!["m1".into(), "m2".into()],
            latest: Some(2_000),
            in_inbox: 2,
            unread: 2,
            found: vec!["m1".into(), "m2".into()],
            counts: MessageCounts {
                messages: 2,
                downloaded: 2,
            },
        }
    );
}

/// A message whose writing stopped before its content is not there, so
/// sync stores it again; and headers alone then write it whole, rather
/// than only its labels, as they would over a message that is all there.
#[test]
fn a_message_whose_writing_stopped_is_written_again() {
    let (_dir, store) = store();
    let whole = message("m1", 1_000);
    store.fail_creates(CONTENT, 1);
    assert!(store.put_message(&whole, None).is_err());
    assert_eq!(store.message(&me(), &whole.id).unwrap(), None);
    assert!(!store.has_message(&me(), &whole.id).unwrap());
    // What is left of it is there to remove.
    assert!(store.has_any_of_message(&me(), &whole.id).unwrap());
    assert!(
        store
            .thread_messages(&me(), &whole.thread)
            .unwrap()
            .is_empty()
    );

    let headers = Message {
        body_text: String::new(),
        downloaded: false,
        ..whole.clone()
    };
    store.put_message(&headers, None).unwrap();
    assert_eq!(store.message(&me(), &whole.id).unwrap(), Some(headers));
    assert!(store.has_message(&me(), &whole.id).unwrap());

    store.put_message(&whole, None).unwrap();
    assert_eq!(store.message(&me(), &whole.id).unwrap(), Some(whole));
}

/// A write that stopped half way leaves a message no list, count or
/// search shows, and that does not keep its thread up: once the message
/// after it goes, the thread falls back to the one before, not to it.
#[test]
fn a_message_whose_writing_stopped_is_not_listed_or_counted() {
    let (_dir, store) = store();
    store.put_message(&message("m1", 1_000), None).unwrap();
    store.fail_creates(CONTENT, 1);
    assert!(store.put_message(&message("m2", 2_000), None).is_err());
    store.put_message(&message("m3", 3_000), None).unwrap();
    store
        .remove_message(&me(), &ProviderMessageId("m3".into()))
        .unwrap();
    assert_eq!(store.listed(), Listed::only_m1());
    // A thread with nothing written in it is not listed at all.
    let alone = Message {
        thread: ProviderThreadId("u".into()),
        ..message("m4", 4_000)
    };
    store.fail_creates(CONTENT, 1);
    assert!(store.put_message(&alone, None).is_err());
    assert_eq!(store.listed(), Listed::only_m1());
    assert_eq!(store.clear_mail(&me()).unwrap(), 1, "only m1 was mail");
}

/// What the store lists and counts of the inbox: every reader that must
/// pass by a message not written yet.
#[derive(Debug, PartialEq)]
struct Listed {
    /// The inbox one message at a time.
    messages: Vec<String>,
    /// The inbox's one thread's latest activity, if it is listed.
    latest: Option<i64>,
    in_inbox: usize,
    unread: usize,
    /// A search for unread mail.
    found: Vec<String>,
    counts: MessageCounts,
}

impl Listed {
    fn only_m1() -> Self {
        Self {
            messages: vec!["m1".into()],
            latest: Some(1_000),
            in_inbox: 1,
            unread: 1,
            found: vec!["m1".into()],
            counts: MessageCounts {
                messages: 1,
                downloaded: 1,
            },
        }
    }
}

impl Store {
    fn listed(&self) -> Listed {
        let threads = self.label_threads(&me(), "INBOX").unwrap();
        assert!(threads.len() <= 1, "{threads:?}");
        let stats = self.label_stats(&me()).unwrap()["INBOX"];
        let unread = Find {
            unread: Some(true),
            ..Find::default()
        };
        let mut found: Vec<String> = self
            .find_messages(&unread)
            .unwrap()
            .into_iter()
            .map(|f| f.id.0)
            .collect();
        found.sort();
        let mut messages: Vec<String> = self
            .label_messages(&me(), "INBOX")
            .unwrap()
            .into_iter()
            .map(|m| m.message.0)
            .collect();
        messages.sort();
        let counts = self.message_counts(&me()).unwrap();
        let written = self.written_message_ids(&me()).unwrap();
        assert_eq!(written.len(), counts.messages, "{written:?}");
        Listed {
            messages,
            latest: threads.first().map(|t| t.latest.as_millis()),
            in_inbox: stats.in_inbox,
            unread: stats.unread,
            found,
            counts,
        }
    }

    /// The store's id of `message`'s thread.
    fn thread_object(&self, message: &Message) -> u64 {
        let id = self.message_id(&message.account, &message.id).unwrap();
        self.link(TYPE, id, "thread").unwrap().unwrap()
    }
}
