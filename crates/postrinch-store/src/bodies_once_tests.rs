//! Keeping each message's body once, from format 5.

use postrinch_model::{
    Account, EmailAddress, Flags, Label, LabelKind, Mailbox, Message, MessageHeaders, Provider,
    ProviderMessageId, ProviderThreadId, SystemLabel, Timestamp,
};

use super::*;
use crate::Find;
use crate::format::{CURRENT, INFO, INFO_KEY};
use crate::keys::scoped;

fn me() -> EmailAddress {
    EmailAddress::parse("me@example.org").unwrap()
}

fn store(root: &std::path::Path) -> Store {
    let store = Store::open(root).unwrap();
    store
        .put_account(&Account::new(me(), Provider::Google))
        .unwrap();
    let inbox = Label::new("INBOX", "Inbox", LabelKind::System(SystemLabel::Inbox));
    store.put_label(&me(), &inbox).unwrap();
    store
}

/// Message `n`, with `body`.
fn message(n: &str, subject: Option<&str>, body: &str) -> Message {
    Message {
        account: me(),
        id: ProviderMessageId(n.into()),
        thread: ProviderThreadId(format!("t{n}")),
        headers: MessageHeaders {
            subject: subject.map(Into::into),
            from: vec![Mailbox::new(
                Some("Zoë Example".into()),
                EmailAddress::parse("zoe@example.net").unwrap(),
            )],
            to: vec![Mailbox::new(None, me())],
            ..Default::default()
        },
        received: Timestamp::from_millis(1_000),
        labels: vec!["INBOX".into()],
        flags: Flags {
            unread: true,
            starred: false,
        },
        snippet: body.chars().take(20).collect(),
        body_text: body.into(),
        downloaded: true,
        attachments: Vec::new(),
        size: 10,
    }
}

/// Bodies of every kind: words, other scripts, none, and one that ends
/// with what the search text's start holds too.
fn messages() -> Vec<Message> {
    vec![
        message("m1", Some("Lunch"), "Shall we meet at the café at noon?"),
        message(
            "m2",
            Some("日本語"),
            "こんにちは、元気ですか。\nSee you — Zoë",
        ),
        message("m3", None, ""),
        message("m4", Some("Lunch"), "Lunch\n"),
    ]
}

fn content_id(store: &Store, id: &str) -> u64 {
    store
        .find(CONTENT, "key", &scoped(&me(), id))
        .unwrap()
        .unwrap()
        .id()
}

/// Put a message's content back as format 5 kept it: its body in
/// `body_text` too, and no `body_start`.
fn as_format_5(store: &Store, message: &Message) {
    let fields = FieldsBuilder::new()
        .str("body_text", message.body_text.clone())
        .null("body_start")
        .build();
    let id = content_id(store, &message.id.0);
    store.db.update(CONTENT, id, fields).unwrap();
}

/// What full-text search finds for each of a few words.
fn found(store: &Store) -> Vec<Vec<(String, u32)>> {
    [
        "+café",
        "+zoë",
        "+lunch",
        "+noon +meet",
        "\"see you\"",
        "+example",
    ]
    .iter()
    .map(|words| {
        let find = Find {
            text: Some((*words).into()),
            ..Default::default()
        };
        let mut found: Vec<(String, u32)> = store
            .find_messages(&find)
            .unwrap()
            .into_iter()
            .map(|f| (f.id.0, f.score.to_bits()))
            .collect();
        found.sort();
        found
    })
    .collect()
}

/// Every content holds its body once: `body_start`, and no `body_text`.
fn assert_kept_once(store: &Store) {
    for object in store.db.scan_type(CONTENT).unwrap() {
        let content = Fields::new(CONTENT, object);
        assert!(content.opt_u64("body_start").unwrap().is_some());
        assert_eq!(content.opt_str("body_text").unwrap(), None);
    }
}

#[test]
fn a_new_message_keeps_its_body_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    for m in messages() {
        store.put_message(&m, None).unwrap();
        assert_eq!(store.message(&me(), &m.id).unwrap(), Some(m));
    }
    assert_kept_once(&store);
}

#[test]
fn a_new_store_has_no_bodies_to_keep_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    store.compact_once().unwrap();
    assert_eq!(store.keep_bodies_once().unwrap(), 0);
    assert!(!store.needs_compaction().unwrap());
}

#[test]
fn bodies_are_kept_once_and_found_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    for m in messages() {
        store.put_message(&m, None).unwrap();
    }
    let before = found(&store);
    for m in messages() {
        as_format_5(&store, &m);
        // Read as format 5 kept it, until it is kept once.
        assert_eq!(store.message(&me(), &m.id).unwrap(), Some(m));
    }
    assert_eq!(found(&store), before);
    store.compact_once().unwrap();

    assert_eq!(store.keep_bodies_once().unwrap(), messages().len());

    assert_kept_once(&store);
    for m in messages() {
        assert_eq!(store.message(&me(), &m.id).unwrap(), Some(m));
    }
    assert_eq!(
        found(&store),
        before,
        "search finds the same, scored the same"
    );
    assert!(
        store.needs_compaction().unwrap(),
        "the old copies are compacted away"
    );
    // Done once: not looked for again.
    as_format_5(&store, &messages()[0]);
    assert_eq!(store.keep_bodies_once().unwrap(), 0);
}

#[test]
fn a_run_stopped_part_way_is_finished_by_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    for m in messages() {
        store.put_message(&m, None).unwrap();
        as_format_5(&store, &m);
    }

    // The compaction is asked for and two contents are kept once, then
    // every write fails.
    store.fail_writes_after(Some(3));
    assert!(store.keep_bodies_once().is_err());
    store.fail_writes_after(None);
    for m in messages() {
        assert_eq!(store.message(&me(), &m.id).unwrap(), Some(m));
    }

    assert_eq!(store.keep_bodies_once().unwrap(), messages().len() - 2);
    assert_kept_once(&store);
    for m in messages() {
        assert_eq!(store.message(&me(), &m.id).unwrap(), Some(m));
    }
}

#[test]
fn a_store_of_format_5_opens_and_keeps_its_bodies_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    for m in messages() {
        store.put_message(&m, None).unwrap();
        as_format_5(&store, &m);
    }
    let before = found(&store);
    let info = FieldsBuilder::new().u32("version", 5).build();
    let info_id = store.find(INFO, "key", INFO_KEY).unwrap().unwrap().id();
    store.db.update(INFO, info_id, info).unwrap();
    drop(store);

    let store = Store::open(dir.path()).unwrap();
    let info = store.find(INFO, "key", INFO_KEY).unwrap().unwrap();
    assert_eq!(info.u32("version").unwrap(), CURRENT);
    for m in messages() {
        assert_eq!(store.message(&me(), &m.id).unwrap(), Some(m));
    }
    assert_eq!(store.keep_bodies_once().unwrap(), messages().len());
    assert_kept_once(&store);
    assert_eq!(found(&store), before);
}

#[test]
fn a_message_stored_again_meanwhile_is_left_as_stored() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let old = message("m1", Some("Lunch"), "At the café?");
    store.put_message(&old, None).unwrap();
    as_format_5(&store, &old);
    let id = content_id(&store, "m1");
    // Stored again with a longer subject, so its body begins further on.
    let new = message("m1", Some("Lunch on Friday"), "At the café, then?");
    store.put_message(&new, None).unwrap();

    assert!(!store.keep_body_once(id).unwrap());
    assert_eq!(store.message(&me(), &new.id).unwrap(), Some(new));
}

#[test]
fn a_removed_message_is_passed_over() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let m = message("m1", Some("Lunch"), "At the café?");
    store.put_message(&m, None).unwrap();
    as_format_5(&store, &m);
    let id = content_id(&store, "m1");
    store.remove_message(&me(), &m.id).unwrap();

    assert!(!store.keep_body_once(id).unwrap());
    assert_eq!(store.keep_bodies_once().unwrap(), 0);
}

#[test]
fn no_content_is_written_while_a_body_is_kept_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let old = message("m1", Some("Lunch"), "At the café?");
    store.put_message(&old, None).unwrap();
    as_format_5(&store, &old);
    let (done, finished) = std::sync::mpsc::channel();
    // As keep_body_once does, between reading a content and writing it.
    let keeping = store.content_lock.write().unwrap();
    let writer = store.clone();
    let new = message("m1", Some("Lunch on Friday"), "At the café, then?");
    let stored = new.clone();
    let storing = std::thread::spawn(move || {
        writer.put_message(&stored, None).unwrap();
        done.send(()).unwrap();
    });
    let wait = std::time::Duration::from_millis(300);
    assert!(finished.recv_timeout(wait).is_err(), "written while held");
    drop(keeping);
    storing.join().unwrap();
    assert_eq!(store.message(&me(), &new.id).unwrap(), Some(new));
}

#[test]
fn a_body_is_not_kept_once_while_a_content_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let m = message("m1", Some("Lunch"), "At the café?");
    store.put_message(&m, None).unwrap();
    as_format_5(&store, &m);
    let id = content_id(&store, "m1");
    let (done, finished) = std::sync::mpsc::channel();
    // As put_message does while it writes the content.
    let writing = store.content_lock.read().unwrap();
    let keeper = store.clone();
    let keeping = std::thread::spawn(move || {
        let kept = keeper.keep_body_once(id).unwrap();
        done.send(()).unwrap();
        kept
    });
    let wait = std::time::Duration::from_millis(300);
    assert!(finished.recv_timeout(wait).is_err(), "kept once while held");
    drop(writing);
    assert!(keeping.join().unwrap());
    assert_eq!(store.message(&me(), &m.id).unwrap(), Some(m));
}

#[test]
fn a_run_stopped_part_way_still_has_the_store_compacted() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    for m in messages() {
        store.put_message(&m, None).unwrap();
        as_format_5(&store, &m);
    }
    store.compact_once().unwrap();
    assert!(!store.needs_compaction().unwrap());

    // As many writes as there are contents, then every write fails. The
    // first goes to asking for compaction, so the run stops with one
    // content left; asked for after the last, it would never be.
    store.fail_writes_after(Some(messages().len()));
    assert!(store.keep_bodies_once().is_err());
    store.fail_writes_after(None);
    assert!(
        store.needs_compaction().unwrap(),
        "what was kept once has its old copies compacted away"
    );

    assert_eq!(store.keep_bodies_once().unwrap(), 1);
    assert!(store.needs_compaction().unwrap());
}

#[test]
fn a_search_text_written_otherwise_is_written_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let m = message("m1", Some("Lunch"), "At the café?");
    store.put_message(&m, None).unwrap();
    let fields = FieldsBuilder::new()
        .str("search_text", "something else")
        .str("body_text", m.body_text.clone())
        .null("body_start")
        .build();
    let id = content_id(&store, "m1");
    store.db.update(CONTENT, id, fields).unwrap();

    assert!(store.keep_body_once(id).unwrap());

    assert_eq!(store.message(&me(), &m.id).unwrap(), Some(m.clone()));
    let content = store.get(CONTENT, id).unwrap();
    let (written, _) = search_text(&m.headers, &m.body_text);
    assert_eq!(content.str("search_text").unwrap(), written);
}

#[test]
fn a_body_whose_headers_do_not_read_is_kept_after_its_search_text() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let m = message("m1", Some("Lunch"), "At the café?");
    store.put_message(&m, None).unwrap();
    let id = content_id(&store, "m1");
    let fields = FieldsBuilder::new()
        .str("search_text", "Lunch")
        .str("body_text", m.body_text.clone())
        .null("body_start")
        .json("headers", &"not headers")
        .build();
    store.db.update(CONTENT, id, fields).unwrap();

    assert!(store.keep_body_once(id).unwrap());

    let content = store.get(CONTENT, id).unwrap();
    assert_eq!(
        content.str("search_text").unwrap(),
        "Lunch\nAt the café?",
        "what search found it by stays, with the body after it"
    );
    let start = content.u64("body_start").unwrap() as usize;
    assert_eq!(&content.str("search_text").unwrap()[start..], m.body_text);
}
