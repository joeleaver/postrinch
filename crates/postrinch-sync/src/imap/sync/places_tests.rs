//! A message's copies, and the thread of a message new to the store.

use super::*;

fn place(folder: &str, flags: &[&str]) -> ImapPlace {
    ImapPlace {
        folder: folder.into(),
        uidvalidity: 1,
        uid: 1,
        message: ProviderMessageId("m1".into()),
        flags: flags.iter().map(|f| f.to_string()).collect(),
        modseq: 0,
        arrived: None,
    }
}

#[test]
fn copies_make_labels_and_flags() {
    let places = [
        place("INBOX", &[SEEN]),
        place("SENT", &[SEEN, FLAGGED]),
        place("TRASH", &[DELETED]),
    ];
    let (labels, flags) = summary(&places).unwrap();
    assert_eq!(labels, ["INBOX", "SENT"]);
    assert!(!flags.unread);
    assert!(flags.starred);
    let (_, flags) = summary(&[place("INBOX", &[]), place("SENT", &[SEEN])]).unwrap();
    assert!(flags.unread);
    assert!(summary(&[place("INBOX", &[SEEN, DELETED])]).is_none());
}

#[test]
fn the_first_copy_is_the_earliest_then_by_folder_and_uid() {
    let at = |folder: &str, uid, millis: Option<i64>| ImapPlace {
        uid,
        arrived: millis.map(Timestamp::from_millis),
        ..place(folder, &[])
    };
    let copies = [
        at("Work", 3, Some(20)),
        at("INBOX", 9, Some(10)),
        at("Archive", 5, Some(10)),
        at("Archive", 2, None),
    ];
    let first = first_copy(&copies).unwrap();
    assert_eq!((first.folder.as_str(), first.uid), ("Archive", 5));
    // Whatever the order.
    let mut reversed = copies.clone();
    reversed.reverse();
    assert_eq!(first_copy(&reversed), Some(first));
    let deleted = ImapPlace {
        flags: vec![DELETED.into()],
        ..at("A", 1, Some(1))
    };
    assert_eq!(first_copy([&deleted]), None);
}

#[test]
fn internal_dates_parse() {
    let t = internal_date("17-Jul-1996 02:44:25 -0700").unwrap();
    assert_eq!(t.as_millis(), 837_596_665_000);
    assert!(internal_date(" 7-Jul-1996 02:44:25 +0000").is_some());
    assert!(internal_date("yesterday").is_none());
}

#[test]
fn recent_is_not_kept() {
    let flags = normalize(&["\\Seen".into(), "\\Recent".into(), "$Label1".into()]);
    assert_eq!(flags, ["$Label1", "\\Seen"]);
}

/// A reply that arrives while its parent is still being written (or after
/// that write stopped half way) joins the parent's thread: the parent's
/// thread is stored before its content. Here the parent replied to a
/// message the store never had, and the reply names only the parent, so
/// the parent's thread is the only way to the right one.
#[test]
fn a_reply_joins_a_parent_still_being_written() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    let me = EmailAddress::parse("me@example.org").unwrap();
    let account = postrinch_model::Account::new(me.clone(), postrinch_model::Provider::Imap);
    store.put_account(&account).unwrap();
    let parent_thread = ProviderThreadId("t-from-the-grandparent".into());
    let parent = Message {
        account: me.clone(),
        id: message_id(&me, "<p@x>"),
        thread: parent_thread.clone(),
        headers: MessageHeaders {
            message_id: Some("<p@x>".into()),
            ..Default::default()
        },
        received: Timestamp::from_millis(1_000),
        labels: Vec::new(),
        flags: Flags::default(),
        snippet: String::new(),
        body_text: String::new(),
        attachments: Vec::new(),
        size: 0,
        downloaded: false,
    };
    store.fail_creates("MessageContent", 1);
    assert!(store.put_message(&parent, None).is_err());
    assert_eq!(
        store.message(&me, &parent.id).unwrap(),
        None,
        "not there yet"
    );

    let reply = MessageHeaders {
        message_id: Some("<r@x>".into()),
        in_reply_to: Some("<p@x>".into()),
        references: vec!["<p@x>".into()],
        ..Default::default()
    };
    let thread = thread(&store, &me, &reply, Own::MessageId("<r@x>")).unwrap();
    assert_eq!(thread, parent_thread);
}
