//! What a removal deletes and what it keeps. removal_race_tests.rs has the
//! ones that stop half way or meet other writers.

use postrinch_model::{
    Account, Answer, AttachmentOrigin, CalendarEvent, CalendarInfo, Day, Draft, DraftAttachment,
    EventChange, EventProposal, EventRecord, EventWhen, Flags, ImapCopyAttempt, ImapFolder,
    ImapPlace, Label, LabelKind, Mailbox, Message, MessageChange, ProposedAnswer, Provider,
    ProviderMessageId, ProviderThreadId, SavedView, SystemLabel, Timestamp,
};

use super::*;
use crate::OutgoingKind;

#[path = "removal_race_tests.rs"]
mod races;

/// Said in all that is the removed account's alone, so what is left of it
/// can be looked for.
const MARK: &str = "quillwort";

fn address(s: &str) -> EmailAddress {
    EmailAddress::parse(s).unwrap()
}

fn id(id: &str) -> ProviderMessageId {
    ProviderMessageId(id.into())
}

fn store_with(accounts: &[&str]) -> (tempfile::TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path()).unwrap();
    for account in accounts {
        add(&store, &address(account));
    }
    (dir, store)
}

fn add(store: &Store, account: &EmailAddress) {
    store
        .put_account(&Account::new(account.clone(), Provider::Google))
        .unwrap();
    let inbox = Label::new("INBOX", "Inbox", LabelKind::System(SystemLabel::Inbox));
    store.put_label(account, &inbox).unwrap();
}

/// A message from `from`, as `name`.
fn message(account: &EmailAddress, n: &str, from: &str, name: Option<&str>) -> Message {
    Message {
        account: account.clone(),
        id: id(n),
        thread: ProviderThreadId(format!("t-{n}")),
        headers: MessageHeaders {
            subject: Some(format!("About {n}")),
            from: vec![Mailbox::new(name.map(str::to_owned), address(from))],
            to: vec![Mailbox::new(None, account.clone())],
            ..Default::default()
        },
        received: Timestamp::from_millis(1_000),
        labels: vec!["INBOX".into()],
        flags: Flags {
            unread: true,
            starred: false,
        },
        snippet: "hello".into(),
        body_text: "hello".into(),
        downloaded: true,
        attachments: Vec::new(),
        size: 10,
    }
}

fn calendar() -> CalendarInfo {
    CalendarInfo {
        id: "c1".into(),
        name: format!("{MARK} rota"),
        color: None,
        primary: true,
        writable: true,
        role: Default::default(),
        shown: true,
        time_zone: None,
        reminders: Vec::new(),
    }
}

fn days() -> EventWhen {
    let day = Day {
        year: 2026,
        month: 12,
        day: 24,
    };
    EventWhen::Days {
        first: day,
        last: day,
    }
}

fn event() -> EventRecord {
    EventRecord {
        event: CalendarEvent {
            id: "e1".into(),
            calendar: "c1".into(),
            summary: Some(MARK.into()),
            location: None,
            description: None,
            busy: true,
            when: days(),
            organizer: None,
            attendees: Vec::new(),
            guest: false,
            answer: None,
            cancelled: false,
            repeating: false,
            link: None,
            reminders: None,
        },
        recurrence: Vec::new(),
        time_zone: None,
        series: None,
        original_start: None,
    }
}

fn draft(account: &EmailAddress, blob: Option<String>) -> Draft {
    let mut draft = Draft::new(account.clone());
    draft.subject = format!("{MARK} draft");
    draft.attachments = blob
        .into_iter()
        .map(|blob| DraftAttachment {
            name: format!("{MARK}.txt"),
            mime_type: "text/plain".into(),
            size: 8,
            blob,
            origin: AttachmentOrigin::Person,
        })
        .collect();
    draft
}

fn folder() -> ImapFolder {
    ImapFolder {
        label_id: "INBOX".into(),
        name: "INBOX".into(),
        delimiter: None,
        role: None,
        uidvalidity: 1,
        uidnext: 2,
        highest_modseq: 0,
        subscribed: true,
        mailbox_id: None,
    }
}

fn view(key: &str, accounts: &[&EmailAddress]) -> SavedView {
    SavedView {
        key: key.into(),
        accounts: accounts.iter().map(|a| (*a).clone()).collect(),
        ..SavedView::new(key, "in:inbox", Timestamp::from_millis(1)).unwrap()
    }
}

/// One of everything an account can have.
fn fill(store: &Store, account: &EmailAddress) {
    let from = format!("{MARK}@example.net");
    let m = message(account, "m1", &from, Some("Quill Wort"));
    store
        .put_message(&m, Some(format!("{MARK} raw").as_bytes()))
        .unwrap();
    let change = MessageChange::read();
    store
        .change_messages(account, std::slice::from_ref(&m.id), &change)
        .unwrap();
    let blob = store
        .put_attachment(format!("{MARK} file").as_bytes())
        .unwrap();
    for (kind, blob) in [
        (OutgoingKind::Send, Some(blob)),
        (OutgoingKind::Keep, None),
        (OutgoingKind::Proposed, None),
    ] {
        store.queue_outgoing(&draft(account, blob), kind).unwrap();
    }
    store
        .update_rules(account, |settings, _| {
            settings
                .rules
                .rules
                .push(postrinch_rules::Rule::new(1, MARK));
        })
        .unwrap();
    store.put_calendar(account, &calendar()).unwrap();
    store.put_event(account, "c1", &event()).unwrap();
    let answer = ProposedAnswer {
        message: m.id.clone(),
        thread: m.thread,
        answer: Answer::Yes,
        agent: "Agent".into(),
        reason: Some(MARK.into()),
        summary: None,
        made: Timestamp::from_millis(1),
    };
    store.put_proposed_answer(account, &answer).unwrap();
    let proposal = EventProposal {
        id: 0,
        change: EventChange::Delete {
            calendar: "c1".into(),
            event: "e1".into(),
            summary: Some(MARK.into()),
            when: days(),
        },
        agent: "Agent".into(),
        reason: None,
        made: Timestamp::from_millis(1),
    };
    store.put_event_proposal(account, proposal).unwrap();
    store.put_imap_folder(account, &folder()).unwrap();
    let place = ImapPlace {
        folder: "INBOX".into(),
        uidvalidity: 1,
        uid: 1,
        message: m.id.clone(),
        flags: Default::default(),
        modseq: 0,
        arrived: None,
    };
    store.put_imap_place(account, &place).unwrap();
    let attempt = ImapCopyAttempt {
        folder: "INBOX".into(),
        message: m.id,
        uidvalidity: 1,
        uidnext: 2,
    };
    store.put_imap_copy_attempt(account, &attempt).unwrap();
}

/// How many objects of each type there are.
fn counts(store: &Store) -> BTreeMap<String, usize> {
    let types = OWNED.iter().map(|(t, _)| *t);
    types
        .chain([ACCOUNT, PERSON, "SavedView"])
        .map(|t| (t.to_owned(), store.db.scan_type(t).unwrap().len()))
        .filter(|(_, n)| *n > 0)
        .collect()
}

/// What is left of the account and its [`MARK`] in the store: in its
/// objects, and in the bytes of its files.
fn assert_nothing_left(dir: &std::path::Path, store: &Store) {
    for (type_name, _) in OWNED {
        let left = store.db.scan_type(type_name).unwrap().len();
        assert_eq!(left, 0, "{type_name}");
    }
    assert!(store.known_people().unwrap().is_empty());
    let files = files_saying(dir, MARK);
    assert!(files.is_empty(), "{files:?}");
}

/// The files under `dir` with `text` in them.
fn files_saying(dir: &std::path::Path, text: &str) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_saying(&path, text));
        } else if std::fs::read(&path)
            .unwrap()
            .windows(text.len())
            .any(|w| w.eq_ignore_ascii_case(text.as_bytes()))
        {
            found.push(path);
        }
    }
    found
}

#[test]
fn nothing_of_the_account_is_left() {
    let (dir, store) = store_with(&["me@example.org"]);
    let me = address("me@example.org");
    fill(&store, &me);
    // All of it is there to be deleted: a type the account can have and
    // `fill` does not make would go untested.
    for (type_name, _) in OWNED {
        assert!(
            !store.db.scan_type(type_name).unwrap().is_empty(),
            "{type_name}"
        );
    }
    store.db.storage().flush().unwrap();
    assert!(!files_saying(dir.path(), MARK).is_empty());

    assert_eq!(store.remove_account(&me).unwrap(), 2, "raw mail and a file");
    assert_nothing_left(dir.path(), &store);
    assert!(store.outbox(&me).unwrap().is_empty(), "in memory too");
    assert!(store.accounts().unwrap().is_empty());
    assert_eq!(store.removed_accounts().unwrap(), [me.key()]);
    store.removal_tidied(&me.key()).unwrap();
    assert!(store.removed_accounts().unwrap().is_empty());
    assert!(counts(&store).is_empty());
    // The record said whose removal it was.
    let files = files_saying(dir.path(), "me@example.org");
    assert!(files.is_empty(), "{files:?}");
}

#[test]
fn another_account_keeps_all_of_its_own() {
    let (_dir, store) = store_with(&["me@example.org", "other@example.org"]);
    let (me, other) = (address("me@example.org"), address("other@example.org"));
    fill(&store, &other);
    let before = counts(&store);
    fill(&store, &me);
    store.remove_account(&me).unwrap();
    let mut expected = before;
    // The other's own inbox and account only: `me` had one of each.
    expected.insert("Label".into(), 1);
    expected.insert(ACCOUNT.into(), 1);
    assert_eq!(counts(&store), expected);
    assert_eq!(store.outbox(&other).unwrap().len(), 1);
    assert_eq!(store.rules(&other).unwrap().0.rules.rules.len(), 1);
    // Files both had.
    let queued = store.outgoing_for(&other).unwrap();
    let blob = &queued[0].draft.attachments[0].blob;
    assert!(store.attachment_bytes(blob).unwrap().is_some());
    assert!(store.raw_message(&other, &id("m1")).unwrap().is_some());
}

#[test]
fn a_person_stays_while_another_accounts_mail_names_them() {
    let (_dir, store) = store_with(&["me@example.org", "other@example.org"]);
    let (me, other) = (address("me@example.org"), address("other@example.org"));
    for m in [
        message(&me, "m1", "shared@example.net", None),
        message(&me, "m2", "mine@example.net", None),
        message(&other, "m1", "shared@example.net", None),
    ] {
        store.put_message(&m, None).unwrap();
    }
    store.remove_account(&me).unwrap();
    let people: HashSet<String> = ["shared@example.net", "other@example.org"]
        .map(str::to_owned)
        .into();
    assert_eq!(store.known_people().unwrap(), people);
    let left = store.message(&other, &id("m1")).unwrap().unwrap();
    assert_eq!(left.headers.from[0].address.key(), "shared@example.net");

    store.remove_account(&other).unwrap();
    assert!(store.known_people().unwrap().is_empty());
}

#[test]
fn a_shared_person_has_a_name_the_mail_that_stays_gives() {
    let (_dir, store) = store_with(&["me@example.org", "other@example.org"]);
    let (me, other) = (address("me@example.org"), address("other@example.org"));
    for m in [
        message(&me, "m1", "a@example.net", Some("Private Name")),
        message(&other, "m1", "a@example.net", Some("Public Name")),
        message(&me, "m2", "b@example.net", Some("Only Mine")),
        message(&other, "m2", "b@example.net", None),
        message(&me, "m3", "c@example.net", Some("Both")),
        message(&other, "m3", "c@example.net", Some("Both")),
    ] {
        store.put_message(&m, None).unwrap();
    }
    store.remove_account(&me).unwrap();
    let names: Vec<Option<String>> = store
        .find_people("example.net", 9)
        .unwrap()
        .into_iter()
        .map(|p| p.name)
        .collect();
    assert_eq!(
        names,
        [Some("Public Name".into()), None, Some("Both".into())]
    );
}

#[test]
fn views_lose_the_account_and_go_if_it_was_their_only_one() {
    let (_dir, store) = store_with(&["me@example.org", "other@example.org"]);
    let (me, other) = (address("me@example.org"), address("other@example.org"));
    for v in [
        view("mine", &[&me]),
        view("both", &[&me, &other]),
        view("every", &[]),
    ] {
        store.put_view(&v).unwrap();
    }
    store.remove_account(&me).unwrap();
    let mut left = store.views().unwrap();
    left.sort_by(|a, b| a.key.cmp(&b.key));
    assert_eq!(left, [view("both", &[&other]), view("every", &[])]);
    assert!(store.put_view(&view("late", &[&me])).is_err());
}

#[test]
fn a_file_mail_being_written_holds_goes_at_the_next_start() {
    let (dir, store) = store_with(&["me@example.org"]);
    let me = address("me@example.org");
    let blob = store.put_attachment(b"held").unwrap();
    store.remove_account(&me).unwrap();
    assert!(store.attachment_bytes(&blob).unwrap().is_some());
    drop(store);
    let store = Store::open(dir.path()).unwrap();
    store.finish_removals().unwrap();
    assert!(store.attachment_bytes(&blob).unwrap().is_none());
}

/// rhypedb#27: a key that another starts with can be missed after a reopen.
#[test]
fn an_account_whose_address_starts_anothers_is_removed_after_a_reopen() {
    for (gone, stays) in [("a@x.co", "a@x.com"), ("a@x.com", "a@x.co")] {
        let (dir, store) = store_with(&["a@x.co", "a@x.com"]);
        for account in ["a@x.co", "a@x.com"] {
            fill(&store, &address(account));
        }
        drop(store);
        let store = Store::open(dir.path()).unwrap();
        store.remove_account(&address(gone)).unwrap();
        let left: Vec<String> = store
            .accounts()
            .unwrap()
            .iter()
            .map(|a| a.address.key())
            .collect();
        assert_eq!(left, [stays]);
        for (type_name, field) in OWNED {
            let owners = store.owned(type_name, field, |_| true).unwrap();
            assert!(!owners.is_empty(), "{type_name}");
            assert!(owners.iter().all(|(_, o)| o == stays), "{type_name}");
        }
        store.removal_tidied(gone).unwrap();
        assert!(store.removed_accounts().unwrap().is_empty());
    }
}

/// As a version that deleted only the account, its calendars and proposed
/// answers left it.
#[test]
fn what_earlier_versions_left_is_cleared_once() {
    let (dir, store) = store_with(&["me@example.org", "other@example.org"]);
    let (me, other) = (address("me@example.org"), address("other@example.org"));
    fill(&store, &other);
    let before = counts(&store);
    fill(&store, &me);
    store.put_view(&view("mine", &[&me])).unwrap();
    for (type_name, field) in [(ACCOUNT, "key"), ("ProposedAnswer", "key")] {
        for (id, _) in store.owned(type_name, field, |o| o == me.key()).unwrap() {
            store.db.delete(type_name, id).unwrap();
        }
    }
    store.remove_info(LEFTOVERS).unwrap();
    drop(store);
    let store = Store::open(dir.path()).unwrap();
    assert!(!store.outgoing_for(&me).unwrap().is_empty(), "left behind");

    assert!(store.clear_leftovers().unwrap());
    let mut expected = before;
    expected.insert("Label".into(), 1);
    expected.insert(ACCOUNT.into(), 1);
    assert_eq!(counts(&store), expected);
    assert!(
        store.clear_leftovers().unwrap(),
        "the window's part is left"
    );
    store.leftovers_tidied().unwrap();
    assert!(!store.clear_leftovers().unwrap());
    assert_eq!(store.outbox(&other).unwrap().len(), 1);
}

#[test]
fn a_new_store_has_no_leftovers() {
    let (_dir, store) = store_with(&[]);
    assert!(!store.clear_leftovers().unwrap());
}
