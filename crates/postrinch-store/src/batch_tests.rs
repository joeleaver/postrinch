//! A batch ([`Store::in_one_write`]) stores what the same writes one at a
//! time store, all of it or nothing, and runs again when a concurrent
//! writer got in first.

use std::fmt::Write as _;

use postrinch_model::{
    Account, EmailAddress, Flags, ImapFolder, ImapPlace, Label, LabelKind, Mailbox, Message,
    MessageHeaders, Provider, ProviderMessageId, ProviderThreadId, SystemLabel, Timestamp,
};

use crate::keys::scoped;
use crate::messages::{THREAD, TYPE};
use crate::{Store, StoreError, StoreResult};

pub(super) const ME: &str = "me@example.org";

pub(super) fn address(text: &str) -> EmailAddress {
    EmailAddress::parse(text).unwrap()
}

/// A store with the account `me@example.org`, its Inbox, Sent and Drafts,
/// and one IMAP folder.
pub(super) fn store(dir: &std::path::Path) -> Store {
    let store = Store::open(dir).unwrap();
    let me = address(ME);
    store
        .put_account(&Account::new(me.clone(), Provider::Imap))
        .unwrap();
    for label in [SystemLabel::Inbox, SystemLabel::Sent, SystemLabel::Drafts] {
        let id = label.provider_id();
        store
            .put_label(&me, &Label::new(id, id, LabelKind::System(label)))
            .unwrap();
    }
    let folder = ImapFolder {
        label_id: "INBOX".into(),
        name: "INBOX".into(),
        delimiter: Some('/'),
        role: None,
        uidvalidity: 1,
        uidnext: 1,
        highest_modseq: 0,
        subscribed: true,
        mailbox_id: None,
    };
    store.put_imap_folder(&me, &folder).unwrap();
    store
}

/// Message `id` in `thread`, from `from` to `to`, at `at`, with `labels`.
pub(super) fn message(
    id: &str,
    thread: &str,
    from: &str,
    to: &[&str],
    at: i64,
    labels: &[&str],
) -> Message {
    let named = |a: &str| Mailbox::new(Some(a.split('@').next().unwrap().into()), address(a));
    Message {
        account: address(ME),
        id: ProviderMessageId(id.into()),
        thread: ProviderThreadId(thread.into()),
        headers: MessageHeaders {
            message_id: Some(format!("<{id}@example.org>")),
            in_reply_to: Some(format!("<{thread}@example.org>")),
            subject: Some(format!("about {thread}")),
            from: vec![named(from)],
            to: to.iter().map(|a| named(a)).collect(),
            ..Default::default()
        },
        received: Timestamp::from_millis(at),
        labels: labels.iter().map(|l| (*l).to_owned()).collect(),
        flags: Flags::default(),
        snippet: format!("snippet of {id}"),
        body_text: String::new(),
        downloaded: false,
        attachments: Vec::new(),
        size: 10,
    }
}

/// Stored before the batch: a thread and people it goes on with.
fn before() -> Vec<Message> {
    vec![message(
        "m0",
        "t1",
        "bob@example.org",
        &[ME],
        50,
        &["INBOX"],
    )]
}

/// The batch: replies in a thread stored before and in one new to it, the
/// same people again and again, messages older and newer than a thread's
/// latest, the account's own sent mail (counted towards its people) and a
/// draft (not counted), and one message twice, its flags changed.
fn batch() -> Vec<Message> {
    let mut again = message("m1", "t1", "bob@example.org", &[ME], 100, &["INBOX"]);
    again.flags.starred = true;
    vec![
        message("m1", "t1", "bob@example.org", &[ME], 100, &["INBOX"]),
        message(
            "m2",
            "t1",
            ME,
            &["bob@example.org", "carol@example.org"],
            200,
            &["SENT"],
        ),
        message("m3", "t1", "carol@example.org", &[ME], 150, &["INBOX"]),
        message(
            "m4",
            "t2",
            "dave@example.org",
            &[ME, "bob@example.org"],
            300,
            &["INBOX"],
        ),
        message("m5", "t2", ME, &["dave@example.org"], 400, &["DRAFT"]),
        message("m6", "t2", ME, &["dave@example.org"], 350, &["SENT"]),
        again,
    ]
}

fn place(uid: u32, message: &str) -> ImapPlace {
    ImapPlace {
        folder: "INBOX".into(),
        uidvalidity: 1,
        uid,
        message: ProviderMessageId(message.into()),
        flags: vec!["\\Seen".into()],
        modseq: u64::from(uid),
        arrived: Some(Timestamp::from_millis(i64::from(uid))),
    }
}

/// Everything the store says of the messages `ids`, their threads, their
/// places and the people, without the ids the store gave them.
fn dump(store: &Store, ids: &[&str]) -> String {
    let me = address(ME);
    let mut out = String::new();
    for id in ids {
        let id = ProviderMessageId((*id).into());
        let Some(m) = store.message(&me, &id).unwrap() else {
            writeln!(out, "{id:?}: none").unwrap();
            continue;
        };
        writeln!(out, "{m:?}").unwrap();
        let object = store.message_id(&me, &id).unwrap();
        let fields = store.get(TYPE, object).unwrap();
        writeln!(out, "  counted {:?}", fields.opt_bool("wrote_counted")).unwrap();
        for relation in ["from", "recipients"] {
            let people = store.links(TYPE, object, relation).unwrap();
            let mut people: Vec<String> = (store.get_many("Person", &people).unwrap())
                .iter()
                .map(|p| p.str("address").unwrap())
                .collect();
            people.sort();
            writeln!(out, "  {relation} {people:?}").unwrap();
        }
        let thread = store
            .find(THREAD, "key", &scoped(&me, &m.thread.0))
            .unwrap();
        let thread = thread.unwrap();
        writeln!(
            out,
            "  thread latest {:?} last {:?} mine {:?}",
            thread.opt_datetime("latest").unwrap(),
            thread.opt_datetime("last_message").unwrap(),
            thread.value("replied_last"),
        )
        .unwrap();
        let mut places = store.imap_message_places(&me, &id).unwrap();
        places.sort_by_key(|p| p.uid);
        writeln!(out, "  places {places:?}").unwrap();
    }
    let mut people = Vec::new();
    let fields = ["address", "name", "wrote", "wrote_at"];
    store
        .each_projected("Person", &fields, |p| {
            people.push(format!(
                "{} {:?} {:?} {:?}",
                p.str("address")?,
                p.opt_str("name")?,
                p.opt_f64("wrote")?,
                p.opt_datetime("wrote_at")?
            ));
            Ok(true)
        })
        .unwrap();
    people.sort();
    writeln!(out, "{}", people.join("\n")).unwrap();
    out
}

const IDS: &[&str] = &["m0", "m1", "m2", "m3", "m4", "m5", "m6"];

/// Stores one message and a copy of it in a place.
fn put(store: &Store, uid: u32, m: &Message) -> StoreResult<()> {
    store.put_imap_place(&m.account, &place(uid, &m.id.0))?;
    store.put_message(m, None)
}

#[test]
fn a_batch_stores_what_one_at_a_time_stores() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (one_by_one, batched) = (store(a.path()), store(b.path()));
    for s in [&one_by_one, &batched] {
        for (uid, m) in (1..).zip(before()) {
            put(s, uid, &m).unwrap();
        }
    }
    for (uid, m) in (10..).zip(batch()) {
        put(&one_by_one, uid, &m).unwrap();
    }
    let writes = batched.writes();
    batched
        .in_one_write(|s| {
            for (uid, m) in (10..).zip(batch()) {
                put(s, uid, &m)?;
                // What was just staged reads back, as if stored.
                assert!(s.has_message(&m.account, &m.id)?);
            }
            Ok::<_, StoreError>(())
        })
        .unwrap();
    assert_eq!(batched.writes(), writes + 1, "one write");
    assert_eq!(dump(&batched, IDS), dump(&one_by_one, IDS));
    // Who was written to, and who answered last, as one at a time.
    let batched = dump(&batched, IDS);
    assert!(batched.contains("carol@example.org Some(\"carol\") Some(1.0)"));
    assert!(batched.contains("thread latest Some(200) last Some(200) mine Bool(true)"));
    assert!(batched.contains("thread latest Some(400) last Some(350) mine Bool(true)"));
}

#[test]
fn a_batch_that_fails_part_way_stores_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let empty = dump(&store, IDS);
    // Its tenth write fails, as a full disk would fail it.
    store.fail_writes_after(Some(10));
    let failed = store.in_one_write(|s| {
        for (uid, m) in (10..).zip(batch()) {
            put(s, uid, &m)?;
        }
        Ok::<_, StoreError>(())
    });
    store.fail_writes_after(None);
    assert!(failed.is_err());
    assert_eq!(dump(&store, IDS), empty, "nothing of the batch");
}

#[test]
fn a_batch_whose_commit_fails_stores_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let empty = dump(&store, IDS);
    let mut runs = 0;
    let failed = store.in_one_write(|s| {
        runs += 1;
        for (uid, m) in (10..).zip(batch()) {
            put(s, uid, &m)?;
        }
        // Last, a link to a label there is not, and never was: the
        // transaction fails at its last write, and running it again would
        // fail the same way.
        let m1 = s.message_id(&address(ME), &ProviderMessageId("m1".into()))?;
        s.db_link(TYPE, m1, "labels", 1 << 40)
    });
    assert!(matches!(
        failed,
        Err(StoreError::Engine(
            rhypedb_engine::EngineError::ObjectNotFound { .. }
        ))
    ));
    assert_eq!(runs, 1, "not run again");
    assert_eq!(dump(&store, IDS), empty, "nothing of the batch");
}

#[test]
fn a_batch_runs_again_when_another_writer_got_in_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let erin = Mailbox::new(Some("Erin".into()), address("erin@example.org"));
    let mut runs = 0;
    store
        .in_one_write(|s| {
            runs += 1;
            s.put_message(
                &message("m1", "t1", "erin@example.org", &[ME], 100, &["INBOX"]),
                None,
            )?;
            if runs == 1 {
                // Another account's sync stores the same person meanwhile:
                // the batch's create of her is refused at its commit.
                store.person_id(&erin)?;
            }
            Ok::<_, StoreError>(())
        })
        .unwrap();
    assert_eq!(runs, 2);
    let me = address(ME);
    let m1 = store.message(&me, &ProviderMessageId("m1".into())).unwrap();
    assert_eq!(m1.unwrap().headers.from[0].address, erin.address);
    let mut people = Vec::new();
    store
        .each_projected("Person", &["address"], |p| {
            people.push(p.str("address")?);
            Ok(true)
        })
        .unwrap();
    people.sort();
    assert_eq!(people, ["erin@example.org", ME]);
}

#[test]
fn a_batch_cannot_delete_or_walk() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let me = address(ME);
    put(&store, 1, &before()[0]).unwrap();
    let deleted = store.in_one_write(|s| s.remove_message(&me, &ProviderMessageId("m0".into())));
    assert!(matches!(deleted, Err(StoreError::NotInOneWrite(_))));
    let walked = store.in_one_write(|s| s.message_ids(&me));
    assert!(matches!(walked, Err(StoreError::NotInOneWrite(_))));
    assert!(
        store
            .has_message(&me, &ProviderMessageId("m0".into()))
            .unwrap()
    );
}

#[test]
fn a_created_object_takes_a_unique_value_another_frees_in_the_batch() {
    // Created with "x", then given "z" once the stored thread that had
    // "z" has let it go: committed in that order, or "z" is not yet free.
    use crate::codec::FieldsBuilder;
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let me = address(ME);
    let key = |id: &str| scoped(&me, id);
    let thread = |id: &str| {
        FieldsBuilder::new()
            .str("key", key(id))
            .str("provider_id", id)
            .build()
    };
    let stored = store.db_create(THREAD, thread("z")).unwrap();
    store
        .in_one_write(|s| {
            let created = s.db_create(THREAD, thread("x"))?;
            let moved = FieldsBuilder::new().str("key", key("y")).build();
            s.db_update(THREAD, stored, moved)?;
            let taken = FieldsBuilder::new()
                .str("key", key("z"))
                .datetime("latest", 5)
                .build();
            s.db_update(THREAD, created, taken)?;
            let later = FieldsBuilder::new().datetime("latest", 9).build();
            s.db_update(THREAD, created, later)?;
            Ok::<_, StoreError>(())
        })
        .unwrap();
    let created = store.find(THREAD, "key", &key("z")).unwrap().unwrap();
    let stored = store.get(THREAD, stored).unwrap();
    assert_eq!(stored.str("key").unwrap(), key("y"));
    assert_eq!(created.str("key").unwrap(), key("z"));
    assert_eq!(created.datetime("latest").unwrap(), 9);
}
