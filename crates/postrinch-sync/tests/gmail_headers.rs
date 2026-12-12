//! A Gmail sync's header pass against a mock of the Gmail API, into a real
//! store: the messages it stores by their headers, a chunk at a time in
//! one write each, come out as storing them one at a time stores them; a
//! label the store lost meanwhile is loaded again; and a message Gmail no
//! longer has is removed.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

mod common;

use common::*;
use postrinch_model::{
    Account, EmailAddress, Flags, Message, Provider, ProviderMessageId, ProviderThreadId, Timestamp,
};
use postrinch_store::Store;
use postrinch_sync::{Envelope, Phase, Progress, SyncReport, parse_headers};
use serde_json::json;
use wiremock::matchers::{method, path, path_regex, query_param};
use wiremock::{Mock, Request, ResponseTemplate};

/// More than two chunks of the header pass (100 each), so one is stored
/// while the next is fetched.
const MANY: usize = 250;

/// The `i`th message the account has: in threads of five, from one of
/// seven people, with labels and flags of four kinds.
struct Spec {
    id: String,
    thread: String,
    labels: Vec<&'static str>,
    headers: Vec<(&'static str, String)>,
    received: i64,
}

fn spec(i: usize) -> Spec {
    let labels = match i % 4 {
        0 => vec!["INBOX"],
        1 => vec!["INBOX", "UNREAD"],
        2 => vec!["Label_1", "STARRED"],
        _ => vec!["INBOX", "Label_1", "UNREAD"],
    };
    Spec {
        id: format!("h{i:03}"),
        thread: format!("t{}", i / 5),
        labels,
        headers: vec![
            ("From", format!("Sender {} <s{}@example.org>", i % 7, i % 7)),
            ("To", "me@example.org".into()),
            ("Subject", format!("subject {i}")),
            ("Message-ID", format!("<h{i}@example.org>")),
        ],
        received: 1_700_000_000_000 + i as i64 * 1_000,
    }
}

fn index_of(id: &str) -> usize {
    id.trim_start_matches('h').parse().unwrap()
}

/// What Gmail answers for the headers of `spec`.
fn metadata(spec: &Spec) -> serde_json::Value {
    let headers: Vec<_> = (spec.headers.iter())
        .map(|(name, value)| json!({"name": name, "value": value}))
        .collect();
    json!({
        "id": spec.id, "threadId": spec.thread, "labelIds": spec.labels,
        "snippet": format!("snippet {}", spec.id),
        "internalDate": spec.received.to_string(), "sizeEstimate": 2048,
        "payload": {"headers": headers},
    })
}

/// An account of the messages `ids`, listed on one page, whose history
/// after the listing is empty. Their headers are answered by `answer`.
async fn mock_account(
    f: &Fixture,
    ids: &[String],
    answer: impl Fn(&Request) -> ResponseTemplate + Send + Sync + 'static,
) {
    get(
        &f.server,
        "profile",
        json!({"emailAddress": "me@example.org", "historyId": "100"}),
    )
    .await;
    mock_labels(&f.server).await;
    let listed: Vec<_> = (ids.iter())
        .map(|id| json!({"id": id, "threadId": "t"}))
        .collect();
    get(&f.server, "messages", json!({"messages": listed})).await;
    Mock::given(method("GET"))
        .and(path_regex("^/gmail/messages/[^/]+$"))
        .and(query_param("format", "metadata"))
        .respond_with(answer)
        .mount(&f.server)
        .await;
    mock_history(&f.server, "100", json!({"historyId": "105"})).await;
}

fn answer_spec(request: &Request) -> ResponseTemplate {
    let id = request.url.path().rsplit('/').next().unwrap();
    ResponseTemplate::new(200).set_body_json(metadata(&spec(index_of(id))))
}

/// `spec` as the store is given it when it is stored by itself, from the
/// same headers.
fn by_itself(me: &EmailAddress, spec: &Spec, known: &HashSet<String>) -> Message {
    let envelope = Envelope {
        account: me.clone(),
        id: ProviderMessageId(spec.id.clone()),
        thread: ProviderThreadId(spec.thread.clone()),
        received: Timestamp::from_millis(spec.received),
        labels: (spec.labels.iter())
            .filter(|l| known.contains(**l))
            .map(|l| (*l).to_owned())
            .collect(),
        flags: Flags {
            unread: spec.labels.contains(&"UNREAD"),
            starred: spec.labels.contains(&"STARRED"),
        },
        snippet: Some(format!("snippet {}", spec.id)),
    };
    let mut block = String::new();
    for (name, value) in &spec.headers {
        block.push_str(&format!("{name}: {value}\r\n"));
    }
    block.push_str("\r\n");
    parse_headers(envelope, block.as_bytes(), 2048).unwrap()
}

/// Everything the store says of the messages `ids`.
fn dump(store: &Store, me: &EmailAddress, ids: &[String]) -> Vec<String> {
    let mut all: Vec<String> = (ids.iter())
        .map(|id| {
            let message = store.message(me, &ProviderMessageId(id.clone()));
            format!("{:?}", message.unwrap())
        })
        .collect();
    let mut waiting = store.undownloaded(me).unwrap();
    waiting.sort();
    all.push(format!("{waiting:?}"));
    all
}

async fn sync(f: &Fixture) -> (SyncReport, Vec<Progress>) {
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let log = Arc::clone(&seen);
    let progress = Arc::new(move |p| log.lock().unwrap().push(p));
    let report = f.sync.sync(&f.me, progress).await.unwrap();
    let seen = seen.lock().unwrap().clone();
    (report, seen)
}

#[tokio::test]
async fn headers_stored_in_chunks_are_stored_as_one_at_a_time() {
    // Paced to a quota well above Gmail's, as it fetches more than its
    // burst.
    let f = fixture_with_quota(100.0).await;
    let ids: Vec<String> = (0..MANY).map(|i| spec(i).id).collect();
    mock_account(&f, &ids, answer_spec).await;
    let (report, progress) = sync(&f).await;
    assert_eq!(report.headers, MANY);
    let finished = Progress::Working {
        phase: Phase::Headers,
        done: MANY,
        total: MANY,
    };
    assert!(progress.contains(&finished), "{progress:?}");

    // The same messages, stored one at a time into a store with the same
    // labels.
    let dir = tempfile::tempdir().unwrap();
    let one_by_one = Store::open(dir.path()).unwrap();
    one_by_one
        .put_account(&Account::new(f.me.clone(), Provider::Google))
        .unwrap();
    let mut known = HashSet::new();
    for label in f.store.labels(&f.me).unwrap() {
        known.insert(label.provider_id.clone());
        one_by_one.put_label(&f.me, &label).unwrap();
    }
    for i in 0..MANY {
        let message = by_itself(&f.me, &spec(i), &known);
        one_by_one.put_message(&message, None).unwrap();
    }
    let batched = dump(&f.store, &f.me, &ids);
    assert_eq!(batched, dump(&one_by_one, &f.me, &ids));
    assert!(batched[2].contains("Label_1") && batched[3].contains("unread: true"));
}

#[tokio::test]
async fn a_label_lost_meanwhile_is_loaded_again_and_the_message_stored() {
    let f = fixture().await;
    let ids = vec![spec(2).id];
    // The store loses Receipts (Label_1) between the labels being read and
    // the message carrying it being stored.
    let (store, me, lost) = (f.store.clone(), f.me.clone(), AtomicBool::new(false));
    mock_account(&f, &ids, move |request| {
        if !lost.swap(true, Ordering::SeqCst) {
            store.remove_label(&me, "Label_1").unwrap();
        }
        answer_spec(request)
    })
    .await;
    let (report, _) = sync(&f).await;
    assert_eq!(report.headers, 1);
    let labels_read = (f.server.received_requests().await.unwrap().iter())
        .filter(|r| r.url.path() == "/gmail/labels")
        .count();
    assert_eq!(labels_read, 2, "the labels were loaded again");
    let message = f.store.message(&f.me, &ProviderMessageId(ids[0].clone()));
    assert_eq!(message.unwrap().unwrap().labels, ["Label_1"]);
}

#[tokio::test]
async fn a_message_gmail_no_longer_has_is_removed() {
    let f = fixture().await;
    let ids: Vec<String> = vec![spec(0).id, spec(1).id];
    // h001 was stored half way before (no content), so it is fetched
    // again; Gmail no longer has it.
    let half = by_itself(&f.me, &spec(1), &HashSet::new());
    f.store.fail_creates("MessageContent", 1);
    assert!(f.store.put_message(&half, None).is_err());
    assert!(f.store.has_any_of_message(&f.me, &half.id).unwrap());
    Mock::given(method("GET"))
        .and(path("/gmail/messages/h001"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&f.server)
        .await;
    mock_account(&f, &ids, answer_spec).await;
    let (report, progress) = sync(&f).await;
    assert_eq!((report.headers, report.removed), (1, 1));
    assert!(!f.store.has_any_of_message(&f.me, &half.id).unwrap());
    assert!(
        f.store
            .has_message(&f.me, &ProviderMessageId(ids[0].clone()))
            .unwrap()
    );
    let finished = Progress::Working {
        phase: Phase::Headers,
        done: 2,
        total: 2,
    };
    assert!(progress.contains(&finished), "{progress:?}");
}
