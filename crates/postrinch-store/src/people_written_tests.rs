use postrinch_model::{
    Account, EmailAddress, Flags, Label, LabelKind, Mailbox, Message, MessageHeaders, Provider,
    ProviderMessageId, ProviderThreadId, SystemLabel, Timestamp,
};

use super::*;
use crate::format::{INFO, INFO_KEY};

const DAY: i64 = 24 * 60 * 60 * 1000;
/// A moment to count from: 14 Nov 2023.
const T0: i64 = 1_700_000_000_000;

fn address(text: &str) -> EmailAddress {
    EmailAddress::parse(text).unwrap()
}

fn mailbox(text: &str) -> Mailbox {
    Mailbox::new(None, address(text))
}

/// A store with the accounts `me@example.org` and `work@example.org`, each
/// with Sent and Drafts.
fn store(dir: &std::path::Path) -> Store {
    let store = Store::open(dir).unwrap();
    for me in ["me@example.org", "work@example.org"] {
        let me = address(me);
        store
            .put_account(&Account::new(me.clone(), Provider::Google))
            .unwrap();
        for label in [SystemLabel::Sent, SystemLabel::Drafts] {
            let id = label.provider_id();
            store
                .put_label(&me, &Label::new(id, id, LabelKind::System(label)))
                .unwrap();
        }
    }
    store
}

/// Message `id` of `account`, from `from` to `to`, at `at`, with `labels`.
fn message(account: &str, id: &str, from: &str, to: &[&str], at: i64, labels: &[&str]) -> Message {
    Message {
        account: address(account),
        id: ProviderMessageId(id.into()),
        thread: ProviderThreadId(format!("t-{id}")),
        headers: MessageHeaders {
            from: vec![mailbox(from)],
            to: to.iter().map(|a| mailbox(a)).collect(),
            ..Default::default()
        },
        received: Timestamp::from_millis(at),
        labels: labels.iter().map(|l| (*l).to_owned()).collect(),
        flags: Flags::default(),
        snippet: String::new(),
        body_text: String::new(),
        downloaded: true,
        attachments: Vec::new(),
        size: 0,
    }
}

/// How much `who` was written to, as kept.
fn wrote(store: &Store, who: &str) -> Option<Wrote> {
    let person = store.find(TYPE, "address", who).unwrap()?;
    Wrote::of(&person).unwrap()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn a_message_halves_every_thirty_days_and_order_does_not_matter() {
    let once = Wrote::once(T0);
    assert!(close(once.at(T0), 1.0));
    assert!(close(once.at(T0 + 30 * DAY), 0.5));
    assert!(close(once.at(T0 + 60 * DAY), 0.25));
    // Mail dated after now counts as of its date, never more.
    assert!(close(once.at(T0 - DAY), 1.0));

    let forward = Wrote::once(T0).and(T0 + 30 * DAY).and(T0 + 90 * DAY);
    let backward = Wrote::once(T0 + 90 * DAY).and(T0).and(T0 + 30 * DAY);
    assert_eq!(forward.at, backward.at);
    assert!(close(forward.weight, backward.weight));
    // 1/8 + 1/4 + 1 on the day of the last.
    assert!(close(forward.at(T0 + 90 * DAY), 1.375));
}

#[test]
fn mail_the_account_sent_counts_once_for_each_recipient_but_itself() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let to = ["ada@example.org", "me@example.org"];
    let sent = message("me@example.org", "m1", "me@example.org", &to, T0, &["SENT"]);
    store.put_message(&sent, None).unwrap();
    // Stored again, as sync does: not counted again.
    store.put_message(&sent, None).unwrap();
    assert_eq!(wrote(&store, "ada@example.org"), Some(Wrote::once(T0)));
    assert_eq!(wrote(&store, "me@example.org"), None, "the account itself");

    // From an alias, in Sent.
    let alias = message(
        "me@example.org",
        "m2",
        "me.too@example.org",
        &["bob@example.org"],
        T0,
        &["SENT"],
    );
    store.put_message(&alias, None).unwrap();
    assert_eq!(wrote(&store, "bob@example.org"), Some(Wrote::once(T0)));
}

#[test]
fn received_mail_and_drafts_do_not_count_until_a_draft_is_sent() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let received = message(
        "me@example.org",
        "m1",
        "cat@example.org",
        &["me@example.org", "dan@example.org"],
        T0,
        &[],
    );
    store.put_message(&received, None).unwrap();
    assert_eq!(wrote(&store, "dan@example.org"), None);

    let mut draft = message(
        "me@example.org",
        "m2",
        "me@example.org",
        &["eve@example.org"],
        T0,
        &["DRAFT"],
    );
    store.put_message(&draft, None).unwrap();
    assert_eq!(wrote(&store, "eve@example.org"), None, "not sent yet");
    // The same message, sent.
    draft.labels = vec!["SENT".into()];
    store.put_message(&draft, None).unwrap();
    store.put_message(&draft, None).unwrap();
    assert_eq!(wrote(&store, "eve@example.org"), Some(Wrote::once(T0)));
}

#[test]
fn the_fill_counts_what_storing_counts() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let messages = [
        message(
            "me@example.org",
            "m1",
            "me@example.org",
            &["ada@example.org"],
            T0,
            &["SENT"],
        ),
        message(
            "me@example.org",
            "m2",
            "me@example.org",
            &["ada@example.org", "bob@example.org"],
            T0 + 40 * DAY,
            &[],
        ),
        message(
            "me@example.org",
            "m3",
            "me.too@example.org",
            &["bob@example.org"],
            T0 + 10 * DAY,
            &["SENT"],
        ),
        // Neither is written: a draft, and what someone else sent.
        message(
            "me@example.org",
            "m4",
            "me@example.org",
            &["cat@example.org"],
            T0,
            &["DRAFT"],
        ),
        message(
            "me@example.org",
            "m5",
            "dan@example.org",
            &["me@example.org", "cat@example.org"],
            T0,
            &[],
        ),
        // The other account's mail from me@: received there, not written by it.
        message(
            "work@example.org",
            "w1",
            "me@example.org",
            &["work@example.org", "cat@example.org"],
            T0,
            &[],
        ),
        // What work@ sent, counted with what me@ sent.
        message(
            "work@example.org",
            "w2",
            "work@example.org",
            &["ada@example.org"],
            T0 + 5 * DAY,
            &["SENT"],
        ),
    ];
    for m in &messages {
        store.put_message(m, None).unwrap();
    }
    let people = [
        "ada@example.org",
        "bob@example.org",
        "cat@example.org",
        "dan@example.org",
        "me@example.org",
    ];
    let live: Vec<Option<Wrote>> = people.iter().map(|p| wrote(&store, p)).collect();
    assert!(live[0].is_some() && live[1].is_some());
    assert_eq!(&live[2..], [None, None, None]);

    // Forgotten, as in a store from before format 10, and filled.
    for person in &people {
        let id = store.find(TYPE, "address", person).unwrap().unwrap().id();
        let none = FieldsBuilder::new().null("wrote").null("wrote_at").build();
        store.db_update(TYPE, id, none).unwrap();
    }
    store.fill_written().unwrap();
    for (person, live) in people.iter().zip(&live) {
        let filled = wrote(&store, person);
        assert_eq!(filled.map(|w| w.at), live.map(|w| w.at), "{person}");
        assert!(
            close(
                filled.map_or(0.0, |w| w.weight),
                live.map_or(0.0, |w| w.weight)
            ),
            "{person}"
        );
    }
    // Again, the same.
    store.fill_written().unwrap();
    assert_eq!(
        wrote(&store, "ada@example.org").map(|w| w.at),
        live[0].map(|w| w.at)
    );
}

#[test]
fn a_store_of_format_9_is_filled_when_it_opens() {
    let dir = tempfile::tempdir().unwrap();
    {
        let store = store(dir.path());
        let sent = message(
            "me@example.org",
            "m1",
            "me@example.org",
            &["ada@example.org"],
            T0,
            &["SENT"],
        );
        store.put_message(&sent, None).unwrap();
        let ada = store
            .find(TYPE, "address", "ada@example.org")
            .unwrap()
            .unwrap()
            .id();
        let none = FieldsBuilder::new().null("wrote").null("wrote_at").build();
        store.db_update(TYPE, ada, none).unwrap();
        let info = || FieldsBuilder::new().str("key", INFO_KEY).u32("version", 9);
        store
            .upsert(INFO, "key", INFO_KEY, info().build(), info().build())
            .unwrap();
    }
    let store = Store::open(dir.path()).unwrap();
    assert_eq!(wrote(&store, "ada@example.org"), Some(Wrote::once(T0)));
}

#[test]
fn people_written_to_come_first_the_most_written_to_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = store(dir.path());
    let now = T0 + 400 * DAY;
    // Mary, weekly until now; Mark, 40 times over a year ago; marge@ once,
    // long before. Martha and Anne Omar mailed the account and were never
    // written to: "mar" starts a word of Martha's name, and is inside one
    // of Anne's.
    let mut n = 0;
    let mut send = |to: &str, at: i64| {
        n += 1;
        let m = message(
            "me@example.org",
            &format!("s{n}"),
            "me@example.org",
            &[to],
            at,
            &["SENT"],
        );
        store.put_message(&m, None).unwrap();
    };
    for week in 0..8 {
        send("mary@example.org", now - week * 7 * DAY);
    }
    for day in 0..40 {
        send("mark@example.org", T0 + day * DAY);
    }
    send("marge@example.org", T0 - 300 * DAY);
    let received = |id: &str, from: Mailbox| {
        let mut m = message(
            "me@example.org",
            id,
            "x@example.org",
            &["me@example.org"],
            T0,
            &[],
        );
        m.headers.from = vec![from];
        m
    };
    let martha = Mailbox::new(Some("Martha Jones".into()), address("mj@example.org"));
    let anne = Mailbox::new(Some("Anne Omar".into()), address("anne@example.org"));
    store.put_message(&received("r1", martha), None).unwrap();
    store.put_message(&received("r2", anne), None).unwrap();

    let found: Vec<String> = store
        .find_people_at("mar", 10, now)
        .unwrap()
        .into_iter()
        .map(|p| p.address)
        .collect();
    assert_eq!(
        found,
        [
            "mary@example.org",
            "mark@example.org",
            "marge@example.org",
            // Never written to: a word starting so first, then by address.
            "mj@example.org",
            "anne@example.org",
        ]
    );
    assert_eq!(store.find_people_at("mar", 2, now).unwrap().len(), 2);
}
