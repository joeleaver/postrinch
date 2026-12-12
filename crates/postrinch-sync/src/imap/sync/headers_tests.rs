//! A batch of copies stored in one write is stored as copy after copy is.

use std::collections::BTreeSet;
use std::fmt::Write as _;

use postrinch_model::{Account, ImapFolder, Label, LabelKind, Provider, SystemLabel};
use postrinch_store::Store;

use super::*;

const ME: &str = "me@example.org";

fn me() -> EmailAddress {
    EmailAddress::parse(ME).unwrap()
}

fn folder_state(label: &str) -> ImapFolder {
    ImapFolder {
        label_id: label.into(),
        name: label.into(),
        delimiter: Some('/'),
        role: None,
        uidvalidity: 7,
        uidnext: 100,
        highest_modseq: 0,
        subscribed: true,
        mailbox_id: None,
    }
}

/// A store with an IMAP account and its folders INBOX and Archive.
fn store(dir: &std::path::Path) -> Store {
    let store = Store::open(dir).unwrap();
    store
        .put_account(&Account::new(me(), Provider::Imap))
        .unwrap();
    let inbox = Label::new("INBOX", "Inbox", LabelKind::System(SystemLabel::Inbox));
    store.put_label(&me(), &inbox).unwrap();
    let archive = Label::new("Archive", "Archive", LabelKind::User);
    store.put_label(&me(), &archive).unwrap();
    for label in ["INBOX", "Archive"] {
        store.put_imap_folder(&me(), &folder_state(label)).unwrap();
    }
    store
}

/// A header block: its Message-ID if any, who it is from and to, and
/// what it answers.
fn header(id: Option<&str>, from: &str, to: &str, replying: Option<&str>) -> Vec<u8> {
    let mut text = format!("From: {from}\r\nTo: {to}\r\nSubject: about {id:?}\r\n");
    if let Some(id) = id {
        writeln!(text, "Message-ID: {id}\r").unwrap();
    }
    if let Some(parent) = replying {
        writeln!(text, "In-Reply-To: {parent}\r\nReferences: {parent}\r").unwrap();
    }
    text.push_str("\r\n");
    text.into_bytes()
}

fn copy(uid: u32, header: Vec<u8>, flags: &[&str], day: u32) -> Fetched {
    Fetched {
        uid,
        flags: Some(flags.iter().map(|f| f.to_string()).collect()),
        modseq: Some(u64::from(uid)),
        size: Some(1_000 + uid),
        internal_date: Some(format!("{day:02}-Jan-2026 10:00:00 +0000")),
        header: Some(header),
        body: None,
    }
}

/// Two batches, an inbox's then an archive's: a reply to a message
/// earlier in its batch, one person again and again, two copies of one
/// message in one batch (the later one arrived first, so it gives the
/// message its time), headers that do not read, a copy only marked
/// deleted, one without a Message-ID, and one the server never answered
/// for, given up on; then copies in the archive of messages the inbox
/// batch stored.
fn batches() -> Vec<(&'static str, Vec<Fetched>, BTreeSet<u32>)> {
    let bob = "Bob <bob@example.org>";
    let inbox = vec![
        copy(1, header(Some("<a@x>"), bob, ME, None), &["\\Seen"], 3),
        copy(
            2,
            header(Some("<b@x>"), ME, bob, Some("<a@x>")),
            &["\\Seen"],
            4,
        ),
        copy(
            3,
            header(Some("<c@x>"), "Carol <carol@example.org>", ME, None),
            &[],
            5,
        ),
        copy(4, b"\xff\xfe not a header".to_vec(), &[], 6),
        copy(5, header(Some("<d@x>"), bob, ME, None), &["\\Deleted"], 7),
        copy(6, header(None, bob, ME, None), &["\\Flagged"], 8),
        copy(7, header(Some("<a@x>"), bob, ME, None), &[], 2),
    ];
    let archive = vec![
        copy(
            1,
            header(Some("<b@x>"), ME, bob, Some("<a@x>")),
            &["\\Seen"],
            1,
        ),
        copy(
            2,
            header(Some("<c@x>"), "Carol <carol@example.org>", ME, None),
            &["\\Seen"],
            9,
        ),
    ];
    vec![
        ("INBOX", inbox, BTreeSet::from([8])),
        ("Archive", archive, BTreeSet::new()),
    ]
}

/// Everything the store says of the account's mail, but the time of the
/// message given up on, which is when it was stored.
fn dump(store: &Store) -> String {
    let me = me();
    let mut out = String::new();
    for id in store.message_ids(&me).unwrap() {
        writeln!(out, "{:?}", store.message(&me, &id).unwrap()).unwrap();
        let mut places = store.imap_message_places(&me, &id).unwrap();
        places.sort_by(|a, b| (&a.folder, a.uid).cmp(&(&b.folder, b.uid)));
        writeln!(out, "  {places:?}").unwrap();
    }
    for label in ["INBOX", "Archive"] {
        writeln!(
            out,
            "{label}: {:?}",
            store.label_threads(&me, label).unwrap()
        )
        .unwrap();
    }
    let people = store.find_people("example.org", &[], 100).unwrap();
    writeln!(out, "{people:?}").unwrap();
    let given_up = crate::imap::message_id_without_header(7, "INBOX", 8);
    let stored = store.message(&me, &given_up).unwrap();
    let when = stored.expect("the message given up on is stored").received;
    out.replace(&format!("{when:?}"), "(when stored)")
}

#[test]
fn a_batch_stores_what_copy_after_copy_stores() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (one_by_one, batched) = (store(a.path()), store(b.path()));
    let mut by_copy = Vec::new();
    let mut by_batch = Vec::new();
    for (label, fetched, give_up) in batches() {
        let state = folder_state(label);
        let mut uids: Vec<u32> = fetched.iter().map(|f| f.uid).collect();
        uids.extend(&give_up);
        uids.sort_unstable();
        // Newest first, as store_batch goes.
        for &uid in uids.iter().rev() {
            let f = fetched.iter().find(|f| f.uid == uid).cloned();
            let f = f.unwrap_or(Fetched {
                uid,
                ..Fetched::default()
            });
            let header = f.header.clone().unwrap_or_default();
            let stored = places::store_copy(&one_by_one, &me(), folder(&state), &f, &header);
            by_copy.push(stored.unwrap());
        }
        let stored = store_batch(&batched, &me(), folder(&state), fetched, &give_up);
        by_batch.extend(stored.unwrap());
    }
    assert_eq!(by_batch, by_copy);
    assert!(by_batch.contains(&Stored::Skipped) && by_batch.contains(&Stored::Known));
    assert_eq!(dump(&batched), dump(&one_by_one));
    // The reply joined its parent's thread, though both came in one batch.
    let thread = |id: &str| {
        let id = crate::imap::message_id(&me(), id);
        batched.message(&me(), &id).unwrap().unwrap().thread
    };
    assert_eq!(thread("<a@x>"), thread("<b@x>"));
    assert_ne!(thread("<a@x>"), thread("<c@x>"));
}
