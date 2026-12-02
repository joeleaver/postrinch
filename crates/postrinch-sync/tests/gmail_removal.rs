//! Removing a Gmail account while a pass for it is under way.

use std::time::Duration;

mod common;

use common::*;
use postrinch_model::{Account, Provider};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, ResponseTemplate};

/// The account is removed while Gmail's list of its labels, or of its mail,
/// is on its way; then it is added again, and the pass comes to write.
async fn removed_while_asking(slow: &str, added_again: bool) {
    let f = fixture().await;
    let body = match slow {
        "labels" => json!({"labels": [{"id": "INBOX", "name": "INBOX", "type": "system"}]}),
        _ => json!({"messages": [{"id": "m1", "threadId": "t-m1"}]}),
    };
    Mock::given(method("GET"))
        .and(path(format!("/gmail/{slow}")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(body)
                .set_delay(Duration::from_millis(400)),
        )
        .mount(&f.server)
        .await;
    get(
        &f.server,
        "profile",
        json!({"emailAddress": "me@example.org", "historyId": "100"}),
    )
    .await;
    mock_labels(&f.server).await;
    get(
        &f.server,
        "messages",
        json!({"messages": [{"id": "m1", "threadId": "t-m1"}]}),
    )
    .await;
    mock_meta(&f.server, "m1", &["INBOX"], "Late").await;
    mock_raw(&f.server, "m1", &["INBOX"], "Late").await;
    mock_history(&f.server, "100", json!({"historyId": "100"})).await;

    let removal = async {
        let asked = format!("/gmail/{slow}");
        loop {
            let requests = f.server.received_requests().await.unwrap();
            if requests.iter().any(|r| r.url.path() == asked) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        f.store.remove_account(&f.me).unwrap();
        if added_again {
            add(&f);
        }
    };
    let pass = f.sync.sync(&f.me, quiet());
    let (pass, ()) = tokio::time::timeout(HUNG, async { tokio::join!(pass, removal) })
        .await
        .unwrap();
    assert!(pass.is_err(), "its account went: {pass:?}");
    if !added_again {
        add(&f);
    }
    assert!(f.store.message_ids(&f.me).unwrap().is_empty());
    assert!(f.store.labels(&f.me).unwrap().is_empty());
    assert!(f.store.known_people().unwrap().is_empty());
}

fn add(f: &Fixture) {
    f.store
        .put_account(&Account::new(f.me.clone(), Provider::Google))
        .unwrap();
}

#[tokio::test]
async fn a_pass_under_way_writes_nothing_after_the_removal() {
    removed_while_asking("labels", false).await;
    removed_while_asking("messages", false).await;
}

#[tokio::test]
async fn a_pass_under_way_writes_nothing_for_the_account_added_again() {
    removed_while_asking("labels", true).await;
    removed_while_asking("messages", true).await;
}
